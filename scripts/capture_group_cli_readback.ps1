[CmdletBinding()]
param(
    [switch]$FixtureOnly,
    [Parameter(Mandatory)][string]$Package,
    [Parameter(Mandatory)][string]$TestRoot,
    [Parameter(Mandatory)][string]$EvidenceDirectory, [string]$PairedReport,
    [string]$UpgradeFromPackage
)
$ErrorActionPreference = 'Stop'
if (!$FixtureOnly) { throw 'Historical isolated readback only. Not dev product acceptance.' }
Write-Warning 'source=isolated-readback productAcceptance=false'
$packageRoot = (Resolve-Path -LiteralPath $Package).Path
$original = (Resolve-Path -LiteralPath $TestRoot).Path
$checkpoint = switch -Wildcard (Split-Path -Leaf $original) {
    'stage3-group-overlap-*' { 'stage3-checkpoint.json' }
    'stage4-compaction-*' { 'stage4-checkpoint.json' }
    'aliasagent-advanced-preview-n6Bk4l' {
        if ($PairedReport -notmatch '^stage[45]-[a-z0-9-]+$' -or
            $original -ine (Join-Path $env:TEMP 'aliasagent-advanced-preview-n6Bk4l')) {
            throw 'Expected the existing paired QA root and an identified report'
        }
        $PairedReport.Substring(0,6) + '-group.json'
    }
    default { throw 'Expected the isolated group acceptance root' }
}
$report = if ($checkpoint -like 'stage*-group.json') {
    Join-Path $PSScriptRoot "../build/1d-transport-discovery/$PairedReport/$checkpoint"
} else { Join-Path $original $checkpoint }
$record = Get-Content -LiteralPath $report -Raw | ConvertFrom-Json
if ($PairedReport) {
    if ($record.dataRoot -ine (Join-Path $original 'data')) { throw 'Paired evidence root mismatch' }
    # The synthetic home and system-only search path must not discover or
    # start an external tunnel when reading the paired fixture on desktop.
    $settings = Get-Content -LiteralPath (Join-Path $original 'data/mobile-access/settings.json') -Raw | ConvertFrom-Json
    if ($settings.executable -or (Test-Path (Join-Path $env:SystemRoot 'System32/cpolar.exe'))) {
        throw 'The readback must have no cpolar binary'
    }
}
$turn = if ($checkpoint -eq 'stage4-checkpoint.json') { $record.turns.H } else { $record.turns.A }
if (!$turn.clientSendId -or !$turn.triggerSeq) { throw 'Missing CLI receipt' }
$manifest = Join-Path $packageRoot 'release-manifest.json'
$actualManifest = (Get-FileHash -LiteralPath $manifest).Hash
$receiptManifest = if ($UpgradeFromPackage) {
    if (!$PairedReport) { throw 'Upgrade readback requires a paired receipt' }
    (Get-FileHash -LiteralPath (Join-Path $UpgradeFromPackage 'release-manifest.json')).Hash
} else { $actualManifest }
if (!$record.groupId -or $receiptManifest -ine $record.build.manifestSha256) {
    throw 'Group or release identity differs from the CLI run'
}
$shellFile = Join-Path $packageRoot 'AliasAgent.Desktop.exe'
$cliFile = Join-Path $packageRoot 'aliasagent.exe'
$assembly = [Reflection.Assembly]::LoadFrom((Join-Path $packageRoot 'AliasAgent.Desktop.dll'))
$writer = [Activator]::CreateInstance($assembly.GetType('AliasAgent.Desktop.MiniDumpWriter',$true), [object[]]@(,$null))
$data = (Resolve-Path -LiteralPath (Join-Path $original 'data')).Path
$evidence = [IO.Directory]::CreateDirectory($EvidenceDirectory).FullName
$image = Join-Path $evidence 'desktop-group.png'
if (Test-Path -LiteralPath $image) { throw 'Evidence already exists' }
$apps = Get-Process -Name 'AliasAgent.Desktop','aliasagent-core','aliasagent-worker','stage5-paired-worker','emulator','qemu-system-x86_64' -ErrorAction SilentlyContinue
if ($apps) { throw 'Another application occupies the acceptance slot' }
# The packaged shell resolves the Windows home before starting the worker.
# A junction under a new synthetic home points it at the previous CLI database.
$qaHome = [IO.Directory]::CreateDirectory((Join-Path $original ('screen-' + [guid]::NewGuid().ToString('N')))).FullName
$null = New-Item -ItemType Junction -Path (Join-Path $qaHome '.aliasagent-dev') -Target $data
$probe = [Net.Sockets.TcpListener]::new([Net.IPAddress]::Loopback, 0)
$probe.Start()
$port = $probe.LocalEndpoint.Port
$probe.Stop()
function New-QAProcess([string]$File, [string[]]$Arguments) {
    $info = [Diagnostics.ProcessStartInfo]::new($File)
    $info.UseShellExecute = $false
    $info.WorkingDirectory = $qaHome
    foreach ($argValue in $Arguments) { $info.ArgumentList.Add($argValue) }
    $info.Environment.Clear()
    foreach ($key in @('SystemRoot','WINDIR','ComSpec','TEMP','TMP')) {
        $info.Environment[$key] = [Environment]::GetEnvironmentVariable($key)
    }
    $info.Environment['Path'] = (Join-Path $env:SystemRoot 'System32')
    foreach ($key in @('USERPROFILE','HOME','LOCALAPPDATA','APPDATA')) { $info.Environment[$key] = $qaHome }
    $info
}
function Invoke-GroupCLI([string]$Method, [hashtable]$Params) {
    if (!$closing) { $monitor.Check() }
    $arguments = @('--profile','dev','--port',"$port",'--config',(Join-Path $data 'config.json'),'call',$Method)
    if (!$Params) { $arguments += '--empty' }
    $info = New-QAProcess $cliFile $arguments
    $info.Environment['ALIASAGENT_DATA_ROOT'] = $data
    $info.Environment['ALIASAGENT_PROFILE'] = 'dev'
    $info.CreateNoWindow = $true
    $info.RedirectStandardInput = $true
    $info.RedirectStandardOutput = $true
    $info.RedirectStandardError = $true
    $p = [Diagnostics.Process]::Start($info)
    try {
        $stdout = $p.StandardOutput.ReadToEndAsync()
        $stderr = $p.StandardError.ReadToEndAsync()
        if ($Params) { $p.StandardInput.Write(($Params | ConvertTo-Json -Depth 8 -Compress)) }
        $p.StandardInput.Close()
        if (!$p.WaitForExit(9000)) {
            $dump = $writer.Write($p.Id, (Join-Path $qaHome "cli-$($p.Id).dmp"), 0x1000)
            $dump | ConvertTo-Json | Set-Content (Join-Path $qaHome "cli-$($p.Id)-dump.json")
            $p.Kill()
            throw "CLI timed out: $Method"
        }
        if ($p.ExitCode -ne 0) {
            $failure = Join-Path $qaHome "cli-$($p.Id)-error.json"
            [ordered]@{method=$Method; time=[DateTimeOffset]::Now; pid=$p.Id; exit=$p.ExitCode
                error=$stderr.Result; port=$port} | ConvertTo-Json | Set-Content -LiteralPath $failure
            throw "CLI failed: $Method ($($p.ExitCode)), see $failure"
        }
        if (!$closing) { $monitor.Check() }
        $stdout.Result | ConvertFrom-Json
    } finally { $p.Dispose() }
}
$start = New-QAProcess $shellFile @('--profile','dev','--port',"$port",'--exit-stdin')
$start.RedirectStandardInput = $true
$start.StandardInputEncoding = [Text.UTF8Encoding]::new($false)
. (Join-Path $PSScriptRoot 'desktop_alerts.ps1')
$monitor = [AliasAgent.DesktopMonitor]::new($start)
$shell = $monitor.Shell
$closing = $false
$identity = $null
$ownedTree = $false
try {
    $until = [DateTime]::UtcNow.AddSeconds(70)
    do {
        $monitor.Check()
        if ($shell.HasExited) { throw "Owned shell exited early: $($shell.ExitCode)" }
        try { $identity = Invoke-GroupCLI 'core.ping' } catch { Start-Sleep -Milliseconds 500 }
    } until ($identity -or [DateTime]::UtcNow -gt $until)
    if (!$identity.ok -or $identity.dataRoot -ine $data -or $identity.profile -ne 'dev') { throw 'Unexpected GUI core identity' }
    $worker = Get-CimInstance Win32_Process -Filter "ProcessId=$($identity.pid)"
    $hostProcess = Get-CimInstance Win32_Process -Filter "ProcessId=$($worker.ParentProcessId)"
    if ($hostProcess.ParentProcessId -ne $shell.Id -or $hostProcess.ExecutablePath -ine (Join-Path $packageRoot 'core/aliasagent-core.exe')) {
        throw 'GUI core process tree differs from the package'
    }
    $ownedTree = $true
    if ($UpgradeFromPackage) {
        & (Join-Path $PSScriptRoot 'read_windows_native_release.ps1') -ProgramRoot $packageRoot -ShellPid $shell.Id -Port $port -OutputFile (Join-Path $evidence 'runtime.json')
    }
    $task = Invoke-GroupCLI 'group.task.get' @{groupId=$record.groupId;clientSendId=$turn.clientSendId;pageSize=1}
    if ($task.groupId -ne $record.groupId -or $task.clientSendId -ne $turn.clientSendId -or
        $task.userSeq -ne $turn.triggerSeq -or $task.evidenceCompleteness -ne 'complete') {
        throw 'Desktop did not restore the original durable task'
    }
    $monitor.Check()
    $until = [DateTime]::UtcNow.AddSeconds(15)
    do { $shell.Refresh(); if ($shell.MainWindowHandle -ne 0) { break }; $monitor.Wait(200) }
    while ([DateTime]::UtcNow -lt $until)
    if ($shell.MainWindowHandle -eq 0) { throw 'No visible desktop window found' }
    $monitor.Wait(2000)
    $shown = Invoke-GroupCLI 'workspace.show' @{target='group';id=$record.groupId}
    if (!$shown.requested) { throw 'Workspace navigation failed' }
    $monitor.Wait(2000)
    & (Join-Path $PSScriptRoot 'capture_windows_release_window.ps1') -WindowPid $shell.Id -ShellPath $shellFile -Dest $image
    $monitor.Check()
    if ($record.single.sessionId) {
        $single = $record.single
        $receipt = Invoke-GroupCLI 'send.status' @{sessionId=$single.sessionId;clientSendId=$single.clientSendId}
        if ($receipt.status -ne 'completed') { throw 'Previous single delivery not restored' }
        $shown = Invoke-GroupCLI 'workspace.show' @{target='session';id=$single.sessionId}
        if (!$shown.requested) { throw 'Single session navigation failed' }
        $monitor.Wait(2000)
        $singleImage = Join-Path $evidence 'desktop-single.png'
        $monitor.Check()
        & (Join-Path $PSScriptRoot 'capture_windows_release_window.ps1') -WindowPid $shell.Id -ShellPath $shellFile -Dest $singleImage
        $monitor.Check()
        $singleHash = (Get-FileHash $singleImage).Hash
    }
    $monitor.Check()
    $receipt = [ordered]@{source='isolated-readback';productAcceptance=$false;groupId=$record.groupId; clientSendId=$turn.clientSendId; port=$port
        singleId=$record.single.sessionId; singleSendId=$record.single.clientSendId; singleImageSha256=$singleHash
        dataRoot=$data; launchId=$identity.launchId; windowPid=$shell.Id; hostPid=$hostProcess.ProcessId; workerPid=$identity.pid
        manifestSha256=$actualManifest; receiptManifestSha256=$receiptManifest; imageSha256=(Get-FileHash $image).Hash} | ConvertTo-Json
} finally {
    $closing = $true
    try {
        if ($ownedTree) {
            $live = Invoke-GroupCLI 'core.ping'
            if ($live.launchId -ne $identity.launchId -or $live.pid -ne $identity.pid) {
                throw 'Core identity changed before shutdown'
            }
            # Have the owning shell stop its watchdog and core in order.
            $shell.StandardInput.WriteLine("exit $($shell.Id)")
            $shell.StandardInput.Close()
            if (!$shell.WaitForExit(20000) -or $shell.ExitCode -ne 0) {
                throw 'Desktop did not complete its own graceful shutdown'
            }
        }
    } finally {
        if (!$shell.HasExited) {
            $remaining = @(Get-CimInstance Win32_Process -Filter "ParentProcessId=$($shell.Id)" |
                Where-Object ExecutablePath -IEQ (Join-Path $packageRoot 'core/aliasagent-core.exe'))
            foreach ($owner in $remaining) {
                $tree = @($owner) + @(Get-CimInstance Win32_Process -Filter "ParentProcessId=$($owner.ProcessId)" |
                    Where-Object ExecutablePath -IEQ (Join-Path $packageRoot 'core/aliasagent-worker.exe'))
                foreach ($row in $tree) {
                    $pidFile = Join-Path $qaHome "shutdown-$($row.ProcessId)"
                    $writer.Write([int]$row.ProcessId, "$pidFile.dmp", 0x1000) |
                        ConvertTo-Json | Set-Content "$pidFile.json"
                }
            }
        }
        if (!$shell.HasExited) { $shell.Kill(); $shell.WaitForExit() }
        $shell.WaitForExit()
        $shell.Dispose()
        if (Get-NetTCPConnection -LocalPort $port -State Listen -ErrorAction SilentlyContinue) {
            throw 'Release port still listens after shutdown'
        }
    }
}
if ($monitor.Alert) { throw $monitor.Alert }
$receipt
