using System.Net.WebSockets;
using System.Text;
using System.Text.Json;

namespace AliasAgent.Desktop;

/// <summary>一次取栈的结果。</summary>
public sealed record VmServiceStackResult(
    bool Ok,
    bool Skipped,
    string StacksPath,
    int IsolateCount,
    int FramesTotal,
    string Detail);

/// <summary>
/// VM service 取栈客户端（change `core-health-watchdog` D2 第 3 级 / 任务 8.1）。
///
/// 通道来源：核心启动时带 `--enable-vm-service=0`，启动后把 `Service.getInfo()` 的 URI
/// 写进 `~/.aliasagent/core.vmuri`（**落文件不落 stdout** —— stdout 本身可能就是故障点）。
/// 本类读那个文件、连 WS、`getVM` → 逐 isolate `getStack`，写 `stacks.txt`。
///
/// **实测结论（design Open Question #1，2026-11-29 本机复现）**：主 isolate 被同步
/// `sleep()` 阻塞时，VM service 仍然回答 `getVM`（VM 级），但 `getIsolate` / `getStack`
/// （isolate 级）**不返回** —— 它们要等 isolate 到 safepoint。所以：
///   - 每个请求都有自己的超时（复用 `core.health.ping_timeout_ms`，不另造数）；
///   - 超时必须**明确记录**原因并交给下一级（MiniDump），不许静默当成「没栈」；
///   - 这条通道仍然有价值：它能把「VM service 活着 / isolate 级无响应」这个区分写进
///     事件包 —— 这正是「事件循环死了但进程还在」的正脸特征。
/// </summary>
public sealed class VmServiceStackClient
{
    /// <summary>`core.vmuri` 的两种可接受形状：JSON（本产品写法）或裸 URI 一行。</summary>
    public static string? ReadWsUri(string path, Action<string>? log = null)
    {
        if (!File.Exists(path))
        {
            log?.Invoke($"[shell] 没有 {path}（核心未启用 VM service 或已停机）");
            return null;
        }

        string text;
        try
        {
            text = File.ReadAllText(path).Trim();
        }
        catch (Exception e)
        {
            log?.Invoke($"[shell] 读 {path} 失败：{e.GetType().Name}: {e.Message}");
            return null;
        }

        if (text.Length == 0) return null;
        if (text.StartsWith('{'))
        {
            try
            {
                using var document = JsonDocument.Parse(text);
                var root = document.RootElement;
                if (root.TryGetProperty("ws", out var ws) && ws.ValueKind == JsonValueKind.String)
                {
                    return ws.GetString();
                }

                if (root.TryGetProperty("uri", out var uri) && uri.ValueKind == JsonValueKind.String)
                {
                    return HttpToWs(uri.GetString());
                }
            }
            catch (Exception e)
            {
                log?.Invoke($"[shell] {path} 不是合法 JSON：{e.Message}");
                return null;
            }
        }

        // 裸 URI 一行（容忍别的手工写法）：http(s) → ws，路径补 /ws。
        return HttpToWs(text);
    }

    /// <summary>把 VM service 的 http URI 换成 WS 端点（`&lt;base&gt;/ws`）。</summary>
    public static string? HttpToWs(string? httpUri)
    {
        if (string.IsNullOrWhiteSpace(httpUri)) return null;
        if (!Uri.TryCreate(httpUri, UriKind.Absolute, out var uri)) return null;
        if (uri.Scheme != "http" && uri.Scheme != "ws") return null;
        var rawPath = uri.AbsolutePath;
        // 已经是 `/ws` 结尾的 ws URI 直接原样返回（裸 URI 文件里可能已经写了完整端点）。
        if (uri.Scheme == "ws" && rawPath.TrimEnd('/').EndsWith("/ws", StringComparison.Ordinal))
        {
            return uri.ToString();
        }

        var basePath = rawPath.EndsWith('/') ? rawPath : rawPath + "/";
        var builder = new UriBuilder(uri) { Scheme = "ws", Path = basePath + "ws" };
        return builder.Uri.ToString();
    }

    private readonly Action<string> _log;
    private readonly TimeSpan _requestTimeout;

    public VmServiceStackClient(TimeSpan requestTimeout, Action<string>? log = null)
    {
        _requestTimeout = requestTimeout <= TimeSpan.Zero ? TimeSpan.FromSeconds(3) : requestTimeout;
        _log = log ?? (_ => { });
    }

    /// <summary>
    /// 抓全 isolate 栈并写 <paramref name="stacksPath"/>。
    ///
    /// 返回的 <see cref="VmServiceStackResult"/> 无论成功失败都会把**原因**写进文件头
    /// （事件包里没有「抓了什么算什么」）。
    /// </summary>
    public async Task<VmServiceStackResult> CaptureAsync(
        string vmUriPath,
        string stacksPath,
        CancellationToken cancellationToken,
        bool enabled = true)
    {
        var timeline = new List<string>();
        if (!enabled)
        {
            const string reason = "core.health.vm_service=false：第 3 级（VM service 栈）被配置关闭，从 MiniDump 起";
            WriteReport(stacksPath, reason, timeline);
            return new VmServiceStackResult(false, true, stacksPath, 0, 0, reason);
        }

        var wsUri = ReadWsUri(vmUriPath, _log);
        if (wsUri == null)
        {
            const string reason = "core.vmuri 不可得（核心未启用 VM service / 文件缺失）：第 3 级不可用";
            WriteReport(stacksPath, reason, timeline);
            return new VmServiceStackResult(false, false, stacksPath, 0, 0, reason);
        }

        timeline.Add("通过 core.vmuri 连接 VM service");
        using var socket = new ClientWebSocket();
        var requests = new VmRequestChannel(socket);
        try
        {
            using (var connectCts = CancellationTokenSource.CreateLinkedTokenSource(cancellationToken))
            {
                connectCts.CancelAfter(_requestTimeout);
                await socket.ConnectAsync(new Uri(wsUri), connectCts.Token).ConfigureAwait(false);
            }

            requests.Start();

            var vm = await requests.CallAsync("getVM", null, _requestTimeout, cancellationToken)
                .ConfigureAwait(false);
            if (vm == null)
            {
                var reason = $"VM service 连上了但 getVM 在 {_requestTimeout.TotalMilliseconds:F0}ms 内没有响应";
                WriteReport(stacksPath, reason, timeline);
                return new VmServiceStackResult(false, false, stacksPath, 0, 0, reason);
            }

            var isolates = new List<(string Id, string Name)>();
            if (vm.Value.TryGetProperty("result", out var result) &&
                result.TryGetProperty("isolates", out var isolateArray) &&
                isolateArray.ValueKind == JsonValueKind.Array)
            {
                foreach (var isolate in isolateArray.EnumerateArray())
                {
                    var id = isolate.TryGetProperty("id", out var idElement) ? idElement.GetString() : null;
                    if (id == null) continue;
                    var name = isolate.TryGetProperty("name", out var nameElement)
                        ? nameElement.GetString() ?? "(无名字)"
                        : "(无名字)";
                    isolates.Add((id, name));
                }
            }

            timeline.Add($"getVM 成功：{isolates.Count} 个 isolate");
            var framesTotal = 0;
            var successes = 0;
            var failures = new List<string>();
            var report = new StringBuilder();
            report.AppendLine($"# VM service isolate 栈（change core-health-watchdog 8.1）");
            report.AppendLine($"# 时间：{DateTime.Now:yyyy-MM-dd HH:mm:ss.fff}");
            report.AppendLine($"# 单请求超时：{_requestTimeout.TotalMilliseconds:F0}ms");
            report.AppendLine();

            foreach (var (id, name) in isolates)
            {
                report.AppendLine($"=== isolate {id}（{name}）===");
                var stack = await requests.CallAsync("getStack",
                        new Dictionary<string, object?> { ["isolateId"] = id },
                        _requestTimeout, cancellationToken)
                    .ConfigureAwait(false);
                if (stack == null)
                {
                    var reason = $"getStack 在 {_requestTimeout.TotalMilliseconds:F0}ms 内没有返回" +
                                 "（实测：主 isolate 被同步阻塞时 isolate 级请求不返回，等不到 safepoint）";
                    report.AppendLine($"  [失败] {reason}");
                    failures.Add($"{id}: {reason}");
                    continue;
                }

                if (stack.Value.TryGetProperty("error", out var error))
                {
                    var reason = $"getStack 回了 JSON-RPC 错误：{error.GetRawText()}";
                    report.AppendLine($"  [失败] {reason}");
                    failures.Add($"{id}: {reason}");
                    continue;
                }

                var frames = 0;
                if (stack.Value.TryGetProperty("result", out var stackResult) &&
                    stackResult.TryGetProperty("frames", out var frameArray) &&
                    frameArray.ValueKind == JsonValueKind.Array)
                {
                    foreach (var frame in frameArray.EnumerateArray())
                    {
                        frames++;
                        var function = frame.TryGetProperty("function", out var functionElement)
                            ? (functionElement.ValueKind == JsonValueKind.Object &&
                               functionElement.TryGetProperty("name", out var nameElement)
                                ? nameElement.GetString()
                                : functionElement.ToString())
                            : "(未知函数)";
                        var script = "";
                        var line = "";
                        if (frame.TryGetProperty("location", out var location))
                        {
                            if (location.TryGetProperty("script", out var scriptElement) &&
                                scriptElement.ValueKind == JsonValueKind.Object &&
                                scriptElement.TryGetProperty("uri", out var uriElement))
                            {
                                script = uriElement.GetString() ?? "";
                            }

                            if (location.TryGetProperty("line", out var lineElement))
                            {
                                line = lineElement.ToString();
                            }
                        }

                        report.AppendLine($"  frame {frames}: {function} @ {script}:{line}");
                    }
                }

                if (frames == 0)
                {
                    report.AppendLine("  [空] 没有帧（isolate 可能已暂停在 VM 入口）");
                }
                else
                {
                    successes++;
                    framesTotal += frames;
                }
            }

            report.AppendLine();
            report.AppendLine($"# 结论：{successes}/{isolates.Count} 个 isolate 取到栈，共 {framesTotal} 帧；" +
                              $"失败 {failures.Count} 个");
            foreach (var failure in failures)
            {
                report.AppendLine($"#   - {failure}");
            }

            await File.WriteAllTextAsync(stacksPath, report.ToString(), cancellationToken).ConfigureAwait(false);
            timeline.Add($"stacks.txt 已写（{framesTotal} 帧）");
            var detail = successes > 0
                ? $"{successes}/{isolates.Count} 个 isolate 取到栈，共 {framesTotal} 帧"
                : $"VM service 应答了 getVM（{isolates.Count} 个 isolate），但 isolate 级栈请求全部失败：" +
                  string.Join("；", failures);
            _log($"[shell] 第 3 级证据：{detail}");
            return new VmServiceStackResult(successes > 0, false, stacksPath, isolates.Count, framesTotal, detail);
        }
        catch (Exception e)
        {
            var reason = $"VM service 取栈失败：{e.GetType().Name}";
            timeline.Add(reason);
            WriteReport(stacksPath, reason, timeline);
            _log($"[shell] 第 3 级证据不可得：{reason}");
            return new VmServiceStackResult(false, false, stacksPath, 0, 0, reason);
        }
        finally
        {
            requests.Dispose();
            try
            {
                using var closeTimeout = new CancellationTokenSource(_requestTimeout);
                await socket.CloseOutputAsync(WebSocketCloseStatus.NormalClosure, "done", closeTimeout.Token)
                    .ConfigureAwait(false);
            }
            catch
            {
                // 连接早就断了：忽略。
            }
        }
    }

    private static void WriteReport(string path, string reason, IReadOnlyList<string> timeline)
    {
        var builder = new StringBuilder();
        builder.AppendLine("# VM service isolate 栈（不可得）");
        builder.AppendLine($"# 时间：{DateTime.Now:yyyy-MM-dd HH:mm:ss.fff}");
        builder.AppendLine($"# 原因：{reason}");
        foreach (var line in timeline)
        {
            builder.AppendLine($"# 过程：{line}");
        }

        try
        {
            var directory = Path.GetDirectoryName(path);
            if (!string.IsNullOrEmpty(directory)) Directory.CreateDirectory(directory);
            File.WriteAllText(path, builder.ToString());
        }
        catch
        {
            // 连失败原因都写不进去：调用方的 incident.json 仍会记 reason。
        }
    }

    /// <summary>
    /// 极简的 JSON-RPC over WS 通道：按 id 收响应、每个请求独立超时。
    ///
    /// 为什么自己写：VM service 是**单通道多请求**的；`ClientWebSocket` 一次只允许一个
    /// 未完成的 `ReceiveAsync`，所以必须有一个收包循环把响应分发给等待者。
    /// </summary>
    private sealed class VmRequestChannel : IDisposable
    {
        private readonly ClientWebSocket _socket;
        private readonly Dictionary<int, TaskCompletionSource<JsonElement?>> _pending = new();
        private readonly CancellationTokenSource _cts = new();
        private Task? _reader;
        private int _nextId = 1;
        private readonly object _gate = new();

        public VmRequestChannel(ClientWebSocket socket)
        {
            _socket = socket;
        }

        public void Start()
        {
            _reader = Task.Run(ReaderLoopAsync);
        }

        private async Task ReaderLoopAsync()
        {
            var buffer = new byte[64 * 1024];
            try
            {
                while (!_cts.IsCancellationRequested && _socket.State == WebSocketState.Open)
                {
                    using var message = new MemoryStream();
                    WebSocketReceiveResult result;
                    do
                    {
                        result = await _socket.ReceiveAsync(buffer, _cts.Token).ConfigureAwait(false);
                        if (result.MessageType == WebSocketMessageType.Close) return;
                        message.Write(buffer, 0, result.Count);
                    } while (!result.EndOfMessage);

                    var text = Encoding.UTF8.GetString(message.ToArray());
                    JsonElement root;
                    try
                    {
                        using var document = JsonDocument.Parse(text);
                        root = document.RootElement.Clone();
                    }
                    catch
                    {
                        continue; // 不是 JSON：跳过（VM service 偶尔有非响应通知）
                    }

                    if (!root.TryGetProperty("id", out var idElement) ||
                        idElement.ValueKind != JsonValueKind.Number ||
                        !idElement.TryGetInt32(out var id))
                    {
                        continue;
                    }

                    TaskCompletionSource<JsonElement?>? completer;
                    lock (_gate) _pending.Remove(id, out completer);
                    completer?.TrySetResult(root);
                }
            }
            catch
            {
                // 连接断了：把所有等待者放掉（它们会超时并记录原因）。
            }
            finally
            {
                lock (_gate)
                {
                    foreach (var completer in _pending.Values) completer.TrySetResult(null);
                    _pending.Clear();
                }
            }
        }

        public async Task<JsonElement?> CallAsync(
            string method,
            Dictionary<string, object?>? parameters,
            TimeSpan timeout,
            CancellationToken cancellationToken)
        {
            var id = Interlocked.Increment(ref _nextId);
            var completer = new TaskCompletionSource<JsonElement?>(TaskCreationOptions.RunContinuationsAsynchronously);
            lock (_gate) _pending[id] = completer;

            var payload = new Dictionary<string, object?>
            {
                ["jsonrpc"] = "2.0",
                ["id"] = id,
                ["method"] = method,
            };
            if (parameters != null) payload["params"] = parameters;
            var bytes = Encoding.UTF8.GetBytes(JsonSerializer.Serialize(payload));
            try
            {
                await _socket.SendAsync(bytes, WebSocketMessageType.Text, true, cancellationToken)
                    .ConfigureAwait(false);
            }
            catch
            {
                lock (_gate) _pending.Remove(id);
                return null;
            }

            using var timeoutCts = CancellationTokenSource.CreateLinkedTokenSource(cancellationToken);
            timeoutCts.CancelAfter(timeout);
            using var registration = timeoutCts.Token.Register(() => completer.TrySetResult(null));
            return await completer.Task.ConfigureAwait(false);
        }

        public void Dispose()
        {
            _cts.Cancel();
            try
            {
                _reader?.Wait(TimeSpan.FromSeconds(1));
            }
            catch
            {
                // 读循环没停下来不影响收尾。
            }

            _cts.Dispose();
        }
    }
}
