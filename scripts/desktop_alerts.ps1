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
        public string Alert { get { return Volatile.Read(ref alert); } }
        public DesktopMonitor(ProcessStartInfo start) {
            start.UseShellExecute = false;
            start.RedirectStandardError = true;
            start.StandardErrorEncoding = Encoding.UTF8;
            Shell = new Process { StartInfo = start };
            Shell.ErrorDataReceived += (sender, e) => {
                if (e.Data == null) return;
                if (e.Data.StartsWith("{\"event\":\"desktop.alert\"", StringComparison.Ordinal))
                    Interlocked.CompareExchange(ref alert, e.Data, null);
                Console.Error.WriteLine(e.Data);
                Console.Error.Flush();
            };
            Shell.Start();
            Shell.BeginErrorReadLine();
        }
        public void Check() {
            if (Shell.HasExited) Shell.WaitForExit(); // drain the final async event
            if (Alert != null) throw new InvalidOperationException(Alert);
        }
    }
}
'@
}
