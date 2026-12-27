## ADDED Requirements

### Requirement: Windows case-insensitive and drive-root-safe workspace boundary
`tools.cpp::is_within_workspace` SHALL compare paths case-insensitively on Windows and SHALL accept files located directly under a Windows drive root workspace (such as `E:/` or `E:\`).

#### Scenario: Different drive letter casing and drive-root workspaces are accepted on Windows
- **WHEN** workspace is `E:/Projects/AliasAgent` and target is `e:\projects\aliasagent\README.md`, or workspace is `E:/` and target is `E:/sample.txt`
- **THEN** `is_within_workspace` returns `true`, while sibling prefixes like `E:/Projects/AliasAgent2/foo.txt` remain rejected (`false`).
