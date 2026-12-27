## MODIFIED Requirements

### Requirement: CLI provides client-composed `dev-group` workflows and optional local stdio `mcp-server` mode
`aliasagent` SHALL provide client-composed `dev-group` subcommands (`open`, `delegate-wait`, `summary`) combining capability-checked `group.create` (with `clientRequestId`), `group.participant.grant` (`read`/`send`/`delegate`), external-author delegation/waiting (defaulting to the existing `task wait` 60-second timeout), and work/reply summary retrieval, and SHALL provide an optional local stdio `mcp-server` mode (`initialize`, `tools/list`, `tools/call`) exposing the canonical 9-tool catalog (`aliasagent_dev_group_{open,delegate_wait,summary}` + `aliasagent_participant_{whoami,read,post,delegate,receipt,events}`), or strictly the 6 `aliasagent_participant_*` tools when `--participant-only` is passed. `dev-group open` SHALL accept an optional third colon-separated role preset segment (`<name>:<template>[:<rolePreset>]`) on `--owner` and `--member`, and `aliasagent_dev_group_open` SHALL accept an optional `rolePreset` string on `owner` and each `members` entry. When any member specifies a role preset, the CLI SHALL fetch `template.list` before `group.create`, reject unknown presets or missing templates without creating a group, intersect `preset.tools` with the target template's effective `tools` (narrowing only, never expanding permissions), embed `overrides.toolsSubset` and `overrides.systemPromptAppend` atomically inside `group.create`, and return structured `appliedPresets` (including `omittedTools`) in the response JSON; when no role preset is specified, `dev-group open` SHALL preserve existing behavior without extra `template.list` calls.

#### Scenario: External coding agent opens a dev group and delegates with real external author identity
- **WHEN** an external agent invokes `aliasagent dev-group open` with `--caller-id` followed by `aliasagent dev-group delegate-wait`
- **THEN** the CLI checks `atomicGroupCreate`, creates the group with `clientRequestId`, grants the caller `read`/`send`/`delegate` access, posts the delegated requirement under the caller's real external author identity, and waits until completion (or exits `5` on timeout) returning structured JSON

#### Scenario: Local stdio `mcp-server --participant-only` hides administrative tools
- **WHEN** an MCP client initializes `aliasagent mcp-server --participant-only` and calls `tools/list`
- **THEN** strictly the 6 restricted participant tools (`aliasagent_participant_{whoami,read,post,delegate,receipt,events}`) are listed and the 3 `aliasagent_dev_group_*` tools are absent

#### Scenario: `dev-group open` applies role presets atomically and narrows tools to template bounds
- **WHEN** an external agent runs `aliasagent dev-group open` (or calls MCP `aliasagent_dev_group_open`) specifying `dev-owner`, `dev-coder`, and `dev-reviewer` presets for members based on existing templates
- **THEN** the CLI resolves each preset from `template.list`, intersects `preset.tools` with each template's `tools`, submits `overrides.toolsSubset` and `overrides.systemPromptAppend` atomically inside `group.create`, persists the reviewer without `write_file` or `edit_file`, and returns `appliedPresets` listing `toolsSubset` and any `omittedTools`

#### Scenario: Unknown role preset is rejected before creating a group
- **WHEN** a caller passes an unrecognized role preset name to `aliasagent dev-group open` or `aliasagent_dev_group_open`
- **THEN** the CLI fails with an input error listing available presets before calling `group.create`, creating no group and leaving existing sessions untouched
