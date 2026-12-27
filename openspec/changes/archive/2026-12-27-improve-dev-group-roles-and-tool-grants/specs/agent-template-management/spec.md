## ADDED Requirements

### Requirement: Software-development role presets are discoverable in template listing
`template.list` SHALL return a read-only `rolePresets` array defining `dev-owner`, `dev-coder`, and `dev-reviewer` with recommended system-prompt scaffolding and role-scoped tool subsets (including companion command output tools `read_spill`, `job_output`, `job_list`, `job_kill` whenever `run_command` is included) compatible with both gateway and external harness providers, without mutating existing user templates.

#### Scenario: CLI caller inspects `rolePresets` to bootstrap a coding and review team
- **WHEN** a user or external CLI caller calls `template.list`
- **THEN** the response contains `rolePresets` with `dev-owner`, `dev-coder`, and `dev-reviewer`, where `dev-reviewer` includes read/search/test tools while omitting file-write tools (`write_file`, `edit_file`) and none of the presets hardcode a provider or overwrite saved templates
