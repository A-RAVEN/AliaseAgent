@echo off
setlocal
rem Usage: rebuild_sidecar.bat [Debug^|Release] [--asan] [run]
set "BUILD_TYPE=Release"
set "ASAN="
set "RUN_AFTER="
:parse
if "%~1"=="" goto :build
if /i "%~1"=="Debug" (set "BUILD_TYPE=Debug") else if /i "%~1"=="Release" (set "BUILD_TYPE=Release") else if /i "%~1"=="--asan" (set "ASAN=-Asan") else if /i "%~1"=="run" (set "RUN_AFTER=-Run") else (exit /b 2)
shift
goto :parse
:build
pwsh.exe -NoProfile -File "%~dp0rebuild_sidecar.ps1" -BuildType %BUILD_TYPE% %ASAN% %RUN_AFTER%
exit /b %ERRORLEVEL%
