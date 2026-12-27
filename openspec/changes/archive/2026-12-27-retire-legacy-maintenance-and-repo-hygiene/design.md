# Design: Retire Legacy Maintenance Scaffolding and Clean Repo/Rule Hygiene (Stage E)

## 1. Non-Destructive Retirement of `legacy-maintenance`

### 1.1 Code Removal Footprint
- **Rust (`rust/core-host/`)**:
  - Remove `Cargo.toml` `legacy-maintenance` feature flag, `src/native/chat/legacy.rs`, `src/native/chat/legacy/review.rs`, `src/native/chat/legacy/review/maintenance.rs`.
  - Remove `legacy::initialize`, `legacy::open`, `legacy::maintain`, and the `context.legacy.preview` / `context.legacy.review` RPC dispatch entries in `src/native/{mod.rs,rpc.rs,chat.rs}`, CLI plumbing in `src/main.rs`, `src/bin/aliasagent.rs`, `src/bin/aliasagent/methods.json`, and `tests/fixtures/public_extensions_v1.json`. Leave `src/native/store/legacy_images.rs` untouched (unrelated image attachment compatibility).
  - Remove any `legacy-maintenance`-only tests while preserving all lossless history (`history.rs`, `History.tsx`, `History.test.tsx`) tests.
- **Web (`web/src/`) & Docs**:
  - Delete `web/src/components/LegacyReview.tsx`.
  - Remove `LegacyReview` import/render and `devReview` state in `web/src/App.tsx`.
  - Remove the `LegacyReview` import/cases from `web/src/group/History.test.tsx` while keeping all lossless history assertions intact.
  - Update `Docs/Regression/core.md` and `Docs/user-guide/real-context-view.md` to remove the retired `context.legacy.preview` / `context.legacy.review` and sidebar entry notes.
- **Desktop Shell (`shell/`)**:
  - Remove `BindReview` native pipe/modal confirmation bridge from `shell/AliasAgent.Desktop/MainForm.cs` and delete `shell/test/AliasAgent.Desktop.Tests/BindReviewTests.cs`.

### 1.2 Safe Dev DB Dead-Trigger Cleanup (`rust/core-host/src/native/store/database.rs`)
- In `database::open` (non-destructive migration / startup hygiene in `rust/core-host/src/native/store/database.rs`):
  - Check whether table `legacy_boundary` exists AND has a row with `completed IS NOT NULL`.
  - If so, query `SELECT name FROM sqlite_master WHERE type = 'trigger' AND name LIKE 'boundary_%'` and execute `DROP TRIGGER IF EXISTS "<escaped_name>"` inside a transaction.
  - **Safety invariant**: Never drop non-`boundary_*` triggers (`history_*`, `invalidate_summary_*`, `accept_group_task`, etc.), never delete any row from `sessions`, `messages`, `summary_nodes`, `history_*`, or `legacy_boundary`/`legacy_scope` audit tables.
  - Idempotent: on subsequent startups, zero `boundary_*` triggers match and the check is a single fast read.

## 2. Rule & Spec Hygiene (User-Authorized)

- **`CLAUDE.md`**:
  - Remove the contradictory "用正式版群聊执行 change (`--profile daily`)" bullet (directly contradicts `AGENTS.md` / `Docs/TESTING.md` prohibition on touching daily release).
  - Replace residual deleted Flutter/Dart paths (`lib/models/*`, `lib/services/*`, `lib/main`, `test/unit/*`, `test/widget/*`, `integration_test/*`) with current Rust/Web/Shell/Sidecar equivalents or mark historical anecdotes clearly as past-tense.
- **`AGENTS.md`**:
  - Remove the expired "Rust 迁移按 RoadMap 的编号阶段执行 / 阶段 1 归入 `ship-rust-transport-in-windows-shell`" rule (Rust migration stages 0–5 are all archived).
  - Keep all active behavioral, lossless-history, login, acceptance, and independent-review rules intact without weakening any safeguard.
- **`.claude/hooks/ensure-adversarial-verify.sh`**:
  - Remove `默认 refuted=true 若不确定` so the hook aligns with `CLAUDE.md`'s explicit rule ("反驳者的判据不许是'不确定就判不成立'").
- **Main Specs (`openspec/specs/*/spec.md`) & `Docs/known-bugs.md` / `TODO.md`**:
  - Update stale `lib/` / `.dart` / `flutter` path references in the 11 main specs without weakening or dropping any Requirement/Scenario, keeping `openspec validate --specs` 100% green and `openspec/changes/archive/` untouched.
  - Prune resolved Flutter-era entries from `Docs/known-bugs.md` while keeping active bugs (including Markdown table/linebreak, gateway subset, etc.) intact.

## 3. Build, Workspace, PowerShell & E2E Hygiene

- **Unified Cargo Workspace (`rust/Cargo.toml` + repo-root `.cargo/config.toml`)**:
  - Create `[workspace]` at `rust/Cargo.toml` with `resolver = "2"` and `members = ["core-host", "audio-contract", "audio-edit", "audio-local", "music-analysis", "music-transcription"]`.
  - Add repo-root `.cargo/config.toml` setting `[build]\ntarget-dir = "rust/core-host/target"` (Cargo resolves `.cargo/config.toml` upward from CWD, so repo-root works whether running from repo root or any subdirectory while still allowing explicit `--target-dir` override, preserving all 12 existing `rust/core-host/target` callers including `LaunchLayout.cs`, `prepare_desktop_assets.ps1`, `start_development.ps1`, `build_windows_release.ps1`, `aliasagent.cmd`, and `check_native_sources.py`).
  - Generate unified `rust/Cargo.lock` and remove the 6 superseded per-crate `rust/*/Cargo.lock` files so `--locked` builds (`start_development.ps1`, `build_windows_release.ps1`) succeed cleanly.
- **VS Generator Auto-Detection (`scripts/build_windows_release.ps1`, `scripts/rebuild_sidecar.ps1`)**:
  - Default `-VisualStudioGenerator` to `''` (auto-detect via `vswhere.exe -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationVersion` mapping major version `18 -> 'Visual Studio 18 2026'`, `17 -> 'Visual Studio 17 2022'`, plus bundled VS CMake discovery when system `cmake` is older than MSVC), while honoring an explicit caller-supplied `-VisualStudioGenerator`.
- **PowerShell 5.1 Fallback (`pwsh` → `powershell.exe`)**:
  - Remove `#requires -Version 7.3` and `ConvertFrom-Json -AsHashtable` (PS 6+ only) in `scripts/start_development.ps1` so it runs natively on Windows PowerShell 5.1 as well as PowerShell 7.
  - Add `pwsh.exe` → `powershell.exe` fallback in `run.bat`, `scripts/start_development.ps1`, `scripts/rebuild_sidecar.bat`, `scripts/rebuild_sidecar.sh`, `shell/AliasAgent.Desktop/LaunchLayout.cs`, `shell/test/AliasAgent.Desktop.Tests/ReleaseLaunchLayoutTests.cs`, `rust/core-host/src/antigravity_execution_tests.rs`, and `web/e2e/{stage2_installed_codex.mjs,stage5_long.mjs,stage5_native.mjs}`.
- **Web E2E Edge Helper & Misc Hygiene**:
  - Extract `web/e2e/edge.mjs` exporting `findEdgeExecutable()` and reuse it across the duplicated `web/e2e/*.mjs` files.
  - Remove hardcoded `aliasagent-advanced-preview-n6Bk4l` temp path in `scripts/capture_group_cli_readback.ps1`.
  - Fix path quoting in `scripts/setup_searxng.bat` by passing `%SEARXNG_DIR%` via `os.environ['SEARXNG_DIR']` instead of an unescaped Python string literal.
  - Add `.gitattributes` enforcing `* text=auto eol=lf` with explicit `*.bat` / `*.cmd` `eol=crlf` and binary rules (`*.png`, `*.dll`, `*.exe`, `*.ico`, `*.wav`, `*.mp4`, etc.).
  - Delete stale untracked temporary root log/screenshot files (`tmp_*.log`, `final-openspec-validate.log`, `Screenshot 2026-05-17 114844.png`, and unused untracked root `sidecar.dll`/`libcurl*.dll`/`zlib*.dll` copies) — preserving all tracked root files (`run.bat`, `global.json`, docs).
