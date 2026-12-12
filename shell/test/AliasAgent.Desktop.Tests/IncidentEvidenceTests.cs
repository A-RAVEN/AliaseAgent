using System.Diagnostics;
using System.Text.Json;
using AliasAgent.Desktop;
using Xunit;
using Xunit.Abstractions;

namespace AliasAgent.Desktop.Tests;

/// <summary>
/// 任务 8.1 / 8.2 / 8.3 / 8.4：证据阶梯与事件包。
///
/// 覆盖哪几件事（每件坏了都会红）：
///   (c) MiniDump 对**活进程**真的写出非空 dump（P/Invoke dbghelp 成功），坏 pid 可归因失败；
///   (d) 壳侧快照无条件可得（netstat / 线程 / 两份日志尾部 / 心跳读数），
///       `incident.json` 含类别、双信号读数、各级成败、时间线；
///   (e) 目录按时间戳命名（同秒冲突追加 -N），轮转按 `incident_keep` 删最旧。
///
/// </summary>
public class IncidentEvidenceTests : IDisposable
{
    private readonly ITestOutputHelper _output;
    private readonly string _root;
    private readonly CoreHealthPaths _paths;

    public IncidentEvidenceTests(ITestOutputHelper output)
    {
        _output = output;
        _root = Path.Combine(Path.GetTempPath(), "aliasagent_incident_" + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(_root);
        _paths = CoreHealthPaths.ForConfigDir(_root);
        Directory.CreateDirectory(Path.Combine(_root, "logs"));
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

    private static CoreHealthConfig Config(int keep = 20)
    {
        var json = JsonSerializer.Serialize(new
        {
            health = new
            {
                incident_keep = keep,
                ping_timeout_ms = 500,
                heartbeat_interval_ms = 1000,
            },
        });
        using var document = JsonDocument.Parse(json);
        return CoreHealthConfig.Parse(document.RootElement, _ => { });
    }

    private IncidentContext Context(int pid, int port) => new()
    {
        Category = "假死",
        CorePid = pid,
        CorePort = port,
        ConsecutivePingFailures = 3,
        PingFailuresThreshold = 3,
        Heartbeat = HeartbeatReading.FromFile(_paths.HeartbeatPath),
        HeartbeatStaleAfter = TimeSpan.FromMilliseconds(3000),
        DetectedAt = DateTime.Now,
        JudgmentDetail = "双信号：pingFailures=3/3，heartbeat 停更 4567ms",
        PingIntervalMs = 500,
        PingTimeoutMs = 500,
        HeartbeatIntervalMs = 1000,
    };

    private static Process StartLongLivedProcess()
    {
        var process = Process.Start(new ProcessStartInfo
        {
            FileName = "ping.exe",
            Arguments = "-n 60 127.0.0.1",
            RedirectStandardOutput = true,
            RedirectStandardError = true,
            UseShellExecute = false,
            CreateNoWindow = true,
        })!;
        return process;
    }

    // -----------------------------------------------------------------
    // (c) MiniDump
    // -----------------------------------------------------------------

    [Fact]
    public void MiniDumpWritesARealDumpForALiveProcess()
    {
        using var process = StartLongLivedProcess();
        try
        {
            var writer = new MiniDumpWriter(_ => { });
            var path = Path.Combine(_root, "core.dmp");
            var production = writer.Write(process.Id, path, MiniDumpWriter.ProductionDumpType);
            _output.WriteLine($"[8.2] 生产类型 dump：ok={production.Ok} bytes={production.Bytes} detail={production.Detail}");
            Assert.True(production.Ok, $"dump 失败：{production.Detail}");
            Assert.True(production.Bytes > 0);
            Assert.True(File.Exists(path));

            // Open Question #3 的「体积 vs 信息」：同一进程再抓一份全内存 dump 做对比测量。
            var fullPath = Path.Combine(_root, "core-full.dmp");
            var full = writer.Write(process.Id, fullPath, MiniDumpWriter.MiniDumpWithFullMemory);
            _output.WriteLine($"[8.2] 全内存 dump：ok={full.Ok} bytes={full.Bytes}");
            if (full.Ok)
            {
                _output.WriteLine($"[8.2] 体积比（全内存 / 生产类型）= {(double)full.Bytes / production.Bytes:F1}x" +
                                  "（原生进程 上的绝对值由 FI-B1 实测回填 design）");
                Assert.True(full.Bytes >= production.Bytes,
                    "全内存 dump 不应小于只含线程栈的 dump（否则类型常量写错了）");
            }

            var bad = writer.Write(999999, Path.Combine(_root, "bad.dmp"), MiniDumpWriter.ProductionDumpType);
            _output.WriteLine($"[8.2] 坏 pid ⇒ ok={bad.Ok} detail={bad.Detail}");
            Assert.False(bad.Ok);
            Assert.False(bad.Skipped);
            Assert.Contains("pid=999999", bad.Detail, StringComparison.Ordinal);
        }
        finally
        {
            try
            {
                process.Kill();
            }
            catch
            {
                // 已经退出。
            }
        }
    }

    // -----------------------------------------------------------------
    // (d) 快照 + incident.json
    // -----------------------------------------------------------------

    [Fact]
    public async Task SnapshotAndIncidentJsonAreComplete()
    {
        using var process = StartLongLivedProcess();
        try
        {
            // 心跳：写一个「刚写过」的文件；壳日志与 sidecar 日志各写几行。
            File.WriteAllText(_paths.HeartbeatPath, """{"seq":7,"pid":1}""");
            File.WriteAllText(_paths.ShellLogPath,
                "[shell] 启动核心：aliasagent-core.exe\n[shell] core.ping 第 1 次尝试 ⇒ Ready\n");
            File.WriteAllText(_paths.SidecarLogPath, "[sidecar] browser record started\n[sidecar] API error 401\n");

            var recorder = new IncidentRecorder(_paths, Config(), _ => { });
            var evidence = await recorder.CaptureAsync(Context(process.Id, 16799), CancellationToken.None);
            _output.WriteLine($"[8.3] 事件包：{evidence.Describe()}");
            _output.WriteLine($"[8.3] 时间线：{string.Join(" | ", evidence.Timeline)}");

            Assert.True(Directory.Exists(evidence.Directory));
            Assert.True(File.Exists(evidence.IncidentJsonPath), "incident.json 必须存在");
            Assert.True(File.Exists(evidence.SnapshotPath), "snapshot.txt 必须存在");
            Assert.True(File.Exists(evidence.DumpPath), "core.dmp 必须存在（进程还活着）");
            Assert.True(evidence.MiniDump.Ok);
            Assert.True(evidence.Snapshot.Ok);
            Assert.True(evidence.HasStackOrDump, "必须取得可读的进程转储");

            var snapshot = File.ReadAllText(evidence.SnapshotPath);
            foreach (var anchor in new[] { "进程与线程", "netstat", "壳日志尾部", "sidecar 日志尾部", "心跳读数" })
            {
                _output.WriteLine($"[8.3] 快照含「{anchor}」：{snapshot.Contains(anchor, StringComparison.Ordinal)}");
                Assert.Contains(anchor, snapshot, StringComparison.Ordinal);
            }
            Assert.Contains("core.ping 第 1 次尝试", snapshot, StringComparison.Ordinal);
            Assert.Contains("API error 401", snapshot, StringComparison.Ordinal);
            Assert.Contains("thread ", snapshot, StringComparison.Ordinal);

            using var document = JsonDocument.Parse(File.ReadAllText(evidence.IncidentJsonPath));
            var root = document.RootElement;
            _output.WriteLine($"[8.3] incident.json：{JsonSerializer.Serialize(root, new JsonSerializerOptions { WriteIndented = false })}");
            Assert.Equal("假死", root.GetProperty("category").GetString());
            Assert.Equal(process.Id, root.GetProperty("core").GetProperty("pid").GetInt32());
            var signals = root.GetProperty("signals");
            Assert.Equal(3, signals.GetProperty("consecutivePingFailures").GetInt32());
            Assert.True(signals.GetProperty("heartbeatExists").GetBoolean());
            Assert.True(root.GetProperty("hasStackOrDump").GetBoolean());
            var steps = root.GetProperty("steps");
            Assert.True(steps.GetProperty("minidump").GetProperty("ok").GetBoolean());
            Assert.True(steps.GetProperty("shell_snapshot").GetProperty("ok").GetBoolean());
            Assert.True(root.GetProperty("timeline").GetArrayLength() >= 4);

            var name = Path.GetFileName(evidence.Directory);
            _output.WriteLine($"[8.4] 事件包目录名：{name}");
            Assert.Matches(@"^\d{8}-\d{6}(-\d+)?$", name);
        }
        finally
        {
            try
            {
                process.Kill();
            }
            catch
            {
                // 已退出。
            }
        }
    }

    [Fact]
    public async Task SecondIncidentInTheSameSecondGetsASuffix()
    {
        using var process = StartLongLivedProcess();
        try
        {
            var recorder = new IncidentRecorder(_paths, Config(), _ => { });
            var timestamp = new DateTime(2026, 11, 29, 22, 7, 32);
            var first = recorder.CreateIncidentDirectory(timestamp);
            var second = recorder.CreateIncidentDirectory(timestamp);
            _output.WriteLine($"[8.4] 同秒两个目录：{Path.GetFileName(first)} / {Path.GetFileName(second)}");
            Assert.Equal("20261129-220732", Path.GetFileName(first));
            Assert.Equal("20261129-220732-2", Path.GetFileName(second));
            Assert.True(Directory.Exists(first));
            Assert.True(Directory.Exists(second));
        }
        finally
        {
            try
            {
                process.Kill();
            }
            catch
            {
                // 已退出。
            }
        }

        await Task.CompletedTask;
    }

    // -----------------------------------------------------------------
    // (e) 轮转
    // -----------------------------------------------------------------

    [Fact]
    public void RotationDeletesOldestBeyondKeep()
    {
        Directory.CreateDirectory(_paths.IncidentsRoot);
        for (var i = 1; i <= 25; i++)
        {
            Directory.CreateDirectory(Path.Combine(_paths.IncidentsRoot, $"20261129-2200{i:D2}"));
        }

        var logs = new List<string>();
        var deleted = IncidentRecorder.Rotate(_paths.IncidentsRoot, 20, logs.Add);
        var remaining = Directory.GetDirectories(_paths.IncidentsRoot)
            .Select(Path.GetFileName)
            .OrderBy(name => name, StringComparer.Ordinal)
            .ToArray();
        _output.WriteLine($"[8.4] 删了 {deleted.Count} 个：{string.Join(",", deleted.Select(Path.GetFileName))}");
        _output.WriteLine($"[8.4] 剩下 {remaining.Length} 个：{string.Join(",", remaining)}");
        Assert.Equal(5, deleted.Count);
        Assert.Equal(20, remaining.Length);
        Assert.Equal("20261129-220006", remaining.First());
        Assert.Contains(logs, line => line.Contains("事件包轮转", StringComparison.Ordinal));

        // keep=1 时只留最新的一个。
        IncidentRecorder.Rotate(_paths.IncidentsRoot, 1, logs.Add);
        var single = Directory.GetDirectories(_paths.IncidentsRoot).Select(Path.GetFileName).ToArray();
        _output.WriteLine($"[8.4] keep=1 ⇒ {string.Join(",", single)}");
        Assert.Single(single);
        Assert.Equal("20261129-220025", single[0]);
    }
}
