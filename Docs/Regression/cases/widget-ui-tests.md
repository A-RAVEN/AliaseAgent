# widget-ui-tests

[全测说明](../README.md) · [规格目录](../specs.md)。禁止额外采集对话数据。以下为用例合同，旧版或在途合同不授权执行与当前规则冲突的操作。

### S-df58ece2d124ba55.bab55bf3afab784f ChatArea with no messages

**Empty state placeholder text** · 主规格

- **WHEN** ChatArea is rendered with an empty message list
- **THEN** the input field displays "Type a message..." placeholder text

### S-1b5e82d68fbbf337.0e3eb43859907276 User message displayed

**Message bubble rendering** · 主规格

- **WHEN** a message with `role: user` and content "Hello" is in the message list
- **THEN** the text "Hello" is visible in the message area
- **AND** the user bubble is visually distinct from an assistant bubble

### S-a192e8294cae15b3.0439b6c6a7ddc338 Assistant message displayed

**Message bubble rendering** · 主规格

- **WHEN** a message with `role: assistant` and content "Hi there" is in the message list
- **THEN** the text "Hi there" is visible in the message area

### S-bf596489904fc6cb.4dcaa0553319f8dc Sessions exist

**Session sidebar rendering** · 主规格

- **WHEN** SessionSidebar is rendered with 3 sessions and `currentId` matching the second session
- **THEN** all 3 session titles are visible
- **AND** the matched session has a highlighted/selected visual state

### S-602665d9f5cf9f8e.47ca40477719a886 No sessions exist

**Session sidebar rendering** · 主规格

- **WHEN** SessionSidebar is rendered with an empty session list
- **THEN** a "New Chat" button is still visible for creating a new session

### S-f1f88d80c7709ea0.0aac5083c2f7d4ba Tool call card displayed

**Tool call card rendering** · 主规格

- **WHEN** a ToolCallActivity with name "read_file" and input text is in the list
- **THEN** the tool name "read_file" is visible in a distinct card
- **AND** the card is visually differentiated from regular message bubbles

### S-520dd276b8717c01.27815477a4ebd0d7 Error message displayed

**Error message rendering** · 主规格

- **WHEN** a message with `role: assistant` and content starting with "Error:" is in the message list
- **THEN** the error text is visible in a standard assistant bubble
- **AND** the "Error:" prefix identifies it as an error to the user

### S-5ab7698483195dec.58260f349a2ee829 Streaming in progress

**Streaming state indication** · 主规格

- **WHEN** `isStreaming` is true and `streamingText` is "Thinking..."
- **THEN** the streaming text "Thinking..." is visible in the message area
- **AND** a loading indicator or animation is shown to indicate active streaming
