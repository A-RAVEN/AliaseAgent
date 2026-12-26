## MODIFIED Requirements

> **禁止额外采集对话数据。** 仅通过现有 CLI 查原群相关成员的真实上下文和已有记录，不监听、抓取、另存、导出或复制。截图只验界面，不能单凭前端消息判定对话过程。 下文为历史记录，旧取证方法不得复用。

### Requirement: Parse tool use events
The C++ SSE parser SHALL accumulate input_json_delta fragments and deliver the complete tool_use at content_block_stop.

#### Scenario: Single fragment tool use
- **WHEN** SSE stream contains content_block_start (tool_use) → input_json_delta (complete JSON) → content_block_stop
- **THEN** on_tool_call is invoked with JSON containing id, name, and complete input

#### Scenario: Fragmented input_json_delta
- **WHEN** SSE stream contains content_block_start → three input_json_delta events with partial JSON fragments → content_block_stop
- **THEN** all fragments are concatenated and delivered as a single complete JSON in on_tool_call

#### Scenario: Multiple tool_use blocks at different indices
- **WHEN** SSE stream contains two tool_use blocks at index 0 and index 1 interleaved
- **THEN** on_tool_call is invoked twice, each with the correct assembled JSON for its index

#### Scenario: tool_use input_json parse failure
- **WHEN** SSE stream contains content_block_start → malformed input_json_delta (not valid JSON) → content_block_stop
- **THEN** the parser SHALL report a failure without invoking on_tool_call for the malformed block and retain subsequent stop reason and usage
