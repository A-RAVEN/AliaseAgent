# Execution & Verification Record — Stage C2 (`harden-desktop-shell-web-and-mobile-contracts`)

## 1. Pre-Review
- Independent read-only pre-reviewer (`93acc554-fa23-4076-aea4-cb126d50939e`) audited `proposal.md`, `design.md`, 7 delta specs, and `tasks.md` against current source code and main specs; blocking findings B1–B5 + NB1–NB10 were resolved and re-verified **PASS** (`openspec validate harden-desktop-shell-web-and-mobile-contracts --strict` exit 0).

## 2. Engineering Regression Suites (All 4 Stacks Green)
1. **Desktop Shell xUnit** (`dotnet test shell/test/AliasAgent.Desktop.Tests --filter "...StageC2ShellHardeningTests|CoreReadinessProbeTests|CoreOutputDrainTests|CoreLauncherTests|JobTreeDrainTests|IncidentEvidenceTests|ShellRestartAndTrayTests"`):
   - **37/37 passed, 0 failed** (including all 9 tests in `StageC2ShellHardeningTests`).
   - Verified interleaved `agent.event` notification skipping + 64 KiB cap (`Rpc.OversizedResponse`) in `CoreReadinessProbe` & `CoreShutdownSender`, non-blocking `CoreOutputDrain.Enqueue` under slow `selfLog`, UI-marshalled outage balloon from a ThreadPool background thread & deferred UI-tick `RefreshTrayMenu` `ContextMenuStrip` disposal across a `ToolStripMenuItem.Click` unwind in `ShellApplication`, `CoreLauncher.StopAsync` clearing `Process = null` and closing the OS `SafeHandle`, multi-thread concurrent `JobObject` `SafeJobHandle` dispose safety, and async `IncidentRecorder` netstat drain.
2. **Rust Core & CLI Catalog** (`cargo test --manifest-path rust/core-host/Cargo.toml`):
   - `mobile_allows_public_group_task_get_and_video_analysis_default`: **PASS** (`group.task.get` with `publicOnly: true` allowed; missing/false/non-bool rejected `-32602`; `videoAnalysis.setDefault` allowed).
   - `cross_group_desktop_only`: **PASS**.
   - `--bin aliasagent` CLI catalog tests: **11/11 passed**.
3. **Android JVM Unit Tests** (`JAVA_HOME="C:\Program Files\Android\Android Studio\jbr" android/gradlew.bat testDebugUnitTest --no-daemon`):
   - **BUILD SUCCESSFUL** (`ImageSelectionTest` covering `Kind.IMAGE` and `Kind.MEDIA` audio/video requests & results, rejecting `*/*`, blank, and non-media MIME types; `MainActivity` `imageRequestKind` binding, `previousPage` crash disposal, and no `savedInstanceState` restoration of `imageRequestActive`).
4. **Web Build & Full Vitest Suite** (`npm --prefix web run build` & `npm --prefix web test`):
   - `tsc --noEmit && vite build`: **PASS** (`dist/index.html` + bundles built cleanly).
   - `vitest run`: **68/68 test files, 742/742 tests passed** (including `src/protocol.test.ts` 30-method `GROUP_RPC_METHODS` parity + `timeoutMs` rejection, and `src/stageC2Hardening.test.tsx` 8/8 tests covering `ReferenceHtmlPreview` `<StrictMode>` dispose cleanup, `ChatMarkdown` memoization with fresh inline `scope`, `GroupView` keystroke isolation via `GroupComposerBar`, `GroupView` virtualization (`VIRTUAL_TIMELINE_THRESHOLD = 40`, `clientHeight > 0`) + `workspaceEditor.ts` `data-first-seq`/`data-last-seq`/`data-loaded-count` + `scrollToIndex`, `SendTracker` terminal pruning past `100` with `updatedAt`, `usePrivateHistory` older-page pagination surviving `revision` ticks without clobbering older rows, `App.tsx` `insertBoundedAttachment` LRU eviction exempting avatars, and desktop `initialize()` retry).

## 3. Real Dev Build Verification (Unique Dev Build, In-Place Rebuild)
- **Pre-check**: Port `16706` free, no prior dev processes running; daily release (`--profile daily`, port `16705`) untouched.
- **Post-review fix & in-place re-publish**: Following independent post-review (`9361d4ac`), fixed `ShellApplication.RefreshTrayMenu` to defer `previousMenu.Dispose()` onto `_uiMarshaller.Post(...)` (plus `Application.Idle -= StartOnce` on `Dispose`) and added `if (!row) return null;` in `GroupView.tsx`, then rebuilt `web/dist` (`npm --prefix web run build`) and `E:\Projects\AliasAgent\shell\dist\AliasAgent.Desktop.exe` (`scripts\build_desktop_shell.ps1`) in-place (exit 0). Note: the live dev run exercised startup, WebView2 GUI rendering, `workspace.inspect`, `group.task.get(publicOnly: true)`, and CLI `core.shutdown`; tray menu click disposal is verified via the STA WinForms xUnit test (`ShellApplication_RefreshTrayMenu_DefersPreviousMenuDisposalAcrossClickUnwind`).
  - `npm --prefix web run build` → exit 0 (`E:\Projects\AliasAgent\web\dist`).
  - `cargo build --manifest-path rust\core-host\Cargo.toml --bins` → exit 0 (`E:\Projects\AliasAgent\rust\core-host\target\debug\aliasagent-core.exe`, `aliasagent.exe`).
  - `scripts\build_desktop_shell.ps1` → exit 0 (`E:\Projects\AliasAgent\shell\dist\AliasAgent.Desktop.exe`, native bundle `49c29a2fdaa4ce778b878ba7478c75fd832374bdc040fb3e8b36e7e5cdf073f2`).
- **Live monitored run**:
  - Shell PID `9444`: `E:\Projects\AliasAgent\shell\dist\AliasAgent.Desktop.exe --profile dev`
  - Core PID `27204`: `E:\Projects\AliasAgent\rust\core-host\target\debug\aliasagent-core.exe`
  - `core.ping`: `ok=true`, `profile="dev"`, `dataRoot="C:\\Users\\76956\\.aliasagent-dev"`.
  - Real GUI screenshot: `workspace.show` navigated to existing dev group `b74db99a-4726-4f95-a5ce-4197dd68fa35` (`Stage C1 Runtime Safety Acceptance`); non-interactive read-only screenshot captured at `build/history-review/stage-c2-dev-accept.png` (161,723 bytes) and visually verified (clean dark theme, timeline + collapsed process rows + member panel + new `GroupComposerBar`, zero error banners).
  - Live `workspace.inspect({ target: "groupComposer", id: "b74db99a-4726-4f95-a5ce-4197dd68fa35" })`: `{"matched":true,"firstSeq":3565,"lastSeq":3568,"loadedCount":3,"dirty":false,"viewportHeight":1210,...}` proving the new timeline seq metadata & `GroupComposerBar` DOM attributes live inside WebView2.
  - Live `group.task.get({ groupId: "60fbfc13-d0ae-41ed-a429-befd8df835c9", clientSendId: "stageb-b-1", publicOnly: true })`: returned `evidenceCompleteness: "complete"`, `status: "completed"`, public messages (`seq` 3542–3551), routing decisions, steps, tool summaries, and work events.
  - Graceful shutdown: `aliasagent.exe --profile dev call core.shutdown --empty` → `{"ok":true}`; `desktop-shell.log` confirmed `核心进程已退出（pid=27204，exit=0）`, `Job 进程树已退出（检查耗时 0ms）`, `KilledTree=False`, `壳退出（exit=0）`; port `16706` confirmed `RELEASED`; zero `desktop.alert` events and no `incidents` directory created.
  - Zero dev chats deleted or modified.

## 4. Explicit Limitations (Unattended PC-Only Run)
- **Physical Android Phone GUI**: Not verified on a physical Android device in this unattended PC-only run (per `AGENTS.md`, no physical phone confirmation was given). Android changes are verified by JVM unit tests (`android/gradlew.bat testDebugUnitTest`) and source/contract inspection only; physical Android media picker & WebView recovery remain explicitly pending a physical Android device test.
