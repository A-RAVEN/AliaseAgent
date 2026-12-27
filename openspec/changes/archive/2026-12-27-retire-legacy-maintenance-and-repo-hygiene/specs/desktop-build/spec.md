## ADDED Requirements

### Requirement: Unified Rust workspace, Visual Studio auto-detection, and Windows PowerShell fallback
The repository SHALL define a unified Cargo workspace at `rust/Cargo.toml` covering all Rust crates while preserving desktop build binary resolution. Windows native build scripts (`scripts/build_windows_release.ps1` and `scripts/rebuild_sidecar.ps1`) SHALL auto-detect the installed Visual Studio CMake generator via `vswhere.exe` unless overridden explicitly. Development scripts and automated tests SHALL fall back from `pwsh` to Windows PowerShell (`powershell.exe`) when PowerShell 7 is not installed.

#### Scenario: Native build detects Visual Studio without hardcoded generator version
- **WHEN** `scripts/rebuild_sidecar.ps1` or `scripts/build_windows_release.ps1` is invoked without `-VisualStudioGenerator` on a machine with Visual Studio C++ tools installed
- **THEN** the script resolves the matching Visual Studio generator via `vswhere.exe` instead of failing on a hardcoded Visual Studio version string.

#### Scenario: Tests and scripts run on hosts without PowerShell 7
- **WHEN** `ReleaseLaunchLayoutTests` or `acp_host_pipes_cancel_and_reap` runs on a Windows host where `pwsh.exe` is absent and `powershell.exe` is present
- **THEN** the harness resolves `powershell.exe` and completes without failing on missing `pwsh`.
