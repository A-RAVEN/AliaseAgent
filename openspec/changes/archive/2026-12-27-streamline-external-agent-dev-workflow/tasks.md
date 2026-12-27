## 1. Proposal & Pre-Review

- [x] 1.1 Independent read-only pre-review of `proposal.md`, `design.md`, 3 delta specs, and `tasks.md` against `rust/core-host/src/native/chat/independent.rs`, `rust/core-host/src/bin/aliasagent.rs`, and `openspec/specs/independent-agent-access/spec.md`; resolve all blocking findings before implementation. (Pre-Reviewer `57292741` VERDICT: PASS, 0 blockers.)

## 2. Structured Delivery Summary on Explicit Participant Receipt (`rust/core-host/`)

- [x] 2.1 Update `rust/core-host/src/native/chat/independent.rs` so ONLY explicit `action == "receipt"` queries attach read-only `delivery.{publicSeqs, works}` metadata for callers holding `can_read` (strictly enforcing `historyAfterSeq`, omitting `delivery` when `can_read == false`, keeping `post`/`delegate` idempotent replay responses unchanged, and keeping `participant events` strictly text-free).
- [x] 2.2 Add Rust unit & protocol tests in `rust/core-host/src/native/chat/independent/tests.rs` verifying explicit `receipt` `delivery` metadata with `can_read: true`, omission with `can_read: false`, unchanged `post`/`delegate` replay equality, text-free `participant events`, zero private leaks, and continued refusal of management RPCs on `?chat=participant`.

## 3. Composable `dev-group` CLI & Local Stdio `mcp-server` (`rust/core-host/src/bin/aliasagent/`)

- [x] 3.1 Implement `dev-group` subcommands (`open`, `delegate-wait`, `summary`) in `rust/core-host/src/bin/aliasagent/` reusing `check_creation_capability`, `group.create` with `clientRequestId`, `group.participant.grant` (`read`/`send`/`delegate`), `participant` authentication, `requestId -> target_send (clientSendId)` resolution via `group.delegation.get` / `participant receipt` (and optional `--send-id` in `summary`), the existing `60s` (`60000` ms) wait timeout default, and exit codes (`0/2/3/4/5/6`); update `aliasagent --help`.
- [x] 3.2 Implement local stdio MCP server mode (`aliasagent mcp-server [--participant-only]`) supporting `initialize`, `tools/list`, and `tools/call` exposing the canonical 9 tools (`aliasagent_dev_group_{open,delegate_wait,summary}` + `aliasagent_participant_{whoami,read,post,delegate,receipt,events}`), or strictly the 6 `aliasagent_participant_*` tools when `--participant-only` is passed.
- [x] 3.3 Add CLI unit tests covering `dev-group` parsing/composition, `mcp-server` protocol handshake + 9-tool vs 6-tool `--participant-only` filtering, and `route_contract` compliance. Run `cargo test --workspace --manifest-path rust/Cargo.toml`. (471 core + 13 CLI + 1 task_cli + 14 audio/music = 499 passed, 0 failed, 0 warnings.)

## 4. Docs, Real Dev Dogfooding Acceptance & Archive

- [x] 4.1 Add `Docs/user-guide/external-dev-workflow.md`, update `Docs/user-guide/agent-management-cli.md` and `README.md` feature index, and verify documented CLI subcommands and MCP tool names match `aliasagent --help`.
- [x] 4.2 Rebuild Rust core/CLI and unique dev shell (`E:/Projects/AliasAgent/shell/dist/AliasAgent.Desktop.exe`) in-place; run a real dogfooding workflow on `%USERPROFILE%\.aliasagent-dev` using `dev-group open` + `dev-group delegate-wait` + `dev-group summary` with a registered external caller identity; verify real external author attribution in `group.view` / `context.history` and read-only GUI screenshot (`ALERTS=0`, zero dev chats deleted, graceful `core.shutdown --empty`). (Group `369cd25b-e399-430f-8793-0cf4d6711ff9`, caller `dcac17d0-fa47-4d83-bae8-346b767cbf23` / `Antigravity·F3验收`, work `W44014a99-56c2-4cbf-87e2-62cd57e22c85` -> `done`, `build/history-review/stage-f3-dev-accept.png`, `ALERTS=0`.)
- [x] 4.3 Independent read-only post-review of diffs, Cargo tests, and real dogfooding evidence; run `python scripts/sync_regression_cases.py`, `--check`, `openspec validate --strict`, and `python scripts/check_native_sources.py`, then archive cleanly. (Post-Reviewer `caa7b7de` VERDICT: PASS, 0 blockers.)
