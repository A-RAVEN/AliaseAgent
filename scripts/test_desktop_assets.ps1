#requires -Version 7.3
# Exercise the broken isolated build layout without starting an application.
[CmdletBinding()]
param([Parameter(Mandatory)][string]$CoreBuild, [Parameter(Mandatory)][string]$WebBuild)
$ErrorActionPreference = 'Stop'
$repo = Split-Path -Parent $PSScriptRoot
$root = Join-Path $repo ('build/desktop-layout-' + [guid]::NewGuid().ToString('N'))
[void][IO.Directory]::CreateDirectory("$root/rust/core-host/target/debug")
[void][IO.Directory]::CreateDirectory("$root/web")
Copy-Item -LiteralPath "$repo/rust/core-host/Cargo.toml" -Destination "$root/rust/core-host"
Copy-Item -LiteralPath "$repo/web/package.json" -Destination "$root/web"
Copy-Item -LiteralPath "$CoreBuild/aliasagent-core.exe" -Destination "$root/rust/core-host/target/debug"
$web = (Get-Item -LiteralPath $WebBuild).FullName
$webHash = (Get-FileHash -LiteralPath "$web/index.html").Hash
[void](New-Item -ItemType Junction -Path "$root/web/dist" -Target $web)
if (Test-Path -LiteralPath "$root/build/dev-native/current.txt") { throw 'Expected missing native selection' }
& "$PSScriptRoot/build_desktop_shell.ps1" -ProgramRoot $root -WebBuild $web
if ($LASTEXITCODE) { throw 'Desktop build failed' }
$version = [IO.File]::ReadAllText("$root/build/dev-native/current.txt").Trim()
$source = "$repo/build/dev-native/$version"
foreach ($worker in 'browser_worker.py','fetch_worker.py','requirements.txt') {
    if ((Get-FileHash -LiteralPath "$root/scripts/$worker").Hash -ne
        (Get-FileHash -LiteralPath "$repo/scripts/$worker").Hash) { throw "Wrong worker: $worker" }
}
foreach ($name in 'libcurl.dll','zlib1.dll','sidecar.dll') {
    if ((Get-FileHash -LiteralPath "$source/$name").Hash -ne
        (Get-FileHash -LiteralPath "$root/build/dev-native/$version/$name").Hash) { throw "Wrong component: $name" }
}
if ((Get-Item -LiteralPath "$root/web/dist").LinkType -or
    (Get-FileHash -LiteralPath "$root/web/dist/index.html").Hash -ne $webHash -or
    (Get-FileHash -LiteralPath "$web/index.html").Hash -ne $webHash) { throw 'Expected an independent physical Web build' }
Write-Output "Verified isolated desktop: $root"
