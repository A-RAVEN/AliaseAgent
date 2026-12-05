# ============================================================================
# AliasAgent Clean Rebuild Script (PowerShell)
# Rebuilds C++ sidecar DLL via Flutter CMake's sidecar_build target,
# then publishes the development DLL and its dependencies.
# ============================================================================
param(
    [ValidateSet("Debug", "Release", "Profile")]
    [string]$BuildType = "Debug",

    [switch]$Asan,
    [switch]$Run
)

if ($Asan -and $BuildType -ne "Debug") {
    Write-Error "--asan is only supported with Debug build type"
    exit 1
}

$ErrorActionPreference = "Stop"

$ProjectRoot    = "$PSScriptRoot\.."
$SidSrc         = "$ProjectRoot\sidecar"
$SidBuild       = "$SidSrc\build\windows"
$FlutterBuildDir = "$ProjectRoot\build\windows\x64"

# ============================================================================
# 1. Clean previous build artifacts (prevents generator mismatch)
# ============================================================================
Write-Host "[*] Cleaning $SidBuild ..." -ForegroundColor Green
if (Test-Path $SidBuild) {
    Remove-Item -Recurse -Force $SidBuild
}
Write-Host "     Clean complete."

# ============================================================================
# 2. Ensure Flutter CMake build directory is configured
# ============================================================================
if (-not (Test-Path "$FlutterBuildDir\CMakeCache.txt")) {
    Write-Error @"
Flutter CMake build dir not configured: $FlutterBuildDir
Run 'flutter build windows --debug' first to generate the CMake cache,
or 'flutter run -d windows' to let Flutter configure it automatically.
"@
    exit 1
}

# ============================================================================
# 3. Build sidecar via Flutter CMake target
# ============================================================================
Write-Host "[*] Building sidecar via Flutter CMake (sidecar_build target)..." -ForegroundColor Green
cmake --build "$FlutterBuildDir" --config "$BuildType" --target sidecar_build
if ($LASTEXITCODE -ne 0) { Write-Error "Build failed"; exit 1 }

$DllPath = "$SidBuild\$BuildType\sidecar.dll"
if (-not (Test-Path $DllPath)) {
    Write-Error "DLL not found: $DllPath"
    exit 1
}
Write-Host "     Build succeeded: $DllPath" -ForegroundColor Green

# ============================================================================
# 4. Deploy DLL to all target directories
# ============================================================================
Write-Host "[*] Deploying DLL..." -ForegroundColor Green

& "$PSScriptRoot/sync_sidecar_dll.ps1" -SourceDirectory (Split-Path -Parent $DllPath)

if ($Asan) {
    $AsanBuildDir = "$SidSrc\build\asan"
    Write-Host "[*] Building sidecar_tests with ASan..." -ForegroundColor Green
    if (Test-Path $AsanBuildDir) {
        Remove-Item -Recurse -Force $AsanBuildDir
    }
    New-Item -ItemType Directory -Force -Path $AsanBuildDir | Out-Null

    Push-Location $AsanBuildDir
    try {
        cmake $SidSrc -DENABLE_ASAN=ON
        if ($LASTEXITCODE -ne 0) { throw "CMake configure failed" }
        cmake --build . --config Debug
        if ($LASTEXITCODE -ne 0) { throw "ASan build failed" }
    } finally {
        Pop-Location
    }

    Write-Host "[*] Running ASan tests..." -ForegroundColor Green
    Push-Location $AsanBuildDir
    try {
        ctest --output-on-failure -C Debug
        if ($LASTEXITCODE -ne 0) { throw "ASan tests failed" }
    } finally {
        Pop-Location
    }
    Write-Host "     ASan tests passed." -ForegroundColor Green
}

# ============================================================================
# 6. Optional: Flutter run
# ============================================================================
Push-Location $ProjectRoot
try {
    if ($Run) {
        Write-Host "[*] Starting Flutter app..." -ForegroundColor Green
        $previousProfile = $env:ALIASAGENT_PROFILE
        try {
            $env:ALIASAGENT_PROFILE = 'dev'
            flutter run -d windows
        } finally {
            $env:ALIASAGENT_PROFILE = $previousProfile
        }
    }
} finally {
    Pop-Location
}

Write-Host "=== Done! ===" -ForegroundColor Green
