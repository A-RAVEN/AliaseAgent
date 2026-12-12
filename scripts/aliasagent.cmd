@echo off
setlocal
set "cli=%~dp0..\rust\core-host\target\debug\aliasagent.exe"
if not exist "%cli%" (
  echo Missing Rust CLI. Run scripts\start_development.ps1 -BuildOnly first. 1>&2
  exit /b 2
)
"%cli%" %*
exit /b %errorlevel%
