## ADDED Requirements

> **禁止额外采集对话数据。** 仅通过现有 CLI 查原群相关成员的真实上下文和已有记录，不监听、抓取、另存、导出或复制。截图只验界面，不能单凭前端消息判定对话过程。 下文为历史记录，旧取证方法不得复用。

### Requirement: Scroll to bottom on new user message
The system SHALL auto-scroll the message list to the bottom when a user sends a message.

#### Scenario: User message triggers scroll
- **WHEN** a user message is added to the message list
- **THEN** the scroll position moves to the bottom of the list

### Requirement: Scroll to bottom on streaming content
The system SHALL auto-scroll to the bottom as assistant streaming text arrives.

#### Scenario: Streaming text triggers scroll
- **WHEN** the assistant is streaming a response (isStreaming=true, streamingText updates)
- **THEN** the scroll position stays at the bottom as new text appears

### Requirement: Scroll to bottom on stream completion
The system SHALL auto-scroll to the bottom when streaming completes and the final assistant message is added.

#### Scenario: Done callback triggers final scroll
- **WHEN** the assistant finishes generating (onDone callback) and the final message is appended
- **THEN** the scroll position moves to the bottom
