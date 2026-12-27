# Proposal: Fix Summary `max_tokens` HTTP 400 on Strict Proxied Models

## Why

In Stage A live dev acceptance (group `f3765619-e220-4326-90b4-8d981a6488b7`, member `ba3edb51-d5fd-41b9-9f94-8e0ec4538486`, `seq=20586/20588/20655/20657`, recorded in `Docs/known-bugs.md`), using `kimi/kimi-for-coding-highspeed` through the local `magpie` multi-model proxy (`http://127.0.0.1:3425`) succeeded on ordinary turns (`max_tokens: 32768`), but failed with HTTP 400 (`Kimi Code: Invalid request Error (invalid_request_error)`) on every compaction summary (`seam` / `l1`) because `needs_output_limit` only checks for an empty `base_url` or `api.anthropic.com`. Strict Anthropic `/v1/messages` upstreams behind custom/local proxies reject requests that omit `max_tokens`, permanently breaking compaction for those models while non-strict proxies (such as `deepseek/deepseek-flash`) do not require it.

## What Changes

- **Dynamic fallback & runtime learning for summary `max_tokens` (`rust/core-host/src/native/chat/model.rs`, `fold/checkpoint.rs`, `brief.rs`)**:
  - Keep omitting `max_tokens` by default on non-`api.anthropic.com` summary calls so endpoints like DeepSeek keep their existing behavior (`model.rs` `resolve_output` unit contract preserved).
  - Add a runtime-learned cache keyed by `(normalized_base_url, model)` for endpoints observed to reject omitted `max_tokens` on summary requests.
  - When a summary request (`seam` / `l1` / `l2` / `brief`) sent with `max_tokens = None` fails with HTTP `400` (`invalid_request_error`), preserve the failed attempt in lossless history, record `(base_url, model)` in the learned cache, and immediately retry once with the **model/provider dynamic profile ceiling** (`catalog_output().unwrap_or(remaining).min(remaining)` — strictly zero fixed compaction design constants, honoring the locked rules in `TODO.md`).
  - Subsequent summary calls to the same `(base_url, model)` include the dynamic profile ceiling on the first attempt without wasting a round-trip 400.
- **Specs & Regression Sync**:
  - Update `model-gateway` and `context-compaction` specs to document dynamic profile fallback for strict Anthropic-compatible proxies while reaffirming the prohibition on compaction-chosen `max_tokens` constants.
- **Engineering & Live Dev Acceptance**:
  - Add Rust unit/protocol tests proving (a) default non-Anthropic summary still omits `max_tokens`, (b) HTTP 400 on omitted `max_tokens` triggers a single retry with `catalog_output.min(remaining)`, preserves both attempts, and caches `(base_url, model)` so the next summary sends the dynamic ceiling immediately, and (c) non-400 errors (e.g. 401/500) do not trigger false fallback.
  - Live dev acceptance on the unique dev build (`E:/Projects/AliasAgent/shell/dist/AliasAgent.Desktop.exe --profile dev`) with real `kimi/kimi-for-coding-highspeed` via local `magpie` proxy verifying `seam`/`l1` compaction succeeds and preserves original attempts in group history.

## Impact

- **Affected specs**: `model-gateway`, `context-compaction`
- **Affected code**: `rust/core-host/src/native/chat/model.rs`, `rust/core-host/src/native/chat/fold/checkpoint.rs`, `rust/core-host/src/native/chat/brief.rs`, and `Docs/known-bugs.md`
- **User experience**: Compaction and brief summaries work out-of-the-box on strict Anthropic-compatible models behind local/custom gateways (like Kimi Code via `magpie`) without requiring manual provider hacks or violating dynamic token-budget rules.
