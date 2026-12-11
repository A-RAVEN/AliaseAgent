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
if (!$OutputRoot) { $OutputRoot = Join-Path $repo 'build/windows-release' }
$output = (New-Item -ItemType Directory -Force -Path $OutputRoot).FullName
$target = Join-Path $output "AliasAgent-$Version-win-x64"
if (Test-Path -LiteralPath $target) { throw "Version already exists at $target. Choose a new version." }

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

# Stage and rename on the same filesystem. Previously published versions are immutable.
$work = Join-Path $output ('.stage-' + [guid]::NewGuid().ToString('N'))
$stage = Join-Path $work 'release'
Push-Location $repo
try {
    New-Item -ItemType Directory -Path $stage | Out-Null
    foreach ($folder in @('core/snapshots', 'native', 'scripts', 'tools', 'web/dist')) {
        New-Item -ItemType Directory -Force -Path (Join-Path $stage $folder) | Out-Null
    }

    Invoke-BuildCommand dotnet @('publish', 'shell/AliasAgent.Desktop/AliasAgent.Desktop.csproj',
        '-c', 'Release', '-r', 'win-x64', '--self-contained', 'true', '-p:AliasAgentReleaseLayout=true',
        '-p:DebugType=None', '-o', $stage)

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
    # Match pubspec.yaml's Windows system SQLite hook in the standalone kernel.
    $nativeAssets = Join-Path $work 'native-assets.json'
    '{"format-version":[1,0,0],"native-assets":{"windows_x64":{"package:sqlite3/src/ffi/libsqlite3.g.dart":["system","winsqlite3.dll"]}}}' |
        Set-Content -LiteralPath $nativeAssets -Encoding Ascii
    $sdkInternal = Join-Path $DartSdk 'lib/_internal'
    $platform = ([uri](Join-Path $sdkInternal 'vm_platform_strong.dill')).AbsoluteUri
    $kernel = Join-Path $stage 'core/alias_agent_core.dill'
    $compilerArguments = @(
        (Join-Path $DartSdk 'bin/snapshots/frontend_server_aot.dart.snapshot'),
        '--sdk-root', $sdkInternal, '--platform', $platform, '--target=vm',
        '--packages', (Join-Path $repo '.dart_tool/package_config.json'),
        '--native-assets', $nativeAssets, '--output-dill', $kernel,
        (Join-Path $repo 'bin/alias_agent_core.dart'))
    $compilerOutput = & (Join-Path $DartSdk 'bin/dartaotruntime.exe') @compilerArguments
    if ($LASTEXITCODE -ne 0 -or !(Test-Path -LiteralPath $kernel -PathType Leaf)) {
        throw ("Standalone kernel compilation failed:`n" + ($compilerOutput | Select-Object -Last 30 | Out-String))
    }
    Copy-Item -LiteralPath $dartVm -Destination (Join-Path $stage 'core')
    Copy-Item -LiteralPath (Join-Path $DartSdk 'bin/snapshots/dartdev_aot.dart.snapshot') -Destination (Join-Path $stage 'core/snapshots')
    Copy-Item -LiteralPath (Join-Path $DartSdk 'LICENSE') -Destination (Join-Path $stage 'core/LICENSE')
    $dartVersion = (Get-Content -LiteralPath (Join-Path $DartSdk 'version') -Raw).Trim()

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

    foreach ($worker in @('browser_worker.py', 'fetch_worker.py', 'requirements.txt')) {
        Copy-Item -LiteralPath "scripts/$worker" -Destination (Join-Path $stage 'scripts')
    }
    Copy-Item -LiteralPath 'tools/rg.exe' -Destination (Join-Path $stage 'tools')

    $manifest = [ordered]@{
        version = $Version
        architecture = 'win-x64'
        shell = 'AliasAgent.Desktop.exe'
        cli = 'aliasagent.exe'
        runtime = 'core/dartvm.exe'
        core = 'core/alias_agent_core.dill'
        webRoot = 'web/dist'
        dartVersion = $dartVersion
        files = @(Get-ChildItem -LiteralPath $stage -Recurse -File | Sort-Object FullName | ForEach-Object {
            [ordered]@{
                path = $_.FullName.Substring($stage.Length + 1).Replace('\', '/')
                sha256 = (Get-FileHash -LiteralPath $_.FullName -Algorithm SHA256).Hash
            }
        })
    }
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
