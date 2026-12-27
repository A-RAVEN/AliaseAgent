# Proposal: Harden Desktop Shell, Web, and Mobile Contracts (Stage C2)

## Why

The 2026-12-26 full-repository audit (RoadMap Stage C2) identified deterministic runtime bugs, protocol mismatches, resource leaks, and UI stalls across the Windows desktop shell, Rust mobile RPC gate, Web client, and Android client:

1. **Desktop shell false outages & blocking/handle bugs**: `CoreReadinessProbe` and `CoreShutdownSender` read only the first WebSocket frame without matching JSON-RPC `id`, so server-pushed `agent.event` notifications cause false `Rpc.UnexpectedResponse` watchdog failures (observed live in `desktop-shell.log`) and missed shutdown acknowledgements; `CoreShutdownSender` lacks a message size cap; `CoreOutputDrain` performs disk I/O (`TrySelfLog`) while holding `_gate`, risking stdout/stderr backpressure; `ShellApplication.onConnectionOutage` invokes WinForms `ShowBalloon` from the watchdog background thread; `RefreshTrayMenu` leaks every replaced `ContextMenuStrip`; `CoreLauncher` never disposes exited `Process` handles; `IncidentRecorder.RunNetstat` synchronously blocks on `StandardOutput.ReadToEnd()` before `WaitForExit(5000)`; and `JobObject` uses a raw `IntPtr` without `SafeHandle` concurrency protection.
2. **Mobile & cross-client protocol drift**: `rust/core-host/src/native/rpc.rs::check_mobile` rejects `group.task.get` (`GroupProcessRow.tsx`) and `videoAnalysis.setDefault` (`ProvidersPage.tsx`) with `-32601` even though mobile Web UI calls both; `web/src/protocol.ts::GROUP_RPC_METHODS` omits 16+ registered `group.*` methods and `RpcClient.request` lacks optional caller-bounded timeout support; Android `ImageSelection.kt` silently rejects audio/video file picker requests (`video/mp4,.mp4,.wav,.flac,.mp3`), and `MainActivity.kt` ignores `previousPage` in `onRenderProcessGone` and can wedge `imageRequestActive` across recreation/cancellation.
3. **Web rendering stalls & memory/state leaks**: `ReferenceHtmlPreview.tsx` registers `{ once: true }` on the worker iframe, breaking under React `<StrictMode>` and leaking Web Workers / Blob URLs; `GroupView.tsx` subscribes the entire view (including the public timeline) to `draftStore` so every keystroke re-renders all messages while `ChatMarkdown.tsx` allocates a new `remarkPlugins` array per render and the timeline lacks virtualization; `App.tsx` never retries desktop `initialize()` failures, lacks generation guards on `loadProfile`/`loadGroupOptions`, and caches `attachmentDataUrls` unboundedly; `sendTracker.ts` never prunes old terminal sends from memory/`localStorage`; and `usePrivateHistory.ts` aborts in-flight older-page pagination whenever an unrelated new group message bumps `revision`.

## What Changes

- **Desktop Shell (`shell/AliasAgent.Desktop/`)**:
  - Skip server-pushed notifications and match JSON-RPC `id` in `CoreReadinessProbe` and `CoreShutdownSender`, enforcing a 64 KiB frame/message cap on both.
  - Move `CoreOutputDrain` drop-report I/O (`TrySelfLog`) outside `_gate`.
  - Marshal `ShellApplication` `onConnectionOutage` balloon notifications to the UI thread, dispose replaced `ContextMenuStrip` instances in `RefreshTrayMenu`, and dispose exited `Process` handles cleanly in `CoreLauncher`.
  - Make `IncidentRecorder.RunNetstat` drain stdout/stderr asynchronously with a bounded 5s timeout and kill-on-timeout.
  - Wrap `JobObject` Win32 handle in a `SafeHandleZeroOrMinusOneIsInvalid` (`SafeJobHandle`).
- **Mobile & Cross-Client Protocol (`rust/core-host/src/native/rpc.rs`, `web/src/protocol.ts`, `android/`)**:
  - Allow mobile `group.task.get` when `publicOnly == true` (rejecting non-`publicOnly` calls with `-32602`) and allow mobile `videoAnalysis.setDefault` (matching existing `videoGeneration.setDefault` / `imageGeneration.setDefault`).
  - Sync `GROUP_RPC_METHODS` in `web/src/protocol.ts` with the exact 30 core-routed `group.*` methods in `rpc.rs` (adding the 16 missing methods, excluding CLI-only helper `group.draft.importVideo`) and add optional `timeoutMs` support to `RpcClient.request` (defaulting to unbounded for long streaming/upload ops).
  - Update Android `ImageSelection.kt` and `MainActivity.kt` to allow audio/video picker requests (`video/mp4,.mp4,.wav,.flac,.mp3`) alongside images while rejecting arbitrary `*/*` / non-media types, clean up `previousPage` in `onRenderProcessGone`, and reset `imageRequestActive` when no live callback exists.
- **Web Rendering & Memory Safety (`web/src/`)**:
  - Replace `{ once: true }` in `ReferenceHtmlPreview.tsx` with explicit worker teardown/replacement and cleanup signaling.
  - Memoize `ChatMarkdown` (`React.memo` + `useMemo` `remarkPlugins`), isolate `GroupView.tsx` composer draft subscription from timeline rendering, and add `@tanstack/react-virtual` virtualization for long group timelines (preserving `data-timeline-key` anchor restoration and jsdom test compatibility).
  - Add desktop `initialize()` retry, generation guards for `loadProfile`/`loadGroupOptions`, and bounded LRU eviction for `attachmentDataUrls` in `App.tsx`; prune old terminal records in `sendTracker.ts`; prevent unrelated `revision` updates from cancelling active older-page pagination in `usePrivateHistory.ts`.

## Impact

- Affected specs: `desktop-shell`, `mobile-remote-access`, `rust-core-transport`, `android-mobile-client`, `chat-reference-preview`, `web-chat-screen`, `web-management-ui`.
- No overlap with any remaining open Stage B changes.
- Honest platform boundary: Android changes are verified via local JVM/Gradle unit tests (`./gradlew testDebugUnitTest`); physical Android phone GUI testing is explicitly blocked/untested in this unattended PC-only run.
