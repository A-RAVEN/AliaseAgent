[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$CandidateRoot
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$repo = Split-Path -Parent $PSScriptRoot
$installer = Join-Path $PSScriptRoot 'install_windows_release.ps1'
$cnLnkName = "AliasAgent " + [char]0x6B63 + [char]0x5F0F + [char]0x7248 + ".lnk"

function Assert-True([bool]$Cond, [string]$Msg) {
    if (-not $Cond) { throw "ASSERT FAILED: $Msg" }
}

$sandbox = Join-Path ([IO.Path]::GetTempPath()) ("aa-install-test-" + [guid]::NewGuid().ToString('N'))
$testRegSubKey = "Software\AliasAgentInstallTest-" + [guid]::NewGuid().ToString('N')
New-Item -ItemType Directory -Path $sandbox -Force | Out-Null

try {
    $installBase = Join-Path $sandbox 'Programs\AliasAgent'
    $dataRoot = Join-Path $sandbox 'Data'
    $startMenu = Join-Path $sandbox 'StartMenu'
    $taskBar = Join-Path $sandbox 'TaskBar'
    $desktop = Join-Path $sandbox 'Desktop'
    foreach ($d in @($installBase, $dataRoot, $startMenu, $taskBar, $desktop)) {
        New-Item -ItemType Directory -Path $d -Force | Out-Null
    }

    # Seed legacy dirs, fake sqlite DB, non-pre backup, and shortcuts
    $old170 = Join-Path $installBase 'AliasAgent-1.7.0-win-x64'
    New-Item -ItemType Directory -Path $old170 -Force | Out-Null
    [IO.File]::WriteAllText((Join-Path $old170 'dummy.txt'), 'old')
    $unknownDir = Join-Path $installBase 'PersonalKeep'
    New-Item -ItemType Directory -Path $unknownDir -Force | Out-Null

    $dbPath = Join-Path $dataRoot 'aliasagent.db'
    python -c "import sqlite3, sys; c=sqlite3.connect(sys.argv[1]); c.execute('CREATE TABLE t(x INT)'); c.execute('INSERT INTO t VALUES(42)'); c.commit(); c.close()" $dbPath
    Assert-True ($LASTEXITCODE -eq 0) "Failed to seed test sqlite DB"
    [IO.File]::WriteAllText((Join-Path $dataRoot 'config.json'), '{"port":16705}')

    $backupsRoot = Join-Path $dataRoot 'backups'
    foreach ($b in @('pre-1.6.0-20260101', 'pre-1.7.0-20260201', 'pre-1.8.0-20260301', 'v15-keep')) {
        New-Item -ItemType Directory -Path (Join-Path $backupsRoot $b) -Force | Out-Null
    }

    # Seed a duplicate English shortcut pointing to old170 and an unrelated shortcut
    $ws = New-Object -ComObject WScript.Shell
    $dupLnk = Join-Path $startMenu 'AliasAgent.Desktop.lnk'
    $sc = $ws.CreateShortcut($dupLnk)
    $sc.TargetPath = Join-Path $old170 'AliasAgent.Desktop.exe'
    $sc.Save()

    $devLnk = Join-Path $startMenu 'AliasAgent Dev.lnk'
    $scDev = $ws.CreateShortcut($devLnk)
    $scDev.TargetPath = Join-Path $repo 'shell\dist\AliasAgent.Desktop.exe'
    $scDev.Save()
    $devLnkShaBefore = (Get-FileHash -LiteralPath $devLnk -Algorithm SHA256).Hash

    # Seed test registry PATH with an old AliasAgent entry + unrelated entries
    $rk = [Microsoft.Win32.Registry]::CurrentUser.CreateSubKey($testRegSubKey)
    try {
        $rk.SetValue('Path', "%USERPROFILE%\bin;$old170;C:\CustomTools", [Microsoft.Win32.RegistryValueKind]::ExpandString)
    } finally { $rk.Close() }

    # 1. WhatIf preview makes zero changes
    $whatIfOut = @(powershell -NoProfile -ExecutionPolicy Bypass -File $installer `
        -SourceRoot $CandidateRoot -InstallBase $installBase -DataRoot $dataRoot `
        -StartMenuDir $startMenu -TaskBarDir $taskBar -DesktopDir $desktop `
        -UserPathRegistrySubKey $testRegSubKey -UpdateUserPath -PruneBackupsKeep 2 -WhatIf)
    Assert-True ($LASTEXITCODE -eq 0) "WhatIf failed"
    $w = ($whatIfOut -join "`n") | ConvertFrom-Json
    Assert-True ($w.whatIf -eq $true) "Expected whatIf=true"
    Assert-True (-not (Test-Path -LiteralPath (Join-Path $installBase 'app'))) "WhatIf must not create app"

    # 2. Real isolated install
    $out = @(powershell -NoProfile -ExecutionPolicy Bypass -File $installer `
        -SourceRoot $CandidateRoot -InstallBase $installBase -DataRoot $dataRoot `
        -StartMenuDir $startMenu -TaskBarDir $taskBar -DesktopDir $desktop `
        -UserPathRegistrySubKey $testRegSubKey -UpdateUserPath -PruneBackupsKeep 2)
    Assert-True ($LASTEXITCODE -eq 0) "Sandbox install failed: $($out -join "`n")"
    $res = ($out -join "`n") | ConvertFrom-Json
    Assert-True ($res.ok -eq $true) "Expected ok=true"
    Assert-True (Test-Path -LiteralPath (Join-Path $installBase 'app\AliasAgent.Desktop.exe')) "app exe missing"
    Assert-True (-not (Test-Path -LiteralPath $old170)) "Old 1.7.0 dir should be removed"
    Assert-True (Test-Path -LiteralPath $unknownDir) "Non-AliasAgent dir must be preserved"
    Assert-True (-not (Test-Path -LiteralPath $dupLnk)) "Duplicate English shortcut should be deleted"
    Assert-True (Test-Path -LiteralPath (Join-Path $startMenu $cnLnkName)) "Chinese official shortcut must exist"
    Assert-True ((Get-FileHash -LiteralPath $devLnk -Algorithm SHA256).Hash -eq $devLnkShaBefore) "Dev shortcut must remain untouched"

    # Verify backup created & v15-keep preserved & pre-* pruned to 2
    Assert-True (Test-Path -LiteralPath (Join-Path $res.backupDir 'aliasagent.db')) "DB backup missing"
    Assert-True (Test-Path -LiteralPath (Join-Path $backupsRoot 'v15-keep')) "v15-keep must be preserved"
    $preRem = @(Get-ChildItem -LiteralPath $backupsRoot -Directory | Where-Object { $_.Name -like 'pre-*' })
    Assert-True ($preRem.Count -eq 2) "Expected 2 pre-* backups, got $($preRem.Count)"

    # Verify PATH updated surgically and kept ExpandString
    $rk2 = [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey($testRegSubKey, $false)
    try {
        $kind2 = $rk2.GetValueKind('Path')
        $val2 = [string]$rk2.GetValue('Path', '', [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames)
    } finally { $rk2.Close() }
    Assert-True ($kind2 -eq [Microsoft.Win32.RegistryValueKind]::ExpandString) "Expected ExpandString preserved"
    Assert-True ($val2 -eq "%USERPROFILE%\bin;C:\CustomTools;$(Join-Path $installBase 'app')") "Unexpected PATH value: $val2"

    # 3. In-place upgrade onto existing app\ + isolated -PruneBuildOutputs verification
    $fakeRepo = Join-Path $sandbox 'FakeRepo'
    $fakeWinRel = Join-Path $fakeRepo 'build\windows-release'
    $fakePkgRoot = Join-Path $fakeRepo 'build\release-packages'
    New-Item -ItemType Directory -Path $fakeWinRel -Force | Out-Null
    New-Item -ItemType Directory -Path $fakePkgRoot -Force | Out-Null
    $ver = [string]$res.version
    $curBase = "AliasAgent-$ver-win-x64"
    New-Item -ItemType Directory -Path (Join-Path $fakeWinRel $curBase) -Force | Out-Null
    New-Item -ItemType Directory -Path (Join-Path $fakeWinRel 'AliasAgent-1.5.0-win-x64') -Force | Out-Null
    foreach ($f in @(
        "$curBase.zip", "$curBase.zip.sha256",
        'AliasAgent-1.6.0-win-x64.zip', 'AliasAgent-1.6.0-win-x64.zip.sha256',
        'AliasAgent-1.5.0-win-x64.zip', 'AliasAgent-1.5.0-win-x64.zip.sha256'
    )) {
        [IO.File]::WriteAllText((Join-Path $fakePkgRoot $f), 'stub')
    }
    $upgradeOut = @(powershell -NoProfile -ExecutionPolicy Bypass -File $installer `
        -SourceRoot $CandidateRoot -InstallBase $installBase -DataRoot $dataRoot -RepoRoot $fakeRepo `
        -StartMenuDir $startMenu -TaskBarDir $taskBar -DesktopDir $desktop `
        -UserPathRegistrySubKey $testRegSubKey -UpdateUserPath -PruneBuildOutputs -PruneBackupsKeep 2)
    Assert-True ($LASTEXITCODE -eq 0) "In-place upgrade failed: $($upgradeOut -join "`n")"
    $upRes = ($upgradeOut -join "`n") | ConvertFrom-Json
    Assert-True ($upRes.ok -eq $true) "Expected upgrade ok=true"
    Assert-True (-not (Test-Path -LiteralPath (Join-Path $installBase 'app.old'))) "app.old must be removed after upgrade"
    Assert-True (Test-Path -LiteralPath (Join-Path $startMenu $cnLnkName)) "Chinese official shortcut must persist after upgrade"
    Assert-True (-not (Test-Path -LiteralPath (Join-Path $fakeWinRel 'AliasAgent-1.5.0-win-x64'))) "Old build dir should be pruned"
    Assert-True (Test-Path -LiteralPath (Join-Path $fakeWinRel $curBase)) "Current build dir must remain"
    Assert-True (Test-Path -LiteralPath (Join-Path $fakePkgRoot 'AliasAgent-1.6.0-win-x64.zip')) "Previous ZIP must remain"
    Assert-True (-not (Test-Path -LiteralPath (Join-Path $fakePkgRoot 'AliasAgent-1.5.0-win-x64.zip'))) "Older ZIP should be pruned"

    # 4. Corrupted candidate fails cleanly & preserves existing app
    $badCandidate = Join-Path $sandbox 'BadCandidate'
    Copy-Item -LiteralPath $CandidateRoot -Destination $badCandidate -Recurse -Force
    [IO.File]::WriteAllText((Join-Path $badCandidate 'release-manifest.json'), '{"version":"9.9.9","files":[]}')
    $prevEap = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    try {
        $null = @(powershell -NoProfile -ExecutionPolicy Bypass -File $installer `
            -SourceRoot $badCandidate -InstallBase $installBase -DataRoot $dataRoot `
            -StartMenuDir $startMenu -TaskBarDir $taskBar -DesktopDir $desktop `
            -UserPathRegistrySubKey $testRegSubKey 2>&1)
        $badExit = $LASTEXITCODE
    } finally {
        $ErrorActionPreference = $prevEap
    }
    Assert-True ($badExit -ne 0) "Corrupted candidate must fail"
    Assert-True (Test-Path -LiteralPath (Join-Path $installBase 'app\AliasAgent.Desktop.exe')) "Existing app must remain intact after failed install"

    Write-Host "ALL SANDBOX INSTALL TESTS PASSED"
} finally {
    try { [Microsoft.Win32.Registry]::CurrentUser.DeleteSubKeyTree($testRegSubKey, $false) } catch {}
    if (Test-Path -LiteralPath $sandbox) { Remove-Item -LiteralPath $sandbox -Recurse -Force }
}
