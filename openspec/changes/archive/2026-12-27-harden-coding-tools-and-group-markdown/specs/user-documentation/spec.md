## ADDED Requirements

### Requirement: User guides document structured command spill behavior, UTF-8 spill continuation, and group Markdown tables
`Docs/user-guide/tools-command.md`, `Docs/user-guide/tools-file.md`, and `Docs/user-guide/group-chat.md` SHALL document omitted empty spill references and structured `os_error`/`os_error_message` launch diagnostics, `read_spill` `next_offset`/`nearest_valid_offset` continuation, batch `edit_file` overlap `pairs` reporting, and GFM table / single-linebreak rendering in group chat.

#### Scenario: User guide matches implemented fields and UI behavior
- **WHEN** the user-documentation consistency check verifies `tools-command.md`, `tools-file.md`, and `group-chat.md`
- **THEN** the documented field names (`os_error`, `os_error_message`, `next_offset`, `nearest_valid_offset`, `pairs`) and table/linebreak rendering behavior match the implemented C++/Web code
