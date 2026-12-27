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

### Requirement: 全产品用例手册与全量重测

项目 SHALL 维护固定入口的全产品测试手册，覆盖所有现存功能、历史真实用例和每条新增或修改的规格场景，包括无规格和动态能力。按稳定编号维护前提、动作、预期、反例和证据。全测直接使用手册，不重新搜索整个工程。

#### Scenario: 添加、修订和归档规格
- **WHEN** 新增或修订场景、改名、合并主规格或发现未登记功能
- **THEN** 同步手册，保留旧版映射、历史首败与受影响范围，未同步或冒用旧结果禁止宣称全量完成

#### Scenario: 清理后在唯一开发版全量回归
- **WHEN** 本次授权清理完成、无损历史核心与跨端已知崩溃/死锁修复就绪，并在唯一开发版启动全产品大回归
- **THEN** 对全部实际功能和真实用例以新操作逐项核对，旧结果、模拟、单一示例、截图与局部核心回归均不能抵扣全产品大回归。记录未具备条件的范围及影响，保留新原件。任何必验项缺失、失败或受阻均不得宣称全量通过

