# Design: Harden Desktop Shell, Web, and Mobile Contracts (Stage C2)

## 1. Desktop Shell Hardening

### 1.1 JSON-RPC `id`-Matched Frame Loop & Cap (`CoreReadinessProbe.cs`, `CoreShutdownSender.cs`)
- Both `CoreReadinessProbe.AttemptOnceAsync` (id `1`) and `CoreShutdownSender.RequestAsync` (id `1` / `2`) share a WebSocket receive loop bounded by `timeoutCts.Token` and a `65536`-byte per-message cap (`OversizedResponse` / `InvalidDataException`), calling `messageStream.SetLength(0)` at the start of every frame iteration so prior skipped notifications never accumulate toward the cap.
- Skip `WebSocketMessageType.Binary` frames safely; treat `WebSocketMessageType.Close` as `PeerClosed` / throw `WebSocketException`.
- On each complete UTF-8 text message, parse JSON and verify `root.ValueKind == JsonValueKind.Object`:
  - If `"id"` is missing or `null`: if `"error"` is present (e.g., JSON-RPC `-32700`), return `JsonRpcError` immediately; otherwise (server-pushed notification such as `agent.event` or `session.list.changed`), dispose the `JsonDocument` and continue reading the next frame until `timeoutCts` expires.
  - If `"id"` matches the integer request ID via `TryGetInt32(out var receivedId) && receivedId == expectedId`, return/inspect the response.
  - If `"id"` is present with a different value, ignore and continue reading.

### 1.2 Lock-Free Drop Reporting (`CoreOutputDrain.cs`)
- Replace `ReportDropsIfDueLocked()` (invoked from both `WriterLoop` sites — inside the idle `Monitor.Wait` loop and after writing a line) with `TakeDropReportLocked()` returning `string?`.
- On both paths, exit `lock (_gate)` before calling `TrySelfLog(report)` so slow or failing disk sinks never block `Enqueue()` on the stdout/stderr reader thread.

### 1.3 UI-Thread Balloon Marshalling, Tray Disposal & Process Cleanup (`ShellApplication.cs`, `CoreLauncher.cs`)
- In `ShellApplication.StartHealthMonitoring()`, marshal the `onConnectionOutage` call to `ShowBalloon(...)` through `_uiMarshaller.Post(() => ...)` (falling back to `DesktopAlert.Report` if `Post` returns `false`, matching `ReportRecovery`).
- In `ShellApplication.RefreshTrayMenu()`, capture `var previous = _tray.ContextMenuStrip;`, assign `_tray.ContextMenuStrip = menu;`, and dispose `previous` (if non-null and not same reference). Also dispose `_tray.ContextMenuStrip` when tearing down `_tray` in `ExitAsync()` and `RecycleAfterWebView2FailureAsync()`.
- In `CoreLauncher.StopAsync()`, once `report.Exited == true`: await `Task.WhenAll(_pumps)` with a short bounded timeout (e.g. `1000ms`), then call `FinishDrainAsync()`, then clear `Process = null` **before** calling `process.Dispose()` (so external callers inspecting `_launcher?.Process is { HasExited: false }` never hit `ObjectDisposedException`).

### 1.4 Non-Blocking Async Netstat Drain (`IncidentRecorder.cs`)
- Make `CaptureAsync` truly `async Task<IncidentEvidence>`, awaiting `WriteSnapshotAsync(snapshotPath, context, cancellationToken)` -> `RunNetstatAsync(port, pid, cancellationToken)`.
- Keep `public IncidentStepResult WriteSnapshot(string path, IncidentContext context)` as a thin sync compatibility wrapper calling `WriteSnapshotAsync(path, context, CancellationToken.None).GetAwaiter().GetResult()`.
- In `RunNetstatAsync`, start `netstat.exe -ano` with redirected stdout/stderr, start `StandardOutput.ReadToEndAsync()` and `StandardError.ReadToEndAsync()` concurrently, wait up to 5 seconds (`CancellationTokenSource.CreateLinkedTokenSource` + `CancelAfter(5000)`), and on timeout kill the process (`try { process.Kill(entireProcessTree: true); } catch {}`) without hanging recovery.

### 1.5 `SafeHandle` JobObject (`JobObject.cs`)
- Introduce `private sealed class SafeJobHandle : SafeHandleZeroOrMinusOneIsInvalid` whose `ReleaseHandle()` calls `CloseHandle(handle)`.
- Replace raw `IntPtr _handle` and `bool _disposed` with `SafeJobHandle _handle` passed directly to P/Invoke (`SetInformationJobObject`, `AssignProcessToJobObject`, `QueryInformationJobObject`, `QueryProcessIdList`, `IsProcessInJob`, `TerminateJobObject`). Check `_handle.IsClosed || _handle.IsInvalid` cleanly before calling Win32 APIs so concurrent `Dispose()` never causes handle reuse or double-close.

## 2. Mobile & Cross-Client Protocol Alignment

### 2.1 Rust Mobile RPC Gate & Catalog Metadata (`rust/core-host/src/native/rpc.rs`, `methods.json`, `rust-core-transport`)
- Add `"group.task.get"` and `"videoAnalysis.setDefault"` to `check_mobile`'s allowlist.
- Enforce a dedicated guard for `"group.task.get"` on mobile: require `params["publicOnly"] == true`, otherwise return `RpcError::invalid("移动端仅允许读取公开任务过程")` (`-32602`).
- Update `openspec/specs/rust-core-transport/spec.md` (`Requirement: Rust 配对传输保留远程应用能力及权限`) so main specs consistently allow mobile `group.task.get` only with `publicOnly: true` while keeping full receipt queries desktop-only.
- Update `rust/core-host/src/bin/aliasagent/methods.json` for `videoAnalysis.setDefault` to remove the stale desktop-only condition (`"仅限本机设置已授权的视觉模型"`), aligning it with `videoGeneration.setDefault` and `imageGeneration.setDefault`.

### 2.2 Web Protocol Sync & Optional Request Timeout (`web/src/protocol.ts`)
- Sync `GROUP_RPC_METHODS` with the exact 30 core-routed `group.*` RPC methods exposed by `rust/core-host/src/native/rpc.rs` (adding the 16 missing methods: `group.create.status`, `group.task.get`, `group.work.list`, `group.work.get`, `group.work.cancel`, `group.work.resolve`, `group.work.policy`, `group.work.trust`, `group.child.create`, `group.parent.set`, `group.participant.grant`, `group.participant.revoke`, `group.owner.transfer`, `group.delegation.get`, `group.draft.attachVideo`, `group.workspaceDirectories`; excluding CLI-only helper `group.draft.importVideo` and unrouted `group.external.send`), and update the exact list assertion in `web/src/protocol.test.ts`.
- Add optional `options?: { timeoutMs?: number }` to `RpcClient.request(...)`: when `timeoutMs` is a positive finite number, schedule a timer that removes the pending entry and rejects with a timeout `Error`, clearing the timer on resolve, reject, or `close()`. Leave default `timeoutMs` unset so long-running core requests are never prematurely timed out.

### 2.3 Android File Chooser & WebView Lifecycle (`ImageSelection.kt`, `MainActivity.kt`)
- Extend `ImageSelection` with `enum class Kind { IMAGE, MEDIA }`, `classifyRequest(types: Array<String>, mode: Int): Kind?`, and `acceptsResult(kind: Kind, scheme: String?, mimeType: String?): Boolean` (keeping `acceptsRequest(types, mode)` and `acceptsResult(scheme, mimeType)` backward-compatible):
  - Trim & lowercase every entry in `acceptTypes` and reject empty arrays or blank entries (`[""]`).
  - `Kind.IMAGE`: single entry `"image/*"` → `Intent.type = "image/*"`, accepts `content://` with `image/*`.
  - `Kind.MEDIA`: non-empty entries all drawn from `{ "video/mp4", ".mp4", "audio/wav", "audio/x-wav", ".wav", "audio/flac", ".flac", "audio/mpeg", ".mp3", "audio/*", "video/*" }` (strictly rejecting `*/*`, `text/plain`, `application/octet-stream`, or mixed unsupported types) → `Intent.type = "*/*"` with `Intent.EXTRA_MIME_TYPES = arrayOf("video/mp4", "audio/*")`, accepts `content://` with `video/mp4` or `audio/*`.
- In `MainActivity.kt`:
  - Track `private var imageRequestKind: ImageSelection.Kind? = null` alongside `imageRequestActive` and validate `selectedImages(data, kind)` strictly against the active request's `Kind`.
  - Do NOT restore `imageRequestActive = true` from `savedInstanceState` in `onCreate` (since `imageResult` cannot survive Activity recreation); always reset `imageRequestActive = false; imageRequestKind = null` in `onCreate`, `onActivityResult`, and `cancelPageInteractions()`.
  - In `onRenderProcessGone(view, detail)`: if `previousPage === view`, destroy & null `previousPage` cleanly; if `browser === view`, call `showFailure(...)`; return `true`.

## 3. Web Rendering Performance & Memory/State Hygiene

### 3.1 `ReferenceHtmlPreview.tsx` `<StrictMode>` & Worker Lifecycle
- Remove `{ once: true }` from the `workerContainer` bootstrap listener.
- Track `let activeWorker = null; let activeUrl = null; let activePort = null;` in the bootstrap script: on `{ dispose: true }` or a new init message, terminate `activeWorker`, revoke `activeUrl` (`URL.revokeObjectURL`), and close `activePort`.
- Capture `const containerWindow = container.current.contentWindow;` inside `useEffect` and send `try { containerWindow.postMessage({ dispose: true }, '*'); } catch {}` during `useEffect` cleanup before closing `port1`.

### 3.2 `ChatMarkdown.tsx` & `GroupView.tsx` Keystroke Isolation + Virtualization
- In `ChatMarkdown.tsx`:
  - Hoist static `urlTransform` and `img` fallback renderer out of render.
  - Memoize `remarkPlugins` with `useMemo` keyed on `[text, preserveLineBreaks]` and `mergedComponents` with `useMemo` keyed on `[components]`.
  - Wrap `ChatMarkdown` in `React.memo` with a custom equality comparator checking `text`, `preserveLineBreaks`, `components`, `rehypePlugins`, `scope?.seq`, and `scope?.memberId` by value (so inline `scope={{ seq }}` props never defeat memoization).
- In `GroupView.tsx` & `workspaceEditor.ts`:
  - Move `useSyncExternalStore(groupDraftStore.subscribe, groupDraftStore.getSnapshot)`, `useVideoDraft`, and the sent-video draft reconciliation effect out of `GroupView` into a dedicated `GroupComposerBar` child component (exposing a stable `composerRef` for external mention/video-attach actions from the timeline/members panel) so typing in the composer NEVER re-renders `GroupView` or the rendered timeline.
  - Virtualize `publicRows` with `@tanstack/react-virtual` (`useVirtualizer`) ONLY when the scroll container has a real measured height (`clientHeight > 0`), keeping all rows mounted in jsdom (`clientHeight === 0`) so existing unit tests keep passing unchanged.
  - Expose `data-first-seq`, `data-last-seq`, and `data-loaded-count` on `[data-testid="group-timeline"]` and read them in `web/src/workspaceEditor.ts:220-226` (falling back to DOM `[data-seq]` query) so `workspace.inspect({ target: 'groupComposer' })` remains exact even when off-screen rows are virtualized.
  - When `jump` (`[data-seq]`), `revealSend` (`[data-process-send]`), or `restoreTimelineAnchor` (`[data-timeline-key]`) targets a row present in `publicRows` that is currently unmounted by virtualization, call `virtualizer.scrollToIndex(index, { align: 'center' })` first so the row mounts and scrolls into view cleanly.

### 3.3 `App.tsx`, `sendTracker.ts`, `usePrivateHistory.ts`
- `App.tsx`:
  - In `client.onStatus`, increment `profileRequest.current++` and `groupOptionsRequest.current++` (matching `templateRequest.current++`), and guard `loadProfile()` and `loadGroupOptions()` with those request generation counters.
  - When `initialize(generation)` fails on desktop (`!remoteMobile`), reset `verifiedStorage.current = null`, `atomicCreation.current = false`, `setCreationReady(false)`, set status `'reconnecting'`, keep `setError(errorText(error))`, and schedule a bounded retry (`3000ms`), cancelled on status change or unmount.
  - Enforce a bounded LRU cap (`MAX_ATTACHMENT_DATA_URLS = 128`) on `attachmentDataUrls`, exempting active avatar paths (`avatarPathsRef.current`) so avatars never revert to identicons; delete evicted paths from `requestedAttachments.current` so scrolled-back chat images reload cleanly.
- `sendTracker.ts`:
  - Stamp `updatedAt: Date.now()` when a `TrackedSend` enters a terminal phase and prune oldest terminal records beyond `MAX_TERMINAL_RECORDS = 100` (from both `this.records` and `localStorage`) on startup and terminal updates, never evicting active/in-flight sends.
- `usePrivateHistory.ts`:
  - Store the latest `Slice` in a `sliceRef` synchronized with `setSlice` and key resets, track the active load mode (`'tail' | 'older'`), and split `useEffect` so `ticket.current` is cleared ONLY on `[client, key, enabled]` change or unmount — never on `revision` change.
  - When `revision` changes while an older-page `more()` request is in flight, mark `pendingTailRefresh.current = true` and trigger a follow-up tail refresh after the older-page fetch completes, reading from `sliceRef.current` so newly fetched older rows are never clobbered.
