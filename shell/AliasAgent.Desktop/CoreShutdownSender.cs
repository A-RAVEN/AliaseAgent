using System.Net.WebSockets;
using System.Text;
using System.Text.Json;

namespace AliasAgent.Desktop;

/// <summary>
/// 向核心发 `core.shutdown` 的礼停发送器（change `windows-desktop-shell` D3 / 任务 4.2）。
///
/// 与 `CoreLauncher.StopAsync` 的关系：launcher 负责「先礼停、超时再杀树」的顺序与
/// 超时，本类只负责「把礼停请求送到并读到 `{ok:true}`」。生产用真 WebSocket；单测里
/// launcher 注入假发送器（不联网）。
/// </summary>
public interface ICoreShutdownSender
{
    /// <summary>发一次礼停请求，返回核心是否回了 `ok=true`（超时/失败返回 false）。</summary>
    Task<bool> RequestShutdownAsync(int port, TimeSpan timeout, CancellationToken cancellationToken);
}

/// <summary>真 WebSocket 实现：连 `ws://127.0.0.1:&lt;port&gt;/ws`，发 `core.shutdown`。</summary>
public sealed class WebSocketCoreShutdownSender : ICoreShutdownSender
{
    private readonly Action<string> _log;

    private readonly string? _expectedLaunchId;

    public WebSocketCoreShutdownSender(Action<string>? log = null, string? expectedLaunchId = null)
    {
        _log = log ?? (_ => { });
        _expectedLaunchId = expectedLaunchId;
    }

    public async Task<bool> RequestShutdownAsync(int port, TimeSpan timeout,
        CancellationToken cancellationToken)
    {
        using var socket = new ClientWebSocket();
        using var timeoutCts = CancellationTokenSource.CreateLinkedTokenSource(cancellationToken);
        timeoutCts.CancelAfter(timeout);
        try
        {
            await socket.ConnectAsync(
                new Uri($"ws://127.0.0.1:{port}{CoreReadinessProbe.WebSocketPath}"),
                timeoutCts.Token).ConfigureAwait(false);
            if (_expectedLaunchId != null)
            {
                using var ping = await RequestAsync(socket, CoreReadinessProbe.PingMethod, 1, timeoutCts.Token)
                    .ConfigureAwait(false);
                if (!ping.RootElement.TryGetProperty("result", out var pingResult) ||
                    pingResult.ValueKind != JsonValueKind.Object ||
                    !pingResult.TryGetProperty("ok", out var pingOk) || pingOk.ValueKind != JsonValueKind.True ||
                    !CoreReadinessProbe.MatchesLaunch(pingResult, _expectedLaunchId))
                {
                    _log($"[shell] 端口 {port} 上的核心归属不匹配，跳过礼停。");
                    return false;
                }
            }

            using var document = await RequestAsync(socket, "core.shutdown", 2, timeoutCts.Token)
                .ConfigureAwait(false);
            var ok = document.RootElement.TryGetProperty("result", out var payload) &&
                     payload.ValueKind == JsonValueKind.Object &&
                     payload.TryGetProperty("ok", out var okElement) &&
                     okElement.ValueKind == JsonValueKind.True;
            _log($"[shell] core.shutdown 响应：{document.RootElement.GetRawText()}（ok={ok}）");
            return ok;
        }
        catch (Exception e)
        {
            _log($"[shell] core.shutdown 请求失败：{e.GetType().Name}: {e.Message}");
            return false;
        }
    }

    private const int MaxResponseBytes = 65536;

    private static async Task<JsonDocument> RequestAsync(
        ClientWebSocket socket, string method, int id, CancellationToken cancellationToken)
    {
        var request = $"{{\"jsonrpc\":\"2.0\",\"id\":{id},\"method\":\"{method}\",\"params\":{{}}}}";
        await socket.SendAsync(Encoding.UTF8.GetBytes(request), WebSocketMessageType.Text, true,
            cancellationToken).ConfigureAwait(false);

        var buffer = new byte[8192];
        using var message = new MemoryStream();
        while (true)
        {
            message.Position = 0;
            message.SetLength(0);
            WebSocketReceiveResult result;
            do
            {
                result = await socket.ReceiveAsync(buffer, cancellationToken).ConfigureAwait(false);
                if (result.MessageType == WebSocketMessageType.Close)
                    throw new WebSocketException($"核心断开连接：{method}");
                if (message.Length + result.Count > MaxResponseBytes)
                    throw new InvalidDataException($"响应体积超过上限（{MaxResponseBytes} 字节）：{method}");
                message.Write(buffer, 0, result.Count);
            } while (!result.EndOfMessage);

            if (result.MessageType != WebSocketMessageType.Text) continue;

            var doc = JsonDocument.Parse(message.GetBuffer().AsMemory(0, (int)message.Length));
            var root = doc.RootElement;
            if (root.ValueKind != JsonValueKind.Object)
            {
                doc.Dispose();
                continue;
            }
            if (!root.TryGetProperty("id", out var idProp) || idProp.ValueKind == JsonValueKind.Null)
            {
                if (root.TryGetProperty("error", out _)) return doc;
                doc.Dispose();
                continue;
            }
            if (idProp.ValueKind == JsonValueKind.Number && idProp.TryGetInt32(out var receivedId) && receivedId == id)
            {
                return doc;
            }
            doc.Dispose();
        }
    }
}
