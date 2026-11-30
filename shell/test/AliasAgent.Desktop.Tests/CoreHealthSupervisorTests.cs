using System.Diagnostics;
using System.Text.Json;
using AliasAgent.Desktop;
using Xunit;
using Xunit.Abstractions;

namespace AliasAgent.Desktop.Tests;

/// <summary>
/// 任务 9.1 / 9.2：限频自动恢复。
///
/// 覆盖哪几件事（每件坏了都会红）：
///   (a) 判定假死 ⇒ **先**采证据（事件包目录真的存在、incident.json 已写）**再**重启；
///   (b) 重启成功 ⇒ 托盘气泡用 spec 原文「检测到核心无响应，已抓现场并重启」；
///   (c) `core.health.auto_restart=false` ⇒ 只证据 + 提示，**不**重启，转显式路径；
///   (d) cooldown 窗内第二次假死 ⇒ 只证据 + 提示 + 日志写明退化原因，不再自动重启；
///   (e) 自动重启失败（就绪失败）⇒ 证据仍在 + 可归因失败气泡，且**这一次尝试也进冷却窗**
///       （不会每 5 秒锤一次）；进程死亡路径不经过本类（由 11.1 与既有崩溃测试回归）。
/// </summary>
public class CoreHealthSupervisorTests : IDisposable
{
    private readonly ITestOutputHelper _output;
    private readonly string _root;
    private readonly CoreHealthPaths _paths;
    private readonly List<string> _logs = new();
    private Process? _core;

    public CoreHealthSupervisorTests(ITestOutputHelper output)
    {
        _output = output;
        _root = Path.Combine(Path.GetTempPath(), "aliasagent_supervisor_" + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(Path.Combine(_root, "logs"));
        _paths = CoreHealthPaths.ForConfigDir(_root);
        // 事件包快照会读日志尾部：放几行进去，快照才是真实形态。
        File.WriteAllText(_paths.ShellLogPath, "[shell] 假死前的最后几行\n");
        File.WriteAllText(_paths.SidecarLogPath, "[sidecar] API error\n");
        File.WriteAllText(_paths.HeartbeatPath, """{"seq":1}""");
    }

    public void Dispose()
    {
        try
        {
            if (_core is { HasExited: false }) _core.Kill();
        }
        catch
        {
            // 已退出。
        }

        try
        {
            if (Directory.Exists(_root)) Directory.Delete(_root, recursive: true);
        }
        catch
        {
            // 临时目录删不掉不影响断言。
        }
    }

    private CoreHealthConfig Config(bool autoRestart = true, int cooldownMs = 600000)
    {
        var json = JsonSerializer.Serialize(new
        {
            health = new
            {
                auto_restart = autoRestart,
                auto_restart_cooldown_ms = cooldownMs,
                vm_service = false,
                ping_timeout_ms = 300,
                incident_keep = 5,
                heartbeat_interval_ms = 1000,
            },
        });
        using var document = JsonDocument.Parse(json);
        return CoreHealthConfig.Parse(document.RootElement, _ => { });
    }

    private Process LiveProcess()
    {
        _core ??= Process.Start(new ProcessStartInfo
        {
            FileName = "ping.exe",
            Arguments = "-n 120 127.0.0.1",
            RedirectStandardOutput = true,
            RedirectStandardError = true,
            UseShellExecute = false,
            CreateNoWindow = true,
        })!;
        return _core;
    }

    private IncidentContext Context() => new()
    {
        Category = CoreHealthText.CategoryStalled,
        CorePid = LiveProcess().Id,
        // 端口只是快照里的一个记录值；不用产品默认端口（文档守卫只允许那个数字出现在
        // DesktopOptions 的常量声明里）。
        CorePort = 16799,
        ConsecutivePingFailures = 3,
        PingFailuresThreshold = 3,
        Heartbeat = HeartbeatReading.FromFile(_paths.HeartbeatPath),
        HeartbeatStaleAfter = TimeSpan.FromMilliseconds(3000),
        DetectedAt = DateTime.Now,
        JudgmentDetail = "双信号：pingFailures=3/3，heartbeat 停更 4567ms",
        PingIntervalMs = 300,
        PingTimeoutMs = 300,
        HeartbeatIntervalMs = 1000,
    };

    private sealed record Balloon(string Title, string Text, bool IsError);

    [Fact]
    public async Task EvidenceIsCapturedBeforeRestartAndBalloonSaysSo()
    {
        var config = Config();
        var watchdog = new CoreHealthWatchdog(config, _logs.Add);
        var balloons = new List<Balloon>();
        var restartCalls = 0;
        IncidentEvidence? evidenceAtRestart = null;
        CoreHealthSupervisor? supervisor = null;
        supervisor = new CoreHealthSupervisor(
            config, _paths, _logs.Add, Context,
            _ =>
            {
                restartCalls++;
                // 断言顺序：重启被调用时事件包必须已经落盘（证据先于进程动作）。
                evidenceAtRestart = supervisor!.LastEvidence;
                Assert.NotNull(evidenceAtRestart);
                Assert.True(File.Exists(evidenceAtRestart!.IncidentJsonPath));
                return Task.FromResult(true);
            },
            (title, text, isError) => balloons.Add(new Balloon(title, text, isError)),
            watchdog);

        var outcome = await supervisor.HandleJudgedAsync(CancellationToken.None);
        _output.WriteLine($"[9.1] 结局={outcome} 重启调用={restartCalls} 气泡={balloons.Count}");
        _output.WriteLine($"[9.1] 气泡标题：{balloons.Single().Title}");
        _output.WriteLine($"[9.1] 气泡正文：{balloons.Single().Text.Replace("\n", " | ")}");
        _output.WriteLine($"[9.1] 日志：{string.Join(" | ", _logs)}");

        Assert.Equal(AutoRecoveryOutcome.Restarted, outcome);
        Assert.Equal(1, restartCalls);
        Assert.NotNull(evidenceAtRestart);
        Assert.Equal(CoreHealthText.StalledRestartedTitle, balloons.Single().Title);
        Assert.Equal(CoreHealthText.StalledRestartedTitle, "检测到核心无响应，已抓现场并重启");
        Assert.Contains(supervisor.LastEvidence!.Directory, balloons.Single().Text, StringComparison.Ordinal);
        Assert.Equal(1, supervisor.AutoRestartAttempts);
        Assert.Equal(CoreHealthState.Healthy, watchdog.State);
        Assert.Contains(_logs, line => line.Contains("开始自动重启核心", StringComparison.Ordinal));
    }

    [Fact]
    public async Task AutoRestartDisabledOnlyCollectsEvidence()
    {
        var config = Config(autoRestart: false);
        var watchdog = new CoreHealthWatchdog(config, _logs.Add);
        var balloons = new List<Balloon>();
        var restartCalls = 0;
        var supervisor = new CoreHealthSupervisor(
            config, _paths, _logs.Add, Context,
            _ =>
            {
                restartCalls++;
                return Task.FromResult(true);
            },
            (title, text, isError) => balloons.Add(new Balloon(title, text, isError)),
            watchdog);

        var outcome = await supervisor.HandleJudgedAsync(CancellationToken.None);
        _output.WriteLine($"[9.1] auto_restart=false ⇒ 结局={outcome} 重启调用={restartCalls}");
        _output.WriteLine($"[9.1] 气泡标题：{balloons.Single().Title}");
        Assert.Equal(AutoRecoveryOutcome.EvidenceOnly, outcome);
        Assert.Equal(0, restartCalls);
        Assert.Equal(CoreHealthText.AutoRestartDisabledTitle, balloons.Single().Title);
        Assert.NotNull(supervisor.LastEvidence);
        Assert.Equal(CoreHealthState.CooldownDegraded, watchdog.State);
        Assert.Contains(_logs, line => line.Contains("已关闭自动重启", StringComparison.Ordinal));
    }

    [Fact]
    public async Task SecondStallInsideCooldownDegradesToExplicit()
    {
        var config = Config(cooldownMs: 600000);
        var watchdog = new CoreHealthWatchdog(config, _logs.Add);
        var balloons = new List<Balloon>();
        var restartCalls = 0;
        var supervisor = new CoreHealthSupervisor(
            config, _paths, _logs.Add, Context,
            _ =>
            {
                restartCalls++;
                return Task.FromResult(true);
            },
            (title, text, isError) => balloons.Add(new Balloon(title, text, isError)),
            watchdog);

        var first = await supervisor.HandleJudgedAsync(CancellationToken.None);
        watchdog.MarkHealthy(); // 第二次判定前的状态（生产里由 watchdog 自己恢复健康）
        var second = await supervisor.HandleJudgedAsync(CancellationToken.None);
        _output.WriteLine($"[9.2] 第一次={first} 第二次={second} 重启调用={restartCalls} 气泡数={balloons.Count}");
        _output.WriteLine($"[9.2] 第二次气泡：{balloons[1].Title}");
        _output.WriteLine($"[9.2] 日志：{string.Join(" | ", _logs)}");

        Assert.Equal(AutoRecoveryOutcome.Restarted, first);
        Assert.Equal(AutoRecoveryOutcome.DegradedToExplicit, second);
        Assert.Equal(1, restartCalls);
        Assert.Equal(CoreHealthText.CooldownDegradedTitle, balloons[1].Title);
        Assert.Contains("自动恢复退化", string.Join("\n", _logs), StringComparison.Ordinal);
        Assert.Contains("冷却窗", string.Join("\n", _logs), StringComparison.Ordinal);
        // 第二次也有自己的事件包（证据不因退化而丢）。
        Assert.Equal(2, Directory.GetDirectories(_paths.IncidentsRoot).Length);
    }

    [Fact]
    public async Task FailedRestartStillHasEvidenceAndEntersCooldown()
    {
        var config = Config();
        var watchdog = new CoreHealthWatchdog(config, _logs.Add);
        var balloons = new List<Balloon>();
        var restartCalls = 0;
        var supervisor = new CoreHealthSupervisor(
            config, _paths, _logs.Add, Context,
            _ =>
            {
                restartCalls++;
                return Task.FromResult(false); // 就绪失败
            },
            (title, text, isError) => balloons.Add(new Balloon(title, text, isError)),
            watchdog);

        var outcome = await supervisor.HandleJudgedAsync(CancellationToken.None);
        var second = await supervisor.HandleJudgedAsync(CancellationToken.None);
        _output.WriteLine($"[9.2] 重启失败 ⇒ 结局={outcome}，紧接着第二次={second}，重启调用={restartCalls}");
        _output.WriteLine($"[9.2] 气泡：{string.Join(" | ", balloons.Select(b => b.Title))}");

        Assert.Equal(AutoRecoveryOutcome.RestartFailed, outcome);
        Assert.True(balloons[0].IsError, "重启失败的气泡要用错误图标");
        Assert.Equal(CoreHealthText.RestartFailedTitle, balloons[0].Title);
        Assert.NotNull(supervisor.LastEvidence);
        // 失败的尝试也进冷却窗 ⇒ 第二次不再锤重启。
        Assert.Equal(AutoRecoveryOutcome.DegradedToExplicit, second);
        Assert.Equal(1, restartCalls);
    }
}
