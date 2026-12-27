# Design: Dev Group Role Presets & Post-Claim Tool Unlock Handoff (Stage F2)

## 1. Explicit Post-Claim Tool-Grant Handoff (`rust/core-host/src/native/chat/work.rs`, `model.rs`)

- **Observed root cause (Stage B `5a86bd37` & Stage C3-1 `a5d1c65b`)**:
  - On a member's initial turn before claiming a work item, `work::surface` restricts the tool catalog to exempt read-only tools (21 tools, `run_command` absent).
  - Immediately after `group_work(claim)` succeeds, the next LLM request receives the expanded 36-tool catalog (`has_run_command=True`). However, the `group_work(claim)` JSON result returned only the work metadata without naming the newly unlocked executable tools, leaving some models anchored on their pre-claim belief ("I have no shell tool").
- **Deterministic programmatic fix (`AGENTS.md` first principle)**:
  - Extract or share the live tool-surface resolution helper used by `work::surface` (`model::Config::load` + `work::policy` + `mcp::bindings`).
  - When `group_work(claim)` transitions a turn from idle (`work_execution == None`) to active (`work_execution == Some(...)`), compute the exact sorted difference between active-work authorized tool names and idle-turn exempt tool names, and include `"unlockedTools": [...]` directly in the `group_work(claim)` JSON result.
  - **Invariants preserved**:
    - Idle turns STILL exclude `run_command`, `write_file`, `edit_file`, and non-exempt tools (zero weakening of `group-task-authorization`).
    - `unlockedTools` ONLY lists tools actually granted by the member's live template subset and policy (e.g., `dev-coder` lists `"run_command"`, `"edit_file"`, `"write_file"`; `dev-reviewer` lists `"run_command"` and NEVER `"write_file"`/`"edit_file"`).
    - Zero drift between `unlockedTools` in the `claim` result and the next request's actual `tools` array.

## 2. Software-Development Role Presets (`rust/core-host/src/native/store/templates.rs`)

- Expose a read-only `rolePresets` array on `template.list` responses defining 3 reusable software-development roles:
  1. `dev-owner`: orchestration + read/search/verification tools (`read_file`, `list_dir`, `glob_file`, `grep_file`, `get_current_time`, `run_command`, `read_spill`, `job_output`, `job_list`, `job_kill`).
  2. `dev-coder`: implementation + test tools (`read_file`, `write_file`, `edit_file`, `list_dir`, `glob_file`, `grep_file`, `get_current_time`, `run_command`, `read_spill`, `job_output`, `job_list`, `job_kill`).
  3. `dev-reviewer`: read/search/test verification tools without file-write tools (`read_file`, `list_dir`, `glob_file`, `grep_file`, `get_current_time`, `run_command`, `read_spill`, `job_output`, `job_list`, `job_kill` — explicitly omits `write_file` and `edit_file`).
- Each preset includes `{name, label, description, systemPrompt, tools}`.
- Presets NEVER hardcode provider/model names, NEVER overwrite or mutate existing user templates, and work equally with gateway models and local Codex/Antigravity execution targets via existing `template.save` / `template.derive`.

## 3. Verification Plan

- **Rust Unit & Protocol Tests**:
  - Post-claim `unlockedTools` tests: verify exact live set match for `dev-coder` (includes `run_command`, `edit_file`, `write_file`) vs `dev-reviewer` (includes `run_command`, excludes `write_file`, `edit_file`) vs read-only subset (excludes `run_command`); verify idle turns remain restricted and `unlockedTools` matches the next request's live `work::surface`.
  - `template.list` `rolePresets` tests: verify all 3 presets are present with exact tool subsets (including companion `read_spill`/`job_*` tools), no hardcoded provider/model, and zero mutation of saved templates.
- **Real Dev Acceptance**:
  - Rebuild Rust core and unique dev shell (`E:/Projects/AliasAgent/shell/dist/AliasAgent.Desktop.exe`) in-place; bootstrap a dev coding + review group from `rolePresets` via CLI, run a real task requiring `claim` + `run_command` verification, confirm `"unlockedTools"` appears in the member's original `message.query(privateMemberId)` claim tool result and matches the subsequent `context.history` snapshot tools, and capture a read-only GUI screenshot (`ALERTS=0`, zero dev chats deleted, graceful `core.shutdown --empty`).
