# Execution Log: improve-chat-error-clarity-and-external-resume (Stage K3)

## 1. Implementation Summary & Dev-Group Provenance
- **AliasAgent Dev Group (`实战·阶段K3 聊天错误清晰化与外部会话恢复`, `groupId=49fbb09a-ed57-4d8a-9f11-09c123140c60`)**:
  - Dogfooded Stage K1's `--text-file` and `dev-group status` CLI commands (`clientRequestId=k3-impl-c20aaf9a`).
  - Completed **Tasks 2.1 + 3.1a** across 6 Rust files (`+786 / -42`):
    - `rust/core-host/src/native/chat/external.rs`, `external/acp.rs`, `external/delivery.rs`, `external/acp_tests.rs`, `external/app_server.rs`, `external/migration/tests.rs`:
      - Introduced `ThreadOpen { id, fresh, recovered }` with `ThreadOpen::merge` so Codex catalog retry (`for retry in [false, true]`) preserves both `fresh` and `recovered` without losing replacement tracking.
      - Distinguished genuine resume-missing replacement (`recovered = true`, Codex `Codex thread missing` with `migration.is_none()` & `!preserve`; ACP `-32002` & `!preserve`) from first creation (`fresh = true, recovered = false`), normal resume (`false, false`), and `delivery.retry` (`preserve = true`).
      - Updated `turns()` so on the first round (`first == true`) when `recovered == true`, it emits `emit_phase(turn, "recovered", RECOVERED_LABEL)` and skips the `"sending"` overwrite; subsequent correction reminder rounds emit `"sending"` normally.
      - Added on-demand `recovery_bootstrap(conn, turn, trigger_msg_seq)` invoked in `deliver()` ONLY when `recovered == true` (zero extra SQL on normal resume): respects actual `Delivery::trigger_seq` (handles `triggerSeq == None`), `visibilitySeq` upper bound, explicit group (`visibility='public'`, `m.seq > history_after_seq`, `history_labels`, `external_participants` anti-forgery label, own prior public reply labeled `你此前公开回复：`, `format_public` zero local path leak) vs solo (`visibility='public'`, `role IN ('user','assistant')`, non-blank content skipping blank tool rows, `用户：`/`助手：`), reverse 16 KiB UTF-8 byte budget with `floor_char_boundary` truncation, and mandatory main-spec disclaimer (`更早的 native 历史不在本 thread 里且不可恢复`).
      - Added 7 new Rust unit tests covering all Codex/ACP recovery, catalog retry, phase ordering, group/solo visibility & label isolation, UTF-8 boundary truncation, and empty-history graceful fallback.
- **Outer Agent Completion (Tasks 2.2 + 3.1b + 2.3)**:
  - Created `web/src/chat/userError.ts` (`formatUserError`, `userErrorMessage`) stripping leading `[-32xxx]` JSON-RPC prefixes, mapping/stripping all 16 known internal error codes while preserving specific Chinese reasons (member names/tokens/paths), mapping Codex/Antigravity protocol errors to clear Chinese, keeping `detail`, and passing clear Chinese through unchanged.
  - Wired `userErrorMessage` at display boundaries ONLY in `web/src/App.tsx` (`errorText` + `turn.failed`), `web/src/chat/SendProgress.tsx` (`progressText`, keeping raw `step.error === send.error` / `chain.error` dedupe guard untouched), `web/src/group/ContextSources.tsx` (all 5 display catches, keeping raw `context_retention_budget` guard untouched), `web/src/group/GroupEditors.tsx` (`Editor` `setError` & `checkRoster`, keeping `:259 /^\[-?\d+\]/` guard strictly untouched), `web/src/group/GroupView.tsx` (all 12 RPC display sites + `member-snapshot-error`), and `web/src/group/GroupCorrectionNotice.tsx` (`'group_route 工具同步'` → `'群主路由同步'`, keeping `<details>` raw `step.error` untouched).
  - Kept `web/src/protocol.ts`, `rust/core-host/src/compaction_plan.rs`, and `rust/core-host/src/native/store/database.rs` **strictly untouched (0 diff)**.
  - Updated obsolete raw-code assertions in `web/src/group/GroupView.test.tsx` (`:804` `群主路由同步超时` & not containing `group_route`; `:1202` `'暂时不可用'`) and added `web/src/chat/userError.test.tsx` covering all 16 codes, external protocol errors, all raw-error guards, `GroupCorrectionNotice`, and `external.phase="recovered"` rendering & clearing.
  - Updated `Docs/known-bugs.md` removing ONLY the 2 K3-resolved entries.

## 2. Full Engineering Regression (Task 3.2)
- **Rust 6-Crate Workspace**: `cargo test --workspace` → **530 passed / 0 failed / 0 warnings** (`aliasagent` 26 + `aliasagent-core` 489 + `task_cli` 1 + `audio-contract` 2 + `audio-edit` 2 + `audio-local` 2 + `music-analysis` 3 + `music-transcription` 5).
- **Web (`web/`)**: `npx tsc --noEmit && npm run build && npm test` → **69 test files passed (69), 770 tests passed (770)**, 0 errors.
- **Hard Invariants**: `git diff -- rust/core-host/src/compaction_plan.rs rust/core-host/src/native/store/database.rs web/src/protocol.ts` = empty.

## 3. Unique Dev Real-Path Acceptance (Task 4.1)
- **Binary & Data Root**: In-place rebuilt `E:\Projects\AliasAgent\shell\dist\AliasAgent.Desktop.exe` with K3 Rust `aliasagent-core` and K3 `web/dist`, running against `%USERPROFILE%\.aliasagent-dev` (port `16706`).
- **Read-Only External Auth Status**: `codex.auth.status` = `{"state":"signedOut"}` (per unattended rules, no login initiated; real signed-in cloud external thread-loss execution remains pending a signed-in external account and is honestly documented rather than faked).
- **Harmless Read-Only Error Probe**: `group.view` on `"nonexistent-k3-probe-id"` returned `exit=4` with structured RPC error `{"code":-32602,"message":"会话 \"nonexistent-k3-probe-id\" 不存在"}` (confirming protocol layer preserves structured error while Web `userErrorMessage` strips `[-32602]` at display layer).
- **Real Gateway Group Turn & Real Context**:
  - Group: `实战·阶段K3真实验收` (`groupId=9a892b20-11b3-452d-89e0-60e165114d46`), Member `开发群主` (`1efee83b-d70a-4aaa-96bb-9e188f60d61b`), `DELEGATE_EXIT=0`, `publicSeq=4737`.
  - Verified directly via `group.view` and `message.query` (`privateMemberId=1efee83b-d70a-4aaa-96bb-9e188f60d61b`, `pageSize=20`).
- **Windows PowerShell 5.1 Real Window Screenshot**:
  - Captured directly via repaired `scripts/capture_windows_release_window.ps1` under Windows PowerShell `5.1.26100.10248` → `E:\Projects\AliasAgent\build\history-review\stage-k3-dev-accept.png` (`164,831 bytes`), visually verified.
- **Clean Teardown**: `CORE_SHUTDOWN={"ok":true}`, `SHUTDOWN: exitCode=0 alerts=0`, `PORT_16706_LISTEN=0`, zero chats deleted or hidden.

## 4. Independent Post-Review (Task 4.2)
- **Reviewer**: Independent `self` subagent `b8ee2d78-ad9a-4415-b8de-41b9055869d9` (read-only audit against actual diffs, tests, OpenSpec artifacts, regression catalog, and `stage-k3-dev-accept.png`).
- **Spot-Checks Verified**: `cargo test -p aliasagent-core native::chat::external` (60 passed / 0 failed, incl. all 7 new K3 tests), `vitest run src/chat/userError.test.tsx src/group/GroupCorrectionNotice.test.tsx src/group/GroupView.test.tsx` (112 passed / 0 failed), `openspec validate --strict`, `sync_regression_cases.py --check`, `check_native_sources.py`, `compaction_plan.rs` / `database.rs` / `protocol.ts` zero diff, all 3 raw-error guards & `<details>` raw `step.error` intact, port `16706` free, 0 running processes, honest `codex.auth.status = signedOut` boundary.
- **Verdict**: **`VERDICT: PASS`** (zero blocking issues).
