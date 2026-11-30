using System.Diagnostics;
using System.Net;
using System.Net.Sockets;
using System.Net.WebSockets;
using System.Text;
using System.Text.Json;
using AliasAgent.Desktop;
using Xunit.Abstractions;

namespace AliasAgent.Desktop.Tests;

/// <summary>故障注入矩阵里一类的证据（「有界时间内发现 + 归因正确 + 恢复发生」）。</summary>
public sealed class FiEvidence
{
    public required string FailureClass { get; init; }
    public required bool DiscoveredWithinBound { get; init; }
    public required long DiscoveryMs { get; init; }
    public required string Attribution { get; init; }
    public required bool RecoveryHappened { get; init; }
    public required string RecoveryDetail { get; init; }
    public required string Artifacts { get; init; }

    public bool Complete =>
        DiscoveredWithinBound &&
        !string.IsNullOrWhiteSpace(Attribution) &&
        RecoveryHappened;

    public override string ToString() =>
        $"FI-{FailureClass}: {DiscoveryMs}ms 内发现={DiscoveredWithinBound} 归因={Attribution} " +
        $"恢复={RecoveryHappened}（{RecoveryDetail}） 产物={Artifacts}";
}

/// <summary>
/// 故障注入矩阵的**诱导器**（change `core-health-watchdog` 任务 11.1–11.6）。
///
/// 每一类失效一个方法，返回该类的证据读数；11.1–11.5 各自只跑自己那类（失败可归因到类，
/// 互不掩盖），11.6 把五类全跑一遍做汇总断言（**不依赖其它用例的执行顺序** —— 汇总
/// 断言自己产出证据，才叫「防矩阵名存实亡」）。
///
/// 所有用例都用临时 config / 临时 USERPROFILE / 临时 lock / 临时事件包根目录：
/// 一个字节都不落到用户真实 `~/.aliasagent`。
/// </summary>
public static class FiMatrixRunner
{
    /// <summary>临时根目录（config / heartbeat / core.vmuri / incidents 全在里面）。</summary>
    public static string CreateRoot(string tag)
    {
        var root = Path.Combine(Path.GetTempPath(), $"aliasagent_fi_{tag}_" + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(Path.Combine(root, "logs"));
        return root;
    }

    public static int GrabFreePort()
    {
        var listener = new TcpListener(IPAddress.Loopback, 0);
        listener.Start();
        var port = ((IPEndPoint)listener.LocalEndpoint).Port;
        listener.Stop();
        return port;
    }

    /// <summary>
    /// FI 用的健康路径：核心按 `USERPROFILE/.aliasagent` 解析输出目录（`ConfigService.configDir`），
    /// 所以临时根目录下**真正的现场**是 `&lt;root&gt;/.aliasagent`（不是 `&lt;root&gt;` 本身）。
    /// 搞错这一层会让「心跳文件缺失」看起来像假死证据，实际只是路径没对上。
    /// </summary>
    public static CoreHealthPaths HealthPathsFor(string root) =>
        CoreHealthPaths.ForConfigDir(Path.Combine(root, ".aliasagent"));

    /// <summary>
    /// 起一个**真核心**（`dart run bin/alias_agent_core.dart`），并等到 `core.ping` 就绪。
    ///
    /// 环境隔离：`USERPROFILE`/`HOME` 指向临时根 ⇒ 核心的心跳 / VM service URI / 数据库 /
    /// 锁全落在临时目录；`--lock` 也显式给临时路径。
    /// </summary>
    public static async Task<(CoreLauncher Launcher, int Port, List<string> Logs)> StartRealCoreAsync(
        string root,
        string configJson,
        bool enableVmService,
        Action<string> log,
        int? port = null,
        CoreOutputDrain? drain = null)
    {
        var repoRoot = new RepoRootLocator().Locate();
        var dart = new DartExecutableResolver().Resolve();
        var configPath = Path.Combine(root, "config.json");
        File.WriteAllText(configPath, configJson);
        var lockPath = Path.Combine(root, "core.lock");
        var chosenPort = port ?? GrabFreePort();
        var environment = new Dictionary<string, string>
        {
            ["USERPROFILE"] = root,
            ["HOME"] = root,
        };
        var command = CoreCommandBuilder.Build(
            dart, repoRoot, chosenPort, configPath, environment, lockPath, enableVmService);
        var logs = new List<string>();
        var launcher = new CoreLauncher(
            command,
            line =>
            {
                lock (logs) logs.Add(line);
                log(line);
            },
            gracefulStop: new WebSocketCoreShutdownSender(line => log(line)).RequestShutdownAsync,
            gracefulStopTimeout: TimeSpan.FromMilliseconds(1200),
            killTimeout: TimeSpan.FromMilliseconds(8000),
            drain: drain);
        launcher.Start();

        // 首次 `dart run` 要编译，预算给足。
        var probe = new CoreReadinessProbe(line =>
        {
            lock (logs) logs.Add(line);
            log(line);
        }, retryIntervalMs: 500, perAttemptTimeoutMs: 5000, totalBudgetMs: 120_000);
        var ready = await probe.WaitUntilReadyAsync(chosenPort);
        if (!ready)
        {
            var last = launcher.LastOutputLine ?? "(无输出)";
            await StopQuietlyAsync(launcher);
            throw new InvalidOperationException($"真核心没有就绪（最后一行：{last}）");
        }

        return (launcher, chosenPort, logs);
    }

    public static async Task StopQuietlyAsync(CoreLauncher launcher)
    {
        try
        {
            await launcher.StopAsync();
        }
        catch
        {
            // 已经退了。
        }

        try
        {
            if (launcher.Process is { HasExited: false })
            {
                launcher.Process.Kill(entireProcessTree: true);
                launcher.Process.WaitForExit(5000);
            }
        }
        catch
        {
            // 同上。
        }
    }

    /// <summary>最小的 WS JSON-RPC 客户端（一次一问一答，够 FI 用）。</summary>
    public sealed class CoreRpc : IAsyncDisposable
    {
        private readonly ClientWebSocket _socket;
        private readonly List<string> _notifications = new();
        private int _nextId = 1;

        private CoreRpc(ClientWebSocket socket)
        {
            _socket = socket;
        }

        public static async Task<CoreRpc> ConnectAsync(int port, TimeSpan? timeout = null)
        {
            var socket = new ClientWebSocket();
            using var cts = new CancellationTokenSource(timeout ?? TimeSpan.FromSeconds(10));
            await socket.ConnectAsync(new Uri($"ws://127.0.0.1:{port}/ws"), cts.Token);
            return new CoreRpc(socket);
        }

        public async Task<JsonElement> CallAsync(
            string method, object? parameters = null, TimeSpan? timeout = null)
        {
            var id = _nextId++;
            var payload = new Dictionary<string, object?>
            {
                ["jsonrpc"] = "2.0",
                ["id"] = id,
                ["method"] = method,
            };
            if (parameters != null) payload["params"] = parameters;
            var bytes = Encoding.UTF8.GetBytes(JsonSerializer.Serialize(payload));
            using var cts = new CancellationTokenSource(timeout ?? TimeSpan.FromSeconds(20));
            await _socket.SendAsync(bytes, WebSocketMessageType.Text, true, cts.Token);

            var buffer = new byte[64 * 1024];
            while (true)
            {
                using var message = new MemoryStream();
                WebSocketReceiveResult result;
                do
                {
                    result = await _socket.ReceiveAsync(buffer, cts.Token);
                    if (result.MessageType == WebSocketMessageType.Close)
                    {
                        throw new IOException($"核心关掉了 WS（等 {method} 的响应时）");
                    }

                    message.Write(buffer, 0, result.Count);
                } while (!result.EndOfMessage);

                var text = Encoding.UTF8.GetString(message.ToArray());
                using var document = JsonDocument.Parse(text);
                var root = document.RootElement.Clone();
                if (root.TryGetProperty("id", out var idElement) &&
                    idElement.ValueKind == JsonValueKind.Number &&
                    idElement.GetInt32() == id)
                {
                    return root;
                }

                // 事件通知：留一份（调试用）。
                lock (_notifications) _notifications.Add(text.Length > 400 ? text[..400] : text);
            }
        }

        public ValueTask DisposeAsync()
        {
            try
            {
                _socket.Abort();
                _socket.Dispose();
            }
            catch
            {
                // 已断开。
            }

            return ValueTask.CompletedTask;
        }
    }

    // =====================================================================
    // FI-A：核心进程死亡（既有崩溃路径）——归因 + **不**自动重启
    // =====================================================================

    public static async Task<FiEvidence> RunAAsync(string root, Action<string> log)
    {
        var config = """{"version":1,"core":{"health":{"ping_interval_ms":300,"ping_timeout_ms":200,"ping_failures":1}}}""";
        var configPath = Path.Combine(root, "config.json");
        File.WriteAllText(configPath, config);
        var healthConfig = CoreHealthConfig.Load(configPath, log);
        var paths = HealthPathsFor(root);

        var repoRoot = new RepoRootLocator().Locate();
        var dart = new DartExecutableResolver().Resolve();
        var lockPath = Path.Combine(root, "core.lock");
        var environment = new Dictionary<string, string> { ["USERPROFILE"] = root, ["HOME"] = root };
        var command = CoreCommandBuilder.Build(
            dart, repoRoot, GrabFreePort(), configPath, environment, lockPath);

        var logs = new List<string>();
        // 用 ping.exe 当核心替身：验的是真实的 Process.Exited → UnexpectedExit 链路。
        var fakeCommand = new CoreCommand
        {
            FileName = "ping.exe",
            ArgumentList = new[] { "-n", "120", "127.0.0.1" },
            WorkingDirectory = Path.GetTempPath(),
            PreviewText = "ping.exe -n 120 127.0.0.1（FI-A 核心替身）",
            Port = command.Port,
        };
        var launcher = new CoreLauncher(fakeCommand, line =>
        {
            lock (logs) logs.Add(line);
            log(line);
        });

        var crashReported = new TaskCompletionSource<int>(TaskCreationOptions.RunContinuationsAsynchronously);
        launcher.UnexpectedExit += code => crashReported.TrySetResult(code);
        var process = launcher.Start();

        var watchdog = new CoreHealthWatchdog(healthConfig, log);
        var judgeCount = 0;
        var restartCount = 0;
        var supervisor = new CoreHealthSupervisor(
            healthConfig, paths, log,
            () => new IncidentContext
            {
                Category = CoreHealthText.CategoryStalled,
                CorePid = process.Id,
                CorePort = command.Port,
                ConsecutivePingFailures = 1,
                PingFailuresThreshold = healthConfig.PingFailures,
                Heartbeat = HeartbeatReading.FromFile(paths.HeartbeatPath),
                HeartbeatStaleAfter = healthConfig.HeartbeatStaleAfter,
                DetectedAt = DateTime.Now,
                JudgmentDetail = "FI-A 注入（不该发生：进程死亡不走假死路径）",
            },
            _ =>
            {
                Interlocked.Increment(ref restartCount);
                return Task.FromResult(true);
            },
            (_, _, _) => { },
            watchdog);

        var loop = new CoreHealthWatchdogLoop(
            healthConfig, watchdog, new CorePingClient(log),
            () => HeartbeatReading.FromFile(paths.HeartbeatPath),
            () => launcher.Process is { HasExited: false },
            log,
            coreStartedAt: () => launcher.Process?.StartTime);
        using var cts = new CancellationTokenSource(TimeSpan.FromSeconds(30));
        var loopTask = loop.RunAsync(() => command.Port, (_, token) =>
        {
            Interlocked.Increment(ref judgeCount);
            return supervisor.HandleJudgedAsync(token);
        }, cts.Token);

        await Task.Delay(500); // 让 watchdog 先跑几轮（健康态）
        var killedAt = Stopwatch.StartNew();
        try
        {
            process.Kill();
        }
        catch
        {
            // 已经退出。
        }

        var exitReported = await Task.WhenAny(crashReported.Task, Task.Delay(TimeSpan.FromSeconds(15))) ==
                           crashReported.Task;
        var exitCode = exitReported ? crashReported.Task.Result : int.MinValue;

        // 崩溃后再观察 2 秒：watchdog 不许把「进程没了」当成假死报一次。
        await Task.Delay(2000);
        cts.Cancel();
        try
        {
            await loopTask.WaitAsync(TimeSpan.FromSeconds(5));
        }
        catch
        {
            // 取消收摊。
        }

        var attribution = exitReported
            ? $"进程退出码 {exitCode}；壳日志路径 {paths.ShellLogPath}；watchdog 让位（判定 {judgeCount} 次）"
            : "进程退出事件没有触发（既有崩溃路径失效）";

        await StopQuietlyAsync(launcher);

        return new FiEvidence
        {
            FailureClass = "A",
            DiscoveredWithinBound = exitReported,
            DiscoveryMs = killedAt.ElapsedMilliseconds,
            Attribution = attribution,
            // 恢复 = 既有的显式重启入口可用（本类**不许**自动重启）。
            RecoveryHappened = exitReported && restartCount == 0 && judgeCount == 0,
            RecoveryDetail = restartCount == 0
                ? "未自动重启（既有裁定：进程死亡只能显式重启）；watchdog 未重复报假死"
                : $"自动重启被触发 {restartCount} 次（违反既有裁定！）",
            Artifacts = $"watchdog 判定 {judgeCount} 次；事件包目录存在={Directory.Exists(paths.IncidentsRoot)}",
        };
    }

    // =====================================================================
    // FI-B1：debug.stall 阻塞主 isolate（真核心 e2e）→ 双信号判定 → 证据 → 自动重启
    // =====================================================================

    /// <summary>FI-B1 的「当前核心 launcher」盒子（重启会替换它；不用静态可变字段，避免用例间串味）。</summary>
    private sealed class LauncherHolder
    {
        public LauncherHolder(CoreLauncher launcher)
        {
            Launcher = launcher;
        }

        public CoreLauncher Launcher { get; set; }
    }

    public static async Task<FiEvidence> RunB1Async(string root, Action<string> log)
    {
        var configPath = Path.Combine(root, "config.json");
        var configJson = """
            {"version":1,
             "core":{"health":{
               "ping_interval_ms":800,
               "ping_timeout_ms":700,
               "ping_failures":2,
               "heartbeat_interval_ms":1000,
               "vm_service":true,
               "auto_restart":true,
               "auto_restart_cooldown_ms":60000,
               "incident_keep":5},
              "debug_hooks":true}}
            """;
        File.WriteAllText(configPath, configJson);
        var healthConfig = CoreHealthConfig.Load(configPath, log);
        var paths = HealthPathsFor(root);

        var (launcher, port, _) = await StartRealCoreAsync(root, configJson, enableVmService: true, log);
        var firstPid = launcher.Process!.Id;
        var boundedMs = healthConfig.PingFailures *
                        (healthConfig.PingIntervalMs + healthConfig.PingTimeoutMs) + 3000;

        // 「当前核心」的可变盒子：重启会替换它，watchdog 循环里的 alive 读的是它。
        var current = new LauncherHolder(launcher);
        var watchdog = new CoreHealthWatchdog(healthConfig, log);
        var restartCount = 0;
        var restartedPid = -1;
        var restartReady = false;

        CoreHealthSupervisor? supervisor = null;
        supervisor = new CoreHealthSupervisor(
            healthConfig, paths, log,
            () => new IncidentContext
            {
                Category = CoreHealthText.CategoryStalled,
                // 证据目标是**核心 VM 进程**（核心自己在心跳/URI 文件里写 pid），
                // 不是 `cmd.exe` 包装进程 —— 否则 dump 里没有一行 Dart 栈。
                CorePid = CorePidProbe.Resolve(paths, current.Launcher.Process?.Id ?? firstPid).Pid,
                CorePort = port,
                ConsecutivePingFailures = 2,
                PingFailuresThreshold = healthConfig.PingFailures,
                Heartbeat = HeartbeatReading.FromFile(paths.HeartbeatPath),
                HeartbeatStaleAfter = healthConfig.HeartbeatStaleAfter,
                DetectedAt = DateTime.Now,
                JudgmentDetail = "双信号：ping 连续失败 + 心跳停更（FI-B1）",
                PingIntervalMs = healthConfig.PingIntervalMs,
                PingTimeoutMs = healthConfig.PingTimeoutMs,
                HeartbeatIntervalMs = healthConfig.HeartbeatIntervalMs,
            },
            async _ =>
            {
                // 真实的恢复链路：礼停（会超时）→ 终止进程树 → 重新启动 → 就绪探测。
                restartCount++;
                log($"[FI-B1] 自动恢复第 {restartCount} 次：礼停/终止旧核心 pid={current.Launcher.Process?.Id}");
                await StopQuietlyAsync(current.Launcher);
                var (next, nextPort, _) = await StartRealCoreAsync(
                    root, configJson, enableVmService: true, log, port: port);
                current.Launcher = next;
                restartedPid = next.Process?.Id ?? -1;
                restartReady = nextPort == port;
                return restartReady;
            },
            (_, _, _) => { },
            watchdog);

        var loop = new CoreHealthWatchdogLoop(
            healthConfig, watchdog, new CorePingClient(log),
            () => HeartbeatReading.FromFile(paths.HeartbeatPath),
            () => current.Launcher.Process is { HasExited: false },
            log,
            coreStartedAt: () => current.Launcher.Process?.StartTime);

        var judgedAt = new TaskCompletionSource<long>(TaskCreationOptions.RunContinuationsAsynchronously);
        using var cts = new CancellationTokenSource(TimeSpan.FromSeconds(120));
        var stopwatch = Stopwatch.StartNew();
        var loopTask = loop.RunAsync(() => port, async (observation, token) =>
        {
            judgedAt.TrySetResult(stopwatch.ElapsedMilliseconds);
            await supervisor!.HandleJudgedAsync(token);
            cts.Cancel();
        }, cts.Token);

        // 注入：主 isolate 同步阻塞 300 秒（spec 的 FI-B1 口径）。
        await using (var rpc = await CoreRpc.ConnectAsync(port))
        {
            try
            {
                await rpc.CallAsync("debug.stall", new { seconds = 300 }, TimeSpan.FromSeconds(3));
            }
            catch (OperationCanceledException)
            {
                log("[FI-B1] debug.stall 的响应按预期超时（主 isolate 被阻塞）");
            }
            catch (Exception e)
            {
                log($"[FI-B1] debug.stall 调用结束于：{e.GetType().Name}: {e.Message}");
            }
        }

        try
        {
            await loopTask.WaitAsync(TimeSpan.FromSeconds(120));
        }
        catch (Exception e)
        {
            log($"[FI-B1] 监控循环收尾：{e.GetType().Name}");
        }

        var discoveryMs = judgedAt.Task.IsCompleted ? judgedAt.Task.Result : -1;
        var evidence = supervisor.LastEvidence;
        var outcome = supervisor.LastOutcome;
        var withinBound = discoveryMs >= 0 && discoveryMs <= boundedMs;

        // 证据 pid 必须就是核心 VM 的 pid（心跳文件里核心自述的那个），
        // 不是 cmd.exe 包装进程的 pid。
        var (evidencePid, evidencePidSource) =
            CorePidProbe.Resolve(paths, current.Launcher.Process?.Id ?? firstPid);
        var heartbeatPid = ReadPidFromJson(paths.HeartbeatPath);

        string attribution;
        if (evidence == null)
        {
            attribution = "没有事件包（判定或采集失败）";
        }
        else
        {
            var hasStack = evidence.VmService.Ok;
            var hasDump = evidence.MiniDump.Ok;
            attribution = $"incident.json 类别={CoreHealthText.CategoryStalled}；" +
                          $"VM 栈={(hasStack ? "有" : "无")}（{evidence.VmService.Detail}）；" +
                          $"dump={(hasDump ? $"{evidence.MiniDump.Bytes} 字节" : "无")}；" +
                          $"快照={(evidence.Snapshot.Ok ? "有" : "无")}；有栈或 dump={evidence.HasStackOrDump}；" +
                          $"证据 pid={evidencePid}（来源 {evidencePidSource}，心跳自述 pid={heartbeatPid}）";
        }

        var recoveryOk = restartCount == 1 && restartedPid > 0 && restartedPid != firstPid && restartReady;

        // 收尾：把新核心礼停掉（不留孤儿）。
        if (!ReferenceEquals(current.Launcher, launcher)) await StopQuietlyAsync(current.Launcher);
        await StopQuietlyAsync(launcher);

        return new FiEvidence
        {
            FailureClass = "B1",
            DiscoveredWithinBound = withinBound,
            DiscoveryMs = discoveryMs,
            Attribution = attribution,
            RecoveryHappened = recoveryOk,
            RecoveryDetail = $"结局={outcome}；重启 {restartCount} 次；pid {firstPid} ⇒ {restartedPid}；" +
                             $"新核心就绪={restartReady}",
            Artifacts = evidence == null
                ? "(无事件包)"
                : $"{evidence.Directory}（{string.Join(",", Directory.GetFiles(evidence.Directory).Select(Path.GetFileName))}）",
        };
    }

    // =====================================================================
    // FI-B2：stdout 洪峰 + 慢消费 → 丢弃计数可见，核心心跳常新、不误判
    // =====================================================================

    public static async Task<FiEvidence> RunB2Async(string root, Action<string> log)
    {
        var configPath = Path.Combine(root, "config.json");
        var configJson = """
            {"version":1,"core":{"health":{"ping_interval_ms":500,"ping_timeout_ms":400,
             "ping_failures":2,"heartbeat_interval_ms":1000,"incident_keep":3}}}
            """;
        File.WriteAllText(configPath, configJson);
        var healthConfig = CoreHealthConfig.Load(configPath, log);
        var paths = HealthPathsFor(root);

        var slowLines = new List<string>();
        var drainReports = new List<string>();
        var slowDrain = new CoreOutputDrain(
            line =>
            {
                Thread.Sleep(2); // 人为慢消费
                lock (slowLines) slowLines.Add(line);
            },
            selfLog: line =>
            {
                lock (drainReports) drainReports.Add(line);
                log(line);
            },
            capacity: 256,
            reportIntervalMs: 200);

        // 真核心的 stdout 就接在这条**同一条**慢排水链路上（不是另造一条）。
        var (launcher, port, _) = await StartRealCoreAsync(
            root, configJson, enableVmService: false, log, drain: slowDrain);
        var heartbeatPath = paths.HeartbeatPath;
        var stopwatch = Stopwatch.StartNew();
        try
        {
            var watchdog = new CoreHealthWatchdog(healthConfig, log);
            var judgeCount = 0;
            var loop = new CoreHealthWatchdogLoop(
                healthConfig, watchdog, new CorePingClient(log),
                () => HeartbeatReading.FromFile(heartbeatPath),
                () => launcher.Process is { HasExited: false },
                log,
                coreStartedAt: () => launcher.Process?.StartTime);
            using var cts = new CancellationTokenSource(TimeSpan.FromSeconds(8));
            var loopTask = loop.RunAsync(() => port, (_, _) =>
            {
                Interlocked.Increment(ref judgeCount);
                return Task.CompletedTask;
            }, cts.Token);

            // 洪峰：直接灌进核心输出用的那条有界队列（核心自身的 print 无法被强制洪峰 ——
            // 如实标注：这一半验的是「排水结构」，核心真实输出仍走同一条链路）。
            for (var i = 0; i < 5000; i++)
            {
                slowDrain.Enqueue($"[测试注入洪峰] line-{i}");
            }

            var firstHeartbeat = ReadMtimeMs(heartbeatPath);
            await Task.Delay(2500);
            var secondHeartbeat = ReadMtimeMs(heartbeatPath);
            var heartbeatAdvanced = secondHeartbeat > firstHeartbeat;

            try
            {
                await loopTask.WaitAsync(TimeSpan.FromSeconds(12));
            }
            catch
            {
                // 取消收摊。
            }

            cts.Cancel();

            var dropped = slowDrain.DroppedCount;
            var reportsVisible = false;
            lock (drainReports)
            {
                reportsVisible = drainReports.Any(line => line.Contains("排水丢弃计数", StringComparison.Ordinal));
            }

            var heartbeatAge = File.Exists(heartbeatPath)
                ? (DateTime.Now - File.GetLastWriteTime(heartbeatPath)).TotalMilliseconds
                : -1;
            var attribution =
                $"排水丢弃计数={dropped}（日志可见={reportsVisible}）；" +
                $"心跳 mtime 推进={heartbeatAdvanced}（最新读数距现在 {heartbeatAge:F0}ms）；" +
                $"watchdog 判定 {judgeCount} 次；核心存活={launcher.Process is { HasExited: false }}";

            await StopQuietlyAsync(launcher);
            return new FiEvidence
            {
                FailureClass = "B2",
                DiscoveredWithinBound = dropped > 0,
                DiscoveryMs = stopwatch.ElapsedMilliseconds,
                Attribution = attribution,
                // 恢复 = 预防为主：慢消费没堵死核心，心跳常新、没被误判假死。
                RecoveryHappened = dropped > 0 && reportsVisible && heartbeatAdvanced && judgeCount == 0,
                RecoveryDetail = "有界队列 + 丢最旧 + 丢弃计数可见；核心心跳常新、未误判假死（结构上消除背压）",
                Artifacts = $"丢弃 {dropped} 行；自述日志 {drainReports.Count} 行",
            };
        }
        finally
        {
            slowDrain.Dispose();
        }
    }

    private static long ReadMtimeMs(string path)
    {
        try
        {
            return File.Exists(path) ? File.GetLastWriteTimeUtc(path).Ticks : -1;
        }
        catch
        {
            return -1;
        }
    }

    /// <summary>读 JSON 文件里的 `pid`（心跳 / vmuri 都有；读不到返回 -1）。</summary>
    private static int ReadPidFromJson(string path)
    {
        try
        {
            if (!File.Exists(path)) return -1;
            using var document = JsonDocument.Parse(File.ReadAllText(path));
            if (document.RootElement.TryGetProperty("pid", out var element) &&
                element.ValueKind == JsonValueKind.Number &&
                element.TryGetInt32(out var pid))
            {
                return pid;
            }
        }
        catch
        {
            // 文件不存在 / 被删了：忽略。
        }

        return -1;
    }

    // =====================================================================
    // FI-D：假网关 accept 后不应答 → 停滞 WARN 归因正确 + 同期 ping 仍通
    // =====================================================================

    public static async Task<FiEvidence> RunDAsync(string root, Action<string> log)
    {
        // 假网关：accept 后**一个字节都不回**，也不断连（上游无声不断连的现场）。
        var gateway = new TcpListener(IPAddress.Loopback, 0);
        gateway.Start();
        var gatewayPort = ((IPEndPoint)gateway.LocalEndpoint).Port;
        var accepted = 0;
        var held = new List<TcpClient>();
        var acceptTask = Task.Run(async () =>
        {
            try
            {
                while (true)
                {
                    var client = await gateway.AcceptTcpClientAsync();
                    Interlocked.Increment(ref accepted);
                    lock (held) held.Add(client);
                }
            }
            catch
            {
                // 网关关闭。
            }
        });

        var configPath = Path.Combine(root, "config.json");
        var configJson = JsonSerializer.Serialize(new
        {
            version = 1,
            providers = new Dictionary<string, object?>
            {
                ["fake"] = new
                {
                    api_key = "fi-d-key",
                    base_url = $"http://127.0.0.1:{gatewayPort}",
                },
            },
            agent_types = new Dictionary<string, object?>
            {
                ["general"] = new
                {
                    provider = "fake",
                    model = "fi-model",
                    system_prompt = "你是 FI-D 测试模板。",
                    tools = Array.Empty<string>(),
                    max_context_tokens = 200000,
                },
            },
            core = new
            {
                health = new
                {
                    ping_interval_ms = 500,
                    ping_timeout_ms = 400,
                    ping_failures = 3,
                    heartbeat_interval_ms = 1000,
                    model_stall_ms = 5000,
                    incident_keep = 3,
                    vm_service = false,
                },
            },
        });
        File.WriteAllText(configPath, configJson);

        var coreLogs = new List<string>();
        var (launcher, port, _) = await StartRealCoreAsync(root, configJson, enableVmService: false,
            line =>
            {
                lock (coreLogs) coreLogs.Add(line);
                log(line);
            });
        var stopwatch = Stopwatch.StartNew();
        string? warnLine = null;
        var pingOkDuring = false;
        try
        {
            await using var rpc = await CoreRpc.ConnectAsync(port);
            var created = await rpc.CallAsync("session.create", new { title = "FI-D" });
            var sessionId = created.GetProperty("result").GetProperty("session").GetProperty("id").GetString()!;

            // `agent.send` 是**同步** RPC（整轮结束才回包）。假网关不应答 ⇒ 它永远不回，
            // 这正是要复现的现场：所以不 await 它，等的是核心侧（事件循环还活着）的 WARN。
            var sendError = new TaskCompletionSource<Exception?>(TaskCreationOptions.RunContinuationsAsynchronously);
            _ = Task.Run(async () =>
            {
                try
                {
                    await rpc.CallAsync("agent.send",
                        new { sessionId, text = "FI-D：请等待上游（假网关不应答）" },
                        TimeSpan.FromSeconds(120));
                    sendError.TrySetResult(null);
                }
                catch (Exception e)
                {
                    sendError.TrySetResult(e);
                }
            });

            var deadline = DateTime.UtcNow.AddSeconds(40);
            while (DateTime.UtcNow < deadline)
            {
                lock (coreLogs)
                {
                    warnLine = coreLogs.FirstOrDefault(line =>
                        line.Contains("模型流停滞", StringComparison.Ordinal));
                }

                if (warnLine != null) break;
                await Task.Delay(200);
            }

            // 同期 ping 仍通（核心没假死：D 类不归 B 管）。
            using (var pingCts = new CancellationTokenSource(TimeSpan.FromSeconds(5)))
            {
                var ping = await new CorePingClient(log).PingAsync(port, TimeSpan.FromSeconds(3), pingCts.Token);
                pingOkDuring = ping == CorePingOutcome.Ok;
            }

            log($"[FI-D] agent.send 的结局（不 await，仅供诊断）：" +
                $"{(sendError.Task.IsCompleted ? sendError.Task.Result?.GetType().Name ?? "(正常回包)" : "(仍在途)")}");
        }
        finally
        {
            await StopQuietlyAsync(launcher);
            try
            {
                gateway.Stop();
                lock (held)
                {
                    foreach (var client in held) client.Dispose();
                }
            }
            catch
            {
                // 网关已关。
            }
        }

        var attributionOk = warnLine != null &&
                            warnLine.Contains("provider=fake", StringComparison.Ordinal) &&
                            warnLine.Contains("model=fi-model", StringComparison.Ordinal) &&
                            warnLine.Contains("已等待=", StringComparison.Ordinal) &&
                            warnLine.Contains("已收字节=", StringComparison.Ordinal) &&
                            warnLine.Contains("用途=", StringComparison.Ordinal);

        return new FiEvidence
        {
            FailureClass = "D",
            DiscoveredWithinBound = warnLine != null && stopwatch.Elapsed <= TimeSpan.FromSeconds(45),
            DiscoveryMs = stopwatch.ElapsedMilliseconds,
            Attribution = warnLine ?? "(没有出现停滞 WARN)",
            RecoveryHappened = attributionOk && pingOkDuring,
            RecoveryDetail = pingOkDuring
                ? "同一次事件里 core.ping 仍然 ok（事件循环活着 ⇒ D 类不归假死探测管）"
                : "核心在同一时刻 ping 不通（可能真的假死了：D 类判据失败）",
            Artifacts = $"假网关 accept 次数={accepted}；核心日志 {coreLogs.Count} 行；" +
                        $"字段齐全={attributionOk}",
        };
    }

    // =====================================================================
    // FI-F：渲染进程失败（handler 注入）
    // =====================================================================

    public static FiEvidence RunF(Action<string> log)
    {
        var logs = new List<string>();
        var errors = new List<(string Title, string Detail, string Hint)>();
        var reloads = 0;
        var stopwatch = Stopwatch.StartNew();
        var handler = new WebView2ProcessFailureHandler(
            line =>
            {
                lock (logs) logs.Add(line);
                log(line);
            },
            () =>
            {
                reloads++;
                return true;
            },
            (title, detail, hint) => errors.Add((title, detail, hint)),
            () => "C:\\Users\\you\\.aliasagent\\logs\\desktop-shell.log");
        var outcome = handler.Handle("RenderProcessExited", "fi-f injected");
        stopwatch.Stop();

        bool logged;
        lock (logs) logged = logs.Any(line => line.Contains("RenderProcessExited", StringComparison.Ordinal));
        return new FiEvidence
        {
            FailureClass = "F",
            DiscoveredWithinBound = logged && reloads == 1,
            DiscoveryMs = stopwatch.ElapsedMilliseconds,
            Attribution = logged
                ? "日志点名失败类别 RenderProcessExited（不是一片白屏）"
                : "没有记录失败类别",
            RecoveryHappened = outcome.Reloaded && reloads == 1 && errors.Count == 0,
            RecoveryDetail = "自动重载页面（renderer 真杀属人工核，见 troubleshooting 的如实标注）",
            Artifacts = $"重载 {reloads} 次；错误页 {errors.Count} 次",
        };
    }
}
