[CmdletBinding()]
param(
    [Parameter(Mandatory)]
    [ValidatePattern('\A[0-9]+\.[0-9]+\.[0-9]+(?:-[0-9A-Za-z]+(?:[.-][0-9A-Za-z]+)*)?\z')]
    [string]$Version,
    [string]$OutputRoot,
    [string]$CMake,
    [string]$VisualStudioGenerator = '',
    [string]$VcpkgRoot = $env:VCPKG_ROOT,
    [string]$VcRuntimeDirectory,
    [string]$Catch2Source,
    [string]$Cargo,
    [string]$CargoTargetDirectory,
    [string]$ReuseAssetsFrom,
    [string]$SidecarDll,
    [switch]$Offline
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

function Invoke-BuildCommand([string]$Executable, [string[]]$Arguments) {
    & $Executable @Arguments
    if ($LASTEXITCODE -ne 0) {
        throw "$Executable failed with exit code $LASTEXITCODE."
    }
}

$repo = Split-Path -Parent $PSScriptRoot
if ($SidecarDll) {
    if (!$ReuseAssetsFrom) { throw '-SidecarDll requires -ReuseAssetsFrom.' }
    $sidecarItem = Get-Item -LiteralPath $SidecarDll
    if ($sidecarItem.PSIsContainer -or $sidecarItem.Name -ine 'sidecar.dll' -or
        ($sidecarItem.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
        throw 'Pass a regular local sidecar.dll build for -SidecarDll.'
    }
    $SidecarDll = $sidecarItem.FullName
    $sidecarHash = (Get-FileHash -LiteralPath $SidecarDll -Algorithm SHA256).Hash
}
if (!$OutputRoot) {
    $OutputRoot = Join-Path $repo 'build/windows-release'
}
if ($CargoTargetDirectory) {
    $CargoTargetDirectory = (New-Item -ItemType Directory -Path $CargoTargetDirectory -Force).FullName
}
$output = (New-Item -ItemType Directory -Force -Path $OutputRoot).FullName
$target = Join-Path $output "AliasAgent-$Version-win-x64"
if (Test-Path -LiteralPath $target) { throw "Version already exists at $target. Choose a new version." }

if (!$Cargo) { $Cargo = 'cargo.exe' }
$cargoExe = (Get-Command -Name $Cargo -CommandType Application).Source

if ($ReuseAssetsFrom) {
    $assetRoot = (Get-Item -LiteralPath $ReuseAssetsFrom).FullName
    $assetFile = Join-Path $assetRoot 'release-manifest.json'
    $assetHash = (Get-FileHash -LiteralPath $assetFile -Algorithm SHA256).Hash
    & (Join-Path $PSScriptRoot 'test_windows_release.ps1') -ProgramRoot $assetRoot -AssetSource
    $assetManifest = Get-Content -LiteralPath $assetFile -Raw | ConvertFrom-Json
    if ((Get-FileHash -LiteralPath $assetFile -Algorithm SHA256).Hash -ne $assetHash) {
        throw 'The asset manifest changed during verification.'
    }
} else {
    if (!$VcpkgRoot) { throw 'Set VCPKG_ROOT to a vcpkg installation with curl[schannel] and zlib for x64-windows.' }
    $toolchain = (Resolve-Path -LiteralPath (Join-Path $VcpkgRoot 'scripts/buildsystems/vcpkg.cmake')).Path
    if (!$VcRuntimeDirectory -or !$CMake -or !$VisualStudioGenerator) {
        $vswhere = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio/Installer/vswhere.exe'
        $vs = & $vswhere -latest -products '*' -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
        if (!$vs) { throw 'Visual C++ is required. Install MSVC or pass -VcRuntimeDirectory.' }
        if (!$VcRuntimeDirectory) {
            $redist = Join-Path $vs 'VC/Redist/MSVC'
            $VcRuntimeDirectory = Get-ChildItem -Path "$redist/*/x64/Microsoft.VC*.CRT" -Directory |
                Sort-Object { [version]$_.Parent.Parent.Name } -Descending |
                Select-Object -First 1 -ExpandProperty FullName
        }
        if (!$CMake) {
            $bundled = Join-Path $vs 'Common7/IDE/CommonExtensions/Microsoft/CMake/CMake/bin/cmake.exe'
            $CMake = if (Test-Path -LiteralPath $bundled) { $bundled } else { 'cmake' }
        }
        if (!$VisualStudioGenerator) {
            $vsVer = & $vswhere -latest -products '*' -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationVersion
            $major = if ($vsVer -and ($vsVer -match '^(\d+)\.')) { [int]$Matches[1] } else { 0 }
            $VisualStudioGenerator = switch ($major) {
                18 { 'Visual Studio 18 2026' }
                17 { 'Visual Studio 17 2022' }
                16 { 'Visual Studio 16 2019' }
                default { throw "Unsupported Visual Studio major version '$vsVer'. Pass -VisualStudioGenerator explicitly." }
            }
        }
    }
    if (!$VcRuntimeDirectory) { throw 'Pass -VcRuntimeDirectory with the x64 MSVC redistributable DLLs.' }
    if ($Catch2Source) { $Catch2Source = (Resolve-Path -LiteralPath $Catch2Source).Path }
}

# Stage and rename on the same filesystem. Previously published versions are immutable.
$work = Join-Path $output ('.stage-' + [guid]::NewGuid().ToString('N'))
$stage = Join-Path $work 'release'
Push-Location $repo
try {
    New-Item -ItemType Directory -Path $stage | Out-Null
    foreach ($folder in @('core', 'native', 'scripts', 'tools', 'web/dist')) {
        New-Item -ItemType Directory -Force -Path (Join-Path $stage $folder) | Out-Null
    }

    Invoke-BuildCommand dotnet @('publish', 'shell/AliasAgent.Desktop/AliasAgent.Desktop.csproj',
        '-c', 'Release', '-r', 'win-x64', '--self-contained', 'true', '-p:AliasAgentReleaseLayout=true',
        '-p:DebugType=None', '-o', $stage)

    $cargoTarget = if ($CargoTargetDirectory) { $CargoTargetDirectory } else { Join-Path $work 'cargo-target' }
    $rustTarget = 'x86_64-pc-windows-msvc'
    $cargoArgs = @('build', '--release', '--locked', '--target', $rustTarget,
        '--manifest-path', 'rust/core-host/Cargo.toml', '--target-dir', $cargoTarget)
    if ($Offline) { $cargoArgs += '--offline' }
    $cargoArgs += '--bin', 'aliasagent-core', '--bin', 'aliasagent'
    $previousVersion = $env:ALIASAGENT_RELEASE_VERSION
    try {
        $env:ALIASAGENT_RELEASE_VERSION = $Version
        Invoke-BuildCommand $cargoExe $cargoArgs
    } finally { $env:ALIASAGENT_RELEASE_VERSION = $previousVersion }
    $hostFile = Join-Path $cargoTarget "$rustTarget/release/aliasagent-core.exe"
    Copy-Item -LiteralPath $hostFile -Destination (Join-Path $stage 'core')
    Copy-Item -LiteralPath $hostFile -Destination (Join-Path $stage 'core/aliasagent-worker.exe')
    Copy-Item -LiteralPath (Join-Path $cargoTarget "$rustTarget/release/aliasagent.exe") -Destination $stage

    $cargoMetadataArgs = @('metadata', '--format-version', '1', '--locked', '--filter-platform', $rustTarget,
        '--manifest-path', 'rust/core-host/Cargo.toml')
    if ($Offline) { $cargoMetadataArgs += '--offline' }
    $cargoMetadataJson = & $cargoExe @cargoMetadataArgs
    if ($LASTEXITCODE -ne 0) { throw "Cargo license inventory failed with exit code $LASTEXITCODE." }
    $cargoMetadata = $cargoMetadataJson | ConvertFrom-Json
    foreach ($crate in $cargoMetadata.packages | Where-Object source) {
        $crateRoot = Split-Path -Parent $crate.manifest_path
        $notices = @(Get-ChildItem -LiteralPath $crateRoot -File |
            Where-Object {
                $_.Name -match '^(LICENSE|LICENCE|COPYING|COPYRIGHT|NOTICE)' -or
                ($_.Name -match '^UNLICENSE(?:\.(?:txt|md))?$' -and
                 ![string]::IsNullOrWhiteSpace([IO.File]::ReadAllText($_.FullName)))
            })
        # Some crates publish the SPDX identifier without a separate text.
        $supplement = !$notices -and $crate.license -ceq 'Unlicense'
        if ($supplement) {
            $text = Get-Item -LiteralPath "$PSScriptRoot/licenses/Unlicense.txt"
            if (![string]::IsNullOrWhiteSpace([IO.File]::ReadAllText($text.FullName))) { $notices = @($text) }
        }
        if (!$notices) { throw "No bundled license or notice for Rust dependency $($crate.name) $($crate.version)." }
        $noticeDirectory = Join-Path $stage "core/rust-licenses/$($crate.name)-$($crate.version)"
        New-Item -ItemType Directory -Path $noticeDirectory -Force | Out-Null
        $notices | Copy-Item -Destination $noticeDirectory
        if ($supplement) {
            "$($crate.name) $($crate.version) - Cargo.toml SPDX: $($crate.license) - $($crate.repository)" |
                Set-Content -LiteralPath "$noticeDirectory/NOTICE.txt" -Encoding utf8
        }
    }

    if ($ReuseAssetsFrom) {
        foreach ($entry in $assetManifest.files) {
            if ($entry.path -cnotmatch '^(native/|web/dist/)') { continue }
            $destination = Join-Path $stage $entry.path
            New-Item -ItemType Directory -Force -Path (Split-Path -Parent $destination) | Out-Null
            $source = Join-Path $assetRoot $entry.path
            $expectedHash = $entry.sha256
            if ($SidecarDll -and $entry.path -eq 'native/sidecar.dll') {
                $source = $SidecarDll
                $expectedHash = $sidecarHash
            }
            Copy-Item -LiteralPath $source -Destination $destination
            if ((Get-FileHash -LiteralPath $destination -Algorithm SHA256).Hash -ne $expectedHash) {
                throw "Asset changed during copy: $($entry.path)"
            }
        }
    } else {
        $nativeBuild = Join-Path $work 'sidecar-build'
        $configureArgs = @('-S', 'sidecar', '-B', $nativeBuild, '-G', $VisualStudioGenerator, '-A', 'x64',
            "-DCMAKE_TOOLCHAIN_FILE=$toolchain", '-DVCPKG_TARGET_TRIPLET=x64-windows', '-DVCPKG_APPLOCAL_DEPS=ON')
        if ($Catch2Source) { $configureArgs += "-DFETCHCONTENT_SOURCE_DIR_CATCH2=$Catch2Source" }
        Invoke-BuildCommand $CMake $configureArgs
        Invoke-BuildCommand $CMake @('--build', $nativeBuild, '--config', 'Release', '--target', 'sidecar', '--parallel')
        $nativeStage = Join-Path $stage 'native'
        Get-ChildItem -LiteralPath (Join-Path $nativeBuild 'Release') -File -Filter '*.dll' |
            Copy-Item -Destination $nativeStage
        foreach ($dll in @('msvcp140.dll', 'vcruntime140.dll', 'vcruntime140_1.dll')) {
            Copy-Item -LiteralPath (Join-Path $VcRuntimeDirectory $dll) -Destination $nativeStage
        }
        foreach ($dependency in @('curl', 'zlib')) {
            $copyright = Join-Path $VcpkgRoot "installed/x64-windows/share/$dependency/copyright"
            Copy-Item -LiteralPath $copyright -Destination (Join-Path $nativeStage "$dependency-LICENSE")
        }

        # Build from project inputs only. Local .env files and the previous dist are
        # deliberately outside Vite's input directory.
        $webBuild = Join-Path $work 'web-build'
        New-Item -ItemType Directory -Path (Join-Path $webBuild 'public') -Force | Out-Null
        foreach ($inputFile in @('package.json', 'package-lock.json', 'index.html', 'tsconfig.json', 'vite.config.ts', 'src', 'test')) {
            Copy-Item -LiteralPath "web/$inputFile" -Destination $webBuild -Recurse
        }
        Copy-Item -LiteralPath 'web/public/favicon.svg' -Destination (Join-Path $webBuild 'public')
        Push-Location $webBuild
        try {
            $npmArguments = @('ci', '--no-audit', '--no-fund')
            if ($Offline) { $npmArguments += '--offline' }
            Invoke-BuildCommand npm.cmd $npmArguments
            Invoke-BuildCommand npm.cmd @('run', 'build', '--', '--outDir', (Join-Path $stage 'web/dist'), '--emptyOutDir')
        } finally { Pop-Location }
    }
    $crt = Join-Path $stage 'native/vcruntime140.dll'
    Copy-Item -LiteralPath $crt -Destination (Join-Path $stage 'core')
    Copy-Item -LiteralPath $crt -Destination $stage

    foreach ($worker in @('browser_worker.py', 'fetch_worker.py', 'requirements.txt')) {
        Copy-Item -LiteralPath "scripts/$worker" -Destination (Join-Path $stage 'scripts')
    }
    Copy-Item -LiteralPath 'tools/rg.exe' -Destination (Join-Path $stage 'tools')

    & "$PSScriptRoot/prepare_video_decoder.ps1" -Destination (Join-Path $stage 'tools') -Offline:$Offline
    $manifest = [ordered]@{
        version = $Version
        architecture = 'win-x64'
        shell = 'AliasAgent.Desktop.exe'
        cli = 'aliasagent.exe'
        transport = 'rust'
        nativeRust = $true
        worker = 'core/aliasagent-worker.exe'
        host = 'core/aliasagent-core.exe'
        webRoot = 'web/dist'
        files = @(Get-ChildItem -LiteralPath $stage -Recurse -File | Sort-Object FullName | ForEach-Object {
            [ordered]@{
                path = $_.FullName.Substring($stage.Length + 1).Replace('\', '/')
                sha256 = (Get-FileHash -LiteralPath $_.FullName -Algorithm SHA256).Hash
            }
        })
    }
    if ($ReuseAssetsFrom) { $manifest['reusedManifestSha256'] = $assetHash }
    if ($SidecarDll) { $manifest['sidecarOverrideSha256'] = $sidecarHash }
    $manifest | ConvertTo-Json -Depth 5 | Set-Content -LiteralPath (Join-Path $stage 'release-manifest.json') -Encoding Ascii
    & (Join-Path $PSScriptRoot 'test_windows_release.ps1') -ProgramRoot $stage
    [System.IO.Directory]::Move($stage, $target)
    Write-Output "Published $target"
} finally {
    Pop-Location
    if ((Test-Path -LiteralPath $work) -and (Split-Path -Parent ([IO.Path]::GetFullPath($work))) -eq $output) {
        Remove-Item -LiteralPath $work -Recurse -Force
    }
}
