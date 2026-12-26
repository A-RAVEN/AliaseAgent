# widget-interaction-tests

[全测说明](../README.md) · [规格目录](../specs.md)。禁止额外采集对话数据。以下为用例合同，旧版或在途合同不授权执行与当前规则冲突的操作。

### S-12cce7c4eebc5da0.f40ad4e994effc17 User types and sends a message

**Send message flow** · 主规格

- **WHEN** user enters "Hello world" in the input field
- **AND** presses the send button (or Enter key)
- **THEN** the onSendMessage callback is invoked with "Hello world"
- **AND** the input field is cleared

### S-699d0e1076f63007.fa5133ca5bf576c5 Empty message not sent

**Send message flow** · 主规格

- **WHEN** the input field is empty or contains only whitespace
- **THEN** the send button is disabled or pressing Enter does not invoke onSendMessage

### S-59a34f9e1f79a743.7bc220444badf780 First message triggers title update

**Auto-title update after first message** · 主规格

- **WHEN** a session has the default title "New Chat"
- **AND** the first user message "帮我写代码" is sent
- **THEN** the session title in the sidebar updates to reflect the message content (first 30 characters or full message if shorter)

### S-9c8ca34ead9e2b82.8cbc2a7179db52d5 Switch to another session

**Session switching** · 主规格

- **WHEN** two sessions exist with different messages
- **AND** user taps on the second session in the sidebar
- **THEN** the message list updates to show the second session's messages
- **AND** the first session's messages are no longer visible

### S-bcceed35c134a9f0.3c1ea01f0778b55f Tool call occurs during streaming

**Tool call activity display** · 主规格

- **WHEN** a ToolCallActivity with name "list_dir" appears in the tool activities list
- **THEN** a tool call card for "list_dir" is visible in the message area
- **AND** the tool input parameters are displayed on the card

### S-2d56a15cc2ee5045.3d7a55272db34ba7 API error renders error message

**Error state display** · 主规格

- **WHEN** a message with `role: assistant` and content prefixed with "Error:" is added to the message list
- **THEN** the error message appears as a standard assistant bubble
- **AND** the error text (including the "Error:" prefix) is visible to the user

### S-2c631e0f1fd3eb0d.b197943d4aeca1d8 New chat from sidebar

**New chat creation** · 主规格

- **WHEN** user presses the "New Chat" button in the sidebar
- **THEN** a new session with default title "New Chat" is created
- **AND** the message area clears to show the empty state placeholder
