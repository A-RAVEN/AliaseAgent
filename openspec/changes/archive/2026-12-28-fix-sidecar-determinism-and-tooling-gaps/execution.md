# Execution Log: fix-sidecar-determinism-and-tooling-gaps (Stage K2)

## 1. Implementation Summary & Dev-Group Provenance
- **AliasAgent Dev Group (`实战·阶段K2 侧车确定性与工具卡竞态清债`, `groupId=3ae498af-f8dd-44b5-afe7-cdae2cf70329`)**:
  - Dogfooded Stage K1's new `--text-file` and `dev-group status` CLI commands (`clientRequestId=k2-impl-238f5e27`, `requestId=ff93025e-caa3-4468-9b08-25e66ea86384`).
  - Completed Tasks **2.1**, **2.2**, **2.3** across 9 files (`+388 / -4`):
    - **2.1 (`sidecar/src/tools.cpp`, `sidecar/test/search_tools_test.cpp`)**: Appended `"--sort"`, `"path"` after `"--no-require-git"` in `grep_file`; added multi-file deterministic order test (`6` scrambled/reverse files asserting exact `rg --sort path` depth-first array and 5-run byte-identical stability).
    - **2.2 (`web/src/group/GroupEditors.tsx`, `GroupView.tsx`, `GroupView.test.tsx`)**: Changed `AddMemberDialog` `onSaved` to `() => void | Promise<void>`, set `submitted.current = true` before `await onSaved()`, synced `suggested` string effect updating both `setName(suggested)` and `initial.current.name = suggested` to prevent false `dirty`, wrapped `GroupView`'s `onReload()` in `try/catch` routing reload errors to `onError` while closing the dialog; added Vitest regression tests for slow reload (no flicker, `data-dirty="false"`, de-duplicated 2nd open) and reload failure (dialog still closes, error banner shown, only 1 `group.member.add`).
    - **2.3 (`web/src/chat/toolResult.ts`, `web/src/components/ToolCard.tsx`, `web/src/chat/toolResult.test.ts`, `web/src/components/ToolCommandStatus.test.tsx`)**: Added `extractCommandDir` (top-level `cwd`/`workdir` + nested `arguments.cwd`/`arguments.workdir`, trimmed, empty/non-string → `null`) and `commandBackendMeta` (`run_command` → `内置命令 · 工作区范围`, `mcp:aliasagent/run_command` → `应用桥命令 · 工作区范围`, `command` → `Codex 原生命令 · 不受工作区限制` with `isExternalNative: true`, non-command → `null`); rendered `data-testid="tool-card-command-backend"` (highlighted `text-warn` for external native) and `data-testid="tool-card-command-dir"` (`目录：...`) in `ToolCard.tsx` while keeping raw input/output folding unchanged; added unit & component tests for all 3 shapes, legacy records, and non-command tools.
- **Outer Agent Completion (Task 2.4 + Interrupt Priority Fix)**:
  - **2.4**: Fixed `scripts/capture_windows_release_window.ps1` (`Main(uint pid)` → `FindMain(uint pid)` + line 42 + explicit C# 5 `uint owner = 0; Rect r = new Rect();`); passed `-CargoTargetDirectory (Join-Path $env:GITHUB_WORKSPACE 'rust/target')` in `.github/workflows/windows-release.yml` and added `-CargoTargetDirectory` YAML contract assertion to `scripts/test_windows_release_packaging.ps1`; cleaned the 3 resolved entries from `Docs/known-bugs.md`.
  - **Priority `desktop.alert` Fix (Triggered During Acceptance, Fixed & Verified Before Resuming)**:
    - During K2 acceptance, `DesktopMonitor` caught a real `desktop.alert` (`System.ObjectDisposedException: Cannot access a disposed object. Object name: 'AliasAgent.Desktop.MainForm'` at `ShellApplication.cs:529`).
    - Root cause: When `core.shutdown` completed during `InitializeWebView2Async`, `AttachCoreCrashHandler(launcher)` synchronously detected the clean shutdown signal and ran `ExitAsync()` to completion (setting `_exitRequested = true` and closing/disposing `_form`), after which `ShowWindowAfterReadyAsync` lacked an `_exitRequested || _form.IsDisposed` guard before calling `_form.Show()`.
    - Fixed `shell/AliasAgent.Desktop/ShellApplication.cs` (`ShowWindowAfterReadyAsync` guards right after `InitializeWebView2Async` and right after `AttachCoreCrashHandler`) and added regression test `CoreShutdownDuringStartupDoesNotShowDisposedMainForm` in `shell/test/AliasAgent.Desktop.Tests/CoreCrashHandlingTests.cs`.

## 2. Full Engineering Regression (Task 3.1)
- **C++ Sidecar Release & Catch2 `~[live]`**: Built Release `sidecar.dll` (`build/dev-native/164e032d251f8792de01c107fdd5897a7e3850f3e04c0d3277de228a4a21ee4a`) & `sidecar_tests.exe`; `sidecar_tests.exe '~[live]'` → **All tests passed (6619 assertions in 445 test cases)**.
- **Web (`web/`)**: `npx tsc --noEmit && npm run build && npm test` → **68 passed (68), 762 passed (762)**, 0 errors.
- **Windows Release Packaging & Workflow Contract**: `scripts/test_windows_release_packaging.ps1` → **ALL PASS** (including new `-CargoTargetDirectory` check; read-only `1.8.3` release strictly untouched `fingerprint=a24ededaa3e9bc162dd50ea69369d8f7e6317c65752abffe284a67e839c93c90`).
- **Desktop Shell C# (`shell/AliasAgent.Desktop.sln`)**: `dotnet test` → **210 passed / 0 failed / 0 skipped** (including `CoreShutdownDuringStartupDoesNotShowDisposedMainForm`).

## 3. Unique Dev Real-Path Acceptance (Task 4.1)
- **Binary & Data Root**: In-place rebuilt `E:\Projects\AliasAgent\shell\dist\AliasAgent.Desktop.exe` with synced Release `sidecar.dll` (`164e032d...`) and `web/dist`, running against `%USERPROFILE%\.aliasagent-dev` (port `16706`).
- **Startup Race Original-Trigger Re-Verification**: 2 consecutive trials sending immediate `core.shutdown` right after `core.ping` succeeded during WebView2 startup → `RACE_REPRO_TRIAL_1: exitCode=0 alerts=0`, `RACE_REPRO_TRIAL_2: exitCode=0 alerts=0`.
- **Gateway Group Real-Context Verification**:
  - Group: `实战·阶段K2真实验收-命令目录` (`groupId=32ca3ff6-868a-48cc-8eec-b4714c793a3a`), Work `W1197b619-46ef-4e1b-83ec-1559a41037d2` (`done`), Member `开发编码员` (`612ca100-22d0-4518-852e-fd9f86c59210`).
  - Verified directly via `group.view` + `message.query` (`privateMemberId=612ca100-22d0-4518-852e-fd9f86c59210`, `pageSize=60`):
    - `seq=4540` (`call_00_PubvHaY6mT2oaJUZviHT7392`): `grep_file({"max_results":50,"pattern":"commandBackendMeta","root":"web/src"})` → 16 matches in deterministic `rg --sort path` order (`chat/toolResult.test.ts` → `chat/toolResult.ts` → `components/ToolCard.tsx`).
    - `seq=4541` (`call_00_ET_TMpoQrsHlusP1zG2NzZ79681`): `run_command({"command":"node -v","workdir":"web"})` → `v22.20.0`.
- **Windows PowerShell 5.1 Real Window Screenshot**:
  - Executed repaired `scripts/capture_windows_release_window.ps1` directly under **Windows PowerShell `5.1.26100.10248`** against `AliasAgent.Desktop.exe` (`shellPid=43500`).
  - Saved & visually verified `E:\Projects\AliasAgent\build\history-review\stage-k2-dev-accept.png` (`270,280 bytes`), showing `AliasAgent 开发版`, group `实战·阶段K2真实验收-命令目录`, workspace `E:\Projects\AliasAgent`, and completed delivery.
- **Explicit Coverage Boundaries**:
  - `codex.auth.status` = `{"state":"signedOut"}` (no login initiated per unattended rules).
  - `ToolTurnGroup` defaults to collapsed with no CLI expand trigger and `AddMemberDialog` rapid-add/error-banner interaction has no UI-automation driver (forbidden by policy); both UI rendering & interaction contracts are covered by Vitest (`ToolCommandStatus.test.tsx`, `toolResult.test.ts`, `GroupView.test.tsx`).
- **Clean Teardown**: `CORE_SHUTDOWN={"ok":true}`, `SHUTDOWN: exitCode=0 alerts=0`, `PORT_16706_LISTEN=0`, zero chats deleted or hidden.

## 4. Independent Post-Review (Task 4.2)
- **Reviewer**: Independent `self` subagent `4c0d1085-2685-4808-ab4f-ef4d0f50338b` (read-only audit against actual workspace diffs, compiled test binaries, OpenSpec artifacts, regression catalog, and `stage-k2-dev-accept.png`).
- **Spot-Checks Verified**: `sidecar_tests.exe "[grep_file]"` (80 assertions / 18 cases), `vitest run` (`GroupView.test.tsx` 90/90, `toolResult.test.ts` 19/19, `ToolCommandStatus.test.tsx` 21/21), `test_windows_release_packaging.ps1` (ALL PASS, `1.8.3` untouched), `dotnet test` (`CoreCrashHandlingTests` 6/6), `openspec validate --strict`, `sync_regression_cases.py --check`, `check_native_sources.py`, `compaction_plan.rs` & `database.rs` zero diff, port `16706` free, 0 running processes.
- **Verdict**: **`VERDICT: PASS`** (zero blocking issues).
