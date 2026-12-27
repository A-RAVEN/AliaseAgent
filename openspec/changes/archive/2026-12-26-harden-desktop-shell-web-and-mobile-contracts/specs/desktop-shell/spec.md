## ADDED Requirements

### Requirement: JSON-RPC id-matched probing, lock-free output drain, safe handles, and async incident capture
The desktop shell SHALL ignore server-pushed WebSocket notifications (such as `agent.event`) when waiting for `core.ping` (`CoreReadinessProbe`) or `core.shutdown` (`CoreShutdownSender`) responses by matching the JSON-RPC `id` and enforcing a 64 KiB response size cap on both probes. `CoreOutputDrain` SHALL execute drop-report disk writes outside `_gate` so slow or failing log sinks cannot block stdout/stderr `Enqueue()`. `ShellApplication` SHALL marshal connection-outage tray balloon notifications onto the UI thread via `UiThreadMarshaller`, SHALL dispose replaced `ContextMenuStrip` instances in `RefreshTrayMenu`, and `CoreLauncher` SHALL dispose exited `Process` handles. `IncidentRecorder.RunNetstat` SHALL drain stdout and stderr asynchronously with a bounded 5-second timeout, and `JobObject` SHALL manage its Win32 handle via a `SafeHandle` wrapper.

#### Scenario: Interleaved agent.event notification does not fail core.ping or core.shutdown
- **WHEN** the core pushes one or more `agent.event` JSON-RPC notifications over WebSocket before replying with `{"jsonrpc":"2.0","id":1,"result":{"ok":true}}` (or `id:2` for `core.shutdown`)
- **THEN** `CoreReadinessProbe` and `CoreShutdownSender` skip the notifications, match the response by `id`, and report success instead of `Rpc.UnexpectedResponse`.

#### Scenario: Slow drop-report sink does not block CoreOutputDrain.Enqueue
- **WHEN** `CoreOutputDrain` triggers a periodic drop report whose `selfLog` callback blocks on slow disk I/O
- **THEN** concurrent `Enqueue()` calls return immediately without waiting for `selfLog` to finish.
