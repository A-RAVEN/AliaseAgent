@echo off
setlocal enabledelayedexpansion
REM ============================================================================
REM AliasAgent Clean Rebuild Script (Batch)
REM Rebuilds C++ sidecar DLL via Flutter CMake's sidecar_build target,
REM then publishes the development DLL and its dependencies.
REM
REM Usage:
REM   rebuild_sidecar.bat [Debug|Release] [--asan] [run]
REM ============================================================================

set "BUILD_TYPE=Debug"
set "ENABLE_ASAN=0"
set "RUN_AFTER="

:parse_args
if "%~1"=="" goto :args_done
if /i "%~1"=="Debug"   set "BUILD_TYPE=Debug"
if /i "%~1"=="Release" set "BUILD_TYPE=Release"
if /i "%~1"=="Profile" set "BUILD_TYPE=Profile"
if /i "%~1"=="--asan"  set "ENABLE_ASAN=1"
if /i "%~1"=="run"     set "RUN_AFTER=run"
shift
goto :parse_args
:args_done

REM Validate: --asan only with Debug
if "%ENABLE_ASAN%"=="1" if /i not "%BUILD_TYPE%"=="Debug" (
    echo [X] --asan is only supported with Debug build type
    exit /b 1
)

set "PROJECT_ROOT=%~dp0.."
set "SID_SRC=%PROJECT_ROOT%\sidecar"
set "SID_BUILD=%SID_SRC%\build\windows"
set "ASAN_BUILD_DIR=%SID_SRC%\build\asan"
set "FLUTTER_BUILD_DIR=%PROJECT_ROOT%\build\windows\x64"

REM ============================================================================
REM 1. Clean previous build artifacts (prevents generator mismatch)
REM ============================================================================
echo [*] Cleaning %SID_BUILD% ...
if exist "%SID_BUILD%" rmdir /s /q "%SID_BUILD%"
echo      Clean complete.

REM ============================================================================
REM 2. Ensure Flutter CMake build directory is configured
REM ============================================================================
if not exist "%FLUTTER_BUILD_DIR%\CMakeCache.txt" (
    echo [X] Flutter CMake build dir not configured: %FLUTTER_BUILD_DIR%
    echo     Run 'flutter build windows --debug' first to generate the CMake cache,
    echo     or 'flutter run -d windows' to let Flutter configure it automatically.
    exit /b 1
)

REM ============================================================================
REM 3. Build sidecar via Flutter CMake target
REM ============================================================================
echo [*] Building sidecar via Flutter CMake (sidecar_build target^)...
cmake --build "%FLUTTER_BUILD_DIR%" --config "%BUILD_TYPE%" --target sidecar_build
if %ERRORLEVEL% neq 0 ( echo [X] Build failed & exit /b 1 )

set "DLL_PATH=%SID_BUILD%\%BUILD_TYPE%\sidecar.dll"
if not exist "%DLL_PATH%" (
    echo [X] DLL not found: %DLL_PATH%
    exit /b 1
)
echo      Build succeeded: %DLL_PATH%

REM ============================================================================
REM 4. Deploy DLL to all target directories
REM ============================================================================
echo [*] Deploying DLL...

powershell -NoProfile -File "%~dp0sync_sidecar_dll.ps1" -SourceDirectory "%SID_BUILD%\%BUILD_TYPE%"
if errorlevel 1 exit /b 1

echo [*] DLL deployed.

REM ============================================================================
REM 5.5 — ASan build (optional, Debug only)
REM ============================================================================
if "%ENABLE_ASAN%"=="1" (
    echo [*] Building sidecar_tests with ASan...
    if exist "%ASAN_BUILD_DIR%" rmdir /s /q "%ASAN_BUILD_DIR%"
    mkdir "%ASAN_BUILD_DIR%"

    pushd "%ASAN_BUILD_DIR%"
    cmake "%SID_SRC%" -DENABLE_ASAN=ON
    cmake --build . --config Debug
    if %ERRORLEVEL% neq 0 ( echo [X] ASan build failed & popd & exit /b 1 )
    popd

    echo [*] Running ASan tests...
    pushd "%ASAN_BUILD_DIR%"
    ctest --output-on-failure -C Debug
    set "ASAN_RESULT=%ERRORLEVEL%"
    popd

    if !ASAN_RESULT! neq 0 ( echo [X] ASan tests failed & exit /b 1 )
    echo      ASan tests passed.
)

REM ============================================================================
REM 7. Optional: Flutter run
REM ============================================================================
if /i "%RUN_AFTER%"=="run" (
    echo [*] Starting Flutter app...
    cd /d "%PROJECT_ROOT%"
    set "ALIASAGENT_PROFILE=dev"
    flutter run -d windows
)

echo [*] Next: run.bat

endlocal
