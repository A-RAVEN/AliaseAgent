using System.Buffers.Binary;
using System.Diagnostics;
using System.Text.Json;
using Xunit;
using Xunit.Abstractions;

namespace AliasAgent.Desktop.Tests;

public sealed class ShutdownTimeoutEvidenceTests(ITestOutputHelper output)
{
    [Fact]
    public async Task SourceWorkerSharesHostImageButOnlyChildIsEvidenceTarget()
    {
        using var fixture = new Fixture();
        var image = Path.Combine(Environment.SystemDirectory, "WindowsPowerShell", "v1.0", "powershell.exe");
        var launcher = new CoreLauncher(new CoreCommand
        {
            FileName = image, WorkingDirectory = fixture.Path, PreviewText = "same-image-fixture",
            Port = 55279, WaitForJobAssignment = true,
            ArgumentList =
            [
                "-NoProfile", "-NonInteractive", "-Command",
                "if ([Console]::OpenStandardInput().ReadByte() -ne 1) { exit 3 }; " +
                "$child = Start-Process -FilePath (Join-Path $PSHOME 'powershell.exe') " +
                "-ArgumentList '-NoProfile -NonInteractive -Command Start-Sleep -Seconds 30' -WindowStyle Hidden -PassThru; " +
                "[IO.File]::WriteAllText((Join-Path $PWD 'child.pid'), [string]$child.Id); $child.WaitForExit(); #",
                "--worker", image, "--worker-arg=--native-worker",
            ],
        }, output.WriteLine);
        using var host = launcher.Start();
        using var job = launcher.AttachToJob(host);
        Assert.NotNull(job);
        try
        {
            var file = Path.Combine(fixture.Path, "child.pid");
            using var timeout = new CancellationTokenSource(TimeSpan.FromSeconds(10));
            int pid;
            while (!File.Exists(file) || !int.TryParse(File.ReadAllText(file), out pid))
                await Task.Delay(30, timeout.Token);
            Assert.NotEqual(host.Id, pid);
            Assert.Equal((pid, "native-worker-job"), launcher.NativeEvidenceTarget());
        }
        finally
        {
            Assert.True(await job.TerminateAndWaitAsync(TimeSpan.FromSeconds(5), output.WriteLine));
            await launcher.StopAsync();
        }
    }

    [Fact]
    public Task AcknowledgedShutdownTimeoutDumpsOwnedHostAndWorkerBeforeCleanup() =>
        VerifyShutdownEvidenceAsync(hostExits: false, failHostDump: false);

    [Fact]
    public Task ExitedHostStillLeavesWorkerEvidence() =>
        VerifyShutdownEvidenceAsync(hostExits: true, failHostDump: false);

    [Fact]
    public Task MissingAcknowledgementAndOneFailedDumpStillCaptureWorker() =>
        VerifyShutdownEvidenceAsync(hostExits: false, failHostDump: true);

    private async Task VerifyShutdownEvidenceAsync(bool hostExits, bool failHostDump)
    {
        using var fixture = new Fixture();
        var workerPath = Path.Combine(Environment.SystemDirectory, "ping.exe");
        var logs = new System.Collections.Concurrent.ConcurrentQueue<string>();
        var dumpWriter = new MiniDumpWriter();
        var launcher = new CoreLauncher(new CoreCommand
        {
            FileName = Path.Combine(Environment.SystemDirectory, "WindowsPowerShell", "v1.0", "powershell.exe"),
            WorkingDirectory = fixture.Path,
            PreviewText = "shutdown-timeout-fixture",
            Port = 55279,
            WaitForJobAssignment = true,
            Environment = new Dictionary<string, string>
            {
                ["ALIASAGENT_DUMP_TEST_WORKER"] = workerPath,
                ["ALIASAGENT_DUMP_TEST_PID_FILE"] = System.IO.Path.Combine(fixture.Path, "child.pid"),
            },
            ArgumentList =
            [
                "-NoProfile", "-NonInteractive", "-Command",
                "if ([Console]::OpenStandardInput().ReadByte() -ne 1) { exit 3 }; " +
                "$child = Start-Process -FilePath $env:ALIASAGENT_DUMP_TEST_WORKER " +
                "-ArgumentList '-n 45 127.0.0.1' -WindowStyle Hidden -PassThru; " +
                "[IO.File]::WriteAllText($env:ALIASAGENT_DUMP_TEST_PID_FILE, [string]$child.Id); " +
                "$child.WaitForExit(); #",
                "--worker", workerPath,
            ],
        }, logs.Enqueue, (_, _, _) => Task.FromResult(!failHostDump),
            gracefulStopTimeout: TimeSpan.FromMilliseconds(200), killTimeout: TimeSpan.FromSeconds(5))
        {
            ShutdownDumpWriter = failHostDump ? (process, path, flags) =>
                process.ProcessName.Equals("powershell", StringComparison.OrdinalIgnoreCase)
                    ? new MiniDumpResult(false, false, 0, "injected Win32 access denied") { OsError = 5 }
                    : dumpWriter.Write(process, path, flags) : null,
        };
        using var host = launcher.Start();
        using var job = launcher.AttachToJob(host);
        Assert.NotNull(job);
        var pidFile = System.IO.Path.Combine(fixture.Path, "child.pid");
        using var timeout = new CancellationTokenSource(TimeSpan.FromSeconds(10));
        int workerPid;
        while (!File.Exists(pidFile) || !int.TryParse(File.ReadAllText(pidFile), out workerPid))
            await Task.Delay(30, timeout.Token);
        using var worker = Process.GetProcessById(workerPid);
        _ = worker.Handle;
        var hostPid = host.Id;
        if (hostExits)
        {
            host.Kill();
            await host.WaitForExitAsync(timeout.Token);
        }

        var report = await launcher.StopAsync();
        Assert.True(report.Exited);
        if (hostExits) Assert.True(await job.TerminateAndWaitAsync(TimeSpan.FromSeconds(5), logs.Enqueue));
        else Assert.True(report.KilledTree);
        await worker.WaitForExitAsync(timeout.Token);
        const string prefix = "[shell] 关停超时证据：";
        var evidence = Assert.Single(logs, line => line.StartsWith(prefix, StringComparison.Ordinal))[prefix.Length..];
        output.WriteLine($"Evidence directory: {evidence}");
        using var summary = JsonDocument.Parse(File.ReadAllText(System.IO.Path.Combine(evidence, "incident.json")));
        var classification = hostExits || failHostDump ? "shutdown-exit-timeout" : "shutdown-acknowledged-exit-timeout";
        Assert.Equal(classification, summary.RootElement.GetProperty("classification").GetString());
        var acknowledged = summary.RootElement.GetProperty("acknowledged");
        if (hostExits) Assert.Equal(JsonValueKind.Null, acknowledged.ValueKind);
        else Assert.Equal(!failHostDump, acknowledged.GetBoolean());
        Assert.Equal("desktop", summary.RootElement.GetProperty("origin").GetString());
        var processes = summary.RootElement.GetProperty("processes").EnumerateArray().ToArray();
        Assert.Equal(2, processes.Length);
        foreach (var (id, role) in new[] { (hostPid, "host"), (workerPid, "worker") })
        {
            var entry = Assert.Single(processes, process => process.GetProperty("Pid").GetInt32() == id);
            Assert.Equal(role, entry.GetProperty("Role").GetString());
            if (role == "host" && (hostExits || failHostDump))
            {
                Assert.Equal(JsonValueKind.Null, entry.GetProperty("Dump").ValueKind);
                if (hostExits) Assert.Equal("exited", entry.GetProperty("State").GetString());
                else
                {
                    Assert.Equal("observed-alive", entry.GetProperty("State").GetString());
                    Assert.Equal("failed", entry.GetProperty("DumpStatus").GetString());
                    Assert.Equal(5, entry.GetProperty("OsError").GetInt32());
                }
                continue;
            }
            Assert.Equal("observed-alive", entry.GetProperty("State").GetString());
            Assert.Equal("written", entry.GetProperty("DumpStatus").GetString());
            var dump = System.IO.Path.Combine(evidence, entry.GetProperty("Dump").GetString()!);
            output.WriteLine($"{role} PID {id}: {dump}");
            VerifyThreadStream(File.ReadAllBytes(dump));
        }
    }

    private static void VerifyThreadStream(byte[] dump)
    {
        Assert.True(dump.Length >= 32);
        Assert.True(dump.AsSpan(0, 4).SequenceEqual("MDMP"u8));
        int Read(int offset) => checked((int)BinaryPrimitives.ReadUInt32LittleEndian(dump.AsSpan(offset, 4)));
        var count = Read(8);
        var directory = Read(12);
        Assert.True(count > 0 && directory >= 32 && directory + 12L * count <= dump.Length);
        var threads = false;
        for (var index = 0; index < count; index++)
        {
            var stream = directory + 12 * index;
            var type = Read(stream);
            var size = Read(stream + 4);
            var offset = Read(stream + 8);
            Assert.True(offset + (long)size <= dump.Length);
            if (type == 3)
            {
                Assert.True(size >= 4 && Read(offset) > 0);
                threads = true;
            }
        }
        Assert.True(threads, "Minidump contains no ThreadList stream");
    }

    private sealed class Fixture : IDisposable
    {
        public string Path { get; } = Directory.CreateTempSubdirectory("AliasAgent-dump-test-").FullName;
        public void Dispose() => Directory.Delete(Path, recursive: true);
    }
}
