## ADDED Requirements

### Requirement: Completed empty command streams omit zero-byte spill references and launch failures expose structured OS diagnostics
When `run_command` finishes cleanly with an empty `stdout` or `stderr` (`0` bytes written), the tool result SHALL omit the corresponding empty `spill` entry while keeping `stdout`/`stderr` text and `truncated` flags intact. When subprocess creation fails (`started == false`), the result SHALL keep `error` as a readable Chinese explanation (preserving `返回结构与退出码`) and SHALL attach structured `os_error` (non-zero OS error code) and `os_error_message` (OS diagnostic text when available) alongside `ok: false`.

#### Scenario: Clean command with empty stderr omits stderr spill reference
- **WHEN** `run_command` executes a command that writes to `stdout` and produces 0 bytes on `stderr` and exits cleanly
- **THEN** the returned JSON contains `ok: true`, `exit_code: 0`, `stderr: ""`, `truncated.stderr: false`, and omits `spill.stderr` (while retaining `spill.stdout` for non-empty `stdout`)

#### Scenario: Process spawn failure keeps Chinese `error` and exposes structured `os_error`
- **WHEN** `subprocess::run` fails to spawn a child process (`started == false`)
- **THEN** the failure result returns `ok: false` with a readable Chinese `error` string plus structured `os_error` (non-zero OS error code) and `os_error_message` explaining why process creation failed
