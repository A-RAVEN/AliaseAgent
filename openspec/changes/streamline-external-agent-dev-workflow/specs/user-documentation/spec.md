## ADDED Requirements

### Requirement: User documentation covers the external coding-agent dev workflow
`Docs/user-guide/external-dev-workflow.md` SHALL document registering a caller identity, opening a dev group via `aliasagent dev-group`, delegating coding and code-review work, configuring `aliasagent mcp-server` in external coding agents, and reading structured delivery summaries; `README.md` SHALL link to it in the feature guide index.

#### Scenario: External dev workflow guide matches CLI subcommands and MCP tool names
- **WHEN** documentation checks inspect `Docs/user-guide/external-dev-workflow.md` and `README.md`
- **THEN** every documented `dev-group` subcommand and `mcp-server` tool name matches `aliasagent --help` and `rust/core-host/src/bin/aliasagent/`
