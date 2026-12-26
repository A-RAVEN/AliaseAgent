## Purpose

> **禁止额外采集对话数据。** 涉及真实对话时，只用现有 CLI 逐一核对原群相关成员的「真实上下文」与已有记录。禁止另开监听、轮询抓取、埋点、另存快照、导出正文或复制数据库。截图只验界面，禁止只凭前端消息或截图判断对话过程。

约束端到端收发消息：从输入到落库、再到界面渲染整条链路。测试也覆盖流式状态切换、工具调用展示、首条消息触发的自动标题更新和 API 错误的传递。

## Requirements

### Requirement: End-to-end message send and receive
The system SHALL verify the full message send→receive→render pipeline using a FakeSidecar and fake repos.

#### Scenario: User sends message and receives reply
- **WHEN** a user message "Hello" is sent via ChatArea input
- **AND** FakeSidecar returns chunk("Hi there!") and done(0, "end_turn")
- **THEN** "Hi there!" appears in the message area as an assistant message

### Requirement: Tool call flow
The system SHALL verify that tool call events are rendered as ToolCallCard widgets.

#### Scenario: Tool call appears during conversation
- **WHEN** FakeSidecar emits a tool_call event for "list_dir"
- **THEN** a ToolCallCard with name "list_dir" appears in the message area

### Requirement: Auto-title update
The system SHALL verify that the session title updates from "New Chat" after the first message.

#### Scenario: First message triggers title update
- **WHEN** a session has default title "New Chat"
- **AND** user sends "帮我写代码" as the first message
- **AND** FakeSidecar returns a reply
- **THEN** the session title in the sidebar updates to the first 30 characters of the message

### Requirement: Error propagation
The system SHALL verify that error stop reasons are reflected in the UI.

#### Scenario: API error bubbles up
- **WHEN** FakeSidecar returns onDone with code 1 and error "Authentication failed"
- **THEN** an error message appears in the message list with the error text

### Requirement: Streaming state management
The system SHALL verify that streaming state transitions correctly during message sending.

#### Scenario: Streaming starts
- **WHEN** `sendMessage()` is called
- **THEN** `isStreaming` becomes true
- **AND** the send button is disabled or inactive

#### Scenario: Streaming ends
- **WHEN** `onDone` is called by the sidecar
- **THEN** `isStreaming` becomes false
- **AND** the input field and send button are re-enabled
