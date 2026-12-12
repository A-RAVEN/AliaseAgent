using System.Diagnostics;
using Xunit;

namespace AliasAgent.Desktop.Tests;

public sealed class JobTreeDrainTests
{
    [Fact]
    public async Task JobDrainConfirmsDescendantExitAfterRootHasAlreadyDied()
    {
        var start = new ProcessStartInfo
        {
            FileName = Path.Combine(Environment.SystemDirectory, "WindowsPowerShell", "v1.0", "powershell.exe"),
            UseShellExecute = false,
            CreateNoWindow = true,
            RedirectStandardInput = true,
            RedirectStandardOutput = true,
            ArgumentList =
            {
                "-NoProfile", "-NonInteractive", "-Command",
                "if ([Console]::ReadLine() -cne 'start') { exit 3 }; " +
                "$child = Start-Process -FilePath (Join-Path ([Environment]::SystemDirectory) 'ping.exe') " +
                "-ArgumentList '-n 30 127.0.0.1' -WindowStyle Hidden -PassThru; " +
                "[Console]::WriteLine($child.Id); $child.WaitForExit()",
            },
        };
        using var root = Process.Start(start)!;
        using var job = JobObject.TryAttach(root, _ => { });
        if (job == null)
        {
            root.StandardInput.Close();
            root.Kill();
        }
        Assert.NotNull(job);
        await root.StandardInput.WriteLineAsync("start");
        await root.StandardInput.FlushAsync();
        var childPid = int.Parse((await root.StandardOutput.ReadLineAsync().WaitAsync(TimeSpan.FromSeconds(10)))!);
        using var child = Process.GetProcessById(childPid);
        _ = child.Handle;

        root.Kill();
        await root.WaitForExitAsync().WaitAsync(TimeSpan.FromSeconds(5));
        Assert.False(child.HasExited);

        var logs = new List<string>();
        Assert.True(await job.TerminateAndWaitAsync(TimeSpan.FromSeconds(5), logs.Add), string.Join("\n", logs));
        Assert.True(child.HasExited);
        Assert.Contains(logs, line => line.Contains("Job 进程树已退出", StringComparison.Ordinal));
    }
}
