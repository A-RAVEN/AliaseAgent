# Read-only evidence for an already running native desktop candidate.
# Only paths for the specified shell, its descendants and their modules are
# returned. Never print command lines, environment variables or MCP endpoints.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$ProgramRoot,
    [Parameter(Mandatory)][ValidateRange(1, 2147483647)][int]$ShellPid,
    [ValidateRange(1, 65535)][int]$Port,
    [string]$OutputFile
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$root = (Get-Item -LiteralPath $ProgramRoot).FullName.TrimEnd('\')
if ($OutputFile) {
    $OutputFile = [System.IO.Path]::GetFullPath($OutputFile)
    if ($OutputFile.StartsWith("$root\", [StringComparison]::OrdinalIgnoreCase) -or (Test-Path -LiteralPath $OutputFile)) {
        throw 'Choose a new evidence file outside the program directory.'
    }
}
$issues = [Collections.Generic.List[string]]::new()
$processes = [Collections.Generic.List[object]]::new()
$report = [ordered]@{
    capturedUtc = [DateTime]::UtcNow.ToString('o')
    programRoot = $root
    shellPid = $ShellPid
    manifestSha256 = $null
    processes = $processes
    listeners = @()
    issues = $issues
}
$manifestPaths = @{}
$moduleHashes = @{}
function Read-ReleaseProcess([object]$ProcessInfo, [string]$Role) {
    $processId = [int]$ProcessInfo.ProcessId
    $item = [ordered]@{
        role = $Role
        pid = $processId
        parentPid = [int]$ProcessInfo.ParentProcessId
        createdUtc = $ProcessInfo.CreationDate.ToUniversalTime().ToString('o')
        executable = $ProcessInfo.ExecutablePath
        sha256 = $null
        modules = @()
    }
    $processes.Add($item)
    if ($Role -eq 'child') {
        if ($ProcessInfo.Name -notin 'conhost.exe','msedgewebview2.exe','WerFault.exe') {
            $issues.Add("Unexpected child during isolated release inventory: $processId")
        }
        return
    }
    $exe = $ProcessInfo.ExecutablePath
    if (!$manifestPaths.ContainsKey($exe)) { throw "Missing program entry for $Role" }
    $item.sha256 = (Get-FileHash -LiteralPath $exe -Algorithm SHA256).Hash
    if ($item.sha256 -ne $manifestPaths[$exe]) { $issues.Add("Executable hash mismatch for $Role") }
    $process = Get-Process -Id $processId -ErrorAction Stop
    try {
        if ($process.Path -ine $exe) { throw "Process identity changed for $Role" }
        $item.modules = @(foreach ($module in $process.Modules) {
            $file = $module.FileName
            $origin = 'external'
            $hash = $null
            if ($file.StartsWith("$root\", [StringComparison]::OrdinalIgnoreCase)) {
                $origin = 'release'
                if (!$moduleHashes.ContainsKey($file)) {
                    $moduleHashes[$file] = (Get-FileHash -LiteralPath $file -Algorithm SHA256).Hash
                }
                $hash = $moduleHashes[$file]
                if ($manifestPaths[$file] -ne $hash) { $issues.Add("Unverified module on $Role - $file") }
            } elseif ($file.StartsWith("$env:SystemRoot\", [StringComparison]::OrdinalIgnoreCase)) {
                $origin = 'windows'
            }
            if ($origin -eq 'external' -and $module.ModuleName -notin 'AudioDevProps2.dll','EmbeddedBrowserWebView.dll') {
                $issues.Add("Unrecognized external module on $Role - $file")
            }
            if ($origin -ne 'release' -and $module.ModuleName -match '^(sidecar|libcurl|zlib1|WebView2Loader)\.dll$') {
                $issues.Add("Release dependency loaded from outside the program directory on $Role - $file")
            }
            [ordered]@{ name = $module.ModuleName; path = $file; origin = $origin; sha256 = $hash }
        })
        if (!$item.modules.Count) { $issues.Add("No module information for $Role") }
    } finally { $process.Dispose() }
}

try {
    $manifestFile = Join-Path $root 'release-manifest.json'
    $manifest = Get-Content -LiteralPath $manifestFile -Raw | ConvertFrom-Json
    $report.manifestSha256 = (Get-FileHash -LiteralPath $manifestFile -Algorithm SHA256).Hash
    if ($manifest.nativeRust -isnot [bool] -or !$manifest.nativeRust) { throw 'A native candidate is required.' }
    foreach ($entry in $manifest.files) {
        $manifestPaths[(Join-Path $root $entry.path.Replace('/', '\'))] = $entry.sha256
    }
    $shell = Get-CimInstance -ClassName Win32_Process -Filter "ProcessId=$ShellPid"
    if (!$shell -or $shell.ExecutablePath -ine (Join-Path $root 'AliasAgent.Desktop.exe')) {
        throw 'The specified PID does not identify the desktop shell in this directory.'
    }
    $queue = [Collections.Generic.Queue[object]]::new()
    $seen = [Collections.Generic.HashSet[int]]::new()
    $queue.Enqueue($shell)
    $hostPath = Join-Path $root 'core\aliasagent-core.exe'
    $workerPath = Join-Path $root 'core\aliasagent-worker.exe'
    $hostPid = 0
    $workerPid = 0
    while ($queue.Count) {
        $entry = $queue.Dequeue()
        $processId = [int]$entry.ProcessId
        if (!$seen.Add($processId)) { continue }
        $role = 'child'
        if ($processId -eq $ShellPid) {
            $role = 'shell'
        } elseif ($entry.ExecutablePath -ieq $hostPath) {
            $role = 'host'
            if ($hostPid -or $entry.ParentProcessId -ne $ShellPid) { $issues.Add('Unexpected host count or parent.') }
            $hostPid = $processId
            if ($entry.CommandLine -notmatch '(^|\s)"?--worker-arg=--native-worker"?(\s|$)') {
                $issues.Add('Missing native host launch argument.')
            }
        } elseif ($entry.ExecutablePath -ieq $workerPath) {
            $role = 'worker'
            if ($workerPid -or $entry.ParentProcessId -ne $hostPid) { $issues.Add('Unexpected worker count or parent.') }
            $workerPid = $processId
            if ($entry.CommandLine -notmatch '(^|\s)"?--native-worker"?(\s|$)') {
                $issues.Add('Missing native worker launch argument.')
            }
        }
        Read-ReleaseProcess $entry $role
        foreach ($child in Get-CimInstance -ClassName Win32_Process -Filter "ParentProcessId=$processId") {
            if ($child.CreationDate -ge $entry.CreationDate) { $queue.Enqueue($child) }
        }
    }
    if (!$hostPid -or !$workerPid) { $issues.Add('Missing native host or worker.') }
    if ($hostPid) {
        $report.listeners = @(Get-NetTCPConnection -State Listen -OwningProcess $hostPid -ErrorAction SilentlyContinue |
            Select-Object LocalAddress, LocalPort, OwningProcess)
        $matching = @($report.listeners | Where-Object {
            $_.LocalAddress -eq '127.0.0.1' -and (!$Port -or $_.LocalPort -eq $Port)
        })
        if (!$matching.Count) { $issues.Add('The expected loopback listener is missing or owned by another process.') }
    }
} catch {
    $issues.Add($_.Exception.Message)
}
$report['ok'] = $issues.Count -eq 0
$json = $report | ConvertTo-Json -Depth 8
if ($OutputFile) {
    $file = [IO.File]::Open($OutputFile, [IO.FileMode]::CreateNew, [IO.FileAccess]::Write)
    try {
        $payload = [Text.Encoding]::UTF8.GetBytes($json)
        $file.Write($payload, 0, $payload.Length)
    } finally { $file.Dispose() }
} else { Write-Output $json }
if ($issues.Count) { throw ($issues -join ' | ') }
