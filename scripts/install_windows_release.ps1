[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$SourceRoot,
    [string]$InstallBase = (Join-Path $env:LOCALAPPDATA 'Programs\AliasAgent'),
    [string]$DataRoot = (Join-Path $env:USERPROFILE '.aliasagent'),
    [string]$ExpectedManifestSha256,
    [string]$ExpectedCliSha256,
    [switch]$StopRunning,
    [switch]$UpdateUserPath,
    [switch]$PruneBuildOutputs,
    [int]$PruneBackupsKeep = 0,
    [switch]$StartAfterInstall,
    [switch]$WhatIf,
    # Optional test redirection hooks (defaults point to standard Windows locations)
    [string]$RepoRoot = '',
    [string]$StartMenuDir = (Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs'),
    [string]$TaskBarDir = (Join-Path $env:APPDATA 'Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar'),
    [string]$DesktopDir = (Join-Path $env:USERPROFILE 'Desktop'),
    [string]$UserPathRegistrySubKey = 'Environment'
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$Utf8NoBom = [System.Text.UTF8Encoding]::new($false)
if (-not $RepoRoot) { $RepoRoot = Split-Path -Parent $PSScriptRoot }
$VersionDirRegex = '^AliasAgent-(?<ver>\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?)-win-x64$'
$ChineseOfficialLnkName = "AliasAgent " + [char]0x6B63 + [char]0x5F0F + [char]0x7248 + ".lnk"
$LegacyEnglishLnkName = "AliasAgent.Desktop.lnk"

function Get-NormPath([string]$Path) {
    return [IO.Path]::GetFullPath($Path).TrimEnd('\', '/')
}

function Test-PathOverlap([string]$A, [string]$B) {
    $na = (Get-NormPath $A) + '\'
    $nb = (Get-NormPath $B) + '\'
    return $na.StartsWith($nb, [StringComparison]::OrdinalIgnoreCase) -or $nb.StartsWith($na, [StringComparison]::OrdinalIgnoreCase)
}

function Get-VersionSortKey([string]$Ver) {
    $parts = @($Ver.Split('-', 2))
    $nums = @($parts[0].Split('.'))
    $preRank = if ($parts.Count -eq 1) { 1 } else { 0 }
    $preText = if ($parts.Count -eq 1) { '' } else { $parts[1] }
    return [pscustomobject]@{
        Major = [int]$nums[0]
        Minor = [int]$nums[1]
        Patch = [int]$nums[2]
        PreRank = $preRank
        Pre = $preText
    }
}

function Invoke-SyncProcess([string]$FilePath, [string[]]$ArgumentList, [int]$TimeoutMs = 90000) {
    $psi = New-Object Diagnostics.ProcessStartInfo $FilePath
    $psi.UseShellExecute = $false
    $psi.RedirectStandardOutput = $true
    $psi.RedirectStandardError = $true
    $escaped = foreach ($v in $ArgumentList) {
        if ($v -match '[\s"]') { '"' + ($v -replace '(\\*)"', '$1$1\"' -replace '(\\+)$', '$1$1') + '"' } else { $v }
    }
    $psi.Arguments = ($escaped -join ' ')
    $proc = [Diagnostics.Process]::Start($psi)
    try {
        $outTask = $proc.StandardOutput.ReadToEndAsync()
        $errTask = $proc.StandardError.ReadToEndAsync()
        if (-not $proc.WaitForExit($TimeoutMs)) {
            try { $proc.Kill() } catch {}
            [void]$proc.WaitForExit(5000)
            throw "Process timed out after ${TimeoutMs}ms: $FilePath $($psi.Arguments)"
        }
        [void][Threading.Tasks.Task]::WaitAll(@($outTask, $errTask), 5000)
        return [pscustomobject]@{
            ExitCode = $proc.ExitCode
            StdOut = $outTask.Result
            StdErr = $errTask.Result
        }
    } finally {
        $proc.Dispose()
    }
}

function Read-ShortcutInfo([string]$LnkPath) {
    if (-not (Test-Path -LiteralPath $LnkPath -PathType Leaf)) { return $null }
    $tmp = Join-Path ([IO.Path]::GetTempPath()) ("aa-lnk-read-" + [guid]::NewGuid().ToString('N') + ".lnk")
    try {
        Copy-Item -LiteralPath $LnkPath -Destination $tmp -Force
        $ws = New-Object -ComObject WScript.Shell
        $sc = $ws.CreateShortcut($tmp)
        return [pscustomobject]@{
            TargetPath = [string]$sc.TargetPath
            WorkingDirectory = [string]$sc.WorkingDirectory
            Arguments = [string]$sc.Arguments
            IconLocation = [string]$sc.IconLocation
        }
    } finally {
        if (Test-Path -LiteralPath $tmp) { Remove-Item -LiteralPath $tmp -Force }
    }
}

function Write-ShortcutSafe([string]$LnkPath, [string]$TargetExe, [string]$WorkingDir, [string]$Description) {
    $parent = Split-Path -Parent $LnkPath
    if (-not (Test-Path -LiteralPath $parent -PathType Container)) {
        New-Item -ItemType Directory -Path $parent -Force | Out-Null
    }
    $tmp = Join-Path $parent ("aa-lnk-tmp-" + [guid]::NewGuid().ToString('N') + ".lnk")
    try {
        $ws = New-Object -ComObject WScript.Shell
        $sc = $ws.CreateShortcut($tmp)
        $sc.TargetPath = $TargetExe
        $sc.WorkingDirectory = $WorkingDir
        $sc.IconLocation = "$TargetExe,0"
        $sc.Description = $Description
        $sc.Save()
        Move-Item -LiteralPath $tmp -Destination $LnkPath -Force
    } finally {
        if (Test-Path -LiteralPath $tmp) { Remove-Item -LiteralPath $tmp -Force }
    }
}

function Get-InstallBaseProcesses([string]$NormInstallBase) {
    $prefix = $NormInstallBase + '\'
    return @(Get-CimInstance Win32_Process | Where-Object {
        $_.ExecutablePath -and $_.ExecutablePath.StartsWith($prefix, [StringComparison]::OrdinalIgnoreCase)
    })
}

# --- 1. Validate inputs & source package ---
if (-not (Test-Path -LiteralPath $SourceRoot -PathType Container)) {
    throw "SourceRoot does not exist: $SourceRoot"
}
$normSource = Get-NormPath $SourceRoot
$normInstallBase = Get-NormPath $InstallBase
$normDataRoot = Get-NormPath $DataRoot
$normRepo = Get-NormPath $RepoRoot
$devDist = Get-NormPath (Join-Path $normRepo 'shell\dist')
$devData = Get-NormPath (Join-Path $env:USERPROFILE '.aliasagent-dev')

foreach ($protected in @($normInstallBase, $normDataRoot, $devDist, $devData)) {
    if (Test-PathOverlap $normSource $protected) {
        throw "SourceRoot ($normSource) must not overlap protected path ($protected)"
    }
}
foreach ($protected in @($normDataRoot, $devDist, $devData)) {
    if (Test-PathOverlap $normInstallBase $protected) {
        throw "InstallBase ($normInstallBase) must not overlap protected path ($protected)"
    }
}

$manifestPath = Join-Path $normSource 'release-manifest.json'
if (-not (Test-Path -LiteralPath $manifestPath -PathType Leaf)) {
    throw "Missing release-manifest.json in $normSource"
}
$manifest = [IO.File]::ReadAllText($manifestPath, $Utf8NoBom) | ConvertFrom-Json
$targetVersion = [string]$manifest.version
if (-not $targetVersion) { throw "Invalid version in $manifestPath" }

$verifyScript = Join-Path $PSScriptRoot 'test_windows_release.ps1'
$verifyArgs = @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', $verifyScript, '-ProgramRoot', $normSource)
if ($ExpectedManifestSha256) { $verifyArgs += @('-ExpectedManifestSha256', $ExpectedManifestSha256) }
if ($ExpectedCliSha256) { $verifyArgs += @('-ExpectedCliSha256', $ExpectedCliSha256) }
$srcCheck = Invoke-SyncProcess 'powershell.exe' $verifyArgs 120000
if ($srcCheck.ExitCode -ne 0) {
    throw "Source package verification failed:`n$($srcCheck.StdOut)`n$($srcCheck.StdErr)"
}

# Collect planned deletions for preview/execution
$appDir = Join-Path $normInstallBase 'app'
$stagingDir = Join-Path $normInstallBase 'app.staging'
$oldDir = Join-Path $normInstallBase 'app.old'

$legacyInstallDirs = @()
if (Test-Path -LiteralPath $normInstallBase -PathType Container) {
    $legacyInstallDirs = @(Get-ChildItem -LiteralPath $normInstallBase -Directory -Force | Where-Object {
        $_.Name -match $VersionDirRegex
    } | Sort-Object Name)
}

$obsoleteBuildDirs = @()
$obsoletePkgFiles = @()
if ($PruneBuildOutputs) {
    $winRelRoot = Join-Path $normRepo 'build\windows-release'
    $pkgRoot = Join-Path $normRepo 'build\release-packages'
    $keepDirName = "AliasAgent-$targetVersion-win-x64"
    if (Test-Path -LiteralPath $winRelRoot -PathType Container) {
        $obsoleteBuildDirs = @(Get-ChildItem -LiteralPath $winRelRoot -Directory -Force | Where-Object {
            $_.Name -match $VersionDirRegex -and $_.Name -cne $keepDirName
        } | Sort-Object Name)
    }
    if (Test-Path -LiteralPath $pkgRoot -PathType Container) {
        $zipEntries = @(Get-ChildItem -LiteralPath $pkgRoot -File -Filter 'AliasAgent-*-win-x64.zip' -Force | ForEach-Object {
            if ($_.Name -match '^AliasAgent-(?<ver>\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?)-win-x64\.zip$') {
                [pscustomobject]@{
                    Version = $Matches['ver']
                    Key = (Get-VersionSortKey $Matches['ver'])
                    Base = "AliasAgent-$($Matches['ver'])-win-x64"
                }
            }
        } | Sort-Object { $_.Key.Major }, { $_.Key.Minor }, { $_.Key.Patch }, { $_.Key.PreRank }, { $_.Key.Pre } -Descending)
        $targetKey = Get-VersionSortKey $targetVersion
        $keepBases = New-Object System.Collections.Generic.HashSet[string]([StringComparer]::Ordinal)
        [void]$keepBases.Add($keepDirName)
        $prevAdded = $false
        foreach ($z in $zipEntries) {
            if ($z.Version -ceq $targetVersion) { continue }
            $isNewer = ($z.Key.Major -gt $targetKey.Major) -or
                ($z.Key.Major -eq $targetKey.Major -and $z.Key.Minor -gt $targetKey.Minor) -or
                ($z.Key.Major -eq $targetKey.Major -and $z.Key.Minor -eq $targetKey.Minor -and $z.Key.Patch -gt $targetKey.Patch)
            if ($isNewer) {
                [void]$keepBases.Add($z.Base)
            } elseif (-not $prevAdded) {
                [void]$keepBases.Add($z.Base)
                $prevAdded = $true
            }
        }
        # Only prune packages and old build dirs if current archive ZIP + .sha256 exists
        $curZip = Join-Path $pkgRoot "$keepDirName.zip"
        $curSha = "$curZip.sha256"
        if ((Test-Path -LiteralPath $curZip -PathType Leaf) -and (Test-Path -LiteralPath $curSha -PathType Leaf)) {
            $obsoletePkgFiles = @(Get-ChildItem -LiteralPath $pkgRoot -File -Force | Where-Object {
                if ($_.Name -match '^(?<base>AliasAgent-\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?-win-x64)(?:\.zip(?:\.sha256)?|-hashes\.json)$') {
                    -not $keepBases.Contains($Matches['base'])
                } else { $false }
            } | Sort-Object Name)
        } else {
            $obsoleteBuildDirs = @()
        }
    }
}

$runningProcs = @(Get-InstallBaseProcesses $normInstallBase)

if ($WhatIf) {
    $preview = [ordered]@{
        whatIf = $true
        version = $targetVersion
        sourceRoot = $normSource
        targetAppDir = $appDir
        runningProcessesInInstallBase = @($runningProcs | ForEach-Object { "$($_.ProcessId):$($_.Name)" })
        legacyInstallDirsToDelete = @($legacyInstallDirs | ForEach-Object FullName)
        obsoleteBuildDirsToDelete = @($obsoleteBuildDirs | ForEach-Object FullName)
        obsoletePkgFilesToDelete = @($obsoletePkgFiles | ForEach-Object FullName)
        updateUserPath = [bool]$UpdateUserPath
        pruneBackupsKeep = $PruneBackupsKeep
        startAfterInstall = [bool]$StartAfterInstall
    }
    Write-Output ($preview | ConvertTo-Json -Depth 4)
    exit 0
}

# --- 2. Stop daily official instance if running ---
if ($runningProcs.Count -gt 0) {
    if (-not $StopRunning) {
        $pids = ($runningProcs | ForEach-Object { "$($_.Name)($($_.ProcessId))" }) -join ', '
        throw "Daily AliasAgent is currently running under $normInstallBase ($pids). Close it first or pass -StopRunning."
    }
    $cliExe = Join-Path $normSource 'aliasagent.exe'
    $defaultDailyRoot = Get-NormPath (Join-Path $env:USERPROFILE '.aliasagent')
    $dataConfig = Join-Path $normDataRoot 'config.json'
    $shutdownArgs = $null
    if (Test-Path -LiteralPath $dataConfig -PathType Leaf) {
        $shutdownArgs = @('--profile', 'daily', '--config', $dataConfig, '--allow-daily-shutdown', 'call', 'core.shutdown', '--empty')
    } elseif ($normDataRoot -ieq $defaultDailyRoot) {
        $shutdownArgs = @('--profile', 'daily', '--allow-daily-shutdown', 'call', 'core.shutdown', '--empty')
    }
    if ($null -ne $shutdownArgs) {
        try {
            $null = Invoke-SyncProcess $cliExe $shutdownArgs 10000
        } catch {}
    }
    $deadline = (Get-Date).AddSeconds(15)
    while ((Get-Date) -lt $deadline) {
        $alive = @(Get-InstallBaseProcesses $normInstallBase)
        if ($alive.Count -eq 0) { break }
        Start-Sleep -Milliseconds 300
    }
    $stillAlive = @(Get-InstallBaseProcesses $normInstallBase)
    foreach ($p in $stillAlive) {
        try { Stop-Process -Id $p.ProcessId -Force -ErrorAction SilentlyContinue } catch {}
    }
    Start-Sleep -Milliseconds 500
    $remaining = @(Get-InstallBaseProcesses $normInstallBase)
    if ($remaining.Count -gt 0) {
        throw "Failed to stop running processes under $normInstallBase"
    }
}

# --- 3. Backup daily database & config ---
$backupDir = $null
$dbPath = Join-Path $normDataRoot 'aliasagent.db'
if (Test-Path -LiteralPath $dbPath -PathType Leaf) {
    $backupsRoot = Join-Path $normDataRoot 'backups'
    New-Item -ItemType Directory -Path $backupsRoot -Force | Out-Null
    $stamp = (Get-Date).ToString('yyyyMMdd-HHmmss')
    $backupDir = Join-Path $backupsRoot "pre-$targetVersion-$stamp"
    if (Test-Path -LiteralPath $backupDir) {
        $backupDir = Join-Path $backupsRoot ("pre-$targetVersion-$stamp-" + [guid]::NewGuid().ToString('N').Substring(0, 6))
    }
    New-Item -ItemType Directory -Path $backupDir -Force | Out-Null
    $bakDb = Join-Path $backupDir 'aliasagent.db'
    $pyCode = "import sqlite3, sys; src=sqlite3.connect(sys.argv[1]); dst=sqlite3.connect(sys.argv[2]); src.backup(dst); r=dst.execute('PRAGMA quick_check').fetchone()[0]; dst.close(); src.close(); assert r=='ok', r"
    $pyRes = Invoke-SyncProcess 'python.exe' @('-c', $pyCode, $dbPath, $bakDb) 60000
    if ($pyRes.ExitCode -ne 0) {
        throw "SQLite backup failed: $($pyRes.StdErr)"
    }
    $cfgPath = Join-Path $normDataRoot 'config.json'
    if (Test-Path -LiteralPath $cfgPath -PathType Leaf) {
        Copy-Item -LiteralPath $cfgPath -Destination (Join-Path $backupDir 'config.json') -Force
    }
}

# --- 4. Copy to staging & verify before touching live app ---
New-Item -ItemType Directory -Path $normInstallBase -Force | Out-Null
if (Test-Path -LiteralPath $stagingDir) { Remove-Item -LiteralPath $stagingDir -Recurse -Force }
if (Test-Path -LiteralPath $oldDir) { Remove-Item -LiteralPath $oldDir -Recurse -Force }

Copy-Item -LiteralPath $normSource -Destination $stagingDir -Recurse -Force

try {
    $stageVerifyArgs = @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', $verifyScript, '-ProgramRoot', $stagingDir)
    if ($ExpectedManifestSha256) { $stageVerifyArgs += @('-ExpectedManifestSha256', $ExpectedManifestSha256) }
    if ($ExpectedCliSha256) { $stageVerifyArgs += @('-ExpectedCliSha256', $ExpectedCliSha256) }
    $stageCheck = Invoke-SyncProcess 'powershell.exe' $stageVerifyArgs 120000
    if ($stageCheck.ExitCode -ne 0) {
        throw "Staging verification failed:`n$($stageCheck.StdOut)`n$($stageCheck.StdErr)"
    }

    $helpRes = Invoke-SyncProcess (Join-Path $stagingDir 'aliasagent.exe') @('--help') 15000
    $firstLine = ($helpRes.StdOut -split '\r?\n')[0].Trim()
    if ($helpRes.ExitCode -ne 0 -or $firstLine -cne "AliasAgent CLI $targetVersion") {
        throw "Staging CLI --help check failed: exit=$($helpRes.ExitCode) header='$firstLine'"
    }

    $selftestData = Join-Path ([IO.Path]::GetTempPath()) ("aa-selftest-" + [guid]::NewGuid().ToString('N'))
    New-Item -ItemType Directory -Path $selftestData -Force | Out-Null
    try {
        $stRes = Invoke-SyncProcess (Join-Path $stagingDir 'AliasAgent.Desktop.exe') @('--selftest', '--data-root', $selftestData) 90000
        if ($stRes.ExitCode -ne 0) {
            throw "Staging desktop --selftest failed (exit $($stRes.ExitCode)): $($stRes.StdOut) $($stRes.StdErr)"
        }
    } finally {
        if (Test-Path -LiteralPath $selftestData) { Remove-Item -LiteralPath $selftestData -Recurse -Force }
    }
} catch {
    if (Test-Path -LiteralPath $stagingDir) { Remove-Item -LiteralPath $stagingDir -Recurse -Force }
    throw
}

# --- 5. Atomic swap with rollback ---
$movedOld = $false
try {
    if (Test-Path -LiteralPath $appDir) {
        [IO.Directory]::Move($appDir, $oldDir)
        $movedOld = $true
    }
    [IO.Directory]::Move($stagingDir, $appDir)
} catch {
    if ($movedOld -and (Test-Path -LiteralPath $oldDir) -and -not (Test-Path -LiteralPath $appDir)) {
        try { [IO.Directory]::Move($oldDir, $appDir) } catch {}
    }
    if (Test-Path -LiteralPath $stagingDir) { Remove-Item -LiteralPath $stagingDir -Recurse -Force }
    throw "Atomic swap failed and rolled back: $($_.Exception.Message)"
}

# --- 6. Post-swap cleanup (old app + legacy versioned dirs) ---
if (Test-Path -LiteralPath $oldDir) { Remove-Item -LiteralPath $oldDir -Recurse -Force }
$deletedLegacyDirs = New-Object System.Collections.Generic.List[string]
foreach ($d in $legacyInstallDirs) {
    if (Test-Path -LiteralPath $d.FullName -PathType Container) {
        Remove-Item -LiteralPath $d.FullName -Recurse -Force
        $deletedLegacyDirs.Add($d.Name)
    }
}

# --- 7. Update official shortcuts & remove duplicate English shortcut ---
$appDesktopExe = Join-Path $appDir 'AliasAgent.Desktop.exe'
$updatedShortcuts = New-Object System.Collections.Generic.List[string]
$deletedShortcuts = New-Object System.Collections.Generic.List[string]

$shortcutTargets = @(
    @{ Path = (Join-Path $StartMenuDir $ChineseOfficialLnkName); CreateIfMissing = $true },
    @{ Path = (Join-Path $TaskBarDir $ChineseOfficialLnkName); CreateIfMissing = $false },
    @{ Path = (Join-Path $DesktopDir $ChineseOfficialLnkName); CreateIfMissing = $false }
)
foreach ($item in $shortcutTargets) {
    $lnk = $item.Path
    $exists = Test-Path -LiteralPath $lnk -PathType Leaf
    if ($exists) {
        $info = Read-ShortcutInfo $lnk
        $tgt = if ($info) { $info.TargetPath } else { '' }
        # Never overwrite non-AliasAgent or dev shortcuts
        if ($tgt -and -not $tgt.StartsWith($normInstallBase + '\', [StringComparison]::OrdinalIgnoreCase)) {
            continue
        }
        Write-ShortcutSafe $lnk $appDesktopExe $appDir "AliasAgent Official ($targetVersion)"
        $updatedShortcuts.Add($lnk)
    } elseif ($item.CreateIfMissing) {
        Write-ShortcutSafe $lnk $appDesktopExe $appDir "AliasAgent Official ($targetVersion)"
        $updatedShortcuts.Add($lnk)
    }
}

$dupLnk = Join-Path $StartMenuDir $LegacyEnglishLnkName
if (Test-Path -LiteralPath $dupLnk -PathType Leaf) {
    $dupInfo = Read-ShortcutInfo $dupLnk
    if ($dupInfo -and $dupInfo.TargetPath.StartsWith($normInstallBase + '\', [StringComparison]::OrdinalIgnoreCase)) {
        Remove-Item -LiteralPath $dupLnk -Force
        $deletedShortcuts.Add($dupLnk)
    }
}

# --- 8. Update User PATH if requested ---
$pathUpdated = $false
if ($UpdateUserPath) {
    $regKey = [Microsoft.Win32.Registry]::CurrentUser.CreateSubKey($UserPathRegistrySubKey)
    try {
        $rawPath = [string]$regKey.GetValue('Path', '', [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames)
        $kind = [Microsoft.Win32.RegistryValueKind]::ExpandString
        if ($null -ne $regKey.GetValue('Path', $null, [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames)) {
            $kind = $regKey.GetValueKind('Path')
        }
        $entries = New-Object System.Collections.Generic.List[string]
        foreach ($seg in ($rawPath -split ';')) {
            if ([string]::IsNullOrWhiteSpace($seg)) { continue }
            $expanded = [Environment]::ExpandEnvironmentVariables($seg.Trim()).TrimEnd('\', '/')
            $isOwnApp = $expanded.Equals($appDir, [StringComparison]::OrdinalIgnoreCase)
            $isOwnLegacy = $false
            if ($expanded.StartsWith($normInstallBase + '\', [StringComparison]::OrdinalIgnoreCase)) {
                $leaf = Split-Path -Leaf $expanded
                if ($leaf -match $VersionDirRegex) { $isOwnLegacy = $true }
            }
            if (-not $isOwnApp -and -not $isOwnLegacy) {
                $entries.Add($seg)
            }
        }
        $entries.Add($appDir)
        $newRaw = ($entries.ToArray() -join ';')
        $regKey.SetValue('Path', $newRaw, $kind)
        $pathUpdated = $true
    } finally {
        $regKey.Close()
    }
    if ($UserPathRegistrySubKey -ieq 'Environment') {
        # Trigger native .NET WM_SETTINGCHANGE broadcast without altering Path's REG_EXPAND_SZ kind
        [Environment]::SetEnvironmentVariable('ALIASAGENT_ENV_SYNC', '1', 'User')
        [Environment]::SetEnvironmentVariable('ALIASAGENT_ENV_SYNC', $null, 'User')
    }
}

# --- 9. Prune old build outputs & backups if requested ---
$deletedBuildDirs = New-Object System.Collections.Generic.List[string]
$deletedPkgFiles = New-Object System.Collections.Generic.List[string]
if ($PruneBuildOutputs) {
    foreach ($d in $obsoleteBuildDirs) {
        if (Test-Path -LiteralPath $d.FullName -PathType Container) {
            Remove-Item -LiteralPath $d.FullName -Recurse -Force
            $deletedBuildDirs.Add($d.Name)
        }
    }
    foreach ($f in $obsoletePkgFiles) {
        if (Test-Path -LiteralPath $f.FullName -PathType Leaf) {
            Remove-Item -LiteralPath $f.FullName -Force
            $deletedPkgFiles.Add($f.Name)
        }
    }
}

$deletedBackups = New-Object System.Collections.Generic.List[string]
if ($PruneBackupsKeep -gt 0) {
    $backupsRoot = Join-Path $normDataRoot 'backups'
    if (Test-Path -LiteralPath $backupsRoot -PathType Container) {
        $preBackups = @(Get-ChildItem -LiteralPath $backupsRoot -Directory -Force | Where-Object {
            $_.Name -like 'pre-*'
        } | Sort-Object LastWriteTimeUtc, Name -Descending)
        if ($preBackups.Count -gt $PruneBackupsKeep) {
            for ($i = $PruneBackupsKeep; $i -lt $preBackups.Count; $i++) {
                Remove-Item -LiteralPath $preBackups[$i].FullName -Recurse -Force
                $deletedBackups.Add($preBackups[$i].Name)
            }
        }
    }
}

$startedPid = $null
if ($StartAfterInstall) {
    $p = Start-Process -FilePath $appDesktopExe -WorkingDirectory $appDir -PassThru
    $startedPid = $p.Id
}

$result = [ordered]@{
    ok = $true
    version = $targetVersion
    appDir = $appDir
    backupDir = $backupDir
    deletedLegacyInstallDirs = @($deletedLegacyDirs.ToArray())
    updatedShortcuts = @($updatedShortcuts.ToArray())
    deletedShortcuts = @($deletedShortcuts.ToArray())
    pathUpdated = $pathUpdated
    deletedBuildDirs = @($deletedBuildDirs.ToArray())
    deletedPkgFiles = @($deletedPkgFiles.ToArray())
    deletedBackups = @($deletedBackups.ToArray())
    startedPid = $startedPid
}
Write-Output ($result | ConvertTo-Json -Depth 4)
