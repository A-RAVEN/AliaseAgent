using System.Diagnostics;
using System.Net.Sockets;
using System.Net.WebSockets;
using AliasAgent.Desktop;
using Xunit;
using Xunit.Abstractions;

namespace AliasAgent.Desktop.Tests;

/// <summary>
/// 任务 7.1 / 7.2：假死 watchdog 的双信号状态机与探测循环。
///
/// 覆盖哪几件事（每件坏了都会红）：
///   (a) **单信号不判**：ping 连续失败但心跳新鲜 ⇒ 只记日志；心跳停更但 ping 正常 ⇒ 同；
///   (b) **双信号齐备才判**，且日志/读数里两个信号各自的读数都在（可归因）；
///   (c) 判定时机有界：≤ 失败阈值 ×（间隔 + 超时）+ 余量；
///   (d) 恢复中 / cooldown 退化时观察被抑制（不把「我们自己杀进程」读成假死）；
///   (e) 任务 7.2：ping 客户端抛错不让循环退出；核心进程退出时 watchdog 收摊、
///       **不**重复报假死（让位给既有崩溃路径）。
/// </summary>
public class CoreHealthWatchdogTests
{
    private readonly ITestOutputHelper _output;

    public CoreHealthWatchdogTests(ITestOutputHelper output)
    {
        _output = output;
    }

    private static CoreHealthConfig Config(int failures = 3, int interval = 5000, int timeout = 3000)
    {
        // 用序列化构造配置块：避免手写 JSON 的转义/花括号错误。
        var json = System.Text.Json.JsonSerializer.Serialize(new
        {
            health = new
            {
                ping_failures = failures,
                ping_interval_ms = interval,
                ping_timeout_ms = timeout,
                heartbeat_interval_ms = 1000,
            },
        });
        using var document = System.Text.Json.JsonDocument.Parse(json);
        return CoreHealthConfig.Parse(document.RootElement, _ => { });
    }

    private static HeartbeatReading Fresh(TimeSpan age) => new(true, age, $"测试心跳 {age.TotalMilliseconds:F0}ms 前");

    private static HeartbeatReading Stale(TimeSpan age) => new(true, age, $"测试心跳 {age.TotalMilliseconds:F0}ms 前");

    [Fact]
    public void PingOnlyFailureIsNotJudged()
    {
        var logs = new List<string>();
        var watchdog = new CoreHealthWatchdog(Config(), logs.Add);
        WatchdogObservation? last = null;
        for (var i = 0; i < 6; i++)
        {
            // 心跳一直新鲜（100ms 前写过）。
            last = watchdog.Observe(CorePingOutcome.NotResponding, Fresh(TimeSpan.FromMilliseconds(100)));
        }

        _output.WriteLine($"[7.1] 仅 ping 异常的结论：{last!.Describe()}");
        _output.WriteLine($"[7.1] 日志：[{string.Join(" | ", logs)}]");
        Assert.Equal(WatchdogVerdict.SingleSignal, last.Verdict);
        Assert.Equal(CoreHealthState.Suspect, watchdog.State);
        Assert.Contains(logs, line => line.Contains("仅 ping 异常", StringComparison.Ordinal));
        Assert.DoesNotContain(logs, line => line.Contains("判定核心假死", StringComparison.Ordinal));
    }

    [Fact]
    public void HeartbeatOnlyStalenessIsNotJudged()
    {
        var logs = new List<string>();
        var watchdog = new CoreHealthWatchdog(Config(), logs.Add);
        var observation = watchdog.Observe(CorePingOutcome.Ok, Stale(TimeSpan.FromMinutes(1)));
        _output.WriteLine($"[7.1] 仅心跳停更的结论：{observation.Describe()}");
        Assert.Equal(WatchdogVerdict.SingleSignal, observation.Verdict);
        Assert.Contains(logs, line => line.Contains("仅心跳异常", StringComparison.Ordinal));
        Assert.DoesNotContain(logs, line => line.Contains("判定核心假死", StringComparison.Ordinal));
    }

    [Fact]
    public void StaleHeartbeatWithOneFailedPingReportsActualProbeAndCount()
    {
        var watchdog = new CoreHealthWatchdog(Config());
        var observation = watchdog.Observe(CorePingOutcome.NotResponding, Stale(TimeSpan.FromMinutes(1)));

        Assert.Equal(WatchdogVerdict.SingleSignal, observation.Verdict);
        Assert.Contains("本次 ping=NotResponding", observation.Reason);
        Assert.Contains("连续失败 1/3", observation.Reason);
    }

    [Fact]
    public async Task ReportsConnectionOutagesOnceUntilPingRecovers()
    {
        var config = Config();
        var outages = new List<CoreConnectionOutage>();
        var recoveries = new List<DateTime>();
        var outcome = CorePingOutcome.NotResponding;
        var heartbeat = Fresh(TimeSpan.Zero);
        var now = new DateTime(2026, 12, 7, 10, 18, 0, DateTimeKind.Local);
        var loop = new CoreHealthWatchdogLoop(config, new CoreHealthWatchdog(config),
            new ScriptedPing(_ => outcome), () => heartbeat, () => true, _ => { }, clock: () => now,
            onConnectionOutage: outages.Add, onConnectionRecovered: recoveries.Add);

        await loop.IterateOnceAsync(16706, CancellationToken.None);
        outcome = CorePingOutcome.Ok;
        await loop.IterateOnceAsync(16706, CancellationToken.None);
        Assert.Empty(outages);
        Assert.Empty(recoveries);

        outcome = CorePingOutcome.NotResponding;
        var firstFailureAt = now.AddSeconds(1);
        for (var i = 0; i < config.PingFailures + 2; i++)
        {
            now = now.AddSeconds(1);
            var observation = await loop.IterateOnceAsync(16706, CancellationToken.None);
            Assert.NotEqual(WatchdogVerdict.JudgedStalled, observation.Verdict);
        }

        var outage = Assert.Single(outages);
        Assert.Equal(firstFailureAt, outage.FirstFailureAt);
        Assert.Equal(16706, outage.Port);
        Assert.Equal(config.PingFailures, outage.Observation.ConsecutivePingFailures);
        Assert.Empty(recoveries);

        heartbeat = Stale(TimeSpan.FromMinutes(1));
        var stalled = await loop.IterateOnceAsync(16706, CancellationToken.None);
        Assert.Equal(WatchdogVerdict.JudgedStalled, stalled.Verdict);
        Assert.Single(outages);

        outcome = CorePingOutcome.Ok;
        heartbeat = Fresh(TimeSpan.Zero);
        now = now.AddSeconds(1);
        await loop.IterateOnceAsync(16706, CancellationToken.None);
        Assert.Equal(now, Assert.Single(recoveries));

        outcome = CorePingOutcome.NotResponding;
        for (var i = 0; i < config.PingFailures; i++)
        {
            await loop.IterateOnceAsync(16706, CancellationToken.None);
        }
        Assert.Equal(2, outages.Count);
    }

    [Fact]
    public void WrappedConnectionRefusalIsDistinctFromProbeTimeout()
    {
        const string secret = "fake-mcp-member-token";
        var refused = new WebSocketException(WebSocketError.Faulted, secret,
            new HttpRequestException(secret, new SocketException((int)SocketError.ConnectionRefused)));
        var timeout = new OperationCanceledException(secret);

        Assert.Equal("ConnectionRefused", CorePingClient.ClassifyFailure(refused));
        Assert.Equal("Timeout", CorePingClient.ClassifyFailure(timeout));
    }

    [Fact]
    public void NativeConnectionOutageIgnoresLegacyVmPid()
    {
        var directory = Directory.CreateTempSubdirectory();
        try
        {
            var paths = CoreHealthPaths.ForConfigDir(directory.FullName);
            File.WriteAllText(Path.Combine(paths.ConfigDir, "core.vmuri"), """{"pid":11111,"uri":"stale-private-token"}""");
            File.WriteAllText(paths.HeartbeatPath, """{"pid":11111,"seq":1}""");
            var config = Config();
            var recorder = new IncidentRecorder(paths, config, _ => { });
            var now = DateTime.Now;
            var observation = new WatchdogObservation(WatchdogVerdict.SingleSignal, CoreHealthState.Suspect,
                config.PingFailures, CorePingOutcome.NotResponding, HeartbeatReading.FromFile(paths.HeartbeatPath), "timeout");
            var outage = new CoreConnectionOutage(43219, now.AddSeconds(-1), now, "Timeout", observation);
            var path = recorder.WriteConnectionOutage(outage, 22222, (33333, "native-worker-job"));
            var text = File.ReadAllText(path);
            Assert.DoesNotContain("stale-private-token", text);
            using var document = System.Text.Json.JsonDocument.Parse(text);
            var evidence = document.RootElement;
            Assert.Equal(33333, evidence.GetProperty("corePid").GetInt32());
            Assert.Equal(22222, evidence.GetProperty("launcherPid").GetInt32());
            Assert.Equal("native-worker-job", evidence.GetProperty("pidSource").GetString());
        }
        finally
        {
            directory.Delete(recursive: true);
        }
    }

    [Fact]
    public void ConnectionSnapshotKeepsReadingsWithoutRawDiagnostics()
    {
        const string secret = "fake-mcp-member-token";
        var directory = Directory.CreateTempSubdirectory();
        try
        {
            var paths = CoreHealthPaths.ForConfigDir(directory.FullName);
            var config = Config();
            var recorder = new IncidentRecorder(paths, config, _ => { });
            var now = DateTime.Now;
            var heartbeat = new HeartbeatReading(true, TimeSpan.FromMilliseconds(100), secret);
            var observation = new WatchdogObservation(WatchdogVerdict.SingleSignal, CoreHealthState.Suspect,
                config.PingFailures, CorePingOutcome.NotResponding, heartbeat, secret);
            var outage = new CoreConnectionOutage(16706, now.AddSeconds(-1), now, "Timeout", observation);
            var path = recorder.WriteConnectionOutage(outage, Environment.ProcessId);
            IncidentRecorder.WriteConnectionRecovery(path, now.AddSeconds(1));

            var text = File.ReadAllText(path);
            Assert.DoesNotContain(secret, text);
            using var document = System.Text.Json.JsonDocument.Parse(text);
            var evidence = document.RootElement;
            Assert.Equal("Timeout", evidence.GetProperty("failureCategory").GetString());
            Assert.Equal(16706, evidence.GetProperty("port").GetInt32());
            Assert.Equal(Environment.ProcessId, evidence.GetProperty("corePid").GetInt32());
            Assert.Equal(100, evidence.GetProperty("heartbeatAgeMs").GetDouble());
            Assert.Equal(now.AddSeconds(1), evidence.GetProperty("recoveredAt").GetDateTime());
        }
        finally
        {
            directory.Delete(recursive: true);
        }
    }

    [Fact]
    public void BothSignalsJudgeAndRecordBothReadings()
    {
        var logs = new List<string>();
        var watchdog = new CoreHealthWatchdog(Config(), logs.Add);
        watchdog.Observe(CorePingOutcome.NotResponding, Fresh(TimeSpan.FromMilliseconds(100)));
        watchdog.Observe(CorePingOutcome.NotResponding, Fresh(TimeSpan.FromMilliseconds(100)));

        WatchdogObservation? judged = null;
        for (var i = 0; i < 3 && judged == null; i++)
        {
            var observation = watchdog.Observe(CorePingOutcome.NotResponding, Stale(TimeSpan.FromMinutes(1)));
            if (observation.Verdict == WatchdogVerdict.JudgedStalled) judged = observation;
        }

        Assert.NotNull(judged);
        _output.WriteLine($"[7.1] 判定：{judged!.Describe()}");
        _output.WriteLine($"[7.1] 判定日志：[{string.Join(" | ", logs)}]");
        Assert.Equal(CoreHealthState.Judged, watchdog.State);
        Assert.Equal(3, judged.ConsecutivePingFailures);
        var log = logs.Single(line => line.Contains("判定核心假死", StringComparison.Ordinal));
        Assert.Contains("连续失败 3 次", log, StringComparison.Ordinal);
        Assert.Contains("心跳停更超过 3000ms", log, StringComparison.Ordinal);
        Assert.Contains("心跳读数", log, StringComparison.Ordinal);
    }

    [Fact]
    public void PingRecoveryResetsTheFailureCount()
    {
        var watchdog = new CoreHealthWatchdog(Config(), _ => { });
        watchdog.Observe(CorePingOutcome.NotResponding, Fresh(TimeSpan.FromMilliseconds(10)));
        watchdog.Observe(CorePingOutcome.NotResponding, Fresh(TimeSpan.FromMilliseconds(10)));
        Assert.Equal(2, watchdog.ConsecutivePingFailures);
        var healthy = watchdog.Observe(CorePingOutcome.Ok, Fresh(TimeSpan.FromMilliseconds(10)));
        _output.WriteLine($"[7.1] 恢复后的结论：{healthy.Describe()}");
        Assert.Equal(WatchdogVerdict.Healthy, healthy.Verdict);
        Assert.Equal(0, watchdog.ConsecutivePingFailures);
        Assert.Equal(CoreHealthState.Healthy, watchdog.State);
    }

    [Fact]
    public void ObservationsAreSuppressedWhileRecoveringOrDegraded()
    {
        var watchdog = new CoreHealthWatchdog(Config(), _ => { });
        watchdog.MarkRecovering();
        var duringRecovery = watchdog.Observe(CorePingOutcome.NotResponding, Stale(TimeSpan.FromMinutes(5)));
        _output.WriteLine($"[7.1] 恢复中的观察：{duringRecovery.Describe()}");
        Assert.Equal(WatchdogVerdict.Suppressed, duringRecovery.Verdict);
        Assert.Equal(CoreHealthState.Recovering, watchdog.State);

        watchdog.MarkHealthy();
        Assert.Equal(CoreHealthState.Healthy, watchdog.State);

        watchdog.MarkCooldownDegraded();
        var duringCooldown = watchdog.Observe(CorePingOutcome.NotResponding, Stale(TimeSpan.FromMinutes(5)));
        _output.WriteLine($"[7.1] 退化后的观察：{duringCooldown.Describe()}");
        Assert.Equal(WatchdogVerdict.Suppressed, duringCooldown.Verdict);
        Assert.Equal(CoreHealthState.CooldownDegraded, watchdog.State);
    }

    /// <summary>按脚本回答的假 ping（不连端口）。</summary>
    private sealed class ScriptedPing : CorePingClient
    {
        private readonly Func<int, CorePingOutcome> _answer;
        public int Calls;

        public ScriptedPing(Func<int, CorePingOutcome> answer) : base(_ => { })
        {
            _answer = answer;
        }

        public override Task<CorePingOutcome> PingAsync(
            int port, TimeSpan timeout, CancellationToken cancellationToken)
        {
            var call = Interlocked.Increment(ref Calls);
            var outcome = _answer(call);
            if (outcome == CorePingOutcome.NotResponding)
            {
                // 模拟「等到超时才放弃」：让判定时机有真实耗时，才能断言「有界」。
                Thread.Sleep((int)Math.Min(timeout.TotalMilliseconds, 200));
            }

            return Task.FromResult(outcome);
        }
    }

    [Fact]
    public async Task JudgementHappensWithinTheBoundedWindow()
    {
        const int intervalMs = 100;
        const int timeoutMs = 150;
        const int failures = 2;
        var config = Config(failures: failures, interval: intervalMs, timeout: timeoutMs);
        var logs = new List<string>();
        var watchdog = new CoreHealthWatchdog(config, logs.Add);
        var ping = new ScriptedPing(_ => CorePingOutcome.NotResponding);
        var loop = new CoreHealthWatchdogLoop(
            config, watchdog, ping,
            () => Stale(TimeSpan.FromMinutes(2)),
            () => true,
            logs.Add);

        var judgedAt = new TaskCompletionSource<long>(TaskCreationOptions.RunContinuationsAsynchronously);
        using var cts = new CancellationTokenSource(TimeSpan.FromSeconds(10));
        var stopwatch = Stopwatch.StartNew();
        var run = loop.RunAsync(
            () => 1234,
            (observation, _) =>
            {
                judgedAt.TrySetResult(stopwatch.ElapsedMilliseconds);
                cts.Cancel();
                return Task.CompletedTask;
            },
            cts.Token);
        await run.WaitAsync(TimeSpan.FromSeconds(15));
        var elapsed = judgedAt.Task.IsCompleted ? judgedAt.Task.Result : -1;
        _output.WriteLine($"[7.1] 判定耗时 {elapsed}ms（上界 = 失败阈值×(间隔+超时)+余量 = " +
                          $"{failures * (intervalMs + timeoutMs) + 500}ms），ping 调用 {ping.Calls} 次");
        Assert.True(elapsed >= 0, "没有在超时内判定假死");
        Assert.True(elapsed <= failures * (intervalMs + timeoutMs) + 500,
            $"判定耗时 {elapsed}ms 超出有界窗口（spec：≤ 失败次数 ×（间隔+超时）+ 余量）");
        Assert.True(ping.Calls >= failures, $"判定前至少要探测 {failures} 次，实际 {ping.Calls}");
        Assert.Contains(logs, line => line.Contains("判定核心假死", StringComparison.Ordinal));
    }

    [Fact]
    public async Task PingClientExceptionDoesNotStopTheLoop()
    {
        var config = Config(failures: 5, interval: 50, timeout: 50);
        var logs = new List<string>();
        var watchdog = new CoreHealthWatchdog(config, logs.Add);

        // 第 1 次抛异常，之后正常应答。
        var calls = 0;
        var ping = new ThrowingThenOkPing(() => Interlocked.Increment(ref calls));
        var loop = new CoreHealthWatchdogLoop(config, watchdog, ping,
            () => Fresh(TimeSpan.FromMilliseconds(10)), () => true, logs.Add);
        using var cts = new CancellationTokenSource();
        var run = loop.RunAsync(() => 1234, null, cts.Token);
        var deadline = DateTime.UtcNow.AddSeconds(10);
        while (DateTime.UtcNow < deadline && calls < 4) await Task.Delay(20);
        cts.Cancel();
        try
        {
            await run.WaitAsync(TimeSpan.FromSeconds(5));
        }
        catch (OperationCanceledException)
        {
            // 正常收摊：run 内部对取消是 return，不许把取消当失败。
        }

        _output.WriteLine($"[7.2] ping 调用次数={calls} 日志=[{string.Join(" | ", logs)}]");
        Assert.True(calls >= 4, $"ping 客户端异常后循环必须继续（实际只探测了 {calls} 次）");
        Assert.Contains(logs, line => line.Contains("ping 客户端异常", StringComparison.Ordinal));
    }

    private sealed class ThrowingThenOkPing : CorePingClient
    {
        private readonly Func<int> _count;
        private bool _thrown;

        public ThrowingThenOkPing(Func<int> count) : base(_ => { })
        {
            _count = count;
        }

        public override Task<CorePingOutcome> PingAsync(
            int port, TimeSpan timeout, CancellationToken cancellationToken)
        {
            _count();
            if (!_thrown)
            {
                _thrown = true;
                throw new InvalidOperationException("假死的 ping 客户端异常（7.2 注入）");
            }

            return Task.FromResult(CorePingOutcome.Ok);
        }
    }

    [Fact]
    public async Task CoreProcessDeathMakesTheWatchdogStepAside()
    {
        var config = Config(failures: 1, interval: 50, timeout: 50);
        var logs = new List<string>();
        var watchdog = new CoreHealthWatchdog(config, logs.Add);
        var ping = new ScriptedPing(_ => CorePingOutcome.NotResponding);
        var alive = true;
        var judgedCount = 0;
        var loop = new CoreHealthWatchdogLoop(config, watchdog, ping,
            () => Stale(TimeSpan.FromMinutes(2)), () => alive, logs.Add);

        using var cts = new CancellationTokenSource(TimeSpan.FromSeconds(10));
        alive = false; // 一开始核心就已经死了（进程死亡路径）
        var run = loop.RunAsync(() => 1234, (_, _) =>
        {
            Interlocked.Increment(ref judgedCount);
            return Task.CompletedTask;
        }, cts.Token);
        var finished = await Task.WhenAny(run, Task.Delay(TimeSpan.FromSeconds(3)));
        _output.WriteLine($"[7.2] 进程已死时循环退出={ReferenceEquals(finished, run)} 判定次数={judgedCount} " +
                          $"日志=[{string.Join(" | ", logs)}]");
        Assert.Same(run, finished);
        await run;
        Assert.Equal(0, judgedCount);
        Assert.Equal(0, ping.Calls);
        Assert.Contains(logs, line => line.Contains("watchdog 收摊", StringComparison.Ordinal));
    }

    [Fact]
    public async Task IterateOnceTreatsHeartbeatReadErrorAsMissing()
    {
        var config = Config(failures: 1, interval: 50, timeout: 50);
        var logs = new List<string>();
        var watchdog = new CoreHealthWatchdog(config, logs.Add);
        var ping = new ScriptedPing(_ => CorePingOutcome.NotResponding);
        var loop = new CoreHealthWatchdogLoop(config, watchdog, ping,
            () => throw new IOException("心跳文件读不了（7.2 注入）"), () => true, logs.Add);
        var observation = await loop.IterateOnceAsync(1234, CancellationToken.None);
        _output.WriteLine($"[7.2] 读心跳抛错后的观察：{observation.Describe()}");
        Assert.Equal(WatchdogVerdict.JudgedStalled, observation.Verdict);
        Assert.False(observation.Heartbeat.Exists);
    }
}
