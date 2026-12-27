# Design: Fix Summary `max_tokens` HTTP 400 on Strict Proxied Models

## 1. Self-Check Against Locked Compaction Rules (`TODO.md`)

1. **All thresholds remain token-only?** Yes — this change does not alter any compaction trigger, batching, or L1→L2 roll-up threshold.
2. **Are limits computed dynamically, not hardcoded?** Yes — the fallback `max_tokens` value is `cfg.catalog_output().unwrap_or(remaining).min(remaining)` computed in `Config::resolve_output` (`rust/core-host/src/native/chat/model.rs`) from model-discovery `max_output_tokens` and remaining context window. Zero hardcoded compaction constants are added.
3. **Does doubling the model window double the dynamic fallback?** Yes — when `catalog_output()` is absent, `remaining` scales linearly with `cfg.window`; when present, it follows the model's declared `max_output_tokens` bounded by `remaining`.
4. **Any new count threshold added?** No.
5. **Size guarantee unchanged?** Yes — "a summary is valid only if measured smaller than what it replaced" remains the sole size guarantee.

## 2. Runtime-Learned Strict-Endpoint Cache (`rust/core-host/src/native/chat/model.rs`)

- Introduce a process-local `OnceLock<Mutex<HashSet<(String, String)>>>` (`SUMMARY_OUTPUT_LIMIT_MODELS`) storing normalized `(base_url, model)` pairs.
- Provide helpers:
  - `pub(super) fn summary_output_limit_required(provider: &Value, model: &str) -> bool`: returns `true` if `needs_output_limit(provider)` is `true` OR `SUMMARY_OUTPUT_LIMIT_MODELS` contains `(normalized_base_url(provider), model.trim().to_owned())`.
  - `pub(super) fn remember_summary_output_limit(provider: &Value, model: &str)`: inserts `(normalized_base_url(provider), model.trim().to_owned())` into `SUMMARY_OUTPUT_LIMIT_MODELS`.
  - `pub(super) fn should_retry_summary_with_output_limit(http_status: Option<u16>, raw_response: Option<&str>, gateway_error: &str) -> bool`:
    - Note that `start_recorded` runs with `private_transport = true`, where `sidecar/src/model_gateway.cpp::private_request_diagnostic` redacts raw provider HTTP 400 text in `GatewayEvent::Done.error` (e.g., into `"unknown: 未提供可识别的拒绝原因"` or `"parameter: 请核对模型参数和工具定义"`).
    - Therefore the predicate MUST inspect `http_status == Some(400)` AND explicitly exclude context-overflow (`!fold::overflow(gateway_error)` and raw body not containing `context_length_exceeded` / `prompt is too long`), AND match either:
      1. the lossless recorded raw `response` body from `history_events` (`kind = 'response'`, case-insensitive match on `max_tokens` or `invalid_request_error` or `invalid request`), OR
      2. a redacted `private_request_diagnostic` category of `parameter:` or `unknown:` (explicitly excluding `tool_pair:`, `media:`, `messages:`, `context_length_exceeded:`).
    - Never returns `true` on `401`, `403`, `404`, `413`, `415`, `422`, `429`, `5xx`, timeout, or cancellation.
- Update `Config::resolve_output(&self, budget: &mut Value, summary: bool)`:
  - Compute `let required = if summary { summary_output_limit_required(&self.provider, &self.model) } else { needs_output_limit(&self.provider) };`
  - Preserve existing formula: `let requested = (remaining > 0 && (required || (!summary && ceiling.is_some()))).then(|| ceiling.unwrap_or(remaining).min(remaining));`
  - Result: existing unit test `model.rs` (non-Anthropic `base_url` with `summary = true` before any 400) continues to resolve `requestedMaxTokens = null`.

## 3. Lossless Single-Retry Flow in `fold/checkpoint.rs` & `brief.rs`

### 3.1 Compaction Summaries (`rust/core-host/src/native/chat/fold/checkpoint.rs::request`)
- Widen `validate_source` parameter in `checkpoint::request` from `impl FnOnce() -> Result<(), RpcError>` to `impl Fn() -> Result<(), RpcError>` (all callers in `fold/summaries.rs` already pass `Fn` closures).
- Helper `attempt_http_response(conn, sid, owner, attempt_id) -> (Option<u16>, Option<String>)` reads the lossless `history_events` (`kind IN ('http.status', 'response')`) written for that attempt.
- Execution flow inside `checkpoint::request`:
  1. Resolve `cost` via `cfg.resolve_output(&mut cost, true)`.
  2. Begin `record`, reserve `summary_inputs`, and execute `model::request(...)`.
  3. If `model::request` fails AND `cost["requestedMaxTokens"].is_null()`:
     - Query `(http_status, raw_response)` for `&record.id`.
     - If `model::should_retry_summary_with_output_limit(http_status, raw_response.as_deref(), &err.message)`:
       - Keep the failed initial `gateway_attempts` & `history_events` intact (lossless history — NEVER overwrite or delete the first 400 attempt!).
       - Mark ONLY this initial `max_tokens = None` attempt's `summary_inputs` row `incomplete = 1` (even if `prior` had already populated an earlier `parent` from a pre-fix run or prior restart, preventing `one_summary_per_source` lock-out!).
       - Call `model::remember_summary_output_limit(&cfg.provider, &cfg.model)`.
       - Re-resolve `retry_cost` via `cfg.resolve_output(&mut retry_cost, true)`. Only if `retry_cost["requestedMaxTokens"].is_number()` (i.e. `remaining > 0`), execute **one** chained retry attempt with `parent = Some(&record.id)` (which now sends `requestedMaxTokens = Some(ceiling.unwrap_or(remaining).min(remaining))`).
       - Because `retry_cost["requestedMaxTokens"]` is `Some(...)`, the retry pass can NEVER recurse or trigger a second fallback retry.
  4. Non-fallback failures keep the existing `if parent.is_none()` terminal HTTP release behavior unchanged.
- Subsequent `seam` / `l1` / `l2` calls for the same `(base_url, model)` hit `SUMMARY_OUTPUT_LIMIT_MODELS` on attempt 1 and succeed immediately without a 400.

### 3.2 Brief Summaries (`rust/core-host/src/native/chat/brief.rs::upload`)
- Replace direct `model::needs_output_limit(&t.provider)` with `model::summary_output_limit_required(&t.provider, &t.model)` when building `GatewayRequest.max_tokens` (guarding `available > 0`, returning `None` if `available <= 0`).
- Inside `brief.rs::upload`:
  - Capture `error` from `GatewayEvent::Done { code, error, usage, stop_reason, .. }` (instead of ignoring `error` with `..`).
  - If `code != 0` and the initial attempt sent `max_tokens: None`:
    - Query `(http_status, raw_response)` recorded under `owner = format!("@reader:{reader}")` and the initial attempt id.
    - If `model::should_retry_summary_with_output_limit(http_status, raw_response.as_deref(), error.as_deref().unwrap_or(""))`:
      - Call `model::remember_summary_output_limit(&t.provider, &t.model)`.
      - Compute the dynamic limit (`declared.unwrap_or(available).min(available)` only when `available > 0`).
      - If a positive dynamic limit exists: re-check `self.current(&src.key, rev)?`, re-acquire a fresh `gateway.reserve().await?` slot (since `slot.start_recorded` consumed the first slot), assign a distinct retry `attempt_id` so both exchanges remain cleanly separated in lossless `history_events`, and execute **one** retry attempt with `max_tokens: Some(limit)`.

## 4. Verification Plan

- **Engineering Unit/Protocol Tests (`cargo test`)**:
  - Preserve existing `model.rs` `resolve_output` assertions (non-Anthropic `summary = true` omits `max_tokens` before learning).
  - Add unit test verifying `remember_summary_output_limit` scopes strictly to `(base_url, model)` without affecting sibling models on the same proxy.
  - Add protocol test with a mock HTTP server returning HTTP 400 `Kimi Code: Invalid request Error (invalid_request_error)` when `max_tokens` is omitted and HTTP 200 SSE when `max_tokens` equals the dynamic catalog/remaining ceiling: assert (1) first summary recovers on single retry, (2) both attempts are preserved in `history_events` / `gateway_attempts`, (3) second summary sends `max_tokens` on the first request (0 retries), and (4) HTTP 401/500 does NOT trigger retry or pollute cache.
- **Real Dev Build Verification**:
  - Rebuild `rust/core-host` and `E:/Projects/AliasAgent/shell/dist/AliasAgent.Desktop.exe` in-place.
  - Run a real dev group turn using `kimi/kimi-for-coding-highspeed` on local `magpie` (`http://127.0.0.1:3425`) configured with a small compaction threshold to trigger real `seam`/`l1` compaction; verify via CLI (`group.view`, `message.query`, `history.events`) that summary succeeds, carries dynamic `max_tokens`, and preserves lossless attempts, with `ALERTS=0` and GUI screenshot.
