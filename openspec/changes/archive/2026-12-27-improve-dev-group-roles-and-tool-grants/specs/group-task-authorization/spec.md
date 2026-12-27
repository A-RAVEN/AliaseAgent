## ADDED Requirements

### Requirement: Claiming work reports newly unlocked executable tools deterministically
When `group_work(claim)` transitions a member turn from idle to active work execution and expands the member's authorized tool surface, the claim tool result SHALL include `unlockedTools` listing the exact sorted tool names newly unlocked by the member's live authorization grants (derived from the same live resolution path as `work::surface`, excluding tools denied by the member's template subset or policy).

#### Scenario: Coder claiming work sees `run_command` and write tools in `unlockedTools`, reviewer does not see write tools
- **WHEN** a member whose template allows `run_command` and `edit_file` claims an open work item while idle
- **THEN** the `group_work(claim)` response includes `"unlockedTools"` containing `"run_command"` and `"edit_file"` matching the next model request's live tool catalog
- **AND** a reviewer member whose template omits `write_file`/`edit_file` never receives those tools in `"unlockedTools"` or the live tool catalog
