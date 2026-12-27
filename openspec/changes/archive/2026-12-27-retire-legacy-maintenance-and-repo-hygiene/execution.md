# Execution Record: `retire-legacy-maintenance-and-repo-hygiene` (Stage E)

## 1. Implementation Summary

- **Retired `legacy-maintenance` scaffolding (2.1–2.2)**:
  - Removed Rust feature `legacy-maintenance`, `src/native/chat/legacy.rs`, `src/native/chat/legacy/review*`, CLI/RPC wiring in `main.rs`, `bin/aliasagent.rs`, `methods.json`, `tests/fixtures/public_extensions_v1.json`, `native/{mod,rpc,chat,store}.rs`, plus now-dead `contexts::no_contexts` and `video_jobs::ensure` (zero compiler warnings; `native/store/legacy_images.rs` untouched).
  - Added idempotent, non-destructive `cleanup_retired_boundary_triggers` in `rust/core-host/src/native/store/database.rs` (drops `boundary_*` triggers strictly when `legacy_boundary.completed IS NOT NULL`; never touches other triggers or chat rows) + unit test `retired_boundary_triggers_dropped_only_when_completed_preserving_chats`.
  - Removed Web `web/src/components/LegacyReview.tsx`, `App.tsx` wiring, `LegacyReview` test in `History.test.tsx` (all lossless `History.tsx` assertions preserved), Desktop Shell `MainForm.cs` `BindReview`/`ServeReviewPipeAsync`, and `BindReviewTests.cs`; updated `Docs/Regression/core.md` and `Docs/user-guide/real-context-view.md`.
- **Rule, Hook & Spec Hygiene (3.1–3.2, explicitly user-authorized)**:
  - Removed conflicting `--profile daily` change-execution bullet and deleted Flutter/Dart paths from `CLAUDE.md`; removed expired Rust Phase 1 bullet from `AGENTS.md`; fixed `.claude/hooks/ensure-adversarial-verify.sh` to remove `默认 refuted=true 若不确定`.
  - Replaced stale Flutter/Dart paths across affected main `openspec/specs/*/spec.md` files (untouched `openspec/changes/archive/`) and pruned 6 resolved Flutter-era entries from `Docs/known-bugs.md` while keeping active bugs and locked compaction rules in `TODO.md` intact.
- **Workspace, Build, PowerShell & Repo Hygiene (4.1–4.3)**:
  - Created unified Cargo workspace `rust/Cargo.toml` (all 6 crates), repo-root `.cargo/config.toml` (`target-dir = "rust/core-host/target"`), unified `rust/Cargo.lock` (removed 6 superseded per-crate `rust/*/Cargo.lock` files).
  - Replaced hardcoded `'Visual Studio 18 2026'` in `scripts/build_windows_release.ps1` and `scripts/rebuild_sidecar.ps1` with `vswhere.exe` auto-detection (keeping explicit `-VisualStudioGenerator` override).
  - Made `scripts/start_development.ps1` Windows PowerShell 5.1-compatible and added `pwsh` → `powershell.exe` fallback across `run.bat`, `scripts/rebuild_sidecar.*`, `LaunchLayout.cs`, `ReleaseLaunchLayoutTests.cs`, `antigravity_execution_tests.rs`, and `web/e2e/{stage2_installed_codex.mjs,stage5_long.mjs,stage5_native.mjs}`; also fixed `ShutdownTimeoutEvidenceTests.cs` reading `host.Id` after `StopAsync` disposal.
  - Extracted shared `web/e2e/edge.mjs` (`findEdge`, `findEdgeExecutable`, `findPowerShell`) and deduplicated all 11 `web/e2e/*.mjs` files (`node --check` 100% green); removed hardcoded temp root in `scripts/capture_group_cli_readback.ps1`; fixed `scripts/setup_searxng.bat` to read `os.environ['SEARXNG_DIR']`; added `.gitattributes`; removed 15 stale untracked root log/screenshot/DLL files.

## 2. Engineering Verification (5.1)

- **Rust**: `cargo build --locked --bins --manifest-path rust/core-host/Cargo.toml` **exit 0, 0 warnings**; `cargo test --manifest-path rust/core-host/Cargo.toml`:
  - `aliasagent` CLI: **11 passed; 0 failed**
  - `aliasagent-core`: **468 passed; 0 failed; 29 ignored** (including `acp_host_pipes_cancel_and_reap` PASSED without `pwsh.exe` and `retired_boundary_triggers_dropped_only_when_completed_preserving_chats` PASSED)
  - `task_cli`: **1 passed; 0 failed**
- **Desktop Shell xUnit**: `dotnet test shell/test/AliasAgent.Desktop.Tests`: **209 passed; 0 failed; 0 skipped** (all 6 `ReleaseLaunchLayoutTests` + all 3 `ShutdownTimeoutEvidenceTests` GREEN).
- **Web**: `npm --prefix web run build` exit 0; `npm --prefix web test`: **68/68 files, 741/741 tests passed**.
- **Static Checks**: `openspec validate --specs` (106/106 passed), `openspec validate retire-legacy-maintenance-and-repo-hygiene --strict` valid, `python scripts/check_native_sources.py` passed (4632 files), `python scripts/sync_regression_cases.py --check` passed (2,955 cases).

## 3. Real Dev Verification (5.2)

- Rebuilt Web, Rust, and unique dev shell `E:/Projects/AliasAgent/shell/dist/AliasAgent.Desktop.exe` in-place.
- Launched monitored dev build (`DEV_SHELL_PID=31376`, core `46796`, port `16706`, `%USERPROFILE%\.aliasagent-dev`, `ALERTS=0`, daily release untouched):
  - `aliasagent.exe methods` confirmed `context.legacy.*` removed (`HAS_LEGACY_IN_METHODS=False`).
  - Read-only SQLite audit of `%USERPROFILE%\.aliasagent-dev\aliasagent.db` confirmed: `boundary_*` triggers dropped **`199 → 0`**, active non-`boundary_*` triggers preserved (`20`), all `21` sessions / `414` messages and `legacy_boundary` audit row preserved (`(1, 1798279779896, 1798288843909)`).
  - Read-only GUI screenshot `build/history-review/stage-e-dev-accept.png` visually confirmed the left sidebar bottom shows only `连接手机` + `设置` (retired `查看升级前的会话范围` button is gone) and all dev chats remain intact.
  - Graceful `core.shutdown --empty` exited cleanly (`DEV_SHELL_EXIT=0 ALERTS=0`, port `16706` released).
