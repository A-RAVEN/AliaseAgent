## 1. Proposal & Pre-Review

- [x] 1.1 Independent read-only pre-review of `proposal.md`, `design.md`, 3 delta specs, and `tasks.md` against current Rust/Web/Shell/Scripts/`AGENTS.md`/`CLAUDE.md` files (especially verifying Cargo workspace `target-dir` compatibility with `scripts/prepare_desktop_assets.ps1` and `CoreLauncher`); resolve all blocking findings before implementation.

## 2. Retire `legacy-maintenance` Scaffolding & Dead Triggers

- [x] 2.1 Remove Rust `legacy-maintenance` scaffolding (`rust/core-host/src/native/chat/legacy.rs`, `legacy/review*`, `Cargo.toml` feature, `main.rs`, `bin/aliasagent.rs`, `methods.json`, `tests/fixtures/public_extensions_v1.json`, `native/{mod,rpc,chat}.rs` wiring — preserving `native/store/legacy_images.rs`) and add idempotent, non-destructive startup cleanup in `rust/core-host/src/native/store/database.rs` that drops `boundary_*` triggers only when `legacy_boundary.completed IS NOT NULL` (leaving all chats, messages, summaries, and history intact). Add Rust unit test proving `boundary_*` triggers are dropped when `completed IS NOT NULL`, preserved when `completed IS NULL`, and user chat rows are untouched.
- [x] 2.2 Remove Web `web/src/components/LegacyReview.tsx` + `App.tsx` wiring, remove `LegacyReview` test imports/cases in `web/src/group/History.test.tsx` (preserving all lossless `History.tsx` assertions), update `Docs/Regression/core.md` and `Docs/user-guide/real-context-view.md`, and remove Desktop Shell `MainForm.cs` `BindReview` + `BindReviewTests.cs`.

## 3. Reconcile Rules, Hooks & Stale Main-Spec Paths (User-Authorized)

- [x] 3.1 Reconcile `CLAUDE.md` and `AGENTS.md` conflicts (remove conflicting `--profile daily` change-execution bullet in `CLAUDE.md`, expired Rust Phase 1 bullet in `AGENTS.md`, and obsolete Flutter/Dart paths), and update `.claude/hooks/ensure-adversarial-verify.sh` to remove the `refuted=true` default bias contradicting `CLAUDE.md`.
- [x] 3.2 Update stale Flutter/Dart (`lib/`, `.dart`, `flutter`) path references across the 11 affected main specs (`openspec/specs/*/spec.md`, never touching `openspec/changes/archive/`) and prune clearly resolved Flutter-era entries from `Docs/known-bugs.md` and `TODO.md` while keeping open bugs and locked compaction rules intact.

## 4. Build, Workspace, PowerShell & Repo Hygiene

- [x] 4.1 Create unified Cargo workspace `rust/Cargo.toml` covering all 6 crates, add repo-root `.cargo/config.toml` pinning `target-dir = "rust/core-host/target"`, generate unified `rust/Cargo.lock` (removing the 6 superseded per-crate `rust/*/Cargo.lock` files), and verify `cargo build --locked --bins --manifest-path rust/core-host/Cargo.toml` updates `rust/core-host/target/debug/aliasagent-core.exe` cleanly.
- [x] 4.2 Replace hardcoded `'Visual Studio 18 2026'` in `scripts/build_windows_release.ps1` and `scripts/rebuild_sidecar.ps1` with `vswhere.exe` auto-detection (keeping explicit `-VisualStudioGenerator` override); remove `#requires -Version 7.3` and `ConvertFrom-Json -AsHashtable` in `scripts/start_development.ps1`; and add `pwsh` → `powershell.exe` fallback in `run.bat`, `scripts/start_development.ps1`, `scripts/rebuild_sidecar.bat`, `scripts/rebuild_sidecar.sh`, `shell/AliasAgent.Desktop/LaunchLayout.cs`, `shell/test/AliasAgent.Desktop.Tests/ReleaseLaunchLayoutTests.cs`, `rust/core-host/src/antigravity_execution_tests.rs`, and `web/e2e/{stage2_installed_codex.mjs,stage5_long.mjs,stage5_native.mjs}`.
- [x] 4.3 Extract shared `web/e2e/edge.mjs` Edge discovery helper for `web/e2e/*.mjs`, remove hardcoded `aliasagent-advanced-preview-n6Bk4l` in `scripts/capture_group_cli_readback.ps1`, fix `scripts/setup_searxng.bat` to read `os.environ['SEARXNG_DIR']`, add `.gitattributes`, and remove stale untracked temporary root log/screenshot/DLL files (`tmp_*.log`, `final-openspec-validate.log`, `Screenshot 2026-05-17 114844.png`, unused root `sidecar.dll`/`libcurl*.dll`/`zlib*.dll`).

## 5. Verification, Real Dev Check & Archive

- [x] 5.1 Run full engineering suites across all stacks:
  - Rust workspace & core tests (`cargo test --manifest-path rust/core-host/Cargo.toml`, specifically confirming `acp_host_pipes_cancel_and_reap` now passes without `pwsh.exe`, plus the new `boundary_*` trigger cleanup test and CLI catalog tests);
  - Desktop Shell xUnit (`dotnet test shell/test/AliasAgent.Desktop.Tests`, specifically confirming all 6 `ReleaseLaunchLayoutTests` now pass without `pwsh.exe`);
  - Web build & Vitest (`npm --prefix web run build && npm --prefix web test`);
  - Static checks (`openspec validate --specs`, `python scripts/check_native_sources.py`, `python scripts/sync_regression_cases.py --check`).
- [x] 5.2 Rebuild Web, Rust, and unique dev shell (`E:/Projects/AliasAgent/shell/dist/AliasAgent.Desktop.exe`) in-place; launch monitored dev build (`--profile dev`, `ALERTS=0`); verify (a) `%USERPROFILE%\.aliasagent-dev\aliasagent.db` `boundary_*` trigger count dropped from `199` to `0` while all existing dev chats remain intact, (b) dev GUI sidebar no longer displays the retired `查看升级前的会话范围` button (verified with read-only GUI screenshot `build/history-review/stage-e-dev-accept.png`), and (c) graceful `core.shutdown --empty` exits 0 and releases port `16706`.
- [x] 5.3 Independent read-only post-review of diffs, test results, and dev DB/GUI evidence; fix any blocking findings, run `python scripts/sync_regression_cases.py` then `--check`, verify `openspec validate --strict`, and archive cleanly.
