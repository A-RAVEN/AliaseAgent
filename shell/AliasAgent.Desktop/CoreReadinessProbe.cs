using System.Diagnostics;
using System.Net.WebSockets;
using System.Text;
using System.Text.Json;

namespace AliasAgent.Desktop;

/// <summary>
/// 核心就绪探测（change `windows-desktop-shell` D3 / 任务 3.8）。
///
/// 只有 `ws://127.0.0.1:&lt;port&gt;/ws` 上收到 `core.ping` 的 `result.ok = true` 才算就绪：
/// 「连上 TCP」不算（那只是端口有人在听），回了 JSON-RPC 错误也不算。
///
/// 三个等待参数是**壳自己的**（design 附录 B 第 5 条）：数值借自
/// `web/src/tokens.ts` 的三个 `kDefault…Ms` 常量，语义不同（那三个是重连退避/心跳），
/// 取同值只为不新增第二套等待数量级；单元测试把这两边绑死防漂移。
/// </summary>
public sealed class CoreReadinessProbe
{
    /// <summary>重试间隔（毫秒）。</summary>
    public const int RetryIntervalMs = 1000;

    /// <summary>单次探测等待上限（毫秒）。</summary>
    public const int PerAttemptTimeoutMs = 5000;

    /// <summary>就绪总预算（毫秒）。</summary>
    public const int TotalBudgetMs = 30000;

    /// <summary>探针发出的方法名（逐字核对用）。</summary>
    public const string PingMethod = "core.ping";

    /// <summary>核心 WebSocket 路径。</summary>
    public const string WebSocketPath = "/ws";

    private readonly Action<string> _log;
    private readonly int _retryIntervalMs;
    private readonly int _perAttemptTimeoutMs;
    private readonly int _totalBudgetMs;
    private readonly string? _expectedLaunchId;

    public CoreReadinessProbe(
        Action<string>? log = null,
        int? retryIntervalMs = null,
        int? perAttemptTimeoutMs = null,
        int? totalBudgetMs = null,
        string? expectedLaunchId = null)
    {
        _log = log ?? (_ => { });
        _retryIntervalMs = retryIntervalMs ?? RetryIntervalMs;
        _perAttemptTimeoutMs = perAttemptTimeoutMs ?? PerAttemptTimeoutMs;
        _expectedLaunchId = expectedLaunchId;
        _totalBudgetMs = totalBudgetMs ?? TotalBudgetMs;
    }

    /// <summary>在总预算内反复探测，返回是否就绪（预算耗尽 = false）。</summary>
    public async Task<bool> WaitUntilReadyAsync(int port, CancellationToken cancellationToken = default)
    {
        var stopwatch = Stopwatch.StartNew();
        var attempt = 0;
        while (stopwatch.ElapsedMilliseconds < _totalBudgetMs)
        {
            cancellationToken.ThrowIfCancellationRequested();
            attempt++;
            var remaining = _totalBudgetMs - (int)stopwatch.ElapsedMilliseconds;
            var timeout = Math.Min(_perAttemptTimeoutMs, Math.Max(remaining, 50));
            var result = await AttemptOnceAsync(port, TimeSpan.FromMilliseconds(timeout), cancellationToken).ConfigureAwait(false);
            _log($"[shell] core.ping 第 {attempt} 次尝试 ⇒ {result.Outcome}（{result.Timing}，{result.FailureCategory ?? "已应答"}；已用 {stopwatch.ElapsedMilliseconds}ms / 预算 {_totalBudgetMs}ms）");
            switch (result.Outcome)
            {
                case AttemptOutcome.Ready:
                    _log($"[shell] 核心就绪：core.ping ok（端口 {port}，第 {attempt} 次尝试）");
                    return true;
                case AttemptOutcome.WrongCore:
                case AttemptOutcome.JsonRpcError:
                    return false;
                case AttemptOutcome.NotReady:
                    break;
            }

            var elapsed = (int)stopwatch.ElapsedMilliseconds;
            var wait = Math.Min(_retryIntervalMs, Math.Max(_totalBudgetMs - elapsed, 0));
            if (wait <= 0) break;
            try
            {
                await Task.Delay(wait, cancellationToken).ConfigureAwait(false);
            }
            catch (OperationCanceledException)
            {
                return false;
            }
        }

        _log($"[shell] 核心在 {_totalBudgetMs}ms 内没有响应 {PingMethod}（尝试 {attempt} 次）");
        return false;
    }

    internal enum AttemptOutcome
    {
        Ready,
        NotReady,
        JsonRpcError,
        WrongCore,
    }

    internal readonly record struct PingAttempt(AttemptOutcome Outcome, long? HandshakeMs, long TotalMs, string? Failure)
    {
        internal string Timing => HandshakeMs is long handshake
            ? $"握手 {handshake}ms，RPC {TotalMs - handshake}ms"
            : $"握手未完成，耗时 {TotalMs}ms";
        internal string? FailureCategory => Failure == null ? null :
            (HandshakeMs.HasValue ? "Rpc." : "Handshake.") + Failure;
    }

    internal static bool MatchesLaunch(JsonElement payload, string? expectedLaunchId) =>
        expectedLaunchId == null ||
        (payload.TryGetProperty("launchId", out var id) &&
         id.ValueKind == JsonValueKind.String &&
         string.Equals(id.GetString(), expectedLaunchId, StringComparison.Ordinal));

    internal async Task<bool> VerifyAttachmentAsync(int port, string challenge,
        Func<JsonElement, bool> verify, CancellationToken cancellationToken) =>
        (await AttemptOnceAsync(port, TimeSpan.FromMilliseconds(PerAttemptTimeoutMs), cancellationToken, challenge, verify)
            .ConfigureAwait(false)).Outcome == AttemptOutcome.Ready;

    internal async Task<PingAttempt> AttemptOnceAsync(int port, TimeSpan timeout, CancellationToken cancellationToken,
        string? challenge = null, Func<JsonElement, bool>? verify = null)
    {
        var clock = Stopwatch.StartNew();
        long? handshakeMs = null;
        PingAttempt Finish(AttemptOutcome outcome, string? failure = null) =>
            new(outcome, handshakeMs, clock.ElapsedMilliseconds, failure);
        using var socket = new ClientWebSocket();
        using var timeoutCts = CancellationTokenSource.CreateLinkedTokenSource(cancellationToken);
        timeoutCts.CancelAfter(timeout);
        try
        {
            await socket.ConnectAsync(new Uri($"ws://127.0.0.1:{port}{WebSocketPath}"), timeoutCts.Token)
                .ConfigureAwait(false);
            handshakeMs = clock.ElapsedMilliseconds;
            var parameters = challenge == null ? "{}" : JsonSerializer.Serialize(new { desktopChallenge = challenge });
            var request = $"{{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"{PingMethod}\",\"params\":{parameters}}}";
            await socket.SendAsync(Encoding.UTF8.GetBytes(request), WebSocketMessageType.Text, true,
                timeoutCts.Token).ConfigureAwait(false);

            var buffer = new byte[8192];
            using var messageStream = new MemoryStream();
            while (true)
            {
                messageStream.Position = 0;
                messageStream.SetLength(0);
                WebSocketReceiveResult result;
                do
                {
                    result = await socket.ReceiveAsync(buffer, timeoutCts.Token).ConfigureAwait(false);
                    if (result.MessageType == WebSocketMessageType.Close) return Finish(AttemptOutcome.NotReady, "PeerClosed");
                    if (messageStream.Length + result.Count > 65536) return Finish(AttemptOutcome.NotReady, "OversizedResponse");
                    messageStream.Write(buffer, 0, result.Count);
                } while (!result.EndOfMessage);

                if (result.MessageType != WebSocketMessageType.Text) continue;

                var text = Encoding.UTF8.GetString(messageStream.GetBuffer(), 0, (int)messageStream.Length);
                using var document = JsonDocument.Parse(text);
                var root = document.RootElement;
                if (root.ValueKind != JsonValueKind.Object) continue;

                // Skip server-pushed notifications (no id, or id not matching our request id=1).
                if (!root.TryGetProperty("id", out var idProp) || idProp.ValueKind == JsonValueKind.Null)
                {
                    if (root.TryGetProperty("error", out _))
                    {
                        _log("[shell] core.ping 回了 JSON-RPC 错误");
                        return Finish(AttemptOutcome.JsonRpcError, "JsonRpcError");
                    }
                    continue;
                }
                if (idProp.ValueKind != JsonValueKind.Number || !idProp.TryGetInt32(out var receivedId) || receivedId != 1)
                {
                    continue;
                }

                if (root.TryGetProperty("error", out _))
                {
                    _log("[shell] core.ping 回了 JSON-RPC 错误");
                    return Finish(AttemptOutcome.JsonRpcError, "JsonRpcError");
                }

                if (root.TryGetProperty("result", out var payload) &&
                    payload.ValueKind == JsonValueKind.Object &&
                    payload.TryGetProperty("ok", out var ok) &&
                    ok.ValueKind == JsonValueKind.True)
                {
                    if (verify != null)
                        return verify(payload) ? Finish(AttemptOutcome.Ready) : Finish(AttemptOutcome.WrongCore, "AttachmentMismatch");
                    if (MatchesLaunch(payload, _expectedLaunchId)) return Finish(AttemptOutcome.Ready);
                    _log($"[shell] 端口 {port} 已由其他核心占用，拒绝连接。");
                    return Finish(AttemptOutcome.WrongCore, "LaunchIdMismatch");
                }

                _log("[shell] core.ping 响应没有 result.ok=true");
                return Finish(AttemptOutcome.NotReady, "UnexpectedResponse");
            }
        }
        catch (Exception error)
        {
            if (timeoutCts.IsCancellationRequested)
                return Finish(AttemptOutcome.NotReady, cancellationToken.IsCancellationRequested ? "Cancelled" : "Timeout");
            return Finish(AttemptOutcome.NotReady, CorePingClient.ClassifyFailure(error));
        }
    }
}
