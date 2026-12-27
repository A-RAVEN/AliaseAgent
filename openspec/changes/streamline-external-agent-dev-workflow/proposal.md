## Why

AliasAgent's management CLI already supports creating groups (`group.create`), registering independent external callers (`caller.register`), granting per-group access (`group.participant.grant`), sending requirements as a real external author (`participant post/delegate`), and waiting for completion (`task wait` / `participant events` with `waitMs`). However, when an external coding agent (such as Antigravity, Claude Code, or Codex) uses AliasAgent daily to spin up dev groups and delegate coding and code-review work, two ergonomic gaps remain:
1. **Multi-step JSON plumbing**: Creating a dev group, attaching the caller's real external identity, delegating a requirement, waiting for completion, and collecting work/reply summaries currently requires chaining 4–6 manual CLI calls with hand-crafted JSON stdin.
2. **Sparse receipt payloads**: `participant receipt` returns only delegation status and sequence pointers, forcing the external agent to manually scrape raw group messages to learn which formal work items finished and which public replies correspond to that request.

## What Changes

- **Structured delivery summary on explicit `participant receipt` queries (`rust/core-host/src/native/chat/independent.rs`)**:
  - Keep `participant events` strictly text-free (preserving `openspec/specs/independent-agent-access/spec.md` `明确点名与结果提醒`) and keep `post`/`delegate` idempotent replay responses byte-for-byte stable.
  - On explicit `action == "receipt"` queries by an authorized caller holding `can_read`, attach a read-only `delivery` object (`delivery.publicSeqs`, `delivery.works`: `[{id, state, title}]`), strictly respecting `can_read` and `historyAfterSeq` without leaking private member tool bodies or bypassing `independent-agent-access` boundaries.
- **Composable high-level CLI workflows & optional local stdio MCP server (`rust/core-host/src/bin/aliasagent/`)**:
  - Add client-composed `aliasagent dev-group` subcommands (`open`, `delegate-wait`, `summary`) orchestrating existing core RPCs (`group.create` with `clientRequestId` + `check_creation_capability`, `group.participant.grant` with `read`/`send`/`delegate`, `participant delegate`, `participant events`, `participant receipt`, `group.work.list`, `message.query`) with clean flags and deterministic JSON output, keeping `?chat=participant` strictly non-administrative and zero dependency on Git worktrees.
  - Add an optional local stdio MCP server entrypoint (`aliasagent mcp-server --profile <daily|dev> [--participant-only]`) exposing a single canonical tool catalog: the 3 `dev-group` tools (`aliasagent_dev_group_open`, `aliasagent_dev_group_delegate_wait`, `aliasagent_dev_group_summary`) plus all 6 `participant` tools (`aliasagent_participant_whoami`, `aliasagent_participant_read`, `aliasagent_participant_post`, `aliasagent_participant_delegate`, `aliasagent_participant_receipt`, `aliasagent_participant_events`), exposing ONLY the 6 participant tools when `--participant-only` is passed.
- **Dogfooding guide & real acceptance (`Docs/user-guide/external-dev-workflow.md`, `README.md`)**:
  - Document the end-to-end external coding agent workflow and verify a real dogfooding run on the unique dev build.

## Capabilities

### Modified Capabilities
- `independent-agent-access`: Include read-only `delivery.{publicSeqs, works}` summary on explicit `participant receipt` queries when `can_read` is granted, while keeping `participant events` text-free, `post`/`delegate` replay stable, and `?chat=participant` strictly non-administrative.
- `agent-management-cli`: Add client-composed `dev-group` subcommands (`open`, `delegate-wait`, `summary`) and optional local stdio `mcp-server` mode with canonical 9-tool (or 6-tool `--participant-only`) catalog.
- `user-documentation`: Add `Docs/user-guide/external-dev-workflow.md` and `README.md` index entry documenting external coding-agent collaboration with AliasAgent.

## Impact

- Affected code: `rust/core-host/src/native/chat/independent.rs`, `rust/core-host/src/bin/aliasagent.rs` and submodules (`dev_group.rs`, `mcp_server.rs`), `Docs/user-guide/external-dev-workflow.md`, `Docs/user-guide/agent-management-cli.md`, `README.md`.
- Zero new UI buttons or forms (strictly follows `AGENTS.md` first principle: agent-only operations stay in tools and CLI). Preserves all existing `call`, `participant`, `task`, and `mobile` CLI contracts.
