@echo off
setlocal
pushd "%~dp0" || exit /b 1
where pwsh.exe >nul 2>nul || (
  echo PowerShell 7.3+ is required. Install pwsh.exe and add it to PATH. 1>&2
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
pwsh.exe -NoProfile -File "%~dp0scripts\start_development.ps1" %*
set "status=%errorlevel%"
popd
exit /b %status%
