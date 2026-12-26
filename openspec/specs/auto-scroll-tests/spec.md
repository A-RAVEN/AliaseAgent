## Purpose

> **禁止额外采集对话数据。** 涉及真实对话时，只用现有 CLI 逐一核对原群相关成员的「真实上下文」与已有记录。禁止另开监听、轮询抓取、埋点、另存快照、导出正文或复制数据库。截图只验界面，禁止只凭前端消息或截图判断对话过程。

验证聊天消息列表在发送用户消息、收到助手流式文本和追加最终回复时自动滚动到底部。用户手动向上滚动查看历史消息后，自动滚动应尊重当前阅读位置。

## Requirements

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
