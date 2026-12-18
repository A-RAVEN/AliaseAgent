# Without -LivePhase this tests a controlled stderr producer, not the shell.
param([ValidateSet('runtime','shutdown','clean','preflight','startup','sequence','normal')][string]$LivePhase, [string]$Report, [int]$Port = 49174)
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'desktop_alerts.ps1')
if ($LivePhase) {
    if (!$Report -or (Test-Path -LiteralPath $Report)) { throw 'Use a new evidence file' }
    if (Get-Process aliasagent*,emulator,*qemu* -ErrorAction SilentlyContinue) { throw 'Application already running' }
    if (Get-NetTCPConnection -LocalPort $Port -State Listen -ErrorAction SilentlyContinue) { throw 'Port occupied' }
    $repo = Split-Path $PSScriptRoot -Parent
    $exe = Join-Path $repo 'shell/dist/AliasAgent.Desktop.exe'
    $cli = Join-Path $repo 'rust/core-host/target/debug/aliasagent.exe'
    $info = [Diagnostics.ProcessStartInfo]::new($exe)
    $info.RedirectStandardInput = $true
    $info.StandardInputEncoding = [Text.UTF8Encoding]::new($false)
    $info.Environment.Remove('ALIASAGENT_TEST_RUST_ROOT') | Out-Null
    $info.Environment.Remove('ALIASAGENT_DATA_ROOT') | Out-Null
    foreach ($a in @('--profile','test','--port',"$Port",'--repo-root',$repo,'--exit-stdin')) {
        $info.ArgumentList.Add($a)
    }
    if ($LivePhase -in 'preflight','startup','sequence','normal') {
        $evidence = [ordered]@{phase=$LivePhase;port=$Port;started=[DateTimeOffset]::Now;
            build=(Get-FileHash (Join-Path $repo 'shell/dist/AliasAgent.Desktop.dll')).Hash}
        $holder = @{}
        $expected = @{preflight='preflight';startup='startup';sequence='runtime';normal=''}
        $listener = $null
        $rejected = $false
        try {
            if ($LivePhase -eq 'preflight') { $info.Environment['ALIASAGENT_TEST_RUST_ROOT'] = $repo }
            if ($LivePhase -eq 'startup') {
                $listener = [Net.Sockets.TcpListener]::new([Net.IPAddress]::Loopback,$Port)
                $listener.ExclusiveAddressUse = $true
                $listener.Start()
            }
            try {
                Invoke-MonitoredDesktop $info {
                    param($reader)
                    $holder.reader = $reader
                    $shell = $reader.Shell
                    $evidence.shell = $shell.Id
                    if ($LivePhase -in 'startup','preflight') { return }
                    try {
                        $deadline = [DateTime]::UtcNow.AddSeconds(50)
                        do {
                            $reader.Wait(200)
                            $shell.Refresh()
                            $hwnd = $shell.MainWindowHandle.ToInt64()
                        } while (!$hwnd -and [DateTime]::UtcNow -lt $deadline)
                        if (!$hwnd) { throw 'No desktop window' }
                        $evidence.hwnd = $hwnd
                        $ping = '{}' | & $cli --profile test --port $Port call core.ping | ConvertFrom-Json
                        if ($LASTEXITCODE -or $ping.profile -ne 'test') { throw 'Unexpected profile' }
                        $holder.root = $ping.dataRoot
                        $evidence.worker = $ping.pid
                        $reader.Check()
                        if ($LivePhase -eq 'sequence') {
                            $shell.StandardInput.WriteLine("probe-runtime $($shell.Id)")
                            try { $reader.Wait(5000) } catch { if (!$reader.Alert) { throw } }
                            if (!$reader.Alert) { throw 'Runtime alert missing' }
                            $evidence.pausedBeforeCapture = [DateTimeOffset]::Now
                            $shell.StandardInput.WriteLine("probe-tail $($shell.Id)")
                        }
                    } finally {
                        if (!$shell.HasExited) { $shell.StandardInput.WriteLine("exit $($shell.Id)") }
                    }
                }
            } catch {
                if (!$holder.reader.Alert -or !$_.Exception.Message.Contains($holder.reader.Alert)) { throw }
                $rejected = $true
            }
            $reader = $holder.reader
            $evidence.rejected = $rejected
            $evidence.count = $reader.Count
            $evidence.exit = $reader.ExitCode
            if ($LivePhase -in 'sequence','normal' -and $reader.ExitCode -ne 0) { throw 'Unclean exit' }
            $evidence.returned = [DateTimeOffset]::Now
            if ($reader.Alert) {
                $evidence.receivedAt = $reader.ReceivedAt
                $evidence.receivedAlive = $reader.ReceivedAlive
                $evidence.first = $reader.Alert | ConvertFrom-Json | Select-Object pid,time,phase,pause,instruction
                $evidence.last = $reader.LastAlert | ConvertFrom-Json | Select-Object pid,time,phase,pause,instruction
            }
            if ($LivePhase -eq 'normal') {
                if ($reader.Count -or $rejected) { throw 'Unexpected alert' }
            } elseif (!$rejected -or !$evidence.receivedAlive -or $evidence.first.pid -ne $evidence.shell -or
                    !$evidence.first.pause -or $evidence.first.phase -ne $expected[$LivePhase]) {
                throw 'Missing or late desktop alert'
            } elseif ($LivePhase -eq 'sequence' -and ($reader.Count -ne 2 -or $evidence.last.phase -ne 'shutdown' -or
                    $evidence.last.pid -ne $evidence.shell -or !$evidence.pausedBeforeCapture)) {
                throw 'Caller failed to retain the shutdown alert after the runtime alert'
            }
        } finally {
            if ($listener) { $listener.Stop() }
            if ($holder.root) { $evidence.testRootRemoved = !(Test-Path -LiteralPath $holder.root) }
            $evidence.remaining = @(Get-Process aliasagent* -ErrorAction SilentlyContinue).Count
            $evidence.listeners = @(Get-NetTCPConnection -LocalPort $Port -State Listen -ErrorAction SilentlyContinue).Count
            $evidence | ConvertTo-Json -Depth 5 | Set-Content -LiteralPath $Report
            if (($holder.root -and !$evidence.testRootRemoved) -or $evidence.remaining -or $evidence.listeners) { throw 'Cleanup failed' }
        }
        return
    }
    $monitor = [AliasAgent.DesktopMonitor]::new($info)
    $app = $monitor.Shell
    $evidence = [ordered]@{shell=$app.Id;port=$Port;phase=$LivePhase;started=[DateTimeOffset]::Now;
        build=(Get-FileHash (Join-Path $repo 'shell/dist/AliasAgent.Desktop.dll')).Hash}
    try {
        $limit = [DateTime]::UtcNow.AddSeconds(50)
        do {
            $monitor.Wait(200)
            $app.Refresh()
            $hwnd = $app.MainWindowHandle.ToInt64()
        } while (!$hwnd -and [DateTime]::UtcNow -lt $limit)
        if (!$hwnd) { throw 'Window missing' }
        $evidence.hwnd = $hwnd
        $monitor.Check()
        $ping = '{}' | & $cli --profile test --port $Port call core.ping | ConvertFrom-Json
        if ($LASTEXITCODE -or $ping.profile -ne 'test') { throw 'Test core not confirmed' }
        $evidence.worker = $ping.pid
        $evidence.cliReturned = [DateTimeOffset]::Now
        $monitor.Check()
        if ($LivePhase -eq 'runtime') {
            $app.StandardInput.WriteLine("probe-runtime $($app.Id)")
            try { $monitor.Wait(5000) } catch { if (!$monitor.Alert) { throw } }
            $evidence.receivedAlive = !$app.HasExited
            if (!$evidence.receivedAlive) { throw 'Runtime notification arrived too late' }
        } else {
            if ($LivePhase -eq 'shutdown') { $app.StandardInput.WriteLine("probe-tail $($app.Id)") }
            $app.StandardInput.WriteLine("exit $($app.Id)")
            if (!$app.WaitForExit(30000)) { throw 'Exit timeout' }
            $app.WaitForExit()
        }
        $evidence.checked = [DateTimeOffset]::Now
        $evidence.rejected = $false
        try { $monitor.Check() } catch {
            if (!$monitor.Alert) { throw }
            $evidence.rejected = $true
        }
        if ($LivePhase -eq 'clean') {
            if ($evidence.rejected -or $monitor.Alert) { throw 'Unexpected alert on normal exit' }
            return
        }
        $alert = $monitor.Alert | ConvertFrom-Json
        if (!$evidence.rejected -or $alert.pid -ne $app.Id -or $alert.phase -ne $LivePhase -or
            !$alert.pause -or $alert.title -ne '验收通知链路检查' -or $alert.instruction -notmatch '优先完成.*暂停手头工作') {
            throw 'Missing or unexpected alert'
        }
        $evidence.receipt = $alert | Select-Object pid,phase,time,pause,title,instruction
    } finally {
        if (!$app.HasExited) {
            $app.StandardInput.WriteLine("exit $($app.Id)")
            if (!$app.WaitForExit(30000)) { throw 'Shell did not stop' }
        }
        $app.WaitForExit()
        $evidence.exit = $app.ExitCode
        $evidence.testRootRemoved = $ping -and $ping.dataRoot -and !(Test-Path -LiteralPath $ping.dataRoot)
        $evidence.remaining = @(Get-Process aliasagent* -ErrorAction SilentlyContinue).Count
        $evidence.listeners = @(Get-NetTCPConnection -LocalPort $Port -State Listen -ErrorAction SilentlyContinue).Count
        $evidence | ConvertTo-Json -Depth 5 | Set-Content -LiteralPath $Report
        $app.Dispose()
        if (!$evidence.testRootRemoved -or $evidence.exit -or $evidence.remaining -or $evidence.listeners) { throw 'Cleanup failed' }
    }
    return
}

function New-AlertProbe([string]$Code) {
    $info = [Diagnostics.ProcessStartInfo]::new((Get-Process -Id $PID).Path)
    $info.CreateNoWindow = $true
    $info.RedirectStandardInput = $true
    foreach ($argValue in @('-NoProfile','-Command',$Code)) { $info.ArgumentList.Add($argValue) }
    return $info
}
$emit = '[Console]::Error.WriteLine(''{"event":"desktop.alert","phase":"controlled-test"}'')'
$probe = [AliasAgent.DesktopMonitor]::new((New-AlertProbe "$emit; [void][Console]::ReadLine()"))
try {
    try { $probe.Wait(7000) } catch { if (!$probe.Alert) { throw } }
    if (!$probe.Alert -or $probe.Shell.HasExited) { throw 'Missed live alert' }
} finally {
    $probe.Shell.StandardInput.Close()
    $probe.Shell.WaitForExit()
    $probe.Shell.Dispose()
}
$rejected = $false
try { Invoke-MonitoredDesktop (New-AlertProbe $emit) }
catch { if ($_ -notmatch 'controlled-test') { throw }; $rejected = $true }
if (!$rejected) { throw 'Missed final alert' }
Invoke-MonitoredDesktop (New-AlertProbe 'exit 0')
'PASS live alert, final alert and clean exit'

$isolated = New-DesktopAcceptanceHome (Split-Path $PSScriptRoot -Parent)
try {
    if ($isolated.StartsWith((Split-Path $PSScriptRoot -Parent) + [IO.Path]::DirectorySeparatorChar)) {
        throw 'Acceptance root inside the program'
    }
    $blocked = $false
    try { New-DesktopAcceptanceHome ([IO.Path]::GetTempPath()) } catch { $blocked = $true }
    if (!$blocked) { throw 'Overlapping temporary parent was accepted' }
} finally {
    [IO.Directory]::Delete($isolated)
}
