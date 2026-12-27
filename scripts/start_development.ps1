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
function Resolve-PowerShellExe {
    $cmd = Get-Command pwsh.exe -ErrorAction SilentlyContinue
    if ($cmd) { return $cmd.Source }
    $winPs = Get-Command powershell.exe -ErrorAction SilentlyContinue
    if ($winPs) { return $winPs.Source }
    throw 'PowerShell (pwsh.exe or powershell.exe) is required on PATH.'
}
function Set-ProcessArguments([Diagnostics.ProcessStartInfo]$Info, [string[]]$Values) {
    if ($PSVersionTable.PSVersion.Major -ge 6) {
        foreach ($argValue in $Values) { $Info.ArgumentList.Add($argValue) }
    } else {
        $escaped = foreach ($v in $Values) {
            if ($v -match '[\s"]') { '"' + ($v -replace '(\\*)"', '$1$1\"' -replace '(\\+)$', '$1$1') + '"' } else { $v }
        }
        $Info.Arguments = ($escaped -join ' ')
    }
}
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
                $parsedConfig = Get-Content -LiteralPath $config -Raw | ConvertFrom-Json
                $configured = if ($parsedConfig.PSObject.Properties['core'] -and $parsedConfig.core) { $parsedConfig.core.port } else { $null }
                if (($configured -is [int] -or $configured -is [long]) -and $configured -ge 1 -and $configured -le 65535) { $Port = [int]$configured }
            }
        }
        $exe = Join-Path $bin 'aliasagent-core.exe'
        # Give only the new process the profile identity. Never mutate the caller's environment.
        $info = New-Object Diagnostics.ProcessStartInfo $exe
        $info.UseShellExecute = $false
        $info.WorkingDirectory = $repo
        $info.EnvironmentVariables['ALIASAGENT_PROFILE'] = 'dev'
        $info.EnvironmentVariables['ALIASAGENT_PROGRAM_ROOT'] = $repo
        $info.EnvironmentVariables['ALIASAGENT_DATA_ROOT'] = $root
        $info.EnvironmentVariables['ALIASAGENT_LAUNCH_ID'] = [guid]::NewGuid().ToString('N')
        Set-ProcessArguments $info @('--worker',$exe,'--worker-arg=--native-worker','--profile','dev',
            '--port',"$Port",'--config',$config,'--lock',(Join-Path $root 'core.lock'),
            '--web-root',(Join-Path $repo 'web/dist'))
        $process = [Diagnostics.Process]::Start($info)
        try {
            $process.WaitForExit()
            if ($process.ExitCode) { throw "Development core exited with code $($process.ExitCode)" }
        } finally { $process.Dispose() }
        return
    }
    $psExe = Resolve-PowerShellExe
    Invoke-DevBuild $psExe @('-NoProfile','-ExecutionPolicy','Bypass','-File',"$PSScriptRoot/build_desktop_shell.ps1")
    if (!$BuildOnly) {
        $flags = @('--profile','dev')
        if ($Port) { $flags += @('--port',"$Port") }
        . (Join-Path $PSScriptRoot 'desktop_alerts.ps1')
        $start = New-Object Diagnostics.ProcessStartInfo "$repo/shell/dist/AliasAgent.Desktop.exe"
        $start.WorkingDirectory = $repo
        Set-ProcessArguments $start $flags
        Invoke-MonitoredDesktop $start
    }
} finally { Pop-Location }
