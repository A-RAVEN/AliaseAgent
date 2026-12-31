using System.Net.WebSockets;
using System.Text;
using System.Text.Json;
using System.Windows.Forms;

namespace AliasAgent.Desktop;

/// <summary>核心广播的无正文瞬态外部委托通知（`delegation.notice`）。</summary>
public sealed record DelegationNotice(
    string Kind,
    string GroupId,
    string GroupTitle,
    string CallerName,
    string RequestId,
    string? StopReason = null);

/// <summary>核心广播的无正文瞬态群对话/任务完成通知（`session.activity` 的 `completionNotice`）。</summary>
public sealed record GroupCompletionNotice(
    string Kind,
    string GroupId,
    string GroupTitle,
    string DedupeKey,
    string? DelegationRequestId,
    bool ViewedInActiveDesktop,
    string? WorkId = null,
    string? WorkTitle = null,
    string? SenderName = null);

/// <summary>桌面托盘气泡呈现数据（由策略生成，不携带正文与敏感信息）。</summary>
public sealed record DelegationBalloon(
    string Title,
    string Text,
    ToolTipIcon Icon,
    string GroupId);

/// <summary>解析核心 WebSocket 推送的 `session.activity` 中的 `completionNotice`。</summary>
public static class GroupCompletionNoticeParser
{
    public static GroupCompletionNotice? TryParse(string rawJson)
    {
        if (string.IsNullOrWhiteSpace(rawJson)) return null;
        try
        {
            using var doc = JsonDocument.Parse(rawJson);
            var root = doc.RootElement;
            if (root.ValueKind != JsonValueKind.Object) return null;
            if (!root.TryGetProperty("method", out var methodProp) ||
                !string.Equals(methodProp.GetString(), "agent.event", StringComparison.Ordinal))
                return null;
            if (!root.TryGetProperty("params", out var payload) ||
                payload.ValueKind != JsonValueKind.Object)
                return null;
            if (!payload.TryGetProperty("type", out var typeProp) ||
                !string.Equals(typeProp.GetString(), "session.activity", StringComparison.Ordinal))
                return null;
            if (!payload.TryGetProperty("data", out var data) ||
                data.ValueKind != JsonValueKind.Object)
                return null;
            if (!data.TryGetProperty("completionNotice", out var notice) ||
                notice.ValueKind != JsonValueKind.Object)
                return null;

            var kind = ReadString(notice, "kind");
            var groupId = ReadString(notice, "groupId");
            var dedupeKey = ReadString(notice, "dedupeKey");
            if (string.IsNullOrWhiteSpace(kind) ||
                string.IsNullOrWhiteSpace(groupId) ||
                string.IsNullOrWhiteSpace(dedupeKey))
            {
                return null;
            }

            var groupTitle = ReadString(notice, "groupTitle") ?? string.Empty;
            var delegationRequestId = ReadString(notice, "delegationRequestId");
            var viewed = notice.TryGetProperty("viewedInActiveDesktop", out var vProp) &&
                         vProp.ValueKind == JsonValueKind.True;
            var workId = ReadString(notice, "workId");
            var workTitle = ReadString(notice, "workTitle");
            var senderName = ReadString(notice, "senderName");
            return new GroupCompletionNotice(
                kind.Trim(),
                groupId.Trim(),
                groupTitle.Trim(),
                dedupeKey.Trim(),
                string.IsNullOrWhiteSpace(delegationRequestId) ? null : delegationRequestId.Trim(),
                viewed,
                string.IsNullOrWhiteSpace(workId) ? null : workId.Trim(),
                string.IsNullOrWhiteSpace(workTitle) ? null : workTitle.Trim(),
                string.IsNullOrWhiteSpace(senderName) ? null : senderName.Trim());
        }
        catch
        {
            return null;
        }
    }

    private static string? ReadString(JsonElement obj, string name) =>
        obj.TryGetProperty(name, out var prop) && prop.ValueKind == JsonValueKind.String
            ? prop.GetString()
            : null;
}

/// <summary>解析核心 WebSocket 推送的 `delegation.notice` 帧。</summary>
public static class DelegationNoticeParser
{
    public static DelegationNotice? TryParse(string rawJson)
    {
        if (string.IsNullOrWhiteSpace(rawJson)) return null;
        try
        {
            using var doc = JsonDocument.Parse(rawJson);
            var root = doc.RootElement;
            if (root.ValueKind != JsonValueKind.Object) return null;
            if (!root.TryGetProperty("method", out var methodProp) ||
                methodProp.ValueKind != JsonValueKind.String)
                return null;

            var method = methodProp.GetString();
            if (!root.TryGetProperty("params", out var payload) ||
                payload.ValueKind != JsonValueKind.Object)
                return null;

            JsonElement data;
            if (string.Equals(method, "delegation.notice", StringComparison.Ordinal))
            {
                data = payload;
            }
            else if (string.Equals(method, "agent.event", StringComparison.Ordinal) &&
                     payload.TryGetProperty("type", out var typeProp) &&
                     string.Equals(typeProp.GetString(), "delegation.notice", StringComparison.Ordinal) &&
                     payload.TryGetProperty("data", out var nested) &&
                     nested.ValueKind == JsonValueKind.Object)
            {
                data = nested;
            }
            else
            {
                return null;
            }

            var kind = ReadString(data, "kind");
            var groupId = ReadString(data, "groupId");
            var requestId = ReadString(data, "requestId");
            if (string.IsNullOrWhiteSpace(kind) ||
                string.IsNullOrWhiteSpace(groupId) ||
                string.IsNullOrWhiteSpace(requestId))
            {
                return null;
            }

            var groupTitle = ReadString(data, "groupTitle") ?? string.Empty;
            var callerName = ReadString(data, "callerName") ?? string.Empty;
            var stopReason = ReadString(data, "stopReason");
            return new DelegationNotice(
                kind.Trim(),
                groupId.Trim(),
                groupTitle.Trim(),
                callerName.Trim(),
                requestId.Trim(),
                string.IsNullOrWhiteSpace(stopReason) ? null : stopReason.Trim());
        }
        catch
        {
            return null;
        }
    }

    private static string? ReadString(JsonElement obj, string name) =>
        obj.TryGetProperty(name, out var prop) && prop.ValueKind == JsonValueKind.String
            ? prop.GetString()
            : null;
}

/// <summary>
/// 外部委托托盘气泡纯策略：字段校验、有界 `(requestId, kind)` 去重、主窗口前台抑制与文案映射。
/// 绝不触发 `DesktopAlert.Report`（业务委托失败不是桌面壳崩溃）。
/// </summary>
public sealed class DelegationBalloonPolicy
{
    public const int MaxTrackedKeys = 256;
    public static readonly TimeSpan WorkCooldown = TimeSpan.FromSeconds(3);

    private readonly HashSet<string> _seen = new(StringComparer.Ordinal);
    private readonly Queue<string> _order = new();
    private readonly HashSet<string> _seenCompletions = new(StringComparer.Ordinal);
    private readonly Queue<string> _completionOrder = new();
    private readonly Dictionary<string, DateTimeOffset> _lastWorkNoticeByGroup = new(StringComparer.Ordinal);
    private readonly int _capacity;
    private readonly Func<DateTimeOffset> _utcNow;

    public DelegationBalloonPolicy(int capacity = MaxTrackedKeys, Func<DateTimeOffset>? utcNow = null)
    {
        _capacity = Math.Max(1, capacity);
        _utcNow = utcNow ?? (() => DateTimeOffset.UtcNow);
    }

    public int TrackedCount => _seen.Count;
    public int TrackedCompletionCount => _seenCompletions.Count;

    public DelegationBalloon? Evaluate(DelegationNotice? notice, bool isWindowForeground)
    {
        if (notice == null) return null;
        if (string.IsNullOrWhiteSpace(notice.Kind) ||
            string.IsNullOrWhiteSpace(notice.GroupId) ||
            string.IsNullOrWhiteSpace(notice.RequestId))
        {
            return null;
        }

        var key = $"{notice.RequestId}\u001f{notice.Kind}";
        if (!_seen.Add(key)) return null;
        _order.Enqueue(key);
        while (_order.Count > _capacity)
        {
            var oldest = _order.Dequeue();
            _seen.Remove(oldest);
        }

        if (isWindowForeground) return null;

        var groupLabel = string.IsNullOrWhiteSpace(notice.GroupTitle)
            ? notice.GroupId
            : Truncate(notice.GroupTitle, 40);
        var callerLabel = string.IsNullOrWhiteSpace(notice.CallerName)
            ? "外部 Agent "
            : $"{Truncate(notice.CallerName, 24)} ";
        var reasonSuffix = string.IsNullOrWhiteSpace(notice.StopReason)
            ? string.Empty
            : $"（{Truncate(notice.StopReason, 40)}）";

        return notice.Kind switch
        {
            "started" => new DelegationBalloon(
                "收到外部委托",
                $"{callerLabel}向「{groupLabel}」派发了委托任务，正在后台执行。点击查看。",
                ToolTipIcon.Info,
                notice.GroupId),
            "completed" => new DelegationBalloon(
                "外部委托已完成",
                $"「{groupLabel}」的外部委托已完成。点击查看结果。",
                ToolTipIcon.Info,
                notice.GroupId),
            "failed" => new DelegationBalloon(
                "外部委托未完成",
                $"「{groupLabel}」的外部委托执行失败{reasonSuffix}。点击查看详情。",
                ToolTipIcon.Warning,
                notice.GroupId),
            "cancelled" => new DelegationBalloon(
                "外部委托已取消",
                $"「{groupLabel}」的外部委托已取消{reasonSuffix}。点击查看详情。",
                ToolTipIcon.Info,
                notice.GroupId),
            "superseded" => new DelegationBalloon(
                "外部委托已替代",
                $"「{groupLabel}」的外部委托已被新请求替代。点击查看详情。",
                ToolTipIcon.Info,
                notice.GroupId),
            _ => null,
        };
    }

    /// <summary>
    /// 通用群对话/任务完成通知策略：
    ///   - 若 `DelegationRequestId` 非空，无条件跳过（由 L1 `delegation.notice` 专属提示，零竞态去重）；
    ///   - 按 `(groupId, dedupeKey)` 有界去重（上限 256）；
    ///   - 窗口前台且正查看同一群（`isWindowForeground && ViewedInActiveDesktop`）时抑制；前台看其他群照常提示；
    ///   - 同一群的 `work_completed` 施加 3 秒短冷却，但终态 `group_completed` / `group_failed` 不受前序任务冷却抑制。
    /// </summary>
    public DelegationBalloon? EvaluateCompletion(GroupCompletionNotice? notice, bool isWindowForeground)
    {
        if (notice == null) return null;
        if (string.IsNullOrWhiteSpace(notice.Kind) ||
            string.IsNullOrWhiteSpace(notice.GroupId) ||
            string.IsNullOrWhiteSpace(notice.DedupeKey))
        {
            return null;
        }

        if (!string.IsNullOrWhiteSpace(notice.DelegationRequestId))
        {
            return null;
        }

        var key = $"{notice.GroupId}\u001f{notice.DedupeKey}";
        if (!_seenCompletions.Add(key)) return null;
        _completionOrder.Enqueue(key);
        while (_completionOrder.Count > _capacity)
        {
            var oldest = _completionOrder.Dequeue();
            _seenCompletions.Remove(oldest);
        }

        if (isWindowForeground && notice.ViewedInActiveDesktop) return null;

        if (string.Equals(notice.Kind, "work_completed", StringComparison.Ordinal))
        {
            var now = _utcNow();
            if (_lastWorkNoticeByGroup.TryGetValue(notice.GroupId, out var prev) &&
                now - prev < WorkCooldown)
            {
                return null;
            }
            _lastWorkNoticeByGroup[notice.GroupId] = now;
        }

        var groupLabel = string.IsNullOrWhiteSpace(notice.GroupTitle)
            ? notice.GroupId
            : Truncate(notice.GroupTitle, 40);
        var workLabel = string.IsNullOrWhiteSpace(notice.WorkTitle)
            ? (notice.WorkId ?? "正式任务")
            : Truncate(notice.WorkTitle, 40);
        var senderLabel = string.IsNullOrWhiteSpace(notice.SenderName)
            ? "外部 Agent"
            : Truncate(notice.SenderName, 24);

        return notice.Kind switch
        {
            "group_completed" => new DelegationBalloon(
                "群对话已完成",
                $"「{groupLabel}」已有新回复。点击查看。",
                ToolTipIcon.Info,
                notice.GroupId),
            "group_failed" => new DelegationBalloon(
                "群任务需要关注",
                $"「{groupLabel}」本轮执行未完成。点击查看详情。",
                ToolTipIcon.Warning,
                notice.GroupId),
            "work_completed" => new DelegationBalloon(
                "群任务已完成",
                $"「{groupLabel}」的任务「{workLabel}」已完成。点击查看。",
                ToolTipIcon.Info,
                notice.GroupId),
            "external_message" => new DelegationBalloon(
                $"{senderLabel}发来新消息",
                $"「{groupLabel}」有来自 {senderLabel} 的新消息。点击查看。",
                ToolTipIcon.Info,
                notice.GroupId),
            _ => null,
        };
    }

    private static string Truncate(string value, int maxLen) =>
        value.Length <= maxLen ? value : value[..maxLen] + "…";
}

/// <summary>
/// 订阅所托管核心的 `delegation.notice` 推送，并提供热窗口群跳转 RPC（优先 `group`，回退 `groupComposer`）。
/// </summary>
internal sealed class CoreDelegationWatcher
{
    public const int MaxNoticeFrameBytes = 65536;
    private static readonly int[] ReconnectDelaysMs = [500, 1000, 2000, 5000];

    private readonly int _port;
    private readonly string? _expectedLaunchId;
    private readonly string? _expectedProfile;
    private readonly Action<DelegationNotice> _onNotice;
    private readonly Action<GroupCompletionNotice>? _onCompletionNotice;
    private readonly Action<string> _log;

    public CoreDelegationWatcher(
        int port,
        string? expectedLaunchId,
        string? expectedProfile,
        Action<DelegationNotice> onNotice,
        Action<string> log,
        Action<GroupCompletionNotice>? onCompletionNotice = null)
    {
        _port = port;
        _expectedLaunchId = expectedLaunchId;
        _expectedProfile = expectedProfile;
        _onNotice = onNotice ?? throw new ArgumentNullException(nameof(onNotice));
        _onCompletionNotice = onCompletionNotice;
        _log = log ?? (_ => { });
    }

    public async Task RunAsync(CancellationToken cancellationToken)
    {
        var attempt = 0;
        while (!cancellationToken.IsCancellationRequested)
        {
            var connected = false;
            try
            {
                connected = await RunConnectionAsync(cancellationToken).ConfigureAwait(false);
            }
            catch (OperationCanceledException) when (cancellationToken.IsCancellationRequested)
            {
                return;
            }
            catch (Exception e)
            {
                _log($"[shell] 外部委托监听连接中断：{e.GetType().Name}: {e.Message}");
            }

            if (cancellationToken.IsCancellationRequested) return;
            attempt = connected ? 0 : Math.Min(attempt + 1, ReconnectDelaysMs.Length - 1);
            var delay = ReconnectDelaysMs[attempt];
            try
            {
                await Task.Delay(delay, cancellationToken).ConfigureAwait(false);
            }
            catch (OperationCanceledException)
            {
                return;
            }
        }
    }

    private async Task<bool> RunConnectionAsync(CancellationToken cancellationToken)
    {
        using var socket = new ClientWebSocket();
        using (var connectCts = CancellationTokenSource.CreateLinkedTokenSource(cancellationToken))
        {
            connectCts.CancelAfter(TimeSpan.FromSeconds(5));
            await socket.ConnectAsync(
                new Uri($"ws://127.0.0.1:{_port}{CoreReadinessProbe.WebSocketPath}"),
                connectCts.Token).ConfigureAwait(false);
            var pingReq = "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"core.ping\",\"params\":{\"compactEvents\":true}}";
            await socket.SendAsync(Encoding.UTF8.GetBytes(pingReq), WebSocketMessageType.Text, true,
                connectCts.Token).ConfigureAwait(false);

            var verified = await VerifyPingAsync(socket, connectCts.Token).ConfigureAwait(false);
            if (!verified)
            {
                _log($"[shell] 外部委托监听：端口 {_port} 核心归属校验失败，断开重试");
                return false;
            }
        }

        _log($"[shell] 外部委托通知监听已连接核心（端口 {_port}）");
        var buffer = new byte[8192];
        using var message = new MemoryStream();
        while (!cancellationToken.IsCancellationRequested && socket.State == WebSocketState.Open)
        {
            var text = await ReceiveTextFrameSafeAsync(socket, buffer, message, MaxNoticeFrameBytes, cancellationToken)
                .ConfigureAwait(false);
            if (text == null)
            {
                if (socket.State != WebSocketState.Open) return true;
                // Oversized or non-text frame safely drained without disconnecting.
                continue;
            }

            var notice = DelegationNoticeParser.TryParse(text);
            if (notice != null)
            {
                _onNotice(notice);
                continue;
            }

            if (_onCompletionNotice != null)
            {
                var completion = GroupCompletionNoticeParser.TryParse(text);
                if (completion != null)
                {
                    _onCompletionNotice(completion);
                }
            }
        }

        return true;
    }

    private async Task<bool> VerifyPingAsync(ClientWebSocket socket, CancellationToken cancellationToken)
    {
        var buffer = new byte[8192];
        using var message = new MemoryStream();
        while (true)
        {
            var text = await ReceiveTextFrameSafeAsync(socket, buffer, message, MaxNoticeFrameBytes, cancellationToken)
                .ConfigureAwait(false);
            if (text == null)
            {
                if (socket.State != WebSocketState.Open) return false;
                continue;
            }

            using var doc = JsonDocument.Parse(text);
            var root = doc.RootElement;
            if (root.ValueKind != JsonValueKind.Object) continue;
            if (!root.TryGetProperty("id", out var idProp) ||
                idProp.ValueKind != JsonValueKind.Number ||
                !idProp.TryGetInt32(out var id) ||
                id != 1)
            {
                continue;
            }

            if (!root.TryGetProperty("result", out var payload) ||
                payload.ValueKind != JsonValueKind.Object ||
                !payload.TryGetProperty("ok", out var ok) ||
                ok.ValueKind != JsonValueKind.True)
            {
                return false;
            }

            if (!CoreReadinessProbe.MatchesLaunch(payload, _expectedLaunchId))
                return false;

            if (_expectedProfile != null &&
                (!payload.TryGetProperty("profile", out var prof) ||
                 prof.ValueKind != JsonValueKind.String ||
                 !string.Equals(prof.GetString(), _expectedProfile, StringComparison.Ordinal)))
            {
                return false;
            }

            return true;
        }
    }

    /// <summary>
    /// 接收一帧完整 WebSocket 消息：若超过 <paramref name="maxBytes"/>，安全排空剩余分片并丢弃，不主动断连。
    /// 返回 null 表示连接关闭、非文本帧或超大帧已安全跳过。
    /// </summary>
    internal static async Task<string?> ReceiveTextFrameSafeAsync(
        WebSocket socket,
        byte[] buffer,
        MemoryStream message,
        int maxBytes,
        CancellationToken cancellationToken)
    {
        message.Position = 0;
        message.SetLength(0);
        var oversized = false;
        WebSocketReceiveResult result;
        do
        {
            result = await socket.ReceiveAsync(buffer, cancellationToken).ConfigureAwait(false);
            if (result.MessageType == WebSocketMessageType.Close) return null;
            if (!oversized)
            {
                if (message.Length + result.Count > maxBytes)
                {
                    oversized = true;
                    message.SetLength(0);
                }
                else
                {
                    message.Write(buffer, 0, result.Count);
                }
            }
        } while (!result.EndOfMessage);

        if (oversized || result.MessageType != WebSocketMessageType.Text) return null;
        return Encoding.UTF8.GetString(message.GetBuffer(), 0, (int)message.Length);
    }

    /// <summary>热窗口群跳转：优先 `workspace.show { target: "group", id }`，被拒时回退 `groupComposer`。</summary>
    public static async Task<bool> NavigateToGroupAsync(
        int port,
        string? expectedLaunchId,
        string groupId,
        Action<string> log,
        CancellationToken cancellationToken)
    {
        if (string.IsNullOrWhiteSpace(groupId)) return false;
        using var socket = new ClientWebSocket();
        using var timeoutCts = CancellationTokenSource.CreateLinkedTokenSource(cancellationToken);
        timeoutCts.CancelAfter(TimeSpan.FromSeconds(5));
        try
        {
            await socket.ConnectAsync(
                new Uri($"ws://127.0.0.1:{port}{CoreReadinessProbe.WebSocketPath}"),
                timeoutCts.Token).ConfigureAwait(false);
            if (expectedLaunchId != null)
            {
                using var ping = await SendRpcAsync(socket, 1, "core.ping", "{}", timeoutCts.Token)
                    .ConfigureAwait(false);
                if (ping == null ||
                    !ping.RootElement.TryGetProperty("result", out var pr) ||
                    pr.ValueKind != JsonValueKind.Object ||
                    !CoreReadinessProbe.MatchesLaunch(pr, expectedLaunchId))
                {
                    log($"[shell] 气泡跳转取消：端口 {port} 核心归属不匹配");
                    return false;
                }
            }

            var groupParams = JsonSerializer.Serialize(new { target = "group", id = groupId });
            using var first = await SendRpcAsync(socket, 2, "workspace.show", groupParams, timeoutCts.Token)
                .ConfigureAwait(false);
            if (first != null && !first.RootElement.TryGetProperty("error", out _))
            {
                log($"[shell] 已通过 workspace.show(group) 定位到群 {groupId}");
                return true;
            }

            var composerParams = JsonSerializer.Serialize(new { target = "groupComposer", id = groupId });
            using var fallback = await SendRpcAsync(socket, 3, "workspace.show", composerParams, timeoutCts.Token)
                .ConfigureAwait(false);
            var ok = fallback != null && !fallback.RootElement.TryGetProperty("error", out _);
            log(ok
                ? $"[shell] 已通过 workspace.show(groupComposer) 定位到群 {groupId}"
                : $"[shell] workspace.show 定位群 {groupId} 未成功");
            return ok;
        }
        catch (Exception e)
        {
            log($"[shell] workspace.show 跳转群 {groupId} 异常：{e.GetType().Name}: {e.Message}");
            return false;
        }
    }

    private static async Task<JsonDocument?> SendRpcAsync(
        ClientWebSocket socket,
        int id,
        string method,
        string paramsJson,
        CancellationToken cancellationToken)
    {
        var req = $"{{\"jsonrpc\":\"2.0\",\"id\":{id},\"method\":\"{method}\",\"params\":{paramsJson}}}";
        await socket.SendAsync(Encoding.UTF8.GetBytes(req), WebSocketMessageType.Text, true, cancellationToken)
            .ConfigureAwait(false);

        var buffer = new byte[8192];
        using var message = new MemoryStream();
        while (true)
        {
            var text = await ReceiveTextFrameSafeAsync(socket, buffer, message, MaxNoticeFrameBytes, cancellationToken)
                .ConfigureAwait(false);
            if (text == null)
            {
                if (socket.State != WebSocketState.Open) return null;
                continue;
            }

            var doc = JsonDocument.Parse(text);
            var root = doc.RootElement;
            if (root.ValueKind == JsonValueKind.Object &&
                root.TryGetProperty("id", out var idProp) &&
                idProp.ValueKind == JsonValueKind.Number &&
                idProp.TryGetInt32(out var receivedId) &&
                receivedId == id)
            {
                return doc;
            }

            doc.Dispose();
        }
    }
}
