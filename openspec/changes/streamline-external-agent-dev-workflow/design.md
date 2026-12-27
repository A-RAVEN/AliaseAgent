# Design: Streamline External Coding Agent Dev Workflow (Stage F3)

## 1. Privilege Boundary & Spec Compatibility (`independent-agent-access`)

- The `?chat=participant` channel (`rust/core-host/src/native/chat/independent.rs`) **MUST remain strictly non-administrative** ("登记本身不得授予任何群权限 / 调用者不能使用管理接口").
- `participant events` **MUST remain strictly text-free** (no message body, no work `title` prose), preserving `openspec/specs/independent-agent-access/spec.md` (`Scenario: 明确点名与结果提醒`: `没有正文、附件和私有资料，按权限另取正文`).
- `post` and `delegate` idempotent replay (`prepare()` / `result()` calling internal base `receipt()`) **MUST remain byte-for-byte stable** across retries (preserving `independent/tests.rs` `assert_eq!(saved, invoke(...))`).
- High-level `dev-group open` and `dev-group summary` run on the local host where the external coding agent already has access to the management CLI (`aliasagent.exe`), composing management RPCs with authenticated `ALIASAGENT_CALLER` calls so all requirements posted to the group carry the **real external author identity**.

## 2. Structured Delivery Summary on Explicit `participant receipt` Queries (`independent.rs`)

- Separate base receipt lookup (used by `prepare()`/`result()` for idempotent replay) from explicit `action == "receipt"` query handling:
  - Only when `action == "receipt"` AND the caller holds `can_read == true` on the target group, attach a read-only `delivery` object derived strictly from public/authorized records after `historyAfterSeq`:
    - `publicSeqs`: array of public reply message `seq` values triggered by that `requestId` (`seq > historyAfterSeq`).
    - `works`: array of `{id, state, title}` for formal works created/updated under that `requestId`.
  - **Strict privacy guard**: Never include private member tool-call arguments, tool raw outputs, private thinking blocks, or messages at `seq <= historyAfterSeq`. When `can_read == false`, omit `delivery` entirely and return only base delegation status/request identity.

## 3. Client-Composed `dev-group` CLI & Stdio `mcp-server` (`rust/core-host/src/bin/aliasagent/`)

- **New CLI subcommands** (client-composed over existing loopback WebSocket RPC + participant protocol, preserving exit codes `0/2/3/4/5/6`):
  - `aliasagent [--profile ...] dev-group open --title <T> --workspace <W> --owner <name:template> --member <name:template>... [--caller-id <id>] [--client-request-id <K>]`:
    - Verifies `core.ping.atomicGroupCreate == true` via existing `check_creation_capability` before submitting `group.create` (with explicit or auto-generated `clientRequestId` required by `sessions.rs` whenever `members` is non-empty).
    - If `--caller-id` (or `ALIASAGENT_CALLER`) is provided, calls `group.participant.grant` with exact core parameter names `{"groupId": G, "callerId": id, "read": true, "send": true, "delegate": true}`, returning `{groupId, participantId, callerId, members}` as a single JSON object.
  - `aliasagent [--profile ...] dev-group delegate-wait --group <G> --request-id <K> --text <prompt> [--timeout-ms <ms>]`:
    - Default `--timeout-ms` reuses the existing `aliasagent.rs` `task wait` default (`60000` ms / `60` seconds — no invented timeout constant).
    - Authenticates as `ALIASAGENT_CALLER`, submits `participant delegate`, waits via `participant events` (`waitMs`) until the matching `result` event arrives (or exits `5` on timeout), then fetches explicit `participant receipt` (with `delivery`) + public replies via `participant read(requestId)` and outputs a single structured JSON summary.
  - `aliasagent [--profile ...] dev-group summary --group <G> [--request-id <K>]`:
    - Reads `group.work.list` and public replies (`message.query` / `group.task.get`), returning a concise structured JSON report of formal works, states, and final public conclusions.
- **Optional local stdio MCP server (`aliasagent [--profile ...] mcp-server [--participant-only]`)**:
  - Speaks standard MCP JSON-RPC 2.0 over stdin/stdout (`initialize`, `tools/list`, `tools/call`) with zero external runtime dependencies.
  - **Canonical 9-tool catalog** (default mode):
    1. `aliasagent_dev_group_open`
    2. `aliasagent_dev_group_delegate_wait`
    3. `aliasagent_dev_group_summary`
    4. `aliasagent_participant_whoami`
    5. `aliasagent_participant_read`
    6. `aliasagent_participant_post`
    7. `aliasagent_participant_delegate`
    8. `aliasagent_participant_receipt`
    9. `aliasagent_participant_events`
  - **`--participant-only` mode**: exposes strictly the 6 `aliasagent_participant_*` tools (items 4–9) and never connects to management RPCs.
  - Opens zero network listeners; connects strictly to the local verified AliasAgent core over loopback WebSocket with existing profile & root identity verification.

## 4. Verification Plan

- **Rust Unit & Protocol Tests**:
  - `independent.rs` tests verifying: (a) explicit `action == "receipt"` returns `delivery.{publicSeqs, works}` when `can_read: true` and omits `delivery` when `can_read: false`, (b) `post`/`delegate` replay equality stays 100% unchanged, (c) `participant events` remains text-free (no `title` or body text), and (d) `?chat=participant` still refuses management RPCs.
  - `aliasagent` CLI tests verifying `dev-group` argument parsing/capability checks (`read`/`send`/`delegate` grant shape, `clientRequestId`, `60000` ms default), `mcp-server` `initialize` + `tools/list` (9 tools default vs 6 tools `--participant-only`), and `route_contract` compliance.
- **Real Dev Dogfooding Acceptance**:
  - On the unique dev build (`E:/Projects/AliasAgent/shell/dist/AliasAgent.Desktop.exe --profile dev`, `%USERPROFILE%\.aliasagent-dev`, `ALERTS=0`):
    - Register a caller identity, run `aliasagent --profile dev dev-group open` on a workspace, run `dev-group delegate-wait` for a real small coding + review task, inspect `dev-group summary`, verify real external author attribution in `group.view` / `context.history` and read-only GUI screenshot (`zero dev chats deleted`, graceful `core.shutdown`).
