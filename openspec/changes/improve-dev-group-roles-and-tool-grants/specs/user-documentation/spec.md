## ADDED Requirements

### Requirement: User guides document dev role presets and post-claim tool unlock handoff
`Docs/user-guide/agent-templates.md`, `Docs/user-guide/group-chat.md`, and `README.md` SHALL document the `dev-owner`, `dev-coder`, and `dev-reviewer` `rolePresets` in `template.list` and the `unlockedTools` field returned when claiming group work.

#### Scenario: Documentation matches implemented preset names and claim result field
- **WHEN** documentation verification inspects `agent-templates.md` and `group-chat.md`
- **THEN** the documented `rolePresets` (`dev-owner`, `dev-coder`, `dev-reviewer`) and `unlockedTools` field match `templates.rs` and `work.rs`
