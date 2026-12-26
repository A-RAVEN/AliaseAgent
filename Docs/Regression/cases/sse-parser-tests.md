# sse-parser-tests

[全测说明](../README.md) · [规格目录](../specs.md)。禁止额外采集对话数据。以下为用例合同，旧版或在途合同不授权执行与当前规则冲突的操作。

### S-199f3818cbd2f48e.320dfa4070a12395 Single text delta

**Parse text delta event** · 主规格

- **WHEN** SSE stream contains `{"type": "content_block_delta", "delta": {"type": "text_delta", "text": "Hello"}}`
- **THEN** the on_chunk callback is invoked with "Hello"

### S-ba17da2f6968d83b.74e0c2c2b3c52264 Multiple sequential text deltas

**Parse text delta event** · 主规格

- **WHEN** SSE stream contains two consecutive content_block_delta events with text
- **THEN** on_chunk is invoked twice, once per event

### S-54c2c7052bf8ec2e.3d0da3ca0241cd51 Empty text in text_delta

**Parse text delta event** · 主规格

- **WHEN** SSE stream contains content_block_delta with text_delta where text is "" or missing
- **THEN** on_chunk is invoked with empty string ""

### S-7b5ad4ad765f059f.bd06a385b52d70bd content_block_delta without "delta" field

**Parse text delta event** · 主规格

- **WHEN** SSE stream contains `{"type": "content_block_delta"}` with no "delta" key
- **THEN** the parser does not crash and no callback is invoked

### S-8777b3a3a5901014.18524ab21d5965e7 Single fragment tool use

**Parse tool use events** · 主规格

- **WHEN** SSE stream contains content_block_start (tool_use) → input_json_delta (complete JSON) → content_block_stop
- **THEN** on_tool_call is invoked with JSON containing id, name, and complete input

### S-98646fb5ab460f70.d6a5571da28d3778 Fragmented input_json_delta

**Parse tool use events** · 主规格

- **WHEN** SSE stream contains content_block_start → three input_json_delta events with partial JSON fragments → content_block_stop
- **THEN** all fragments are concatenated and delivered as a single complete JSON in on_tool_call

### S-241f6cd0d8eb3229.fb04cd4f373f813c Multiple tool_use blocks at different indices

**Parse tool use events** · 主规格

- **WHEN** SSE stream contains two tool_use blocks at index 0 and index 1 interleaved
- **THEN** on_tool_call is invoked twice, each with the correct assembled JSON for its index

### S-6e3f7b39e04899b9.2bb69f41d818cc9f tool_use input_json parse failure

**Parse tool use events** · 主规格

- **WHEN** SSE stream contains content_block_start → malformed input_json_delta (not valid JSON) → content_block_stop
- **THEN** the parser SHALL report a failure without invoking on_tool_call for the malformed block and retain subsequent stop reason and usage

### S-5572d9b18c977719.72f864b02d0bde94 Thinking block with signature

**Parse thinking block events** · 主规格

- **WHEN** SSE stream contains content_block_start (thinking) → thinking_delta → signature_delta → content_block_stop
- **THEN** on_thinking is invoked with JSON containing thinking text and signature

### S-33abbded6d63e531.2760cbd0f5cdd8b5 end_turn stop reason

**Parse message_stop event** · 主规格

- **WHEN** SSE stream contains message_delta with stop_reason: "end_turn" followed by message_stop
- **THEN** on_done is called with code 0, empty string error, and stop_reason "end_turn"

### S-935a270b3794df29.736e251a2b365e4b tool_use stop reason

**Parse message_stop event** · 主规格

- **WHEN** SSE stream contains message_delta with stop_reason: "tool_use" followed by message_stop
- **THEN** on_done is called with code 0, empty string error, and stop_reason "tool_use"

### S-e5ec673bb2e21d17.071e6c3e0e6cc5ce message_delta without stop_reason field

**Parse message_stop event** · 主规格

- **WHEN** SSE stream contains message_delta without stop_reason → message_stop
- **THEN** on_done is called with code 0, empty string error, and empty string stop_reason

### S-e936966638556782.175cc2005545f2ee message_stop without prior message_delta

**Parse message_stop event** · 主规格

- **WHEN** SSE stream contains message_stop without any prior message_delta
- **THEN** on_done is called with code 0, empty string error, and empty string stop_reason

### S-ba8c28ccf9f60feb.212e669265d285fe [DONE] marker after message_delta

**Parse [DONE] marker** · 主规格

- **WHEN** SSE stream contains data: [DONE] after a message_delta with stop_reason
- **THEN** on_done is called with code 0 and the carry-forward stop_reason

### S-3762dbe425bca8c9.b21abefad4d0647c [DONE] marker without prior message_delta

**Parse [DONE] marker** · 主规格

- **WHEN** SSE stream contains data: [DONE] with no prior message_delta
- **THEN** on_done is called with code 0, empty string error, and empty string stop_reason

### S-e62a6bf288cbc643.1fe3ad34319d3bc0 Error event with message

**Parse error event** · 主规格

- **WHEN** SSE stream contains `{"type": "error", "error": {"message": "Invalid API key"}}`
- **THEN** on_done is called with code -1 and the error message string, and empty string stop_reason

### S-57cfcc37d9f7fda0.e74bfd6252f981d1 message_start event

**Handle recognized-but-ignored event types** · 主规格

- **WHEN** SSE stream contains `{"type": "message_start", ...}`
- **THEN** the parser does not crash, LOG_INFO is emitted, no callback is invoked

### S-7618cb5ba56149be.c40751e40296f332 ping event

**Handle recognized-but-ignored event types** · 主规格

- **WHEN** SSE stream contains `{"type": "ping"}`
- **THEN** the parser does not crash, no log output, no callback is invoked

### S-944ec3c42690e86c.d7fffb1e99829d13 content_block_start with unknown type (e.g., "text")

**Handle recognized-but-ignored event types** · 主规格

- **WHEN** SSE stream contains content_block_start with type "text" (not tool_use or thinking)
- **THEN** the parser does not crash, LOG_INFO is emitted, no callback is invoked

### S-83265410b77a85a9.5457fba48eb1e834 Unknown event type

**Handle unrecognized event types** · 主规格

- **WHEN** SSE stream contains an event with an unrecognized type field
- **THEN** the parser does not crash
- **AND** LOG_WARN is emitted with the type and a prefix of the raw data

### S-c6b072d401ae796c.acebfc36591b0b36 JSON parse error in data line

**Handle malformed SSE data** · 主规格

- **WHEN** SSE stream contains a data line that is not valid JSON (e.g., truncated or corrupted)
- **THEN** the parser does not crash
- **AND** LOG_ERR is emitted
- **AND** subsequent valid events are still processed correctly

### S-0e3219a14bf2ad93.920ed9a56990124c Thinking + text + tool_use in one stream

**Multi-block stream integration** · 主规格

- **WHEN** SSE stream contains thinking block (index 0), text deltas, and tool_use block (index 1) interleaved
- **THEN** all three callback types fire with correct content, in correct order, with no cross-contamination between index-keyed maps
