## MODIFIED Requirements

### Requirement: read_file handles path outside workspace
The C++ Sidecar SHALL handle accessible local paths outside the workspace.

#### Scenario: Relative path to a sibling directory
- **WHEN** read_file is called with a path containing ".." that escapes the workspace
- **THEN** returns a successful result for the accessible test target

### Requirement: read_file handles no workspace set
The C++ Sidecar SHALL return an error for a relative path when the **current context's** workspace has not been configured.

#### Scenario: No workspace set
- **WHEN** read_file is called with a relative path on a context whose workspace is empty
- **THEN** returns JSON with ok:false and error "No workspace set"

### Requirement: list_dir handles access denied
The C++ Sidecar SHALL handle accessible local paths outside the workspace.

#### Scenario: Relative path to a sibling directory
- **WHEN** list_dir is called with a path containing ".." that escapes the workspace
- **THEN** returns a successful result for the accessible test target

### Requirement: list_dir handles cannot-read and no-workspace
The C++ Sidecar SHALL return appropriate errors for unreadable directories and a missing workspace on the current context.

#### Scenario: Cannot read directory (permissions) *(best-effort)*
- **WHEN** list_dir is called on a directory that passes path_exists/is_dir but cannot be opened (OS-level permissions)
- **THEN** returns JSON with ok:false and error "Cannot read directory: <path>"
- **NOTE**: Requires OS-level permission restriction (e.g., ACLs on Windows, chmod on Unix). Best-effort — skip with `WARN` if test environment cannot set up the precondition.

#### Scenario: No workspace set
- **WHEN** list_dir is called with a relative path on a context whose workspace is empty
- **THEN** returns JSON with ok:false and error "No workspace set"

#### Scenario: Cannot resolve path *(best-effort)*
- **WHEN** list_dir is called with a path that canonical() cannot resolve (workspace is set)
- **THEN** returns JSON with ok:false and error "Cannot resolve path: <path>"
- **NOTE**: Same platform constraints as `read_file` Cannot resolve path — best-effort.
