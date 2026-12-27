## ADDED Requirements

### Requirement: Wide-character Windows environment lookup and leak-free subprocess setup
`command_tool.cpp::resolve_powershell()` SHALL use `GetEnvironmentVariableW` with UTF-8 conversion instead of `GetEnvironmentVariableA` so non-ASCII Windows environment paths resolve cleanly, and `subprocess.cpp` SHALL close all partially created pipe handles/fds on error and bound poll sleep intervals cleanly.

#### Scenario: Non-ASCII PATH entries resolve cleanly during PowerShell discovery
- **WHEN** `resolve_powershell()` inspects `PATH` or `ProgramFiles` containing non-ASCII Unicode characters on Windows
- **THEN** wide-character environment lookup resolves the paths without ANSI codepage corruption.
