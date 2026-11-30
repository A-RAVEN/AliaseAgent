using System.Diagnostics;
using AliasAgent.Desktop;
using Xunit;
using Xunit.Abstractions;

namespace AliasAgent.Desktop.Tests;

/// <summary>
/// 任务 6.1 / 6.2：核心输出排水加固。
///
/// 缺陷现场（2026-11-29 假死的候选机制之一）：壳的读取循环里**同步**写日志，写盘一慢
/// 读取就停 → 管道写满 → 核心的 `print` 堵死事件循环 → 心跳停更、端口在听但不应答。
///
/// 覆盖哪几件事（每件坏了都会红）：
///   (a) 慢消费时读取侧**永不阻塞**（入队是纯内存操作），队列**有界**；
///   (b) 队列满时**丢最旧**且**丢弃计数可见**（周期写壳日志，不是静默丢行）；
///   (c) 正常速率下**不丢行**（正常路径全量、顺序不乱）；
///   (d) 写盘抛错只影响日志完整性：继续读、继续计数，写入失败可见；
///   (e) 真子进程洪峰 + 慢消费：子进程**能正常退出**（没被管道堵死），核心退出监听仍触发。
/// </summary>
public class CoreOutputDrainTests
{
    private readonly ITestOutputHelper _output;

    public CoreOutputDrainTests(ITestOutputHelper output)
    {
        _output = output;
    }

    [Fact]
    public void SlowConsumerDoesNotBlockTheReaderAndDropsAreCounted()
    {
        var written = new List<string>();
        var selfLog = new List<string>();
        var drain = new CoreOutputDrain(
            line =>
            {
                // 人为慢消费：每行 5ms。
                Thread.Sleep(5);
                lock (written) written.Add(line);
            },
            selfLog: line =>
            {
                lock (selfLog) selfLog.Add(line);
            },
            capacity: 128,
            reportIntervalMs: 100);
        try
        {
            var stopwatch = Stopwatch.StartNew();
            for (var i = 0; i < 4000; i++) drain.Enqueue($"line-{i}");
            stopwatch.Stop();
            _output.WriteLine($"[6.1] 入队 4000 行耗时 {stopwatch.ElapsedMilliseconds}ms，" +
                              $"队列长度 {drain.PendingCount}，丢弃 {drain.DroppedCount}");
            Assert.True(stopwatch.ElapsedMilliseconds < 2000,
                $"入队被写盘拖住了（{stopwatch.ElapsedMilliseconds}ms）：读取线程会被管道反压");
            Assert.True(drain.PendingCount <= 128, "队列必须是有界的（不许无界增长吃内存）");
            Assert.True(drain.DroppedCount > 0, "慢消费 + 洪峰必须产生可观察的丢弃计数");

            // 等一个上报周期，丢弃计数必须写进壳日志（可见降级）。
            var deadline = DateTime.UtcNow.AddSeconds(5);
            while (DateTime.UtcNow < deadline)
            {
                lock (selfLog)
                {
                    if (selfLog.Any(line => line.Contains("排水丢弃计数", StringComparison.Ordinal))) break;
                }

                Thread.Sleep(20);
            }

            string[] reports;
            lock (selfLog) reports = selfLog.ToArray();
            _output.WriteLine($"[6.1] 排水自述日志：[{string.Join(" | ", reports)}]");
            Assert.Contains(reports, line => line.Contains("排水丢弃计数", StringComparison.Ordinal));
            Assert.Contains(reports, line => line.Contains($"累计 {drain.DroppedCount}", StringComparison.Ordinal));
            Assert.Contains(reports, line => line.Contains("核心不受影响", StringComparison.Ordinal));
        }
        finally
        {
            drain.Dispose();
        }
    }

    [Fact]
    public void NormalRateWritesEveryLineInOrder()
    {
        var written = new List<string>();
        // 容量 256 > 本用例的 100 行：正常速率（没有慢消费）下不该丢任何一行。
        var drain = new CoreOutputDrain(line =>
        {
            lock (written) written.Add(line);
        }, capacity: 256);
        try
        {
            for (var i = 0; i < 100; i++) drain.Enqueue($"[core:out] 第 {i} 行");
            // 排空（FlushAsync 只等「队列空且没有在写的行」，超时不抛）。
            drain.FlushAsync(TimeSpan.FromSeconds(5)).GetAwaiter().GetResult();
            string[] lines;
            lock (written) lines = written.ToArray();
            _output.WriteLine($"[6.1] 正常速率写出 {lines.Length} 行，丢弃 {drain.DroppedCount}");
            Assert.Equal(100, lines.Length);
            Assert.Equal(0, drain.DroppedCount);
            Assert.Equal("[core:out] 第 0 行", lines.First());
            Assert.Equal("[core:out] 第 99 行", lines.Last());
        }
        finally
        {
            drain.Dispose();
        }
    }

    [Fact]
    public void SinkFailureOnlyHurtsLogCompleteness()
    {
        var selfLog = new List<string>();
        var drain = new CoreOutputDrain(
            _ => throw new IOException("磁盘满（测试注入）"),
            selfLog: line =>
            {
                lock (selfLog) selfLog.Add(line);
            },
            capacity: 32,
            reportIntervalMs: 100);
        try
        {
            for (var i = 0; i < 20; i++) drain.Enqueue($"line-{i}");
            var deadline = DateTime.UtcNow.AddSeconds(5);
            while (DateTime.UtcNow < deadline && drain.SinkFailures < 20) Thread.Sleep(20);

            _output.WriteLine($"[6.2] 写盘失败次数={drain.SinkFailures} 已写出={drain.WrittenCount}");
            string[] logs;
            lock (selfLog) logs = selfLog.ToArray();
            _output.WriteLine($"[6.2] 自述日志：[{string.Join(" | ", logs)}]");
            Assert.True(drain.SinkFailures > 0, "写盘抛错必须被计数（不静默）");
            Assert.Equal(0, drain.WrittenCount);
            Assert.Contains(logs, line => line.Contains("排水写盘失败", StringComparison.Ordinal));
            // 仍然可以继续入队：排水器没有死掉。
            drain.Enqueue("after-failure");
            Assert.Equal("after-failure", drain.LastLine);
        }
        finally
        {
            drain.Dispose();
        }
    }

    [Fact]
    public void FloodingChildProcessDoesNotDeadlockAndExitIsStillObserved()
    {
        var lines = new List<string>();
        var selfLog = new List<string>();
        var drain = new CoreOutputDrain(
            line =>
            {
                Thread.Sleep(3); // 人为慢消费
                lock (lines) lines.Add(line);
            },
            selfLog: line =>
            {
                lock (selfLog) selfLog.Add(line);
            },
            capacity: 256,
            reportIntervalMs: 100);
        var launcher = new CoreLauncher(
            new CoreCommand
            {
                FileName = "cmd.exe",
                ArgumentList = new[]
                {
                    "/c",
                    "for /L %i in (1,1,4000) do @echo flood-%i",
                },
                WorkingDirectory = Path.GetTempPath(),
                PreviewText = "cmd.exe /c for /L ...（FI-B2 洪峰替身）",
                Port = 1,
            },
            _ => { },
            drain: drain);
        var exited = new TaskCompletionSource<int>(TaskCreationOptions.RunContinuationsAsynchronously);
        launcher.UnexpectedExit += code => exited.TrySetResult(code);
        try
        {
            var process = launcher.Start();
            _output.WriteLine($"[6.2] 洪峰子进程 pid={process.Id}");

            // 子进程必须在有界时间内自己退出：读取被堵住的话管道会满，它永远写不完。
            var finished = exited.Task.Wait(TimeSpan.FromSeconds(30));
            _output.WriteLine($"[6.2] 子进程退出={finished} 已写出={drain.WrittenCount} " +
                              $"丢弃={drain.DroppedCount} 最后一行={launcher.LastOutputLine}");
            Assert.True(finished, "洪峰子进程没有在 30 秒内退出：排水把读取堵死了");
            Assert.NotNull(launcher.LastOutputLine);
            Assert.True(drain.DroppedCount > 0, "慢消费 + 洪峰必须丢行并计数");
            var deadline = DateTime.UtcNow.AddSeconds(5);
            while (DateTime.UtcNow < deadline)
            {
                lock (selfLog)
                {
                    if (selfLog.Any(l => l.Contains("排水丢弃计数", StringComparison.Ordinal))) break;
                }

                Thread.Sleep(20);
            }

            string[] reports;
            lock (selfLog) reports = selfLog.ToArray();
            Assert.Contains(reports, line => line.Contains("排水丢弃计数", StringComparison.Ordinal));
        }
        finally
        {
            drain.Dispose();
        }
    }
}
