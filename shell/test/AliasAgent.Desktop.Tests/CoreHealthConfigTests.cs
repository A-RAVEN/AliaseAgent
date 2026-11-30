using System.Text.Json;
using AliasAgent.Desktop;
using Xunit;
using Xunit.Abstractions;

namespace AliasAgent.Desktop.Tests;

/// <summary>
/// 任务 1.2：壳侧也要读**同一份** `core.health.*` / `core.debug_hooks`。
///
/// 为什么壳侧必须自己解析：假死判定的三个输入（ping 间隔 / 超时 / 连续失败次数）与
/// 恢复限频（cooldown、auto_restart）、证据阶梯开关（vm_service）全在壳进程里用；
/// 键名或范围与 Dart 侧不一致时，两侧会算出不同的判定时机。
///
/// 覆盖哪几件事（每件坏了都会红）：
///   (a) 缺省值与 spec 表一致；
///   (b) 整块缺席 = 全缺省且**不刷日志**（没配健康监控是合法状态）；
///   (c) 合法值被读入；
///   (d) 每个非法键回落缺省并**逐键留一行日志**（回落可见）；
///   (e) `Load` 从真实 config.json 读（文件不存在 / 坏 JSON 也回落而不是抛）；
///   (f) 派生阈值 = 3 × 心跳周期（不是第二个可配项）。
/// </summary>
public class CoreHealthConfigTests
{
    private readonly ITestOutputHelper _output;

    public CoreHealthConfigTests(ITestOutputHelper output)
    {
        _output = output;
    }

    private CoreHealthConfig ParseCore(string coreJson, out List<string> logs)
    {
        var captured = new List<string>();
        using var document = JsonDocument.Parse($$"""{"core": {{coreJson}}}""");
        var config = CoreHealthConfig.Parse(document.RootElement.GetProperty("core"), captured.Add);
        _output.WriteLine($"[1.2] 解析结果：ping={config.PingIntervalMs}/{config.PingTimeoutMs}ms " +
                          $"failures={config.PingFailures} heartbeat={config.HeartbeatIntervalMs}ms " +
                          $"stall={config.ModelStallMs}ms keep={config.IncidentKeep} " +
                          $"autoRestart={config.AutoRestart} cooldown={config.AutoRestartCooldownMs} " +
                          $"vmService={config.VmService} debugHooks={config.DebugHooks}");
        _output.WriteLine($"[1.2] 回落日志({captured.Count})：[{string.Join(" | ", captured)}]");
        logs = captured;
        return config;
    }

    [Fact]
    public void DefaultsMatchTheSpecTable()
    {
        var d = CoreHealthConfig.Defaults;
        _output.WriteLine($"[1.2] 缺省：{d.PingIntervalMs}/{d.PingTimeoutMs}/{d.PingFailures}/" +
                          $"{d.HeartbeatIntervalMs}/{d.ModelStallMs}/{d.IncidentKeep}/" +
                          $"{d.AutoRestart}/{d.AutoRestartCooldownMs}/{d.VmService}/{d.DebugHooks}");
        Assert.Equal(5000, d.PingIntervalMs);
        Assert.Equal(3000, d.PingTimeoutMs);
        Assert.Equal(3, d.PingFailures);
        Assert.Equal(5000, d.HeartbeatIntervalMs);
        Assert.Equal(60000, d.ModelStallMs);
        Assert.Equal(20, d.IncidentKeep);
        Assert.True(d.AutoRestart);
        Assert.Equal(600000, d.AutoRestartCooldownMs);
        Assert.True(d.VmService);
        Assert.False(d.DebugHooks);
        Assert.Equal(TimeSpan.FromMilliseconds(15000), d.HeartbeatStaleAfter);
    }

    [Fact]
    public void AbsentBlockMeansDefaultsWithoutNoise()
    {
        // 这里的 16799 只是「一个已经配了端口」的占位；刻意不用产品的默认端口，
        // 因为 `test/unit/desktop_shell_docs_test.dart` 会扫描 shell/**/*.cs，那个数字
        // 只允许出现在 DesktopOptions.DefaultCorePort 的声明里。
        var config = ParseCore("""{"port": 16799}""", out var logs);
        Assert.Equal(CoreHealthConfig.DefaultPingFailures, config.PingFailures);
        Assert.Empty(logs);
    }

    [Fact]
    public void ValidValuesAreRead()
    {
        var config = ParseCore("""
            {
              "port": 16799,
              "health": {
                "ping_interval_ms": 800,
                "ping_timeout_ms": 1200,
                "ping_failures": 5,
                "heartbeat_interval_ms": 2000,
                "model_stall_ms": 30000,
                "incident_keep": 7,
                "auto_restart": false,
                "auto_restart_cooldown_ms": 120000,
                "vm_service": false
              },
              "debug_hooks": true
            }
            """, out var logs);

        Assert.Equal(800, config.PingIntervalMs);
        Assert.Equal(1200, config.PingTimeoutMs);
        Assert.Equal(5, config.PingFailures);
        Assert.Equal(2000, config.HeartbeatIntervalMs);
        Assert.Equal(30000, config.ModelStallMs);
        Assert.Equal(7, config.IncidentKeep);
        Assert.False(config.AutoRestart);
        Assert.Equal(120000, config.AutoRestartCooldownMs);
        Assert.False(config.VmService);
        Assert.True(config.DebugHooks);
        Assert.Empty(logs);
        Assert.Equal(TimeSpan.FromMilliseconds(6000), config.HeartbeatStaleAfter);
    }

    [Fact]
    public void EveryIllegalKeyFallsBackAndIsNamedOnce()
    {
        var config = ParseCore("""
            {
              "health": {
                "ping_interval_ms": "不是数字",
                "ping_timeout_ms": 0,
                "ping_failures": 11,
                "heartbeat_interval_ms": 999,
                "model_stall_ms": 600001,
                "incident_keep": 0,
                "auto_restart": "yes",
                "auto_restart_cooldown_ms": 59999,
                "vm_service": 1
              }
            }
            """, out var logs);

        Assert.Equal(CoreHealthConfig.DefaultPingIntervalMs, config.PingIntervalMs);
        Assert.Equal(CoreHealthConfig.DefaultPingTimeoutMs, config.PingTimeoutMs);
        Assert.Equal(CoreHealthConfig.DefaultPingFailures, config.PingFailures);
        Assert.Equal(CoreHealthConfig.DefaultHeartbeatIntervalMs, config.HeartbeatIntervalMs);
        Assert.Equal(CoreHealthConfig.DefaultModelStallMs, config.ModelStallMs);
        Assert.Equal(CoreHealthConfig.DefaultIncidentKeep, config.IncidentKeep);
        Assert.True(config.AutoRestart);
        Assert.Equal(CoreHealthConfig.DefaultAutoRestartCooldownMs, config.AutoRestartCooldownMs);
        Assert.True(config.VmService);

        var joined = string.Join("\n", logs);
        foreach (var key in new[]
                 {
                     "ping_interval_ms", "ping_timeout_ms", "ping_failures", "heartbeat_interval_ms",
                     "model_stall_ms", "incident_keep", "auto_restart", "auto_restart_cooldown_ms",
                     "vm_service",
                 })
        {
            _output.WriteLine($"[1.2] 日志点名 {key}：{joined.Contains(key, StringComparison.Ordinal)}");
            Assert.Contains(key, joined, StringComparison.Ordinal);
        }

        Assert.Equal(9, logs.Count);
    }

    [Fact]
    public void LoadReadsRealFileAndFallsBackOnBadInput()
    {
        var dir = Path.Combine(Path.GetTempPath(), "aliasagent-health-config-" + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(dir);
        var missing = Path.Combine(dir, "nope.json");
        var broken = Path.Combine(dir, "broken.json");
        var good = Path.Combine(dir, "config.json");
        File.WriteAllText(broken, "{ 这不是 JSON");
        File.WriteAllText(good, """
            {"version":1,"core":{"health":{"ping_failures":4,"heartbeat_interval_ms":1500}}}
            """);
        try
        {
            var logs = new List<string>();
            var fromMissing = CoreHealthConfig.Load(missing, logs.Add);
            Assert.Equal(CoreHealthConfig.DefaultPingFailures, fromMissing.PingFailures);
            Assert.Contains(logs, line => line.Contains("健康配置回落全缺省", StringComparison.Ordinal));

            logs.Clear();
            var fromBroken = CoreHealthConfig.Load(broken, logs.Add);
            Assert.Equal(CoreHealthConfig.DefaultHeartbeatIntervalMs, fromBroken.HeartbeatIntervalMs);
            Assert.Contains(logs, line => line.Contains("无法解析", StringComparison.Ordinal));

            logs.Clear();
            var fromGood = CoreHealthConfig.Load(good, logs.Add);
            _output.WriteLine($"[1.2] 真实文件读数：failures={fromGood.PingFailures} " +
                              $"heartbeat={fromGood.HeartbeatIntervalMs} 日志=[{string.Join(" | ", logs)}]");
            Assert.Equal(4, fromGood.PingFailures);
            Assert.Equal(1500, fromGood.HeartbeatIntervalMs);
            // 九个键里给了两个 ⇒ 其余七个各喊一次回落。
            Assert.Equal(7, logs.Count);
        }
        finally
        {
            try
            {
                Directory.Delete(dir, recursive: true);
            }
            catch
            {
                // 临时目录删不掉不影响断言。
            }
        }
    }
}
