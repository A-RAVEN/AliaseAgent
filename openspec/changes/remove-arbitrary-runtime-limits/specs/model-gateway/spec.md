## MODIFIED Requirements

### Requirement: HTTP timeout
The C++ Sidecar SHALL enforce a transfer inactivity timeout (default 120 seconds) for the API connection.

#### Scenario: Request timeout
- **WHEN** the API does not respond within the timeout period
- **THEN** the connection is closed and `on_done` is called with a timeout error

### Requirement: Adaptive thinking parameter in request body
The C++ Sidecar SHALL conditionally include adaptive thinking configuration in the API request body based on the `thinking_mode` and `thinking_effort` parameters. When `thinking_mode` is `"adaptive"`, the body SHALL contain `"thinking":{"type":"adaptive","display":"summarized"}` and `"output_config":{"effort":"<level>"}`. Otherwise ordinary calls SHALL set `thinking.type=disabled` and omit output_config. Output SHALL follow the resolved request budget. **Modified (this change): when a summary-profile request is used (thinking disabled for summarization), `thinking.type` SHALL be `"disabled"` and the request SHALL NOT carry a `max_tokens` constant chosen by the context-compaction design — the summarization output length SHALL be governed by the model/provider profile instead of a fixed design constant, and the "a summary is valid only if it is measured smaller than what it replaced" rule SHALL be the only size guarantee.**

**External validation (official docs, verified 2026-08-02 via MCP webReader)**:
- DeepSeek Anthropic-compatible endpoint (https://api-docs.deepseek.com/guides/anthropic_api/): "thinking | Supported (`budget_tokens` is ignored)" and "output_config | Only `effort` is supported" — the ONLY effective thinking control is `output_config.effort`; `budgetTokens`/`budget_tokens` is ignored by the API.
- Anthropic extended thinking (https://platform.claude.com/docs/en/build-with-claude/extended-thinking): `thinking.type="adaptive"` with `display` and `output_config.effort`.
- `display:"summarized"` ensures visible thinking text on models where the default is `"omitted"` (empty thinking field).

#### Scenario: Adaptive thinking enabled
- **WHEN** `send_message` receives `thinking_mode = "adaptive"` and `thinking_effort = "high"`
- **THEN** the request JSON body includes `"thinking":{"type":"adaptive","display":"summarized"}`, `"output_config":{"effort":"high"}` and uses the independently resolved output budget

#### Scenario: Thinking disabled
- **WHEN** `send_message` receives `thinking_mode = "disabled"` or empty string
- **THEN** the request JSON body explicitly disables thinking without output_config and uses the independently resolved output budget

#### Scenario: Summary profile output length is model-governed
- **WHEN** a summary-profile request is made (thinking disabled for summarization)
- **THEN** the request body sets `thinking.type` to `"disabled"` (so the summary does not spend its budget on reasoning) and does NOT carry a `max_tokens` constant chosen by the compaction design — compatible endpoints omit the field and required-field endpoints receive the dynamically resolved limit

#### Scenario: display summarized always set
- **WHEN** adaptive thinking is enabled
- **THEN** `"display":"summarized"` is always included to ensure visible thinking content on Opus 4.7+ models
