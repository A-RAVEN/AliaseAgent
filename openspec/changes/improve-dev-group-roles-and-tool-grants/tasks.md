## 1. Proposal & Pre-Review

- [x] 1.1 Independent read-only pre-review of `proposal.md`, `design.md`, 3 delta specs, and `tasks.md` against `rust/core-host/src/native/chat/{work.rs,model.rs}` and `rust/core-host/src/native/store/templates.rs`; resolve all blocking findings before implementation. (Pre-Reviewer `57292741` VERDICT: PASS, 0 blockers.)

## 2. Post-Claim Tool Unlock Handoff & Dev Role Presets (`rust/core-host/`)

- [ ] 2.1 Update `rust/core-host/src/native/chat/work.rs` (sharing the live authorization resolution path with `work::surface` / `model::Config::load` / `work::policy` / `mcp::bindings`) so `group_work(claim)` computes the exact sorted newly unlocked executable tools and returns `"unlockedTools": [...]` in the claim result (consistent across idempotent replays via `work_events` persistence) while strictly preserving idle tool restrictions and template subset filters.
- [ ] 2.2 Add read-only `rolePresets` (`dev-owner`, `dev-coder`, `dev-reviewer`, including companion command tools `read_spill`, `job_output`, `job_list`, `job_kill` and omitting `write_file`/`edit_file` on `dev-reviewer`) to `template.list` in `rust/core-host/src/native/store/templates.rs` (and update `template.list` notes/resultExample in `rust/core-host/src/bin/aliasagent/methods.json`) without mutating user templates or hardcoding providers/models.

## 3. Tests, Docs, Real Dev Acceptance & Archive

- [ ] 3.1 Add Rust unit & protocol tests covering: (a) `unlockedTools` exact match against live `work::surface` for `dev-coder`, `dev-reviewer`, and read-only subsets while idle turns stay restricted, and (b) `template.list` `rolePresets` shape, tool subsets, and zero template mutation. Run `cargo test --workspace --manifest-path rust/Cargo.toml`.
- [ ] 3.2 Update `Docs/user-guide/agent-templates.md`, `Docs/user-guide/group-chat.md`, and `README.md` with verifiable grep checks matching `rolePresets` (`dev-owner`, `dev-coder`, `dev-reviewer`) and `unlockedTools`.
- [ ] 3.3 Rebuild Rust core and unique dev shell (`E:/Projects/AliasAgent/shell/dist/AliasAgent.Desktop.exe`) in-place; bootstrap a dev coding + review group from `rolePresets` via CLI, run a real task requiring `claim` + `run_command`, verify `"unlockedTools"` in original `message.query(privateMemberId)` and matching tools in `context.history`, and capture a read-only GUI screenshot (`ALERTS=0`, zero dev chats deleted, graceful `core.shutdown --empty`).
- [ ] 3.4 Independent read-only post-review of diffs, tests, and real dev evidence; run `python scripts/sync_regression_cases.py`, `--check`, `openspec validate --strict`, and `python scripts/check_native_sources.py`, then archive cleanly.
