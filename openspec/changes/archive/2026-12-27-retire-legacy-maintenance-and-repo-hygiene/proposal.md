# Proposal: Retire Legacy Maintenance Scaffolding and Clean Repo/Rule Hygiene (Stage E)

## Why

The one-time pre-upgrade legacy dev-chat cleanup (`legacy-maintenance`) has already completed (`legacy_boundary.completed` is stamped in `%USERPROFILE%\.aliasagent-dev\aliasagent.db`), yet ~1,600 lines of permanent scaffolding across Rust, Web, and the Desktop Shell plus 199 obsolete `boundary_*` SQLite triggers remain active on every database write. Separately, repository governance and build scripts still carry known friction: contradictory rules between `AGENTS.md`, `CLAUDE.md`, and `.claude/hooks/ensure-adversarial-verify.sh`; stale Flutter/Dart paths in 11 main specs and docs; 6 disconnected Rust crates without a Cargo workspace; hardcoded `'Visual Studio 18 2026'` CMake generators and `pwsh`-only calls that break 7 local tests on hosts without PowerShell 7; duplicated Edge path lookups in `web/e2e/*.mjs`; missing `.gitattributes`; and stale log files in the repo root. User explicitly authorized executing Stage E (including updating `AGENTS.md` and `CLAUDE.md`) prior to Stage D full regression.

## What Changes

- **Retire `legacy-maintenance` scaffolding & dead `boundary_*` triggers**:
  - Remove `rust/core-host/src/native/chat/legacy.rs`, `rust/core-host/src/native/chat/legacy/`, `web/src/components/LegacyReview.tsx`, `shell/AliasAgent.Desktop/MainForm.cs` `BindReview` bridge, `shell/test/AliasAgent.Desktop.Tests/BindReviewTests.cs`, and their wiring in `rust/core-host/src/{main.rs,bin/aliasagent.rs,bin/aliasagent/methods.json,native/mod.rs,native/rpc.rs,native/chat.rs}`, `rust/core-host/tests/fixtures/public_extensions_v1.json`, `web/src/{App.tsx,group/History.test.tsx}`, `Docs/Regression/core.md`, and `Docs/user-guide/real-context-view.md` (preserving `native/store/legacy_images.rs` untouched).
  - Add an idempotent, non-destructive DB startup cleanup in `rust/core-host/src/native/store/database.rs` that drops leftover `boundary_*` triggers when `legacy_boundary` exists and `completed IS NOT NULL`, without touching any chat, message, summary, or history rows.
- **Unify rules & remove stale Flutter/Dart references (explicitly user-authorized)**:
  - Reconcile conflicts between `AGENTS.md`, `CLAUDE.md`, and `Docs/TESTING.md` (remove the conflicting `--profile daily` change-execution rule in `CLAUDE.md`, expired Rust Phase 1 rule in `AGENTS.md`, and stale Flutter/Dart `lib/` paths in `CLAUDE.md`, `TODO.md`, `Docs/known-bugs.md`, and 11 main `openspec/specs/*/spec.md` files; never touch `openspec/changes/archive/`).
  - Fix `.claude/hooks/ensure-adversarial-verify.sh` to remove the `refuted=true` default bias that contradicts `CLAUDE.md`.
  - Prune clearly resolved historical items in `Docs/known-bugs.md` while keeping open bugs intact.
- **Build, test-harness & repository hygiene**:
  - Add a unified Cargo workspace at `rust/Cargo.toml` covering all 6 crates (`core-host`, `audio-contract`, `audio-edit`, `audio-local`, `music-analysis`, `music-transcription`) with repo-root `.cargo/config.toml` pinning `target-dir = "rust/core-host/target"` and a workspace `rust/Cargo.lock` so all 12 existing `rust/core-host/target` callers and `--locked` builds continue working seamlessly.
  - Replace hardcoded `'Visual Studio 18 2026'` in `scripts/build_windows_release.ps1` and `scripts/rebuild_sidecar.ps1` with `vswhere.exe` auto-detection (preserving explicit `-VisualStudioGenerator` override).
  - Replace hard `pwsh` / `pwsh.exe` / PowerShell 7.3 requirements in `run.bat`, `scripts/start_development.ps1`, `scripts/rebuild_sidecar.bat`, `scripts/rebuild_sidecar.sh`, `shell/AliasAgent.Desktop/LaunchLayout.cs`, `shell/test/AliasAgent.Desktop.Tests/ReleaseLaunchLayoutTests.cs`, `rust/core-host/src/antigravity_execution_tests.rs`, and `web/e2e/{stage2_installed_codex.mjs,stage5_long.mjs,stage5_native.mjs}` with `pwsh` → `powershell.exe` resolution so all 7 previously skipped tests run on Windows PowerShell 5.1 hosts.
  - Extract shared Edge discovery helper (`web/e2e/edge.mjs`) for `web/e2e/*.mjs`, remove hardcoded temp path `aliasagent-advanced-preview-n6Bk4l` in `scripts/capture_group_cli_readback.ps1`, fix quoting in `scripts/setup_searxng.bat`, add `.gitattributes` for consistent LF/CRLF handling, and remove stale temporary root logs (`tmp_*.log`, `final-openspec-validate.log`, stray root screenshot).

## Impact

- **Affected specs**: `session-persistence`, `desktop-build`, `web-management-ui` (plus non-semantic Flutter/Dart path cleanup across 11 existing main specs without altering requirements)
- **Affected areas**: `rust/`, `web/`, `shell/`, `scripts/`, `AGENTS.md`, `CLAUDE.md`, `.claude/hooks/`, `Docs/`, `TODO.md`, `.gitattributes`
- **User experience**: Cleaner dev sidebar (no obsolete one-time cleanup button), faster dev SQLite writes (199 dead triggers removed), consistent rule documents, and reliable local builds/tests without requiring PowerShell 7 or hardcoded VS 2026 paths.
