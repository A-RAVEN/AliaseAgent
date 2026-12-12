using System.Diagnostics;
using System.Text.RegularExpressions;
using AliasAgent.Desktop;
using Xunit;
using Xunit.Abstractions;

namespace AliasAgent.Desktop.Tests;

/// <summary>
/// 任务 11.1–11.6：故障注入验证矩阵（「绝大多数崩溃都能立刻定位」的可执行证明）。
///
/// 独立用例按类留下证据，避免因汇总重复诱发故障。
///
/// 诚实边界（照 design D1）：A–F 覆盖本机可枚举的失效类；整机断电 / 蓝屏 / OS 杀进程
/// 不在应用内方案的覆盖范围（用户文档写明）。F 的「真杀 renderer」属 UI 层人工核，
/// 这里验的是 handler 的日志与重载逻辑（真实事件订阅另有源码守卫）。
///
/// 隔离：每一类用独立临时根目录（config / test 数据根 / lock / 事件包全在里面）。
/// </summary>
public class FiMatrixTests
{
    private readonly ITestOutputHelper _output;

    public FiMatrixTests(ITestOutputHelper output)
    {
        _output = output;
    }

    private void Log(string line) => _output.WriteLine($"[FI] {line}");

    private string NewRoot(string tag) => FiMatrixRunner.CreateRoot(tag);

    [Fact]
    public async Task FiA_KilledCoreIsAttributedAndNeverAutoRestarted()
    {
        var root = NewRoot("a");
        try
        {
            var evidence = await FiMatrixRunner.RunAAsync(root, Log);
            _output.WriteLine($"[11.1] {evidence}");
            Assert.True(evidence.DiscoveredWithinBound, "进程死亡没有在有界时间内被发现");
            Assert.Contains("进程退出码", evidence.Attribution, StringComparison.Ordinal);
            Assert.True(evidence.RecoveryHappened,
                $"进程死亡必须走既有显式重启路径（不自动重启、不重复报假死）：{evidence.RecoveryDetail}");
            Assert.True(evidence.Complete);
        }
        finally
        {
            TryDelete(root);
        }
    }

    [Fact]
    public async Task FiB1_RealCoreStallIsJudgedWithEvidenceAndRestarted()
    {
        var root = NewRoot("b1");
        try
        {
            var evidence = await FiMatrixRunner.RunB1Async(root, Log);
            _output.WriteLine($"[11.2] {evidence}");
            Assert.True(evidence.DiscoveredWithinBound,
                $"双信号没有在有界窗口内判定假死（{evidence.DiscoveryMs}ms）：{evidence.Attribution}");
            Assert.Contains("incident.json 类别=假死", evidence.Attribution, StringComparison.Ordinal);
            Assert.Contains("有栈或 dump=True", evidence.Attribution, StringComparison.Ordinal);
            // 证据必须抓的是原生 worker（与心跳自述 PID 对照）。
            Assert.Contains("来源 native-worker-job", evidence.Attribution, StringComparison.Ordinal);
            var heartbeatPid = Regex.Match(evidence.Attribution, @"心跳自述 pid=(\d+)");
            Assert.True(heartbeatPid.Success, evidence.Attribution);
            Assert.Contains($"证据 pid={heartbeatPid.Groups[1].Value}", evidence.Attribution,
                StringComparison.Ordinal);
            Assert.True(evidence.RecoveryHappened,
                $"假死后应当自动重启并重新就绪：{evidence.RecoveryDetail}");
            Assert.True(evidence.Complete);
            // 事件包实物路径要能被报告直接引用（不许只存在内存里）。
            _output.WriteLine($"[11.2] 事件包实物：{evidence.Artifacts}");
        }
        finally
        {
            TryDelete(root);
        }
    }

    [Fact]
    public async Task FiB2_SlowDrainKeepsCoreHeartbeatFreshAndCountsDrops()
    {
        var root = NewRoot("b2");
        try
        {
            var evidence = await FiMatrixRunner.RunB2Async(root, Log);
            _output.WriteLine($"[11.3] {evidence}");
            Assert.True(evidence.DiscoveredWithinBound, "慢消费 + 洪峰没有产生可观察的丢弃计数");
            Assert.Contains("日志可见=True", evidence.Attribution, StringComparison.Ordinal);
            Assert.Contains("心跳 mtime 推进=True", evidence.Attribution, StringComparison.Ordinal);
            Assert.Contains("watchdog 判定 0 次", evidence.Attribution, StringComparison.Ordinal);
            Assert.True(evidence.RecoveryHappened, evidence.Attribution);
            Assert.True(evidence.Complete);
        }
        finally
        {
            TryDelete(root);
        }
    }

    [Fact]
    public async Task FiD_SilentGatewayProducesStallWarnWhilePingStillWorks()
    {
        var root = NewRoot("d");
        try
        {
            var evidence = await FiMatrixRunner.RunDAsync(root, Log);
            _output.WriteLine($"[11.4] {evidence}");
            Assert.True(evidence.DiscoveredWithinBound,
                $"停滞 WARN 没有在有界时间内出现：{evidence.Attribution}");
            Assert.Contains("provider=fake", evidence.Attribution, StringComparison.Ordinal);
            Assert.Contains("用途=", evidence.Attribution, StringComparison.Ordinal);
            Assert.Contains("已收字节=", evidence.Attribution, StringComparison.Ordinal);
            Assert.True(evidence.RecoveryHappened, evidence.RecoveryDetail);
            Assert.True(evidence.Complete);
        }
        finally
        {
            TryDelete(root);
        }
    }

    [Fact]
    public void FiF_RenderProcessFailureIsLoggedAndReloaded()
    {
        var evidence = FiMatrixRunner.RunF(Log);
        _output.WriteLine($"[11.5] {evidence}");
        Assert.True(evidence.DiscoveredWithinBound, "ProcessFailed 没有被记录 / 没有重载");
        Assert.Contains("RenderProcessExited", evidence.Attribution, StringComparison.Ordinal);
        Assert.True(evidence.RecoveryHappened, evidence.RecoveryDetail);
        Assert.True(evidence.Complete);
    }

    private void TryDelete(string root)
    {
        // 留证开关：`ALIASAGENT_FI_KEEP=1` 时不删临时根目录，事件包实物留给报告/复核用
        // （任务 13.3 要求「事件包实物留存路径写进报告」）。
        if (Environment.GetEnvironmentVariable("ALIASAGENT_FI_KEEP") == "1" ||
            Directory.EnumerateFiles(root, "*.dmp", SearchOption.AllDirectories).Any())
        {
            _output.WriteLine($"[FI] 留证：保留 {root}");
            return;
        }

        try
        {
            if (Directory.Exists(root)) Directory.Delete(root, recursive: true);
        }
        catch
        {
            // 临时目录删不掉不影响断言（路径已打印在日志里）。
        }
    }
}
