[CmdletBinding()]
param(
    [Parameter(Mandatory)]
    [ValidatePattern('\A[0-9]+\.[0-9]+\.[0-9]+(?:-[0-9A-Za-z]+(?:[.-][0-9A-Za-z]+)*)?\z')]
    [string]$Version,
    [string]$OutputRoot,
    [string]$CMake,
    [string]$VisualStudioGenerator = 'Visual Studio 18 2026',
    [string]$VcpkgRoot = $env:VCPKG_ROOT,
    [string]$VcRuntimeDirectory,
    [string]$Catch2Source,
    [string]$DartSdk,
    [string]$Cargo,
    [string]$CargoTargetDirectory,
    [switch]$NativeRust,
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
if ($ReuseAssetsFrom -and !$NativeRust) { throw '-ReuseAssetsFrom requires -NativeRust.' }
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
    $outputFolder = if ($NativeRust) { 'build/windows-native-candidates' } else { 'build/windows-release' }
    $OutputRoot = Join-Path $repo $outputFolder
}
if ($CargoTargetDirectory) {
    $CargoTargetDirectory = (New-Item -ItemType Directory -Path $CargoTargetDirectory -Force).FullName
}
$output = (New-Item -ItemType Directory -Force -Path $OutputRoot).FullName
$target = Join-Path $output "AliasAgent-$Version-win-x64"
if (Test-Path -LiteralPath $target) { throw "Version already exists at $target. Choose a new version." }

if (!$Cargo) { $Cargo = 'cargo.exe' }
$cargoExe = (Get-Command -Name $Cargo -CommandType Application).Source

if (!$NativeRust) {
    if (!$DartSdk) {
        $flutterBin = Split-Path -Parent (Get-Command flutter.bat).Source
        $DartSdk = Join-Path $flutterBin 'cache/dart-sdk'
    }
    $DartSdk = (Resolve-Path -LiteralPath $DartSdk).Path
    $dartVm = Join-Path $DartSdk 'bin/dartvm.exe'
    $runtimeDescription = & $dartVm --version 2>&1
    if ($LASTEXITCODE -ne 0 -or ($runtimeDescription -join ' ') -notmatch 'windows_x64') {
        throw "An x64 Windows Dart SDK is required. Found: $runtimeDescription"
    }
}

if ($ReuseAssetsFrom) {
    $assetRoot = (Get-Item -LiteralPath $ReuseAssetsFrom).FullName
    $assetFile = Join-Path $assetRoot 'release-manifest.json'
    $assetHash = (Get-FileHash -LiteralPath $assetFile -Algorithm SHA256).Hash
    & (Join-Path $PSScriptRoot 'test_windows_release.ps1') -ProgramRoot $assetRoot -RequireRust
    $assetManifest = Get-Content -LiteralPath $assetFile -Raw | ConvertFrom-Json
    if ((Get-FileHash -LiteralPath $assetFile -Algorithm SHA256).Hash -ne $assetHash) {
        throw 'The asset manifest changed during verification.'
    }
} else {
    if (!$VcpkgRoot) { throw 'Set VCPKG_ROOT to a vcpkg installation with curl[schannel] and zlib for x64-windows.' }
    $toolchain = (Resolve-Path -LiteralPath (Join-Path $VcpkgRoot 'scripts/buildsystems/vcpkg.cmake')).Path
    if (!$VcRuntimeDirectory -or !$CMake) {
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
    $coreFolder = if ($NativeRust) { 'core' } else { 'core/snapshots' }
    foreach ($folder in @($coreFolder, 'native', 'scripts', 'tools', 'web/dist')) {
        New-Item -ItemType Directory -Force -Path (Join-Path $stage $folder) | Out-Null
    }

    Invoke-BuildCommand dotnet @('publish', 'shell/AliasAgent.Desktop/AliasAgent.Desktop.csproj',
        '-c', 'Release', '-r', 'win-x64', '--self-contained', 'true', '-p:AliasAgentReleaseLayout=true',
        '-p:DebugType=None', '-o', $stage)

    if (!$NativeRust) {
        $pubArguments = @('pub', 'get', '--enforce-lockfile')
        if ($Offline) { $pubArguments += '--offline' }
        Invoke-BuildCommand flutter.bat $pubArguments
        # The CLI uses no native assets. Compile outside the Flutter package so the
        # CLI compiler does not attempt to run the desktop SQLite build hook.
        Push-Location ([IO.Path]::GetTempPath())
        try {
            Invoke-BuildCommand (Join-Path $DartSdk 'bin/dart.exe') @(
                'compile', 'exe', '--target-arch=x64', '-DALIASAGENT_PACKAGED_CLI=true',
                "-DALIASAGENT_RELEASE_VERSION=$Version", "--packages=$repo/.dart_tool/package_config.json",
                '-o', (Join-Path $stage 'aliasagent.exe'), (Join-Path $repo 'bin/alias_agent.dart'))
        } finally { Pop-Location }
        $kernel = Join-Path $stage 'core/alias_agent_core.dill'
        & (Join-Path $PSScriptRoot 'build_windows_core_kernel.ps1') -DartSdk $DartSdk -OutputFile $kernel
        Copy-Item -LiteralPath $dartVm -Destination (Join-Path $stage 'core')
        Copy-Item -LiteralPath (Join-Path $DartSdk 'bin/snapshots/dartdev_aot.dart.snapshot') -Destination (Join-Path $stage 'core/snapshots')
        Copy-Item -LiteralPath (Join-Path $DartSdk 'LICENSE') -Destination (Join-Path $stage 'core/LICENSE')
        $dartVersion = (Get-Content -LiteralPath (Join-Path $DartSdk 'version') -Raw).Trim()
    }

    $cargoTarget = if ($CargoTargetDirectory) { $CargoTargetDirectory } else { Join-Path $work 'cargo-target' }
    $rustTarget = 'x86_64-pc-windows-msvc'
    $cargoArgs = @('build', '--release', '--locked', '--target', $rustTarget,
        '--manifest-path', 'rust/core-host/Cargo.toml', '--target-dir', $cargoTarget)
    if ($Offline) { $cargoArgs += '--offline' }
    $cargoArgs += '--bin', 'aliasagent-core'
    if ($NativeRust) { $cargoArgs += '--bin', 'aliasagent' }
    $previousVersion = $env:ALIASAGENT_RELEASE_VERSION
    try {
        if ($NativeRust) { $env:ALIASAGENT_RELEASE_VERSION = $Version }
        Invoke-BuildCommand $cargoExe $cargoArgs
    } finally { $env:ALIASAGENT_RELEASE_VERSION = $previousVersion }
    $hostFile = Join-Path $cargoTarget "$rustTarget/release/aliasagent-core.exe"
    Copy-Item -LiteralPath $hostFile -Destination (Join-Path $stage 'core')
    if ($NativeRust) {
        Copy-Item -LiteralPath $hostFile -Destination (Join-Path $stage 'core/aliasagent-worker.exe')
        Copy-Item -LiteralPath (Join-Path $cargoTarget "$rustTarget/release/aliasagent.exe") -Destination $stage
    }

    $cargoMetadataArgs = @('metadata', '--format-version', '1', '--locked', '--filter-platform', $rustTarget,
        '--manifest-path', 'rust/core-host/Cargo.toml')
    if ($Offline) { $cargoMetadataArgs += '--offline' }
    $cargoMetadataJson = & $cargoExe @cargoMetadataArgs
    if ($LASTEXITCODE -ne 0) { throw "Cargo license inventory failed with exit code $LASTEXITCODE." }
    $cargoMetadata = $cargoMetadataJson | ConvertFrom-Json
    foreach ($crate in $cargoMetadata.packages | Where-Object source) {
        $crateRoot = Split-Path -Parent $crate.manifest_path
        $notices = @(Get-ChildItem -LiteralPath $crateRoot -File |
            Where-Object Name -match '^(LICENSE|LICENCE|COPYING|COPYRIGHT|NOTICE)')
        if (!$notices) { throw "No bundled license or notice for Rust dependency $($crate.name) $($crate.version)." }
        $noticeDirectory = Join-Path $stage "core/rust-licenses/$($crate.name)-$($crate.version)"
        New-Item -ItemType Directory -Path $noticeDirectory -Force | Out-Null
        $notices | Copy-Item -Destination $noticeDirectory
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
    if ($NativeRust) { Copy-Item -LiteralPath $crt -Destination $stage }

    foreach ($worker in @('browser_worker.py', 'fetch_worker.py', 'requirements.txt')) {
        Copy-Item -LiteralPath "scripts/$worker" -Destination (Join-Path $stage 'scripts')
    }
    Copy-Item -LiteralPath 'tools/rg.exe' -Destination (Join-Path $stage 'tools')

    $manifest = [ordered]@{
        version = $Version
        architecture = 'win-x64'
        shell = 'AliasAgent.Desktop.exe'
        cli = 'aliasagent.exe'
        transport = 'rust'
        host = 'core/aliasagent-core.exe'
        webRoot = 'web/dist'
        files = @(Get-ChildItem -LiteralPath $stage -Recurse -File | Sort-Object FullName | ForEach-Object {
            [ordered]@{
                path = $_.FullName.Substring($stage.Length + 1).Replace('\', '/')
                sha256 = (Get-FileHash -LiteralPath $_.FullName -Algorithm SHA256).Hash
            }
        })
    }
    if ($NativeRust) {
        $manifest['nativeRust'] = $true
        $manifest['worker'] = 'core/aliasagent-worker.exe'
        if ($ReuseAssetsFrom) { $manifest['reusedManifestSha256'] = $assetHash }
        if ($SidecarDll) { $manifest['sidecarOverrideSha256'] = $sidecarHash }
    } else {
        $manifest['runtime'] = 'core/dartvm.exe'
        $manifest['core'] = 'core/alias_agent_core.dill'
        $manifest['dartVersion'] = $dartVersion
    }
    $manifest | ConvertTo-Json -Depth 5 | Set-Content -LiteralPath (Join-Path $stage 'release-manifest.json') -Encoding Ascii
    & (Join-Path $PSScriptRoot 'test_windows_release.ps1') -ProgramRoot $stage -RequireRust -NativeRust:$NativeRust
    [System.IO.Directory]::Move($stage, $target)
    if ($NativeRust) { Write-Output "Built isolated native candidate $target" }
    else { Write-Output "Published $target" }
} finally {
    Pop-Location
    if ((Test-Path -LiteralPath $work) -and (Split-Path -Parent ([IO.Path]::GetFullPath($work))) -eq $output) {
        Remove-Item -LiteralPath $work -Recurse -Force
    }
}
