# Build the C++ target directly. The desktop and CLI both resolve the immutable
# bundle selected by build/dev-native/current.txt.
[CmdletBinding()]
param(
    [ValidateSet('Debug','Release')][string]$BuildType = 'Release',
    [string]$CMake,
    [string]$VisualStudioGenerator = '',
    [string]$VcpkgRoot = $env:VCPKG_ROOT,
    [string]$Catch2Source,
    [switch]$Asan,
    [switch]$Run
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
if (!$VcpkgRoot) { throw 'Set VCPKG_ROOT to the x64-windows vcpkg installation with curl[schannel] and zlib.' }
if ($Asan -and $BuildType -ne 'Debug') { throw '-Asan requires -BuildType Debug.' }
$repo = Split-Path -Parent $PSScriptRoot
$source = Join-Path $repo 'sidecar'
$vswhere = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio/Installer/vswhere.exe'
if (!$CMake -or !$VisualStudioGenerator) {
    if (Test-Path -LiteralPath $vswhere) {
        if (!$CMake) {
            $vs = & $vswhere -latest -products '*' -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
            if ($vs) {
                $bundled = Join-Path $vs 'Common7/IDE/CommonExtensions/Microsoft/CMake/CMake/bin/cmake.exe'
                if (Test-Path -LiteralPath $bundled) { $CMake = $bundled }
            }
        }
        if (!$VisualStudioGenerator) {
            $vsVer = & $vswhere -latest -products '*' -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationVersion
            $major = if ($vsVer -and ($vsVer -match '^(\d+)\.')) { [int]$Matches[1] } else { 0 }
            $VisualStudioGenerator = switch ($major) {
                18 { 'Visual Studio 18 2026' }
                17 { 'Visual Studio 17 2022' }
                16 { 'Visual Studio 16 2019' }
                default { '' }
            }
        }
    }
    if (!$CMake) { $CMake = 'cmake' }
    if (!$VisualStudioGenerator) { throw 'Could not auto-detect Visual Studio generator via vswhere.exe. Pass -VisualStudioGenerator explicitly.' }
}
$build = Join-Path $source 'build/windows'
$toolchain = (Resolve-Path -LiteralPath (Join-Path $VcpkgRoot 'scripts/buildsystems/vcpkg.cmake')).Path
$configure = @('-S', $source, '-B', $build, '-G', $VisualStudioGenerator, '-A', 'x64',
    "-DCMAKE_TOOLCHAIN_FILE=$toolchain", '-DVCPKG_TARGET_TRIPLET=x64-windows',
    '-DVCPKG_APPLOCAL_DEPS=ON', "-DENABLE_ASAN=$([int]$Asan.IsPresent)")
if ($Catch2Source) {
    $configure += "-DFETCHCONTENT_SOURCE_DIR_CATCH2=$((Resolve-Path -LiteralPath $Catch2Source).Path)"
}
& $CMake @configure
if ($LASTEXITCODE) { throw 'Sidecar CMake configuration failed.' }
& $CMake --build $build --config $BuildType --target sidecar --parallel
if ($LASTEXITCODE) { throw 'Sidecar build failed.' }
if ($Asan) {
    & $CMake --build $build --config $BuildType --target sidecar_tests --parallel
    if ($LASTEXITCODE) { throw 'ASan build failed.' }
    $ctest = Join-Path (Split-Path -Parent (Get-Command $CMake -CommandType Application).Source) 'ctest.exe'
    & $ctest --test-dir $build --output-on-failure -C $BuildType
    if ($LASTEXITCODE) { throw 'ASan tests failed.' }
}
& (Join-Path $PSScriptRoot 'sync_sidecar_dll.ps1') -SourceDirectory (Join-Path $build $BuildType)
if ($Run) { & (Join-Path $PSScriptRoot 'start_development.ps1') }
