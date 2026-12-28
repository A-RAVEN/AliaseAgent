## MODIFIED Requirements

### Requirement: User documentation covers the external coding-agent dev workflow
`Docs/user-guide/external-dev-workflow.md` and `Docs/user-guide/agent-management-cli.md` SHALL document registering a caller identity, opening a dev group via `aliasagent dev-group`, delegating coding and code-review work (including `--text-file` / `--text -`, dual-ID `wait`, read-only `status`, and `--auto-start-background`), and reading structured delivery summaries through the pure CLI interface; `README.md` SHALL link to `Docs/user-guide/external-dev-workflow.md` in the feature guide index. These user guides MUST NOT document a removed `aliasagent mcp-server` subcommand or `aliasagent_dev_group_*` / `aliasagent_participant_*` MCP server tools, while preserving `Docs/user-guide/mcp.md` (AliasAgent acting as an MCP client) unchanged.

#### Scenario: External dev workflow guide matches pure CLI subcommands and omits removed `mcp-server`
- **WHEN** documentation checks inspect `Docs/user-guide/external-dev-workflow.md`, `Docs/user-guide/agent-management-cli.md`, and `README.md`
- **THEN** every documented `dev-group` and `participant` subcommand matches `aliasagent --help` and `rust/core-host/src/bin/aliasagent/`, no `aliasagent mcp-server` configuration or tool list remains, and `Docs/user-guide/mcp.md` remains indexed and intact
