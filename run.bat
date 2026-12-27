@echo off
setlocal
pushd "%~dp0" || exit /b 1
set "PS_EXE="
where pwsh.exe >nul 2>nul && set "PS_EXE=pwsh.exe"
if not defined PS_EXE where powershell.exe >nul 2>nul && set "PS_EXE=powershell.exe"
if not defined PS_EXE (
  echo PowerShell ^(pwsh.exe or powershell.exe^) is required and must be on PATH. 1>&2
  popd
  exit /b 1
)
where cargo.exe >nul 2>nul || (
  if exist "%~dp0build\rust-toolchain\cargo\bin\cargo.exe" if exist "%~dp0build\rust-toolchain\rustup\settings.toml" (
    set "CARGO_HOME=%~dp0build\rust-toolchain\cargo"
    set "RUSTUP_HOME=%~dp0build\rust-toolchain\rustup"
    set "PATH=%~dp0build\rust-toolchain\cargo\bin;%PATH%"
  )
)
"%PS_EXE%" -NoProfile -ExecutionPolicy Bypass -File "%~dp0scripts\start_development.ps1" %*
set "status=%errorlevel%"
popd
exit /b %status%
