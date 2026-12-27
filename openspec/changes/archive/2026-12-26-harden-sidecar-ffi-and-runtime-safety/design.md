# Design: Harden C++ Sidecar FFI, Concurrency, SSRF, Spill, and Path Safety

## 1. Cross-FFI Exception Safety, Atomic Context Entry, & UTF-8 Serialization

- Every `extern "C"` and context-scoped export in `sidecar/src/context_api.cpp` — including `glob_file`, `grep_file`, `read_image`, `read_clipboard_image`, `list_dir`, `create_context_json`, `dispose_context_json`, `set_workspace`, `get_workspace`, `send_message`, `cancel_request`, and the outer handle wrappers — MUST execute inside `guarded(slot, what, [&] { ... })` so no C++ exception can cross the ABI boundary and call `std::terminate`.
- **Closing `resolve_handle` → `Lease` TOCTOU**: Add an atomic/mutex-guarded `bool Context::try_enter()` that increments `in_flight_` only when `!disposing_` (returning `false` if disposal has already begun). `Lease` (or a `try_acquire_lease(handle)` helper) acquires `shared_ptr<Context>` and calls `try_enter()` atomically before running any tool, ensuring `dispose_context_json` cannot observe `in_flight_ == 0` while a newly resolved handle is about to enter.
- In `sidecar/src/tools.cpp`, replace `catch (const json::parse_error&)` with `catch (const json::exception&)` in all tool entry points (`read_file`, `write_file`, `edit_file`, `list_dir`, `glob_file`, `grep_file`, `read_image`, `read_clipboard_image`), check `.is_string()` on `msg["type"]` in `grep_file` (`on_stdout_chunk`), and validate optional parameter types before `.get<T>()` (treating explicit `null` as omitted/default where optional or returning structured `{ok:false, error}`).
- **Strict `read_file` exemption**: `read_file` MUST keep its strict UTF-8 rejection (`resp.dump()` catching `json::type_error` → `"Cannot read file: expected valid UTF-8 text"` without calling `record_observation`), preserving `sidecar/test/tool_execution_test.cpp`'s non-UTF-8 edit-protection guardrail. Apply `dump(-1, ' ', false, nlohmann::json::error_handler_t::replace)` to `grep_file`, `glob_file` (including stderr/exit-2 error paths), `list_dir` (switching from raw `json_escape` to sanitized JSON serialization), and diagnostic/error responses so GBK or invalid UTF-8 bytes never crash the process.

## 2. Browser Worker Teardown, Lock Hierarchy & Handle Isolation (`sidecar/src/browser.cpp`)

- **Lock discipline**: Preserve the existing lock hierarchy `g_lifecycle_mutex` → `g_cmd_mutex`. Because `stop_worker()` is called both while holding only `g_lifecycle_mutex` (`start_worker`, `reset_session`) and while holding `g_lifecycle_mutex` + `g_cmd_mutex` (`send_command_locked`), `stop_worker()` itself MUST NEVER acquire `g_lifecycle_mutex` or `g_cmd_mutex`. Instead, `shutdown_worker_atexit()` acquires `g_lifecycle_mutex` before calling `stop_worker()`.
- **`stop_worker()` ordering**:
  1. Set `g_alive = false`.
  2. Close `g_stdin_wr` to signal graceful EOF.
  3. If `g_proc` is valid, wait briefly (e.g., 500 ms) for graceful exit; if still running, sweep descendant processes (`terminate_descendant_processes(GetProcessId(g_proc))`), terminate via `TerminateJobObject` / `TerminateProcess`, and `WaitForSingleObject(g_proc, 2000)`.
  4. **After** the worker & descendants are terminated (guaranteeing stderr write ends are closed), join `g_stderr_thread`.
  5. **Only after** `g_stderr_thread.join()` completes (since `stderr_drain` reads `g_proc` via `worker_running()`), close `g_proc` and null it out along with `g_stdout_rd`, `g_stderr_rd`, `g_job`.
- **Testable hung-worker seam**: Expose an internal test hook / helper (e.g., `browser::stop_worker_handles_for_test` or configurable worker launch hook) allowing Catch2 tests to spawn a child process that ignores stdin EOF while holding stderr open, verifying `stop_worker()` completes promptly without deadlocking.
- **`PROC_THREAD_ATTRIBUTE_HANDLE_LIST` & pipe cleanup in `start_worker()`**: Close all previously created pipes on any `CreatePipe` failure; use `STARTUPINFOEXW` + `InitializeProcThreadAttributeList` + `UpdateProcThreadAttribute(..., PROC_THREAD_ATTRIBUTE_HANDLE_LIST, handles, 3 * sizeof(HANDLE), ...)` with `EXTENDED_STARTUPINFO_PRESENT` so only `{hStdinRd, hStdOutWr, hStdErrWr}` are inherited.
- **Probe isolation & wide paths**: Guard `browser_available()` 60s probe state under a dedicated `g_probe_mutex` (never blocking `g_lifecycle_mutex`), cache the verified Python binary name, and replace `CreateJobObjectA`/`GetModuleFileNameA`/`GetFileAttributesA` with `*W` equivalents.

## 3. OpenAI Transport, Web Fetch SSRF, and Search Provider Concurrency

- **`sidecar/src/openai_transport.cpp` & search providers**:
  - In `parse_openai_event` (and `build_openai_request`, `kimi_search.cpp`, `zhipuai_search.cpp`, `searxng_search.cpp`), catch `const json::exception&` and validate `.is_string()` / `.is_object()` / `.is_number_integer()` before extracting fields.
  - Parse SSE data lines starting with `"data:"`, stripping one optional leading space after `:` per WHATWG SSE.
  - Fix the per-request `curl_slist` leak by returning/attaching owned headers via an out-parameter `curl_slist** out_headers` (or small RAII `OpenAICurlHandle` helper) and updating both `sidecar/src/kimi_search.cpp` and `sidecar/test/search_provider_test.cpp` to free `headers` cleanly.
- **`sidecar/src/web_fetch.cpp`**:
  - **Unconditional URL authority & SSRF pre-flight**: Run URL authority parsing and literal IPv4/IPv6/`localhost` SSRF validation **before** branching between crawl4ai and curl fallback (so machines without Python still enforce pre-flight checks). Reject embedded `\` (backslash), whitespace, or control characters in authority. Strip `userinfo@` by taking the substring after the **last** `@` in authority (blocking `http://allowed.com@127.0.0.1/`). If the remaining host starts with `[`, extract up to the matching `]` as the IPv6 literal (preventing `:` port stripping from truncating `[::1]` or `[::]`). Otherwise strip `:port` at the first `:`.
  - **`is_blocked_ipv6`**: Block `::/128` (all 16 bytes `0x00`) in addition to `::1/128`, `::ffff:0:0/96`, `64:ff9b::/96`, `fe80::/10`, and `fc00::/7`.
  - **Curl fallback decompressed size cap + error mapping**: Add `bool overflow = false;` to `FetchWriteCtx`. In `fetch_write_callback`, check `ctx->accumulated > static_cast<size_t>(kMaxResponseBytes) || total > static_cast<size_t>(kMaxResponseBytes) - ctx->accumulated`; on overflow set `ctx->overflow = true` and return `0` to abort transfer. In `web_fetch_impl`, when `res == CURLE_WRITE_ERROR && write_ctx.overflow`, map directly to `describe_fetch_size_rejection(CURLE_FILESIZE_EXCEEDED, -1, url)` so the error message preserves the required limit and URL wording. Update `openspec/specs/web-fetch/spec.md`'s `Curl fallback size protection` via `## MODIFIED Requirements`.
  - **`strip_html_tags`**: Track `bool tag_name_done = false;` upon first whitespace inside `<...>` so `<script type="text/javascript">` records `tag_name == "script"` and strips its body until `</script>`.
  - **Cached Python binary & wide paths**: Store the verified Python executable name in `PythonProbeState` during `probe_python_binaries()` (requiring `ret == 0`) so `run_crawl4ai_subprocess` reuses it without re-running `_popen`. Add `subprocess::wide_to_utf8` in `subprocess.h`/`.cpp` and use `GetModuleHandleExW` + `GetModuleFileNameW` + `runtime_paths::open_file` (replacing narrow `fopen`) in `resolve_script_path()`.
- **`sidecar/src/search_provider.cpp`, `curl_global_init`, & `rust/core-host/src/gateway.rs`**:
  - Guarantee `curl_global_init(CURL_GLOBAL_DEFAULT)` via a process-wide `std::call_once` before any curl usage in `web_fetch` / `search_provider` / `model_gateway`.
  - In `dispatch_web_search`, lock `g_dispatch_mutex` ONLY to snapshot providers/config (including `g_test_providers`/`g_test_mode_active`); run `std::async` and let `std::future` destruct **outside** `g_dispatch_mutex` so a timed-out provider never blocks concurrent callers.
  - Extract a testable helper `apply_search_config_json(const std::string&)` (bypassing the process-level `once_flag` in tests) with `.is_string()` checks on all config fields, validate request field types (`query`, `max_results`, `provider`) in `dispatch_web_search`, and serialize outputs with `dump(-1, ' ', false, json::error_handler_t::replace)`.
  - In `rust/core-host/src/gateway.rs`, cache loaded `Arc<Library>` instances by canonical DLL path in a static `OnceLock<Mutex<HashMap<PathBuf, Arc<Library>>>>` so repeated `Gateway::open`/drop cycles reuse the loaded DLL without `FreeLibrary` churn.

## 4. Spill, Workspace Boundary, Gateway EOF, Crash Lock Safety & Subprocess

- **`sidecar/src/spill.cpp`**:
  - Build `how` in `shape_stream` with `std::ostringstream` / `std::string` instead of `char how[256]` + `snprintf`.
  - In `int_field` and `read_request`, guard numeric extraction against out-of-range floats/integers, guard `preview * 2` against signed overflow (`preview > std::numeric_limits<long long>::max() / 2`), and check range bounds in `uint64_t`: `u_offset > u_total || u_limit > u_total - u_offset` → **strictly return `{"ok":false,"error":"读取区间越界：..."}`** (NEVER clamp or return empty success, preserving `tool-output-spill` and `ffi-bridge` specs).
  - Replace full-file read in `read_request` with `_fseeki64`/`fseeko` to `u_offset` and read `u_limit + (u_offset + u_limit < u_total ? 1 : 0)` bytes (reading 1 lookahead byte when `end < total` to verify `is_char_start` at the end boundary, then trimming to `u_limit`, while handling growing in-flight spill files via actual `fread` byte count).
- **`sidecar/src/tools.cpp` (`is_within_workspace`)**:
  - Normalize `\` → `/`, strip trailing `/` except for Windows drive roots (`C:/`) or POSIX `/`, compare case-insensitively on `_WIN32`, and check boundary as `resolved.size() == ws.size() || ws.back() == '/' || resolved[ws.size()] == '/'`.
- **`sidecar/src/command_tool.cpp`**:
  - Replace `GetEnvironmentVariableA` in `resolve_powershell()` with `GetEnvironmentVariableW` + `subprocess::wide_to_utf8` so Unicode `PATH` / `ProgramFiles` entries resolve accurately.
- **`sidecar/src/model_gateway.cpp` & `sidecar/src/crash_handler.cpp`**:
  - Flush any non-empty `ctx.line_buf` at EOF after `curl_easy_perform` succeeds when the stream omits a trailing `\n`.
  - Add an RAII scope guard in `ModelGateway::execute` clearing callback slots (`on_chunk`, `on_tool_call`, `on_thinking`, `on_done`, `writer`, `on_upload`) and matching `cancel_request_id` on all exit paths.
  - Eliminate mutex acquisition in `model_gateway.cpp::dump_ffi_ring_buffer()` during crash handling (use lock-free/try_lock atomic snapshot without holding `g_ffi_ring_mutex` across `crash_log`), and add a `std::atomic_flag` reentrancy guard in `crash_handler.cpp` (skipping heap-allocating `crash_rotate_dumps` inside SEH crash paths).
- **`sidecar/src/subprocess.cpp`**:
  - Ensure partial pipe creation failures on both Windows and POSIX close all previously created handles/fds cleanly.
  - Replace fixed `Sleep(1)` spin loops with bounded progressive sleep (`1 ms -> 2 ms -> 5 ms -> 10 ms`).
