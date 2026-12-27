## ADDED Requirements

### Requirement: Dynamic output-limit fallback for strict Anthropic-compatible proxy summaries
When a summary-profile request (`seam`, `l1`, `l2`, or `brief`) to a non-`api.anthropic.com` endpoint omits `max_tokens` and receives an HTTP `400` `invalid_request_error`, the core SHALL preserve the failed attempt in lossless history, record the `(base_url, model)` pair as requiring an output limit, and retry once with the model/provider's dynamic output ceiling (`min(catalog max_output_tokens, remaining_window)` or `remaining_window` when catalog output is absent). The retry SHALL NOT use any hardcoded compaction design constant. Subsequent summary requests to the same `(base_url, model)` SHALL send the dynamic output ceiling on the first attempt without affecting other models on the same proxy.

#### Scenario: Proxied strict model recovers from HTTP 400 on omitted summary max_tokens
- **WHEN** a compaction summary request to a local/custom proxy (e.g. `magpie` forwarding `kimi/kimi-for-coding-highspeed`) omits `max_tokens` and returns HTTP 400 `invalid_request_error`
- **THEN** the core preserves the HTTP 400 attempt in history, learns `(base_url, model)`, retries once with the model's dynamic profile output ceiling (not a hardcoded compaction constant), and uses the dynamic ceiling on the first attempt of subsequent summaries for that `(base_url, model)`.

#### Scenario: Non-strict sibling model on the same proxy keeps omitting max_tokens
- **WHEN** `(base_url, "kimi/kimi-for-coding-highspeed")` is learned as requiring `max_tokens` and another model (e.g. `deepseek/deepseek-flash`) on the same `base_url` runs a summary
- **THEN** the sibling model still omits `max_tokens` unless it also returns an HTTP 400 requiring an output limit.
