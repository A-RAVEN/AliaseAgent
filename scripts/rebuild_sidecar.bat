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
set "PS_EXE="
where pwsh.exe >nul 2>nul && set "PS_EXE=pwsh.exe"
if not defined PS_EXE where powershell.exe >nul 2>nul && set "PS_EXE=powershell.exe"
if not defined PS_EXE (
  echo PowerShell ^(pwsh.exe or powershell.exe^) is required on PATH. 1>&2
  exit /b 1
)
"%PS_EXE%" -NoProfile -ExecutionPolicy Bypass -File "%~dp0rebuild_sidecar.ps1" -BuildType %BUILD_TYPE% %ASAN% %RUN_AFTER%
exit /b %ERRORLEVEL%
