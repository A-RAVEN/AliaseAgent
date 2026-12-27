## Why

Using AliasAgent groups for daily coding and code-review workflows currently hits two recurring friction points confirmed in real dev runs:
1. **Post-claim tool-grant cognitive mismatch**: In both Stage B (`5a86bd37`) and Stage C3-1 (`a5d1c65b`) live dev runs, the core correctly expanded a member's tool catalog from 21 to 36 tools (`has_run_command=True`) immediately upon claiming work, yet gateway models still falsely reported lacking shell execution tools and abandoned their tasks because `group_work(claim)` returned only the work record without naming the newly unlocked executable tools.
2. **Manual software-dev role setup friction**: Spinning up a reliable coding & code-review team (`owner/architect`, `coder`, `reviewer`) currently requires manually authoring each template's system prompt and tool subset (including companion command output tools `read_spill` / `job_*`) every time.

## What Changes

- **Explicit post-claim tool unlock handoff (`rust/core-host/src/native/chat/work.rs`, `model.rs`)**:
  - When `group_work(claim)` transitions a member turn from idle to active work execution, deterministically compute the newly unlocked executable tools using the exact same live resolution path as `work::surface` (`model::Config::load` + `work::policy` + `mcp::bindings`) and include `"unlockedTools": [...]` in the `group_work(claim)` JSON result, without relaxing idle tool restrictions or template tool-subset filters.
- **Software-development role template presets (`rust/core-host/src/native/store/templates.rs`)**:
  - Expose a read-only `rolePresets` array in `template.list` defining 3 standard coding roles (`dev-owner`, `dev-coder`, `dev-reviewer`) with role-appropriate tool subsets (including companion command tools `read_spill`, `job_output`, `job_list`, `job_kill`, and omitting `write_file`/`edit_file` on `dev-reviewer`), compatible with both gateway models and local Codex/Antigravity providers without mutating saved templates or hardcoding providers/models.
- **User documentation**:
  - Update `Docs/user-guide/agent-templates.md`, `Docs/user-guide/group-chat.md`, and `README.md` with the software-development role presets and post-claim tool unlock behavior.

## Capabilities

### Modified Capabilities
- `group-task-authorization`: Deterministically include `unlockedTools` in `group_work(claim)` results matching the member's live post-claim authorized tool surface.
- `agent-template-management`: Expose read-only `rolePresets` (`dev-owner`, `dev-coder`, `dev-reviewer`) in `template.list` with role-scoped tool subsets.
- `user-documentation`: Document `rolePresets` (`dev-owner`, `dev-coder`, `dev-reviewer`) and post-claim `unlockedTools` handoff in user guides.

## Impact

- Affected code: `rust/core-host/src/native/chat/work.rs`, `rust/core-host/src/native/chat/model.rs`, `rust/core-host/src/native/store/templates.rs`, `Docs/user-guide/{agent-templates.md,group-chat.md}`, `README.md`.
- Zero schema migrations, zero Git worktree complexity (group-level workspace isolation—optional Git worktree for code repos, non-Git isolated directories/versioned promotion for non-code assets—coordinated with child groups and spec-driven workflows is deferred as low-priority Stage G), zero approval popups, zero compaction threshold changes.
