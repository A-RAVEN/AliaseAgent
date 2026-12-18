# Relay desktop stderr on a background reader even while PowerShell is waiting
# for a CLI reply. The first alert also stops the next acceptance operation.
if (!('AliasAgent.DesktopMonitor' -as [type])) {
    Add-Type -TypeDefinition @'
using System;
using System.Diagnostics;
using System.Text;
using System.Threading;
namespace AliasAgent {
    public sealed class DesktopMonitor {
        public Process Shell { get; private set; }
        private string alert;
        public DateTimeOffset ReceivedAt { get; private set; }
        public bool ReceivedAlive { get; private set; }
        public string LastAlert { get; private set; }
        public int Count { get; private set; }
        public int? ExitCode { get; private set; }
        public void Drain() {
            Shell.WaitForExit();
            ExitCode = Shell.ExitCode;
        }
        private readonly ManualResetEventSlim stopped = new ManualResetEventSlim();
        public string Alert { get { return Volatile.Read(ref alert); } }
        public DesktopMonitor(ProcessStartInfo start) {
            start.UseShellExecute = false;
            start.RedirectStandardError = true;
            start.StandardErrorEncoding = Encoding.UTF8;
            Shell = new Process { StartInfo = start };
            Shell.ErrorDataReceived += (sender, e) => {
                if (e.Data == null) { stopped.Set(); return; }
                if (e.Data.StartsWith("{\"event\":\"desktop.alert\"", StringComparison.Ordinal))
                {
                    if (Count++ == 0) {
                        ReceivedAt = DateTimeOffset.Now;
                        ReceivedAlive = !Shell.HasExited;
                    }
                    LastAlert = e.Data;
                    Interlocked.CompareExchange(ref alert, e.Data, null);
                    stopped.Set();
                }
                Console.Error.WriteLine(e.Data);
                Console.Error.Flush();
            };
            Shell.Start();
            Shell.BeginErrorReadLine();
        }
        public void Wait(int milliseconds) {
            if (!stopped.Wait(milliseconds)) { Check(); return; }
            Check();
            throw new InvalidOperationException("Desktop stderr closed during readback");
        }
        public void Check() {
            if (stopped.IsSet && Alert == null && !Shell.WaitForExit(250))
                throw new InvalidOperationException("Desktop stderr closed while the shell was still running");
            if (Shell.HasExited) Shell.WaitForExit(); // drain the final async event
            if (Alert != null) throw new InvalidOperationException(Alert);
        }
    }
}
'@
}

# Stay attached while the user owns a development window. Forward alerts even
# during idle time, and never publish a successful exit before draining stderr.
function Invoke-MonitoredDesktop([Diagnostics.ProcessStartInfo]$Start, [scriptblock]$OnStarted) {
    $monitor = [AliasAgent.DesktopMonitor]::new($Start)
    try {
        if ($OnStarted) { & $OnStarted $monitor }
        # Forward immediately on the reader thread. No further work is allowed
        # after an alert, but the owner can still close the window normally.
        while (!$monitor.Shell.WaitForExit(100)) {
            if (!$monitor.Alert) { $monitor.Check() }
        }
        $monitor.Drain()
        $monitor.Check()
        if ($monitor.Shell.ExitCode) { throw "Desktop exited with code $($monitor.Shell.ExitCode)" }
    } finally {
        # Check() can race a new alert. Never detach the reader in that case.
        if ($monitor.Alert -and $null -eq $monitor.ExitCode) { $monitor.Drain() }
        $monitor.Shell.Dispose()
    }
}

# Allocate only synthetic dev homes. Never use or relocate a user's profile.
function New-DesktopAcceptanceHome([string]$ProgramRoot) {
    $program = [IO.Path]::TrimEndingDirectorySeparator([IO.Path]::GetFullPath($ProgramRoot))
    $temp = [IO.Path]::TrimEndingDirectorySeparator([IO.Path]::GetFullPath([IO.Path]::GetTempPath()))
    if ($temp -ieq $program -or $temp.StartsWith($program + [IO.Path]::DirectorySeparatorChar, [StringComparison]::OrdinalIgnoreCase)) {
        throw 'Temporary acceptance data would overlap the program directory.'
    }
    [IO.Directory]::CreateTempSubdirectory('aliasagent-dev-review-').FullName
}
