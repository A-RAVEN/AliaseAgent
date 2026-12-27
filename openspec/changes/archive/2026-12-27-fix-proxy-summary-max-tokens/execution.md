# Execution Record: `fix-proxy-summary-max-tokens`

## 1. Implementation Summary

- `rust/core-host/src/native/chat/model.rs`:
  - Added `(normalized_base_url, model)` runtime cache `SUMMARY_OUTPUT_LIMIT_MODELS` (`OnceLock<Mutex<HashSet<(String, String)>>>`) with `summary_output_limit_required`, `remember_summary_output_limit`, `attempt_http_response` (querying `history_events` ordered by `h.seq DESC`), and `should_retry_summary_with_output_limit(http_status, raw_response, gateway_error)` (inspecting lossless raw response + non-overflow redacted diagnostics while excluding `context_length_exceeded` / `401` / `5xx`).
  - Wired `Config::resolve_output` so non-learned non-Anthropic summaries continue omitting `max_tokens`, whereas Anthropic direct or learned strict proxies compute dynamic `catalog_output().unwrap_or(remaining).min(remaining)` with zero hardcoded compaction design constants.
- `rust/core-host/src/native/chat/fold/checkpoint.rs`:
  - Widened `validate_source` from `FnOnce` to `Fn`.
  - On HTTP 400 rejection of an initial `max_tokens = None` summary matching `should_retry_summary_with_output_limit`, preserves the failed attempt in lossless history, releases its `summary_inputs` claim (`incomplete = 1`, even when an earlier `prior` parent exists), learns `(base_url, model)`, and performs a single chained fallback retry (`parent = Some(&record.id)`) with the dynamic profile output limit when `remaining > 0`.
- `rust/core-host/src/native/chat/brief.rs`:
  - Consults `summary_output_limit_required` with `available > 0` guard in `brief::request`.
  - Captures `GatewayEvent::Done.error`, checks `attempt_http_response`, re-checks `self.current(&src.key, rev)?`, re-acquires `gateway.reserve().await?`, and executes a single fallback retry under `format!("{request_id}:retry")` when HTTP 400 matches the predicate.

## 2. Engineering Tests (Rust)

- `cargo test --manifest-path rust/core-host/Cargo.toml native::chat::model::tests`: **12/12 PASS** (preserving non-Anthropic `summary = true` omission before learning, scoping `(base_url, model)` without leaking to sibling models, decoding `lz4`-compressed >512B HTTP 400 error bodies via `history::decode` in `attempt_http_response_decodes_lz4_compressed_error_body`, and excluding `401` / `500` / `context_length_exceeded`).
- `cargo test --manifest-path rust/core-host/Cargo.toml brief_request_preserves_zero_available_guard_and_learned_scoping`: **1/1 PASS** (`available <= 0` returns `Some(<= 0)` so `brief::upload` rejects before dispatch; `*meter = json!({})` resets stale fields on retry).
- `ALIASAGENT_TEST_GATEWAY_DLL=sidecar/build/windows/Debug/sidecar.dll cargo test --manifest-path rust/core-host/Cargo.toml proxied_summary_retries_once_with_dynamic_max_tokens_and_caches -- --ignored`: **1/1 PASS** (real `sidecar.dll` + local mock HTTP proxy: HTTP 400 on initial omitted-`max_tokens` → learned dynamic `32768` → HTTP 200; `gateway_attempts == ["failed", "completed"]`; second summary succeeds on first attempt with `max_tokens = 32768`; HTTP 401 does zero retries and does not pollute cache; uses `#[ignore]` + `ALIASAGENT_TEST_GATEWAY_DLL` convention and unique ephemeral port with no global cache clear).

## 3. Real Dev Live Verification

- Built `rust/core-host --bins` and `E:/Projects/AliasAgent/shell/dist/AliasAgent.Desktop.exe` in-place; ran unique monitored dev build (`DEV_SHELL_PID=8056`, core `56352`, port `16706`, `%USERPROFILE%\.aliasagent-dev`, `ALERTS=0`, daily release untouched).
- In existing real Kimi group `f3765619-e220-4326-90b4-8d981a6488b7` (`阶段A·真实二级压缩与重启复用`, member `ba3edb51-d5fd-41b9-9f94-8e0ec4538486` `林`, template `阶段A·二级压缩实测` → local `magpie` / `kimi/kimi-for-coding-highspeed`, `pct=1`), sent `stagec3-kimi-1` (`userSeq=3569`):
  - `context.usage.list` confirmed lossless attempt pair:
    - `5b70f5df-52ea-4765-84b2-1253449a58f2` (`purpose=l1`, `status=failed`, `reqMax=null`)
    - `9de2943e-358d-4596-b69a-5cbddad7296b` (`purpose=l1`, `status=completed`, `reqMax=32768`, `seq=39848..39875`)
  - `group.view` confirmed `recentCompactions`: `accepted=true`, `level=1`, `lo=3466, hi=3467`, `actualOutputTokens=298`, `projectionBefore=79164 → projectionAfter=57888`, `compactionWarning=""`.
  - Read-only GUI screenshot verified: `build/history-review/stage-c3-kimi-summary.png` (showing `摘要来源 · 1`, `第 1 层 · #3466–3467`, context ring `一级摘要（估算）179`, `ALERTS=0`).
- Updated `Docs/known-bugs.md` Kimi `max_tokens` entry with verified fix evidence.
- Gracefully shut down dev build via `core.shutdown --empty` (port `16706` released, zero dev chats deleted).
