#requires -Version 7.3
[CmdletBinding(DefaultParameterSetName='Desktop')]
param(
    [Parameter(ParameterSetName='Build')][switch]$BuildOnly,
    [Parameter(ParameterSetName='Headless')][switch]$Headless,
    [Parameter(ParameterSetName='Desktop')][Parameter(ParameterSetName='Headless')]
    [ValidateRange(1,65535)][int]$Port,
    [string]$Catch2Source,
    [switch]$Offline
)
$ErrorActionPreference = 'Stop'
$repo = Split-Path $PSScriptRoot -Parent
$bin = Join-Path $repo 'rust/core-host/target/debug'
function Invoke-DevBuild([string]$File, [string[]]$Arguments) {
    & $File @Arguments
    if ($LASTEXITCODE) { throw "$File failed, exit $LASTEXITCODE" }
}
Push-Location $repo
try {
    $cargo = 'cargo.exe'
    if (!(Get-Command $cargo -ErrorAction SilentlyContinue)) {
        throw 'Install Rust (x64 MSVC toolchain) and add cargo.exe to PATH.'
    }
    if (!(Test-Path -LiteralPath 'tools/rg.exe' -PathType Leaf)) {
        throw 'Missing tools/rg.exe. See Docs/ripgrepDoc.md.'
    }
    $flags = @('build','--locked','--bins','--manifest-path','rust/core-host/Cargo.toml',
               '--target-dir', (Join-Path $repo 'rust/core-host/target'))
    if ($Offline) { $flags += '--offline' }
    & "$PSScriptRoot/prepare_video_decoder.ps1" -Destination "$repo/tools" -Offline:$Offline
    Invoke-DevBuild $cargo $flags
    $sidecar = @{BuildType='Release'}
    if ($Catch2Source) { $sidecar.Catch2Source = $Catch2Source }
    & "$PSScriptRoot/rebuild_sidecar.ps1" @sidecar
    Push-Location web
    try {
        if (!(Test-Path 'node_modules/.bin/vite.cmd')) {
            $install = @('ci','--no-audit','--no-fund')
            if ($Offline) { $install += '--offline' }
            Invoke-DevBuild npm.cmd $install
        }
        Invoke-DevBuild npm.cmd @('run','build')
    } finally { Pop-Location }
    if ($Headless) {
        $root = Join-Path $env:USERPROFILE '.aliasagent-dev'
        $config = Join-Path $root 'config.json'
        if (!$Port) {
            $Port = 16706
            if (Test-Path -LiteralPath $config) {
                $configured = (Get-Content -LiteralPath $config -Raw | ConvertFrom-Json -AsHashtable).core.port
                if ($configured -is [long] -and $configured -ge 1 -and $configured -le 65535) { $Port = $configured }
            }
        }
        $exe = Join-Path $bin 'aliasagent-core.exe'
        # Give only the new process the profile identity. Never mutate the caller's environment.
        $info = [Diagnostics.ProcessStartInfo]::new($exe)
        $info.UseShellExecute = $false
        $info.WorkingDirectory = $repo
        $info.Environment['ALIASAGENT_PROFILE'] = 'dev'
        $info.Environment['ALIASAGENT_PROGRAM_ROOT'] = $repo
        $info.Environment['ALIASAGENT_DATA_ROOT'] = $root
        $info.Environment['ALIASAGENT_LAUNCH_ID'] = [guid]::NewGuid().ToString('N')
        foreach ($argValue in @('--worker',$exe,'--worker-arg=--native-worker','--profile','dev',
            '--port',"$Port",'--config',$config,'--lock',(Join-Path $root 'core.lock'),
            '--web-root',(Join-Path $repo 'web/dist'))) { $info.ArgumentList.Add($argValue) }
        $process = [Diagnostics.Process]::Start($info)
        try {
            $process.WaitForExit()
            if ($process.ExitCode) { throw "Development core exited with code $($process.ExitCode)" }
        } finally { $process.Dispose() }
        return
    }
    Invoke-DevBuild pwsh.exe @('-NoProfile','-File',"$PSScriptRoot/build_desktop_shell.ps1")
    if (!$BuildOnly) {
        $flags = @('--profile','dev')
        if ($Port) { $flags += @('--port',"$Port") }
        . (Join-Path $PSScriptRoot 'desktop_alerts.ps1')
        $start = [Diagnostics.ProcessStartInfo]::new("$repo/shell/dist/AliasAgent.Desktop.exe")
        $start.WorkingDirectory = $repo
        foreach ($flag in $flags) { $start.ArgumentList.Add($flag) }
        Invoke-MonitoredDesktop $start
    }
} finally { Pop-Location }
