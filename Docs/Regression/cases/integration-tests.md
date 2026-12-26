# integration-tests

[全测说明](../README.md) · [规格目录](../specs.md)。禁止额外采集对话数据。以下为用例合同，旧版或在途合同不授权执行与当前规则冲突的操作。

### S-438b72a5fa3fd9b8.50132cab94800773 User sends message and receives reply

**End-to-end message send and receive** · 主规格

- **WHEN** a user message "Hello" is sent via ChatArea input
- **AND** FakeSidecar returns chunk("Hi there!") and done(0, "end_turn")
- **THEN** "Hi there!" appears in the message area as an assistant message

### S-34eab6520c2ead74.c86e6aae50592fac Tool call appears during conversation

**Tool call flow** · 主规格

- **WHEN** FakeSidecar emits a tool_call event for "list_dir"
- **THEN** a ToolCallCard with name "list_dir" appears in the message area

### S-46b4e01a318457df.189b9b4b617e0786 First message triggers title update

**Auto-title update** · 主规格

- **WHEN** a session has default title "New Chat"
- **AND** user sends "帮我写代码" as the first message
- **AND** FakeSidecar returns a reply
- **THEN** the session title in the sidebar updates to the first 30 characters of the message

### S-8228d6896a3017aa.94219467f4b93949 API error bubbles up

**Error propagation** · 主规格

- **WHEN** FakeSidecar returns onDone with code 1 and error "Authentication failed"
- **THEN** an error message appears in the message list with the error text

### S-82a25e870597d08c.4f8887d4311a7045 Streaming starts

**Streaming state management** · 主规格

- **WHEN** `sendMessage()` is called
- **THEN** `isStreaming` becomes true
- **AND** the send button is disabled or inactive

### S-91fd8af478340ea8.b741cdbfc1cdeaf1 Streaming ends

**Streaming state management** · 主规格

- **WHEN** `onDone` is called by the sidecar
- **THEN** `isStreaming` becomes false
- **AND** the input field and send button are re-enabled

### S-df8249db1d72bbb9.041fa9b67a91d163 添加、修订和归档规格

**全产品用例手册与全量重测** · preserve-lossless-agent-history (ADDED)

- **WHEN** 新增或修订场景、改名、合并主规格或发现未登记功能
- **THEN** 同步手册，保留旧版映射、历史首败与受影响范围，未同步或冒用旧结果禁止宣称全量完成

### S-d192dc896def972f.f845fe2e8b1b71fa 清理后在唯一开发版全量回归

**全产品用例手册与全量重测** · preserve-lossless-agent-history (ADDED)

- **WHEN** 本次用户主导清理完成并开始重测
- **THEN** 对全部实际功能和真实用例以新操作逐项核对，旧结果、模拟、单一示例与截图均不能抵扣。记录未具备条件的范围及影响，保留新原件。任何必验项缺失、失败或受阻均不得宣称全量通过
