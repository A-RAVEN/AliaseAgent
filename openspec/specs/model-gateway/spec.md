# Model Gateway — Spec

## Purpose

Define the C++ sidecar's behavior when it calls the Anthropic-format `/v1/messages` endpoint and
streams SSE events back to 旧核心 over FFI.
## Requirements
### Requirement: Usage telemetry
The C++ Sidecar SHALL parse usage from the SSE `message_start` and `message_delta` events on the Anthropic-format `/v1/messages` endpoint and surface the measured input/output token counts to 旧核心. Field names follow the Anthropic `/v1/messages` usage format: `input_tokens` (message_start) and `output_tokens` (message_delta) — this exact DeepSeek field naming is **live-verified 2026-08-26**, so the sidecar SHALL parse the usage block defensively as a fallback (read whichever token-count field the endpoint returns). (`prompt_tokens`/`completion_tokens` are the DeepSeek chat/completions fields and do NOT apply to the `/v1/messages` endpoint.)

#### Scenario: Input usage surfaced
- **WHEN** the SSE stream contains `message_start` with a usage block
- **THEN** the sidecar parses and forwards the measured input token count (`input_tokens`) to 旧核心

#### Scenario: Output usage surfaced
- **WHEN** the SSE stream contains `message_delta` with a usage block
- **THEN** the sidecar forwards the measured output token count (`output_tokens`) to 旧核心

### Requirement: Anthropic-compatible Messages API call
The C++ Sidecar SHALL construct and send HTTP POST requests to the Messages API endpoint with the correct headers (`x-api-key`, `anthropic-version`, `content-type`) and JSON body (model, messages, system, tools, stream: true). The base URL is configurable to support both Anthropic official (`https://api.anthropic.com`) and DeepSeek Anthropic-compatible (`https://api.deepseek.com/anthropic`) endpoints.

#### Scenario: Successful API call
- **WHEN** `send_message` is invoked with valid parameters
- **THEN** an HTTP POST is sent to `{base_url}/v1/messages` with streaming enabled

#### Scenario: API key from config
- **WHEN** constructing the request
- **THEN** the API key is read from the provider configuration passed by 旧核心

#### Scenario: Invalid API key
- **WHEN** the API returns HTTP 401
- **THEN** `on_done` is called with error code and "Authentication failed" message

### Requirement: SSE stream parsing
The C++ Sidecar SHALL parse the Server-Sent Events (SSE) stream from the API response, extracting `data:` lines and decoding JSON event objects.

#### Scenario: Parse text delta
- **WHEN** SSE event contains `{"type": "content_block_delta", "delta": {"type": "text_delta", "text": "Hello"}}`
- **THEN** `on_chunk` callback is invoked with "Hello"

#### Scenario: Parse message stop
- **WHEN** SSE event contains `{"type": "message_stop"}`
- **THEN** `on_done` callback is invoked with code 0 and the `stop_reason` accumulated from `message_delta`

#### Scenario: Parse error event
- **WHEN** SSE event contains `{"type": "error", "error": {"message": "..."}}`
- **THEN** `on_done` callback is invoked with non-zero code and the error message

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

### Requirement: Tool use detection
The C++ Sidecar SHALL detect `content_block_start` events with `tool_use` type, track the block index, accumulate `input_json_delta` fragments, and invoke `on_tool_call` at `content_block_stop` with the fully assembled tool_use JSON (including `id`, `name`, and complete `input` object).

#### Scenario: Tool use requested
- **WHEN** SSE stream contains `content_block_start` (tool_use) → `input_json_delta` (accumulated) → `content_block_stop`
- **THEN** `on_tool_call` is invoked with JSON containing tool id, name, and fully resolved input parameters

### Requirement: Thinking block handling
The C++ Sidecar SHALL detect `content_block_start` events with `thinking` type, accumulate `thinking_delta.thinking` and `signature_delta.signature` per block index, and invoke `on_thinking` at `content_block_stop` with the complete thinking block JSON `{"type":"thinking","thinking":"...","signature":"..."}`.

#### Scenario: Thinking block with signature
- **WHEN** SSE stream contains `content_block_start` (thinking) → `thinking_delta` ×N → `signature_delta` → `content_block_stop`
- **THEN** `on_thinking` is invoked with complete thinking and signature fields

#### Scenario: No thinking in response
- **WHEN** the model is not using extended thinking or thinking is disabled
- **THEN** no `on_thinking` callback is invoked, no thinking-related warnings are logged

### Requirement: stop_reason extraction
The C++ Sidecar SHALL extract `stop_reason` from the `message_delta` SSE event and pass it to the `on_done` callback.

#### Scenario: tool_use stop reason
- **WHEN** `message_delta` contains `delta.stop_reason: "tool_use"`
- **THEN** `on_done` receives `stop_reason = "tool_use"`

#### Scenario: end_turn stop reason
- **WHEN** `message_delta` contains `delta.stop_reason: "end_turn"`
- **THEN** `on_done` receives `stop_reason = "end_turn"`

### Requirement: Content array format
When building subsequent API requests, the system SHALL consistently use the content block array format `[{"type":"text","text":"..."}, ...]` for all messages. Single content blocks SHALL NOT be unwrapped to bare strings or bare objects.

#### Scenario: Assistant message with text only
- **WHEN** an assistant message contains only text
- **THEN** its content is `[{"type":"text","text":"..."}]`, not a bare string

#### Scenario: Assistant message with tool_use
- **WHEN** an assistant message contains a tool_use block
- **THEN** its content is `[{"type":"tool_use","id":"...","name":"...","input":{...}}]`, not a bare tool_use object

#### Scenario: Tool result message content
- **WHEN** a tool result is sent back to the API
- **THEN** its content is `[{"type":"tool_result","tool_use_id":"...","content":"..."}]`, not a bare tool_result object

### Requirement: HTTP timeout
The C++ Sidecar SHALL enforce a transfer inactivity timeout (default 120 seconds) for the API connection.

#### Scenario: Request timeout
- **WHEN** the API does not respond within the timeout period
- **THEN** the connection is closed and `on_done` is called with a timeout error

### Requirement: C++ logging
The C++ Sidecar SHALL write diagnostic logs to `~/.aliasagent/logs/` directory, recording all key events during API communication for debugging purposes.

#### Scenario: Request logging
- **WHEN** an HTTP request is initiated
- **THEN** the request URL, HTTP method, model name, and full request body are written to the log

#### Scenario: Response status logging
- **WHEN** an HTTP response is received
- **THEN** the response status code is written to the log

#### Scenario: SSE event type logging
- **WHEN** each SSE event is received and parsed
- **THEN** the event type (e.g. `content_block_delta`, `message_stop`, `error`) is written to the log

#### Scenario: Unrecognized SSE event
- **WHEN** an SSE event with an unrecognized or unexpected event type is received
- **THEN** a warning is written to the log with the raw event type string

#### Scenario: JSON parse failure
- **WHEN** SSE event data fails to parse as valid JSON
- **THEN** an error is written to the log with the raw data fragment (truncated to 512 characters)

#### Scenario: Non-200 HTTP response
- **WHEN** the API returns HTTP ≥ 400
- **THEN** the full response body is written to the log (truncated to 2048 characters)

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

### Requirement: Curl execution on dedicated thread
The C++ Sidecar SHALL execute `curl_easy_perform` on a dedicated `std::thread`, with the FFI calling thread joining the curl thread before returning. This keeps the synchronous send_message contract while allowing callback dispatch to occur in real-time.

#### Scenario: Request executes on curl thread
- **WHEN** `send_message` is invoked
- **THEN** curl runs on a dedicated thread and the FFI call returns only after curl completes

#### Scenario: Callbacks fire during stream
- **WHEN** SSE events arrive during the curl stream
- **THEN** callbacks (on_chunk, on_thinking) are invoked from the curl thread in real-time, before curl completes

### Requirement: Request serialization
The C++ Sidecar SHALL serialize request execution **per context**: each context SHALL own its ModelGateway and `execute()` SHALL hold that context's request mutex across the entire request lifecycle (thread spawn + join), so that at most one active request exists **per context** and no gateway `impl_` state (curl handle, event buffers) is ever accessed concurrently. Requests belonging to different contexts MAY execute concurrently because they use different gateways and mutexes.

#### Scenario: Concurrent calls serialize within one context
- **WHEN** `send_message` is invoked on a context while that context's previous curl thread is still streaming
- **THEN** the second call blocks on that context's request mutex until the first completes, then executes

#### Scenario: Different contexts do not serialize globally
- **WHEN** two contexts each invoke `send_message` while neither has completed
- **THEN** their execution intervals SHALL overlap; the second context SHALL NOT wait for the first context's global completion

#### Scenario: Curl handle never shared across threads
- **WHEN** two requests overlap in time
- **THEN** the same CURL handle is never used by more than one thread at any given time (libcurl requirement)

### Requirement: Cancellation support (request-id targeted cancel)
The C++ Sidecar SHALL support cancelling a request via an FFI `cancel_request(handle, id)` call that is **request-id targeted within the given context**. The sidecar SHALL keep cancellation state per context; that state's `cancel_request_id` is NOT reset at request start. When `cancel_request(handle, id)` is called, a request on that same context whose id matches SHALL be aborted whether it is already in-flight (observed via XFERINFO — `CURLE_ABORTED_BY_CALLBACK`, `cancelled` set, not mislabeled a connection error) OR only enqueued/not-yet-started (checked at execute() start, before any network I/O), and SHALL deliver `on_done(-1, "cancelled")` in both cases. The `cancel_request_id` SHALL be cleared once that specific request resolves, so a later request that reuses the id is not spuriously cancelled. Requests on other contexts are unaffected even when their ids match. A late abort after the stream already delivered its done SHALL NOT deliver a second done (single-done invariant). After cancellation, `execute()` returns normally and that context's request mutex is released. An unknown context SHALL return a JSON `unknown_context` error and SHALL NOT cancel any request.

#### Scenario: In-flight request-id cancel
- **WHEN** `cancel_request(handle, id)` is called while the request with that id on the same context is streaming
- **THEN** the transfer aborts (`CURLE_ABORTED_BY_CALLBACK`), `cancelled` is set (not mislabeled a connection error), and `on_done(-1, "cancelled")` is delivered after join

#### Scenario: Enqueued-not-started request-id cancel
- **WHEN** `cancel_request(handle, id)` is called while the request with that id on the same context is queued but not yet running
- **THEN** `execute()` aborts at its start check (before network I/O) and delivers `on_done(-1, "cancelled")`

#### Scenario: Latch cleared after the target resolves
- **WHEN** the request identified by `cancel_request_id` on one context completes (cancelled or otherwise)
- **THEN** that context's `cancel_request_id` is cleared so a later request reusing the id is not spuriously cancelled

#### Scenario: Cancellation does not cross contexts
- **WHEN** two contexts each have an active request and one context cancels its own request id
- **THEN** only that context's request aborts; the other context's request continues even if the numeric request ids match

### Requirement: Single done delivery
The Sidecar SHALL deliver exactly one done event per request. The `[DONE]` compatibility marker and `message_stop` SHALL be mutually exclusive at dispatch time (a `done_dispatched` guard checked when pushing the done event), so a successful response that contains both (as recorded in the DeepSeek endpoint fixture) triggers only one on_done.

#### Scenario: message_stop and [DONE] both present
- **WHEN** the stream contains both `message_stop` and a trailing `data: [DONE]`
- **THEN** on_done fires exactly once

### Requirement: Tool use remains block-complete delivery
Tool use JSON SHALL continue to be delivered only at `content_block_stop` after all `input_json_delta` fragments are accumulated and parsed. No incremental tool_use events SHALL be emitted.

#### Scenario: Tool use delivered at block stop
- **WHEN** a tool_use block streams input_json_delta fragments
- **THEN** on_tool_call fires once at content_block_stop with the complete JSON

### Requirement: API 报错时要说明原因

旧接口的上层报错 SHALL 包含 HTTP 状态和已有服务端原因。私有模型网关 SHALL 限于状态、固定分类和预定义建议，不回传、记录未知字段、服务端原文或凭据。私有 400、422 区分工具结果配对、消息、参数、媒体和上下文，未知原因不猜测。认证与上下文长度错误保留既有处理。

#### Scenario: 私有网关参数拒绝
- **WHEN** 私有网关收到含错误字段与敏感正文的 400
- **THEN** 回调仅含状态、既有元数据和已知固定分类及建议。未知正文不显示也不触发重试。

#### Scenario: 4xx 的错误文本带上服务端原因

- **WHEN** 旧接口端点返回 HTTP 400，正文是 `{"error":{"message":"insufficient balance"}}`
- **THEN** 交给上层的错误文本 SHALL 同时含状态码与 `insufficient balance`；把原因去掉（只留状态码）SHALL 让对应用例失败

#### Scenario: 401 也带上服务端原因

- **WHEN** 旧接口端点返回 HTTP 401，正文里带了原因
- **THEN** 错误文本 SHALL 在指明鉴权失败的同时带上那段原因，SHALL NOT 只有一句固定话术

#### Scenario: 读不出原因时不编

- **WHEN** 旧接口端点返回 4xx 但正文为空或不含可读原因
- **THEN** 错误文本 SHALL 只报状态码并注明"没有更多信息"，SHALL NOT 编一个原因

### Requirement: EOF trailing SSE frame flush, RAII callback teardown, and lock-safe crash dump
`model_gateway.cpp` SHALL flush any remaining non-empty buffered SSE line upon stream EOF even if the server omits a trailing newline, SHALL clear callback slots and matching `cancel_request_id` via an RAII scope guard on all exit paths of `ModelGateway::execute`, and SHALL NOT hold `g_ffi_ring_mutex` across `crash_log` calls inside `dump_ffi_ring_buffer()`. `crash_handler.cpp` SHALL guard crash dump execution with an atomic reentrancy flag and avoid heap-allocating rotation inside SEH crash handlers.

#### Scenario: SSE stream ending without trailing newline still delivers final event
- **WHEN** a `/v1/messages` response stream ends with `data: {"type":"message_stop"}` without a terminating `\n`
- **THEN** `model_gateway` flushes the buffered line at EOF and dispatches the final event cleanly.

### Requirement: Dynamic output-limit fallback for strict Anthropic-compatible proxy summaries
When a summary-profile request (`seam`, `l1`, `l2`, or `brief`) to a non-`api.anthropic.com` endpoint omits `max_tokens` and receives an HTTP `400` `invalid_request_error`, the core SHALL preserve the failed attempt in lossless history, record the `(base_url, model)` pair as requiring an output limit, and retry once with the model/provider's dynamic output ceiling (`min(catalog max_output_tokens, remaining_window)` or `remaining_window` when catalog output is absent). The retry SHALL NOT use any hardcoded compaction design constant. Subsequent summary requests to the same `(base_url, model)` SHALL send the dynamic output ceiling on the first attempt without affecting other models on the same proxy.

#### Scenario: Proxied strict model recovers from HTTP 400 on omitted summary max_tokens
- **WHEN** a compaction summary request to a local/custom proxy (e.g. `magpie` forwarding `kimi/kimi-for-coding-highspeed`) omits `max_tokens` and returns HTTP 400 `invalid_request_error`
- **THEN** the core preserves the HTTP 400 attempt in history, learns `(base_url, model)`, retries once with the model's dynamic profile output ceiling (not a hardcoded compaction constant), and uses the dynamic ceiling on the first attempt of subsequent summaries for that `(base_url, model)`.

#### Scenario: Non-strict sibling model on the same proxy keeps omitting max_tokens
- **WHEN** `(base_url, "kimi/kimi-for-coding-highspeed")` is learned as requiring `max_tokens` and another model (e.g. `deepseek/deepseek-flash`) on the same `base_url` runs a summary
- **THEN** the sibling model still omits `max_tokens` unless it also returns an HTTP 400 requiring an output limit.

### Requirement: 按会话与成员隔离的稳定 `metadata.user_id`

C++ Sidecar SHALL 提供向后兼容的可选接口 `set_gateway_user_id`，允许调用方为单次 `gateway_transport` 请求指定稳定的 `metadata.user_id`（字符集 `[a-zA-Z0-9\-_]`，长度 ≤ 512）；未设置或传入空值时继续默认发送 `"aliasagent"`。核心 SHALL 为同一会话及同一成员派生跨轮恒定的 `metadata.user_id`，以隔离不同会话与不同群成员的网关缓存路由。

#### Scenario: 指定成员级 user_id 写入 `/v1/messages` 请求体
- **WHEN** 调用方在发起网关请求前调用 `set_gateway_user_id(transport, "aliasagent-0123456789abcdef01234567")`
- **THEN** `/v1/messages` 出站 JSON 包含 `metadata.user_id == "aliasagent-0123456789abcdef01234567"`

#### Scenario: 未指定或非法字符安全回退默认值
- **WHEN** 调用方未调用 `set_gateway_user_id` 或传入空字符串
- **THEN** `/v1/messages` 出站 JSON 保持默认 `metadata.user_id == "aliasagent"`，既有 FFI 调用方零破坏

### Requirement: 私有模型网关对常见供应商 HTTP 与 SSE 故障输出固定分类而不回显正文

私有模型网关（`private_transport == true`）在遇到 `HTTP 401`、`402`、`403`、`429`、`5xx` 以及流式 SSE `type == "error"`（检查错误对象的 `type`、`code` 与已知关键词）故障时，SHALL 输出封闭的固定分类前缀（`provider_auth_failed:`、`provider_billing_exhausted:`、`provider_permission_denied:`、`provider_rate_limited:`、`provider_upstream_error:`）与预定义建议，并保留 HTTP 状态码与 `end` 类型，MUST NOT 回显任意上游响应正文、未知字段或凭据；既有 `400`/`413`/`422` 的上下文超限与五类请求体诊断及非私有旧网关路径保持不变。

#### Scenario: 私有网关收到 HTTP 402/429/403/5xx 或 SSE 限流/过载错误时给出固定分类且零正文泄露

- **WHEN** 私有模型网关请求上游返回 `HTTP 402`、`429`、`403`、`503` 或 HTTP 200 SSE 错误对象（如 `error.type="rate_limit_error"` / `overloaded_error`），且响应体包含内部账单/追踪正文与合成密钥片段
- **THEN** 网关错误包含对应封闭分类前缀（如 `provider_billing_exhausted:` / `provider_rate_limited:` / `provider_permission_denied:` / `provider_upstream_error:`）与对应 HTTP 状态码或 `end=sse_error`，且绝不包含响应体原文或密钥片段

