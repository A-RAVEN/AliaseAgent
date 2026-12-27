## ADDED Requirements

### Requirement: Complete FFI exception guard, atomic context entry, and UTF-8 replacement
All context-scoped FFI exports and outer handle wrappers in `sidecar/src/context_api.cpp` (including `glob_file`, `grep_file`, `read_image`, `read_clipboard_image`, `list_dir`, `create_context_json`, `dispose_context_json`, `set_workspace`, `get_workspace`, `send_message`, and `cancel_request`) SHALL execute inside `guarded(...)`. Context entry SHALL atomically reject entering a context once disposal has started (`Context::try_enter()`) so concurrent disposal cannot race with newly resolved handles. Tool JSON handlers SHALL catch `nlohmann::json::exception` and validate JSON field types; `grep_file`, `glob_file`, `list_dir`, and error/diagnostic serializers SHALL use `error_handler_t::replace` while `read_file` SHALL preserve its strict UTF-8 rejection guardrail.

#### Scenario: Non-UTF-8 file content and null optional parameter never terminate host
- **WHEN** `grep_file`, `glob_file`, or `list_dir` is invoked through the context FFI with a `null` optional parameter or encounters GBK / invalid UTF-8 bytes in matched lines or filenames
- **THEN** the FFI call returns valid UTF-8 JSON (replacing invalid bytes or returning structured `{ok: false, error}`) without throwing across the ABI or aborting the host process, while `read_file` on invalid UTF-8 bytes continues to return `ok: false` without recording an edit observation.

#### Scenario: Concurrent context disposal rejects late handle entry cleanly
- **WHEN** a context begins disposal (`disposing_ == true`) while another thread attempts to enter that context via handle resolution
- **THEN** `Context::try_enter()` refuses entry and returns `unknown_context` / `context_disposing` without racing on torn-down context resources.

### Requirement: Process-lifetime sidecar library reuse
`rust/core-host/src/gateway.rs` SHALL retain loaded `Arc<Library>` handles per canonical `sidecar.dll` path instead of unloading and reloading the DLL on every `Gateway::open` / drop cycle, preserving `curl_global_init` and static worker synchronization across requests.

#### Scenario: Repeated gateway creation reuses cached DLL handle
- **WHEN** multiple `Gateway` instances are opened and dropped sequentially against the same `sidecar.dll` path
- **THEN** the underlying DLL handle is reused from the process cache without repeated `FreeLibrary` teardown churn.
