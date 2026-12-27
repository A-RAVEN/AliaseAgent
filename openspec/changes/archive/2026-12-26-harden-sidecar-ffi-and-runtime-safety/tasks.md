## 1. Proposal & Pre-Review

- [x] 1.1 Independent read-only pre-review of `proposal.md`, `design.md`, 8 delta specs, and `tasks.md` against current C++ sidecar and Rust gateway code; resolve all blocking findings (B1–B5) and re-verify PASS before editing code.

## 2. FFI Exception Safety, Atomic Entry, JSON/UTF-8 Resilience & Workspace Paths

- [x] 2.1 Wrap all remaining unguarded context exports and outer handle wrappers (`glob_file`, `grep_file`, `read_image`, `read_clipboard_image`, `list_dir`, `create_context_json`, `dispose_context_json`, `set_workspace`, `get_workspace`, `send_message`, `cancel_request`, handle wrappers) in `guarded(...)` in `sidecar/src/context_api.cpp`, and add atomic/locked `Context::try_enter()` in `context.h`/`.cpp` to eliminate the `resolve_handle` → `Lease` disposal TOCTOU.
- [x] 2.2 Catch `nlohmann::json::exception` (not just `parse_error`), handle `null` optional params safely, add `.is_string()` check on `msg["type"]` in `grep_file`, and serialize with `error_handler_t::replace` in `grep_file`, `glob_file`, `list_dir`, and diagnostic/error paths across `sidecar/src/tools.cpp` (**strictly preserving `read_file`'s UTF-8 rejection guardrail**).
- [x] 2.3 Fix `tools.cpp::is_within_workspace` on Windows for case-insensitive matching and drive roots (e.g., `E:/` with `ws.back() == '/'` boundary).
- [x] 2.4 Add `subprocess::wide_to_utf8` in `sidecar/src/subprocess.h`/`.cpp` and replace residual `*A` / narrow Win32 calls with `*W` / wide equivalents: `GetEnvironmentVariableA` in `command_tool.cpp::resolve_powershell()`, `CreateJobObjectA`/`GetModuleFileNameA`/`GetFileAttributesA` in `browser.cpp`, and `GetModuleHandleExA`/`GetModuleFileNameA`/narrow `fopen` in `web_fetch.cpp::resolve_script_path()`.

## 3. Browser Worker, Subprocess & Gateway Safety

- [x] 3.1 Fix `sidecar/src/browser.cpp::stop_worker()` to terminate worker & descendant tree before joining `g_stderr_thread` (closing `g_proc` strictly after `join()`, and never acquiring `g_lifecycle_mutex`/`g_cmd_mutex` inside `stop_worker()`), add `PROC_THREAD_ATTRIBUTE_HANDLE_LIST` & partial pipe cleanup in `start_worker()`, lock `g_lifecycle_mutex` in `shutdown_worker_atexit()`, and synchronize `browser_available()` under a dedicated `g_probe_mutex` with cached verified Python binary.
- [x] 3.2 Fix `sidecar/src/subprocess.cpp` to close all partially created pipe handles/fds on error (Windows & POSIX) and use bounded progressive backoff instead of tight `Sleep(1)` spin.
- [x] 3.3 Fix `sidecar/src/model_gateway.cpp` (EOF trailing-line flush, RAII callback/cancel cleanup on all exit paths, lock-free/try_lock `dump_ffi_ring_buffer()`) and add `std::atomic_flag` reentrancy guard in `sidecar/src/crash_handler.cpp`.

## 4. Network Tools (OpenAI Transport, Web Fetch SSRF, Search Provider) & Spill

- [x] 4.1 Fix `sidecar/src/openai_transport.cpp`/`.h` (`json::exception` & type checks in `parse_openai_event`/`build_openai_request`, `"data:"` with optional space, eliminate `curl_slist` leak by returning/freeing owned headers cleanly across `kimi_search.cpp` and `sidecar/test/search_provider_test.cpp`) and harden `json::exception` + `.is_string()` in `kimi_search.cpp`, `zhipuai_search.cpp`, `searxng_search.cpp`.
- [x] 4.2 Fix `sidecar/src/web_fetch.cpp` (unconditional pre-flight authority parsing before both crawl4ai and curl paths: strip `userinfo@`, reject `\`, preserve IPv6 `[...]`, block `::/128`; cap decompressed bytes in `fetch_write_callback` and map overflow `CURLE_WRITE_ERROR` to `describe_fetch_size_rejection(CURLE_FILESIZE_EXCEEDED, -1, url)`; strip attributed `<script ...>`/`<style ...>` tags; reuse cached verified Python binary).
- [x] 4.3 Fix `sidecar/src/search_provider.cpp` (snapshot providers under `g_dispatch_mutex` and keep `std::future` teardown outside the lock; extract reusable `apply_search_config_json` with `.is_string()` guards; validate request field types; serialize with `error_handler_t::replace`), guarantee `curl_global_init` via `std::call_once`, and cache `Arc<Library>` by canonical DLL path in `rust/core-host/src/gateway.rs`.
- [x] 4.4 Fix `sidecar/src/spill.cpp` (dynamic `how` formatting without 256-byte cap; `uint64_t` overflow-safe `offset`/`limit` & `preview * 2` bounds strictly returning `ok:false` out-of-range error; seek + streaming slice read with 1-byte UTF-8 end-boundary lookahead).

## 5. Engineering Regressions, Real Dev Verification & Independent Post-Review

- [x] 5.1 Add Catch2 unit/integration tests in `sidecar/test/` and Rust real-DLL tests covering:
  - `grep_file`/`glob_file`/`list_dir` on GBK non-UTF-8 bytes & `null` optional params (plus verify existing `read_file` strict UTF-8 rejection test stays green);
  - `context_api` disposal TOCTOU (`try_enter()` rejects entering a disposing context);
  - Windows case-insensitive & drive-root (`E:/`) `is_within_workspace`;
  - `browser::stop_worker()` against a testable hung child process that ignores stdin EOF and holds stderr open (proving no deadlock);
  - `openai_transport` malformed JSON field types, `"data:"` without space, and `curl_slist` ownership cleanup;
  - `web_fetch` unconditional pre-flight SSRF (`http://example.com@127.0.0.1/`, `http://127.0.0.1\@example.com/`, `http://[::1]/`, `http://[::]/`), decompressed size cap returning limit+URL via `describe_fetch_size_rejection`, `<script type="text/javascript">` stripping;
  - `search_provider` concurrent non-blocking dispatch while slow provider blocks (unblocked via `std::promise` to avoid test hang), reusable `apply_search_config_json` bad field types, and `dispatch_web_search` bad request field types (`query: null`, `max_results: "x"`);
  - `spill` long group path `how` non-truncation (> 256 bytes), `INT64_MAX` `offset`/`limit` & `preview_chars` overflow returning `ok:false` out-of-range error, and sliced streaming read with UTF-8 boundary check;
  - `model_gateway` EOF trailing-line flush without `\n`;
  - Rust `gateway.rs`: run real-DLL tests with `ALIASAGENT_TEST_GATEWAY_DLL` and `-- --ignored`, plus assert repeated `Gateway::open`/drop reuses cached `Arc<Library>`.
- [x] 5.2 Rebuild `sidecar.dll` in-place (`cmake --build` + `scripts/sync_sidecar_dll.ps1`) and rebuild `aliasagent-core.exe`; verify loaded binary & DLL version on the unique dev build (`shell/dist/AliasAgent.Desktop.exe --profile dev`, monitored stderr `ALERTS=0`). Using official CLI (`group.create` + `group.send`) in a dedicated acceptance group (retaining the new group, leaving existing user chats untouched), verify through real original context (`group.view` + `message.query(privateMemberId)` + `tool.detail`) that `grep_file` on a non-UTF-8 GBK file in workspace returns valid JSON without crashing the core; check `.aliasagent-dev` search backend / `web_fetch` catalog availability and verify `web_fetch` SSRF rejection (`http://example.com@127.0.0.1/`) through real dev model if `web_fetch` is declared in catalog (or explicitly document the `catalog.rs` search-backend gate while proving `web_fetch` SSRF via real `sidecar.dll` tests).
- [x] 5.3 Independent read-only post-review of actual code diffs, Catch2/Rust real-DLL test outputs, and dev CLI original records; resolve any blocking findings, run `python scripts/sync_regression_cases.py` then `python scripts/sync_regression_cases.py --check`, verify `openspec validate --strict` and `python scripts/check_native_sources.py`, and archive cleanly.
