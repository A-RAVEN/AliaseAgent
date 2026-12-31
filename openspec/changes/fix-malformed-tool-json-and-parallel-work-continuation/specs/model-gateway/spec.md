## MODIFIED Requirements

### Requirement: input_json_delta accumulation
The C++ Sidecar SHALL accumulate `input_json_delta.partial_json` fragments per content block index, and SHALL only invoke `on_tool_call` at `content_block_stop` after assembling the complete `input` JSON object. When a properly framed `tool_use` block completes at `content_block_stop` with syntactically invalid JSON in `partial_json`, the sidecar SHALL emit `on_tool_call` with `input: null` and a concise `malformed_input_error` description without failing the whole stream, so the host can return a structured tool error for in-step self-correction while never executing the malformed call. Stream-framing errors (orphan `input_json_delta` without a matching `content_block_start`, duplicate block index, or unclosed `pending_tool_uses` at stream end) SHALL still fail `on_done` with `code = -1` and `"invalid gateway tool input"`.

#### Scenario: Single input_json_delta
- **WHEN** SSE stream contains `content_block_start` (tool_use, input:{}) → `input_json_delta` (full JSON) → `content_block_stop`
- **THEN** the complete input JSON is parsed and included in the `on_tool_call` payload

#### Scenario: Fragmented input_json_delta
- **WHEN** SSE stream contains multiple `input_json_delta` events for the same block index with incremental `partial_json` strings
- **THEN** all fragments are concatenated and parsed as a single JSON object at `content_block_stop`

#### Scenario: Malformed JSON in a closed tool_use block yields structured error instead of crashing the step
- **WHEN** SSE stream contains a properly framed `tool_use` block whose accumulated `partial_json` has invalid JSON syntax (e.g. a trailing extra `]`) and `stop_reason` is `"tool_use"`
- **THEN** `on_tool_call` emits the tool call with `input: null` and non-empty `malformed_input_error`, `on_done` completes with `code = 0`, and the host refuses the whole batch without executing any tool while returning an error `tool_result` so the model can self-correct on the next turn (and `max_tokens` truncation still fails with the truncation error first)

#### Scenario: Broken tool stream framing still fails gateway done
- **WHEN** SSE stream contains an orphan `input_json_delta` without `content_block_start` or terminates with an unclosed `tool_use` block
- **THEN** `on_done` reports `code = -1` and `"invalid gateway tool input"`
