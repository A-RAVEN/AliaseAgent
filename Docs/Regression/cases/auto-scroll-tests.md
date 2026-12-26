# auto-scroll-tests

[全测说明](../README.md) · [规格目录](../specs.md)。禁止额外采集对话数据。以下为用例合同，旧版或在途合同不授权执行与当前规则冲突的操作。

### S-5388d6a40bc4559b.ce5360d1bddd8d69 User message triggers scroll

**Scroll to bottom on new user message** · 主规格

- **WHEN** a user message is added to the message list
- **THEN** the scroll position moves to the bottom of the list

### S-d369370d71d33b4b.690f7c74008272ca Streaming text triggers scroll

**Scroll to bottom on streaming content** · 主规格

- **WHEN** the assistant is streaming a response (isStreaming=true, streamingText updates)
- **THEN** the scroll position stays at the bottom as new text appears

### S-30bc438a43405ff6.26f8a66c717617f8 Done callback triggers final scroll

**Scroll to bottom on stream completion** · 主规格

- **WHEN** the assistant finishes generating (onDone callback) and the final message is appended
- **THEN** the scroll position moves to the bottom
