using AliasAgent.Desktop;
using Xunit;
using Xunit.Abstractions;

namespace AliasAgent.Desktop.Tests;

/// <summary>
/// 证据目标进程的解析（任务 8.2 / 11.2 的实现修正）。
///
/// 现场：本机 `dart` 只是 `dart.bat`，壳经 `cmd.exe /C` 启动核心 ⇒ `CoreLauncher.Process`
/// 是 **cmd.exe 包装进程**。抓它的 dump 一行 Dart 栈都没有，证据阶梯名存实亡。
/// 正解是核心自己在 `core.vmuri` / `core.heartbeat` 里写的 `pid`（那是 VM 进程）。
///
/// 覆盖哪几件事（每件坏了都会红）：
///   (a) 优先取 `core.vmuri` 的 pid；
///   (b) 没有 vmuri / 它的 pid 已不存在 ⇒ 取 heartbeat 的 pid；
///   (c) 两个都没有 ⇒ 回落启动器 pid，并把来源写进日志（可归因）；
///   (d) 文件不是 JSON / 没有 pid 字段 ⇒ 当作没有，不抛。
/// </summary>
public class CorePidProbeTests : IDisposable
{
    private readonly ITestOutputHelper _output;
    private readonly string _root;
    private readonly CoreHealthPaths _paths;

    public CorePidProbeTests(ITestOutputHelper output)
    {
        _output = output;
        _root = Path.Combine(Path.GetTempPath(), "aliasagent_pidprobe_" + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(Path.Combine(_root, "logs"));
        _paths = CoreHealthPaths.ForConfigDir(_root);
    }

    public void Dispose()
    {
        try
        {
            if (Directory.Exists(_root)) Directory.Delete(_root, recursive: true);
        }
        catch
        {
            // 临时目录删不掉不影响断言。
        }
    }

    private static int CurrentPid() => Environment.ProcessId;

    [Fact]
    public void PrefersTheVmUriPid()
    {
        File.WriteAllText(_paths.VmUriPath, $$"""{"uri":"http://x","ws":"ws://x","pid":{{CurrentPid()}}}""");
        File.WriteAllText(_paths.HeartbeatPath, """{"seq":1,"pid":999999}""");
        var logs = new List<string>();
        var (pid, source) = CorePidProbe.Resolve(_paths, 1234, logs.Add);
        _output.WriteLine($"[pid] ⇒ pid={pid} source={source} 日志=[{string.Join(" | ", logs)}]");
        Assert.Equal(CurrentPid(), pid);
        Assert.Equal("core.vmuri", source);
        Assert.Contains(logs, line => line.Contains("core.vmuri", StringComparison.Ordinal));
    }

    [Fact]
    public void FallsBackToHeartbeatWhenVmUriIsGoneOrStaleProcess()
    {
        // vmuri 里的 pid 已经不存在（模拟旧文件）⇒ 必须继续找 heartbeat。
        File.WriteAllText(_paths.VmUriPath, """{"pid":999999}""");
        File.WriteAllText(_paths.HeartbeatPath, $$"""{"seq":7,"pid":{{CurrentPid()}}}""");
        var logs = new List<string>();
        var (pid, source) = CorePidProbe.Resolve(_paths, 1234, logs.Add);
        _output.WriteLine($"[pid] ⇒ pid={pid} source={source} 日志=[{string.Join(" | ", logs)}]");
        Assert.Equal(CurrentPid(), pid);
        Assert.Equal("core.heartbeat", source);
        Assert.Contains(logs, line => line.Contains("已经不存在", StringComparison.Ordinal));
    }

    [Fact]
    public void FallsBackToLauncherWhenBothFilesAreMissing()
    {
        var logs = new List<string>();
        var (pid, source) = CorePidProbe.Resolve(_paths, 4321, logs.Add);
        _output.WriteLine($"[pid] ⇒ pid={pid} source={source} 日志=[{string.Join(" | ", logs)}]");
        Assert.Equal(4321, pid);
        Assert.Equal("launcher", source);
        Assert.Contains(logs, line => line.Contains("启动器", StringComparison.Ordinal));
    }

    [Fact]
    public void GarbageFilesDoNotThrow()
    {
        File.WriteAllText(_paths.VmUriPath, "不是 JSON 也不是 pid");
        File.WriteAllText(_paths.HeartbeatPath, """{"seq":3}""");
        var (pid, source) = CorePidProbe.Resolve(_paths, 777, _ => { });
        _output.WriteLine($"[pid] ⇒ pid={pid} source={source}");
        Assert.Equal(777, pid);
        Assert.Equal("launcher", source);
    }
}
