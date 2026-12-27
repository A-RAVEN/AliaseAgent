## ADDED Requirements

### Requirement: Strict-proxy summary fallback preserves single-attempt semantics and lossless records
When a compaction summary attempt fails with HTTP `400` because a proxied upstream requires `max_tokens`, the system SHALL preserve the initial failed attempt and its HTTP status in history, release only that attempt's `summary_inputs` claim for a single chained fallback retry (`parent = initial_attempt_id`) carrying the model's dynamic output ceiling, and SHALL NOT introduce any compaction-chosen `max_tokens` constant or count threshold. Non-400 errors (such as `401`, `403`, `429`, `5xx`, timeouts, or cancellations) SHALL NOT trigger this fallback.

#### Scenario: Initial HTTP 400 attempt and dynamic-limit retry are both preserved losslessly
- **WHEN** an L1 compaction summary to a proxied model fails with HTTP 400 due to omitted `max_tokens` and succeeds on the chained dynamic-limit retry
- **THEN** both the failed HTTP 400 attempt and the succeeded retry attempt remain queryable in lossless history, and the published L1 summary is accepted only after passing the standard measured-smaller check.

#### Scenario: Non-400 failure does not trigger output-limit fallback
- **WHEN** a compaction summary fails with HTTP 401 or HTTP 500
- **THEN** the core does not record `(base_url, model)` in the output-limit cache and does not execute a `max_tokens` fallback retry.
