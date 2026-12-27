# Execution Record — `harden-sidecar-ffi-and-runtime-safety`

## 1. Pre-Review
- Independent read-only pre-reviewer (`3c389796-47be-4138-b1a9-6d13da318cda`) flagged 5 blocking items (B1–B5) and 7 non-blocking items across `proposal.md`, `design.md`, `tasks.md`, and 8 delta specs.
- All findings resolved and re-verified **PASS** before implementation (`openspec validate harden-sidecar-ffi-and-runtime-safety --strict` passed; `python scripts/sync_regression_cases.py --check` passed).

## 2. Implemented Changes
- **FFI & Atomic Context Entry** (`sidecar/include/context.h`, `sidecar/src/context.cpp`, `sidecar/src/context_api.cpp`):
  - Added locked `Context::try_enter()` serialized under `idle_mutex_` with `try_mark_disposing()` / `enter()` / `leave()`.
  - Added `ScopedHandleLease` and wrapped all context exports and handle wrappers in `guarded(...)` (plus `try/catch` in `send_message` / `cancel_request`).
- **JSON/UTF-8 Resilience & Windows Workspace Paths** (`sidecar/src/tools.cpp`, `sidecar/src/subprocess.h`/`.cpp`, `sidecar/src/command_tool.cpp`):
  - Caught `nlohmann::json::exception` everywhere, handled `null` optional params safely, checked `msg["type"].is_string()` in `grep_file`, and serialized `grep_file`, `glob_file`, `list_dir`, and error/diagnostic payloads with `error_handler_t::replace`.
  - **Preserved** `read_file`'s strict UTF-8 rejection guardrail (`Cannot read file: expected valid UTF-8 text`).
  - Fixed `is_within_workspace` on Windows for case-insensitive matching and drive roots (`ws.back() == '/'`).
  - Added `subprocess::wide_to_utf8`, replaced `GetEnvironmentVariableA` in `command_tool.cpp::resolve_powershell()`, and replaced `*A`/narrow calls in `browser.cpp` and `web_fetch.cpp`.
- **Browser Worker, Subprocess, Gateway & Crash Handler** (`sidecar/src/browser.h`/`.cpp`, `sidecar/src/subprocess.cpp`, `sidecar/src/model_gateway.h`/`.cpp`, `sidecar/src/crash_handler.cpp`, `sidecar/src/sidecar_api.cpp`):
  - Fixed `browser.cpp::stop_worker()` to terminate worker & descendant tree before joining `g_stderr_thread`, keeping `g_proc` valid until after `join()`, locking `g_lifecycle_mutex` in `shutdown_worker_atexit()`, adding `g_probe_mutex` + cached verified Python binary in `browser_available()`, adding `PROC_THREAD_ATTRIBUTE_HANDLE_LIST` & partial pipe cleanup in `start_worker_argv()`, and exposing `stop_hung_child_for_tests()`.
  - Fixed `subprocess.cpp` partial pipe handle/fd cleanup and bounded progressive backoff (`1->2->5->10ms` with 5s cap).
  - Fixed `model_gateway.cpp`: extracted `process_sse_line()` with EOF trailing-line flush, RAII `ExecuteCleanup`, lock-free/try_lock stack snapshot in `dump_ffi_ring_buffer()`, and shared process-global `ensure_curl_global_init()` (`std::call_once`).
  - Fixed `crash_handler.cpp`: added `std::atomic_flag g_crashing` reentrancy guard and moved `crash_rotate_dumps()` to startup `crash_init()`.
- **Network Tools, Spill & Rust DLL Cache** (`sidecar/src/openai_transport.h`/`.cpp`, `sidecar/src/kimi_search.cpp`, `sidecar/src/zhipuai_search.cpp`, `sidecar/src/searxng_search.cpp`, `sidecar/src/deepseek_search.cpp`, `sidecar/src/web_fetch.h`/`.cpp`, `sidecar/src/search_provider.h`/`.cpp`, `sidecar/src/spill.cpp`, `rust/core-host/src/gateway.rs`):
  - Hardened `openai_transport` (`json::exception` & type checks, optional space after `"data:"`, RAII `OpenAICurlHandle` freeing both `CURL*` and `curl_slist*`), plus `kimi_search`, `zhipuai_search`, `searxng_search`.
  - Hardened `web_fetch`: unconditional pre-flight `parse_fetch_url_host()` before both crawl4ai and curl (reject `\`, strip `userinfo@` via last `@`, preserve IPv6 `[...]`, block `::/128`), `FetchWriteCtx::overflow` cap mapped to `describe_fetch_size_rejection(CURLE_FILESIZE_EXCEEDED, -1, url)`, `tag_name_done` in `strip_html_tags`, cached verified Python binary, wide Windows path resolution.
  - Hardened `search_provider`: reusable `apply_search_config_json` with `.is_string()` checks, request field validation, `g_config_mutex` + per-provider mutexes (keeping `std::future` teardown outside any global lock so slow/hung providers never lock out distinct providers while preserving per-provider serialization for `context_ownership_test.cpp`), `error_handler_t::replace`.
  - Hardened `spill.cpp`: dynamic `std::ostringstream how` (no 256B truncation), overflow-safe `uint64_t` `offset`/`limit` & `preview * 2` bounds strictly returning `ok:false`, `_fseeki64`/`fseeko` + streaming slice read with 1-byte UTF-8 end-boundary lookahead.
  - Cached `Arc<windows::Library>` per canonical DLL path in `rust/core-host/src/gateway.rs::LIBRARY_CACHE`.

## 3. Engineering Verification
- **C++ Sidecar Catch2 (`sidecar_tests.exe`, VS 18 2026 CMake)**:
  - New `[c1]` test suite (`sidecar/test/runtime_safety_test.cpp`): **9/9 test cases, 99 assertions passed**.
  - `[c1],[context]` combined (including `context_ownership_test.cpp`): **36/36 test cases, 659 assertions passed**.
  - `[search_provider],[web_fetch]` combined: **21/21 test cases, 3,127 assertions passed**.
  - Full `sidecar_tests.exe` run prior to per-provider mutex fix: 445/446 passed (only failure was `context_ownership_test.cpp:581`, subsequently fixed and re-verified passing in `[c1],[context]`).
- **Rust Real-DLL Gateway Tests (`cargo test --manifest-path rust\core-host\Cargo.toml gateway::tests`)**:
  - Normal tests: **2/2 passed**.
  - `-- --ignored` real-DLL tests against synced **Release** `sidecar.dll` (`build/dev-native/4c11596547c1544b756c16524c3cb92991a778cf15b19911c634b3ff00f58470/sidecar.dll`): **5/5 passed** (including `repeated_open_and_drop_reuses_cached_library`).

## 4. Real Dev Build Verification (`%USERPROFILE%\.aliasagent-dev`, port 16706)
- **Built & synced in-place**:
  - `sidecar/build/windows/Release/sidecar.dll` → synced via `scripts/sync_sidecar_dll.ps1` to `build/dev-native/4c11596547c1544b756c16524c3cb92991a778cf15b19911c634b3ff00f58470` (`current.txt` updated from pre-fix `22bd79a2...` to `4c115965...`).
  - `rust/core-host/target/debug/aliasagent-core.exe` & `aliasagent.exe` rebuilt cleanly.
- **Dedicated Acceptance Group**:
  - Group ID: `b74db99a-4726-4f95-a5ce-4197dd68fa35` (`Stage C1 Runtime Safety Acceptance`)
  - Member: `244b449b-fcad-47ed-94f2-e3ca6eed62b9` (`小安`, `general`, `magpie / deepseek/deepseek-flash`)
  - Workspace: `C:\Users\76956\AliasAgent-C1-Accept` (`gbk_sample.txt`, 48 bytes GBK encoded containing `C1_GBK_NEEDLE_7741`)
- **Live Before/After Proof**:
  - **Pre-fix Release DLL (`22bd79a2...`, Turn 1 `seq=3565`, `callId=6d108d65-9441-4407-bcd3-8a6be99d06d5`)**: Reproduced the exact P0 crash — `grep_file` matched `C1_GBK_NEEDLE_7741`, `resp.dump()` threw `nlohmann::json::type_error` across unguarded `context_api::grep_file` into Rust → `fatal runtime error: Rust cannot catch foreign exceptions, aborting`, triggering watchdog recovery (`incidents/20261227-010107`) and `desktop.alert`. First failure preserved untouched.
  - **Post-fix Release DLL (`4c115965...`, `DEV_SHELL_PID=29992`, `CORE_PID=39432` unchanged before/after, worker PID `48268` verified loading `4c115965...\sidecar.dll`, `ALERTS=0`)**:
    - Turn 2 (`seq=3566`, `runId=e7ffa7e5-ef44-4e32-b63c-d40ca63c42df`, `call_00_UZ0HhjOCajn9myRQBWhH9394`): `message.query(privateMemberId)` `seq=3567` verified raw tool result: `{"count":1,"matches":[{"line":1,"path":"gbk_sample.txt","text":"Ĳ C1_GBK_NEEDLE_7741\n"}],"ok":true}` (`status="done"`).
    - `context.history` recorded complete chain `seq=39706..39839` (`tool.output=39749`, `tool.result=39750`, `message.private=39751`, `message.public=39838`, `step.finished=39839`).
    - Public reply `seq=3568` cleanly reported the match and confirmed `web_fetch` is absent from tool catalog.
    - Read-only GUI screenshot captured at `build/history-review/stage-c1-gbk-accept.png` (161,747 bytes), showing both Turn 1 (`1 状态未知`) and Turn 2 (`1 次调用` + clean reply).
- **Web Fetch Catalog Gate (Honest Limitation)**:
  - `config.get` on `.aliasagent-dev` has no configured search backend (`[rust-worker] tool discovery complete browser=true search=false`), so `catalog.rs:75-77` omits `web_fetch` from the live model's tool catalog. `web_fetch` SSRF pre-flight (`http://example.com@127.0.0.1/`, `http://127.0.0.1\@example.com/`, `http://[::1]/`, `http://[::]/`), decompressed size cap, and attributed `<script>`/`<style>` stripping are proven via Catch2 tests against the compiled sidecar code (`runtime_safety_test.cpp`).

## 5. Independent Post-Review Remediation (B1–B3 & NB1–NB4)
- Independent post-reviewer (`b3ad618c-bdf8-43ad-aca8-bbd468111393`) raised 3 blocking findings (B1–B3) and 4 non-blocking items (NB1–NB4):
  - **B1 (`sidecar/src/tools.cpp::is_within_workspace`)**: Added `normalize_boundary_path()` normalizing `\` → `/` and stripping trailing slashes (preserving Windows drive roots `X:/` and POSIX `/`) on local copies of `ws` and `resolved`; added raw backslash & trailing-slash assertions in `sidecar/test/runtime_safety_test.cpp`.
  - **B2 (`sidecar/src/model_gateway.cpp::execute`)**: Moved `ExecuteCleanup` before `if (!impl_->curl)` and cleared `impl->writer = nullptr;` and `impl->on_upload = nullptr;` alongside the 4 stream callbacks, `upload_body`, and matching `cancel_request_id`; added Catch2 test `C1 model_gateway: ExecuteCleanup clears bound writer and upload observer on all exit paths`.
  - **B3 (`sidecar/src/web_fetch.cpp::parse_fetch_url_host`)**: Rejected any byte `c == '\\' || uc <= 0x20 || uc == 0x7F` in URL authority; added Catch2 assertions for `http://12\t7.0.0.1/` and `http://127.0.0.1 /`.
  - **NB1–NB4**: Gated `DeleteProcThreadAttributeList` on `InitializeProcThreadAttributeList` succeeding (`browser.cpp`); added `g_crashing` reentrancy guard to POSIX crash/terminate handlers (`crash_handler.cpp`); reset `g_deepseek_section_seen`/`g_session_model_present` at top of `apply_search_config_json` (`search_provider.cpp`); hardened `web_fetch.cpp::int_field()` with unsigned & `std::isfinite`/range checks.
- **Rebuilt & Re-verified**:
  - Debug `sidecar_tests.exe "[c1],[context],[web_fetch]"`: **56/56 test cases, 3,764 assertions passed**.
  - Release `sidecar/build/windows/Release/sidecar.dll` rebuilt and synced via `scripts/sync_sidecar_dll.ps1` → `build/dev-native/49c29a2fdaa4ce778b878ba7478c75fd832374bdc040fb3e8b36e7e5cdf073f2` (SHA256 `B6C1ADE84A6A8777DA6DA9FFD40FDACDF3A463C6876D2DC33EC36DC74D6E360E`, `current.txt` updated).
  - Rust `gateway::tests` (normal 2/2 + `-- --ignored` 5/5 against `build/dev-native/49c29a2f.../sidecar.dll`): **all passed**.
  - **Provenance note**: The live dev GBK `grep_file` acceptance run in group `b74db99a-4726-4f95-a5ce-4197dd68fa35` ran on the prior C1 Release build (`4c115965...`), whose `grep_file` GBK path was unchanged by the B1–B3/NB1–NB4 fixes; B1–B3/NB1–NB4 are verified via Catch2 (56/56, 3,764 assertions) and Rust real-DLL tests (5/5) on final synced build `49c29a2f...`.
- **Final Post-Review Verdict**: **PASS** (`b3ad618c-bdf8-43ad-aca8-bbd468111393`).
