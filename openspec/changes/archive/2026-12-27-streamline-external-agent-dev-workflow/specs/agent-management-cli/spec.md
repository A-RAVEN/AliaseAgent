## ADDED Requirements

### Requirement: CLI provides client-composed `dev-group` workflows and optional local stdio `mcp-server` mode
`aliasagent` SHALL provide client-composed `dev-group` subcommands (`open`, `delegate-wait`, `summary`) combining capability-checked `group.create` (with `clientRequestId`), `group.participant.grant` (`read`/`send`/`delegate`), external-author delegation/waiting (defaulting to the existing `task wait` 60-second timeout), and work/reply summary retrieval, and SHALL provide an optional local stdio `mcp-server` mode (`initialize`, `tools/list`, `tools/call`) exposing the canonical 9-tool catalog (`aliasagent_dev_group_{open,delegate_wait,summary}` + `aliasagent_participant_{whoami,read,post,delegate,receipt,events}`), or strictly the 6 `aliasagent_participant_*` tools when `--participant-only` is passed.

#### Scenario: External coding agent opens a dev group and delegates with real external author identity
- **WHEN** an external agent invokes `aliasagent dev-group open` with `--caller-id` followed by `aliasagent dev-group delegate-wait`
- **THEN** the CLI checks `atomicGroupCreate`, creates the group with `clientRequestId`, grants the caller `read`/`send`/`delegate` access, posts the delegated requirement under the caller's real external author identity, and waits until completion (or exits `5` on timeout) returning structured JSON

#### Scenario: Local stdio `mcp-server --participant-only` hides administrative tools
- **WHEN** an MCP client initializes `aliasagent mcp-server --participant-only` and calls `tools/list`
- **THEN** strictly the 6 restricted participant tools (`aliasagent_participant_{whoami,read,post,delegate,receipt,events}`) are listed and the 3 `aliasagent_dev_group_*` tools are absent
