# model-gateway

[全测说明](../README.md) · [规格目录](../specs.md)。禁止额外采集对话数据。以下为用例合同，旧版或在途合同不授权执行与当前规则冲突的操作。

### S-8b0c0fa1c53bb4ad.97af26afb2cdf7c1 Input usage surfaced

**Usage telemetry** · 主规格

- **WHEN** the SSE stream contains `message_start` with a usage block
- **THEN** the sidecar parses and forwards the measured input token count (`input_tokens`) to 旧核心

### S-4fa77d3fcc912a11.b8669262272392ba Output usage surfaced

**Usage telemetry** · 主规格

- **WHEN** the SSE stream contains `message_delta` with a usage block
- **THEN** the sidecar forwards the measured output token count (`output_tokens`) to 旧核心

### S-7a8df8ac1425d167.f790e3baf2854f6b Successful API call

**Anthropic-compatible Messages API call** · 主规格

- **WHEN** `send_message` is invoked with valid parameters
- **THEN** an HTTP POST is sent to `{base_url}/v1/messages` with streaming enabled

### S-c73dec5751c45b13.1c1f011795289581 API key from config

**Anthropic-compatible Messages API call** · 主规格

- **WHEN** constructing the request
- **THEN** the API key is read from the provider configuration passed by 旧核心

### S-c24bcace2cea4e06.90871c0d8da8a114 Invalid API key

**Anthropic-compatible Messages API call** · 主规格

- **WHEN** the API returns HTTP 401
- **THEN** `on_done` is called with error code and "Authentication failed" message

### S-5342ec98eb156eed.97d8cf3838482f73 Parse text delta

**SSE stream parsing** · 主规格

- **WHEN** SSE event contains `{"type": "content_block_delta", "delta": {"type": "text_delta", "text": "Hello"}}`
- **THEN** `on_chunk` callback is invoked with "Hello"

### S-8626161cf71efa84.bf4845612018e29b Parse message stop

**SSE stream parsing** · 主规格

- **WHEN** SSE event contains `{"type": "message_stop"}`
- **THEN** `on_done` callback is invoked with code 0 and the `stop_reason` accumulated from `message_delta`

### S-e5a5dc4f37cda1d6.1c9569a4c2e7ede4 Parse error event

**SSE stream parsing** · 主规格

- **WHEN** SSE event contains `{"type": "error", "error": {"message": "..."}}`
- **THEN** `on_done` callback is invoked with non-zero code and the error message

### S-781de2f36cb3d02d.512bdbe5ac889230 Single input_json_delta

**input_json_delta accumulation** · 主规格

- **WHEN** SSE stream contains `content_block_start` (tool_use, input:{}) → `input_json_delta` (full JSON) → `content_block_stop`
- **THEN** the complete input JSON is parsed and included in the `on_tool_call` payload

### S-57dd6155740f155f.80c6666eafdc9758 Fragmented input_json_delta

**input_json_delta accumulation** · 主规格

- **WHEN** SSE stream contains multiple `input_json_delta` events for the same block index with incremental `partial_json` strings
- **THEN** all fragments are concatenated and parsed as a single JSON object at `content_block_stop`

### S-aae5cd4befe5cbcb.671f3b61395e85a0 Malformed JSON in a closed tool_use block yields structured error instead of crashing the step

**input_json_delta accumulation** · 主规格

- **WHEN** SSE stream contains a properly framed `tool_use` block whose accumulated `partial_json` has invalid JSON syntax (e.g. a trailing extra `]`) and `stop_reason` is `"tool_use"`
- **THEN** `on_tool_call` emits the tool call with `input: null` and non-empty `malformed_input_error`, `on_done` completes with `code = 0`, and the host refuses the whole batch without executing any tool while returning an error `tool_result` so the model can self-correct on the next turn (and `max_tokens` truncation still fails with the truncation error first)

### S-bdbe7c6a6802c2a2.0c451cebbbbbdc9c Broken tool stream framing still fails gateway done

**input_json_delta accumulation** · 主规格

- **WHEN** SSE stream contains an orphan `input_json_delta` without `content_block_start` or terminates with an unclosed `tool_use` block
- **THEN** `on_done` reports `code = -1` and `"invalid gateway tool input"`

### S-bfd25bcd0295c257.cdb80af2603fb78d Tool use requested

**Tool use detection** · 主规格

- **WHEN** SSE stream contains `content_block_start` (tool_use) → `input_json_delta` (accumulated) → `content_block_stop`
- **THEN** `on_tool_call` is invoked with JSON containing tool id, name, and fully resolved input parameters

### S-40b34eed2529c91b.08819b786caa4157 Thinking block with signature

**Thinking block handling** · 主规格

- **WHEN** SSE stream contains `content_block_start` (thinking) → `thinking_delta` ×N → `signature_delta` → `content_block_stop`
- **THEN** `on_thinking` is invoked with complete thinking and signature fields

### S-e2e19d3529e48c86.9b50fd012e97f394 No thinking in response

**Thinking block handling** · 主规格

- **WHEN** the model is not using extended thinking or thinking is disabled
- **THEN** no `on_thinking` callback is invoked, no thinking-related warnings are logged

### S-30a65299757b9d13.d81975f5b4a7027d tool_use stop reason

**stop_reason extraction** · 主规格

- **WHEN** `message_delta` contains `delta.stop_reason: "tool_use"`
- **THEN** `on_done` receives `stop_reason = "tool_use"`

### S-03ac631a1c1830bb.d18f988e3d35a845 end_turn stop reason

**stop_reason extraction** · 主规格

- **WHEN** `message_delta` contains `delta.stop_reason: "end_turn"`
- **THEN** `on_done` receives `stop_reason = "end_turn"`

### S-a245c132d6e814d4.24696664843a077e Assistant message with text only

**Content array format** · 主规格

- **WHEN** an assistant message contains only text
- **THEN** its content is `[{"type":"text","text":"..."}]`, not a bare string

### S-cb65f9a61416b9bd.e3aa3f78f9ba272e Assistant message with tool_use

**Content array format** · 主规格

- **WHEN** an assistant message contains a tool_use block
- **THEN** its content is `[{"type":"tool_use","id":"...","name":"...","input":{...}}]`, not a bare tool_use object

### S-09ed0f04f14f2a8b.9a56fa4c96eb317e Tool result message content

**Content array format** · 主规格

- **WHEN** a tool result is sent back to the API
- **THEN** its content is `[{"type":"tool_result","tool_use_id":"...","content":"..."}]`, not a bare tool_result object

### S-6ef267c3ab547e8c.d9fc334b2946a7d5 Request timeout

**HTTP timeout** · 主规格

- **WHEN** the API does not respond within the timeout period
- **THEN** the connection is closed and `on_done` is called with a timeout error

### S-57f49225a20cc20f.fa35e40768d3551e Request logging

**C++ logging** · 主规格

- **WHEN** an HTTP request is initiated
- **THEN** the request URL, HTTP method, model name, and full request body are written to the log

### S-243a6ff4544f6dcb.a0ed772642a9f6e4 Response status logging

**C++ logging** · 主规格

- **WHEN** an HTTP response is received
- **THEN** the response status code is written to the log

### S-2626d96e6f465942.235f58f39ed83184 SSE event type logging

**C++ logging** · 主规格

- **WHEN** each SSE event is received and parsed
- **THEN** the event type (e.g. `content_block_delta`, `message_stop`, `error`) is written to the log

### S-958227d8b52388f8.8eb88f2a577e3a6b Unrecognized SSE event

**C++ logging** · 主规格

- **WHEN** an SSE event with an unrecognized or unexpected event type is received
- **THEN** a warning is written to the log with the raw event type string

### S-1db5ba3371814312.bb497a10b4c7f1e3 JSON parse failure

**C++ logging** · 主规格

- **WHEN** SSE event data fails to parse as valid JSON
- **THEN** an error is written to the log with the raw data fragment (truncated to 512 characters)

### S-bcf1ce7082a4cac6.d855cb4991dca687 Non-200 HTTP response

**C++ logging** · 主规格

- **WHEN** the API returns HTTP ≥ 400
- **THEN** the full response body is written to the log (truncated to 2048 characters)

### S-9379ade6ae9a44c3.3717fe2f84e78f5b Adaptive thinking enabled

**Adaptive thinking parameter in request body** · 主规格

- **WHEN** `send_message` receives `thinking_mode = "adaptive"` and `thinking_effort = "high"`
- **THEN** the request JSON body includes `"thinking":{"type":"adaptive","display":"summarized"}`, `"output_config":{"effort":"high"}` and uses the independently resolved output budget

### S-ef03221cbc16a07a.44291ba37fbf2307 Thinking disabled

**Adaptive thinking parameter in request body** · 主规格

- **WHEN** `send_message` receives `thinking_mode = "disabled"` or empty string
- **THEN** the request JSON body explicitly disables thinking without output_config and uses the independently resolved output budget

### S-d207f0ae7374ee4e.b7cf6073e41df0db Summary profile output length is model-governed

**Adaptive thinking parameter in request body** · 主规格

- **WHEN** a summary-profile request is made (thinking disabled for summarization)
- **THEN** the request body sets `thinking.type` to `"disabled"` (so the summary does not spend its budget on reasoning) and does NOT carry a `max_tokens` constant chosen by the compaction design — compatible endpoints omit the field and required-field endpoints receive the dynamically resolved limit

### S-1ae33acd4f5496b6.ee7f004f0942d7af display summarized always set

**Adaptive thinking parameter in request body** · 主规格

- **WHEN** adaptive thinking is enabled
- **THEN** `"display":"summarized"` is always included to ensure visible thinking content on Opus 4.7+ models

### S-af91db09e5ac0a4a.64f3055b5f349171 Request executes on curl thread

**Curl execution on dedicated thread** · 主规格

- **WHEN** `send_message` is invoked
- **THEN** curl runs on a dedicated thread and the FFI call returns only after curl completes

### S-90ec5e134f66ca0f.70a5ab0d2fc65a0b Callbacks fire during stream

**Curl execution on dedicated thread** · 主规格

- **WHEN** SSE events arrive during the curl stream
- **THEN** callbacks (on_chunk, on_thinking) are invoked from the curl thread in real-time, before curl completes

### S-aa7245170d378b1d.c98a5e35d08487d7 Concurrent calls serialize within one context

**Request serialization** · 主规格

- **WHEN** `send_message` is invoked on a context while that context's previous curl thread is still streaming
- **THEN** the second call blocks on that context's request mutex until the first completes, then executes

### S-120c66250728f2d7.da3a84f672b1b59e Different contexts do not serialize globally

**Request serialization** · 主规格

- **WHEN** two contexts each invoke `send_message` while neither has completed
- **THEN** their execution intervals SHALL overlap; the second context SHALL NOT wait for the first context's global completion

### S-4de128a81a821812.9b8a866453bcb716 Curl handle never shared across threads

**Request serialization** · 主规格

- **WHEN** two requests overlap in time
- **THEN** the same CURL handle is never used by more than one thread at any given time (libcurl requirement)

### S-243a58aaab9a98cb.f7f39bbfe40ae833 In-flight request-id cancel

**Cancellation support (request-id targeted cancel)** · 主规格

- **WHEN** `cancel_request(handle, id)` is called while the request with that id on the same context is streaming
- **THEN** the transfer aborts (`CURLE_ABORTED_BY_CALLBACK`), `cancelled` is set (not mislabeled a connection error), and `on_done(-1, "cancelled")` is delivered after join

### S-cda194d865355fbe.1697988c710dad5d Enqueued-not-started request-id cancel

**Cancellation support (request-id targeted cancel)** · 主规格

- **WHEN** `cancel_request(handle, id)` is called while the request with that id on the same context is queued but not yet running
- **THEN** `execute()` aborts at its start check (before network I/O) and delivers `on_done(-1, "cancelled")`

### S-42311e6487aaf911.71f55e3097aa4bb3 Latch cleared after the target resolves

**Cancellation support (request-id targeted cancel)** · 主规格

- **WHEN** the request identified by `cancel_request_id` on one context completes (cancelled or otherwise)
- **THEN** that context's `cancel_request_id` is cleared so a later request reusing the id is not spuriously cancelled

### S-b2243037a026e6ae.9b23eaeff21af9b0 Cancellation does not cross contexts

**Cancellation support (request-id targeted cancel)** · 主规格

- **WHEN** two contexts each have an active request and one context cancels its own request id
- **THEN** only that context's request aborts; the other context's request continues even if the numeric request ids match

### S-22813548cc37bd19.0606e921fb421c8d message_stop and [DONE] both present

**Single done delivery** · 主规格

- **WHEN** the stream contains both `message_stop` and a trailing `data: [DONE]`
- **THEN** on_done fires exactly once

### S-8dc0fe4742f9809c.5a826b06b76b653f Tool use delivered at block stop

**Tool use remains block-complete delivery** · 主规格

- **WHEN** a tool_use block streams input_json_delta fragments
- **THEN** on_tool_call fires once at content_block_stop with the complete JSON

### S-1b5365b4ad620044.2221309e4ea1bb87 私有网关参数拒绝

**API 报错时要说明原因** · 主规格

- **WHEN** 私有网关收到含错误字段与敏感正文的 400
- **THEN** 回调仅含状态、既有元数据和已知固定分类及建议。未知正文不显示也不触发重试。

### S-3aed00eb0f8e08a5.775d18722e2e59a1 4xx 的错误文本带上服务端原因

**API 报错时要说明原因** · 主规格

- **WHEN** 旧接口端点返回 HTTP 400，正文是 `{"error":{"message":"insufficient balance"}}`
- **THEN** 交给上层的错误文本 SHALL 同时含状态码与 `insufficient balance`；把原因去掉（只留状态码）SHALL 让对应用例失败

### S-e792db717634c570.16858d0c239e49d8 401 也带上服务端原因

**API 报错时要说明原因** · 主规格

- **WHEN** 旧接口端点返回 HTTP 401，正文里带了原因
- **THEN** 错误文本 SHALL 在指明鉴权失败的同时带上那段原因，SHALL NOT 只有一句固定话术

### S-5563b73818aaf13f.ffa36cebd73df18a 读不出原因时不编

**API 报错时要说明原因** · 主规格

- **WHEN** 旧接口端点返回 4xx 但正文为空或不含可读原因
- **THEN** 错误文本 SHALL 只报状态码并注明"没有更多信息"，SHALL NOT 编一个原因

### S-efad248d292bf6bd.c4728f56b54ad6d5 SSE stream ending without trailing newline still delivers final event

**EOF trailing SSE frame flush, RAII callback teardown, and lock-safe crash dump** · 主规格

- **WHEN** a `/v1/messages` response stream ends with `data: {"type":"message_stop"}` without a terminating `\n`
- **THEN** `model_gateway` flushes the buffered line at EOF and dispatches the final event cleanly.

### S-63a31897e42b9be4.a1cbe5bafe0dcb3e Proxied strict model recovers from HTTP 400 on omitted summary max_tokens

**Dynamic output-limit fallback for strict Anthropic-compatible proxy summaries** · 主规格

- **WHEN** a compaction summary request to a local/custom proxy (e.g. `magpie` forwarding `kimi/kimi-for-coding-highspeed`) omits `max_tokens` and returns HTTP 400 `invalid_request_error`
- **THEN** the core preserves the HTTP 400 attempt in history, learns `(base_url, model)`, retries once with the model's dynamic profile output ceiling (not a hardcoded compaction constant), and uses the dynamic ceiling on the first attempt of subsequent summaries for that `(base_url, model)`.

### S-0ed62c084942a00e.08270f12cbc4b24e Non-strict sibling model on the same proxy keeps omitting max_tokens

**Dynamic output-limit fallback for strict Anthropic-compatible proxy summaries** · 主规格

- **WHEN** `(base_url, "kimi/kimi-for-coding-highspeed")` is learned as requiring `max_tokens` and another model (e.g. `deepseek/deepseek-flash`) on the same `base_url` runs a summary
- **THEN** the sibling model still omits `max_tokens` unless it also returns an HTTP 400 requiring an output limit.

### S-a0ff84239c1ffe8b.e824d0bf7762083d 指定成员级 user_id 写入 `/v1/messages` 请求体

**按会话与成员隔离的稳定 `metadata.user_id`** · 主规格

- **WHEN** 调用方在发起网关请求前调用 `set_gateway_user_id(transport, "aliasagent-0123456789abcdef01234567")`
- **THEN** `/v1/messages` 出站 JSON 包含 `metadata.user_id == "aliasagent-0123456789abcdef01234567"`

### S-05340bf0c504a28b.3b88506a791dbb98 未指定或非法字符安全回退默认值

**按会话与成员隔离的稳定 `metadata.user_id`** · 主规格

- **WHEN** 调用方未调用 `set_gateway_user_id` 或传入空字符串
- **THEN** `/v1/messages` 出站 JSON 保持默认 `metadata.user_id == "aliasagent"`，既有 FFI 调用方零破坏

### S-22e87a5357e366fa.bc5f0ca82589bc04 私有网关收到 HTTP 402/429/403/5xx 或 SSE 限流/过载错误时给出固定分类且零正文泄露

**私有模型网关对常见供应商 HTTP 与 SSE 故障输出固定分类而不回显正文** · clarify-provider-errors-and-child-failure-context (ADDED)

- **WHEN** 私有模型网关请求上游返回 `HTTP 402`、`429`、`403`、`503` 或 HTTP 200 SSE 错误对象（如 `error.type="rate_limit_error"` / `overloaded_error`），且响应体包含内部账单/追踪正文与合成密钥片段
- **THEN** 网关错误包含对应封闭分类前缀（如 `provider_billing_exhausted:` / `provider_rate_limited:` / `provider_permission_denied:` / `provider_upstream_error:`）与对应 HTTP 状态码或 `end=sse_error`，且绝不包含响应体原文或密钥片段
