# chat-ui

[全测说明](../README.md) · [规格目录](../specs.md)。禁止额外采集对话数据。以下为用例合同，旧版或在途合同不授权执行与当前规则冲突的操作。

### S-9f889dd525fd214d.8c6b457fa70a0338 New session starts empty

**Message list display** · 主规格

- **WHEN** user creates a new session
- **THEN** the message list area is empty with a placeholder hint

### S-37f7989c215b52c5.ff94202948bbc906 User sends a message

**Message list display** · 主规格

- **WHEN** user submits a message via the input box
- **THEN** the message appears immediately in the message list, aligned to the right (or styled as user message)

### S-ab0d2d767c57d068.0fbf380a0b4699d8 Assistant streams response

**Message list display** · 主规格

- **WHEN** the assistant generates a response via SSE streaming
- **THEN** the response text appears incrementally in the message list, aligned to the left (or styled as assistant message)

### S-e2b068f281e92ee8.4335de81df21f40b Scroll to bottom on new content

**Message list display** · 主规格

- **WHEN** new message content appears (user message or streaming assistant response)
- **THEN** the message list auto-scrolls to the bottom

### S-0531cceb635e181c.af5a1c65cca2e116 Code block rendering

**Markdown rendering** · 主规格

- **WHEN** assistant response contains a fenced code block (```)
- **THEN** the code block is rendered with monospace font, visually distinct from normal text

### S-87e66919b605bac6.c84a857c9dc14f45 Inline formatting

**Markdown rendering** · 主规格

- **WHEN** assistant response contains **bold**, *italic*, or `inline code`
- **THEN** each is rendered with appropriate styling

### S-93a5e8ed83651133.744dcbd423f8db71 Submit via Enter

**Message input** · 主规格

- **WHEN** user presses Enter (without Shift) in the input box
- **THEN** the message is submitted and the input box clears

### S-120b5fa6b78963da.b4f3b041266b6f2f Newline via Shift+Enter

**Message input** · 主规格

- **WHEN** user presses Shift+Enter in the input box
- **THEN** a newline is inserted in the input text without submitting

### S-49c0a9b221468db1.c922e5d59e2fcb03 Submit via button

**Message input** · 主规格

- **WHEN** user clicks the send button
- **THEN** the message is submitted and the input box clears

### S-99e18143a2c12cf6.5e6d741f33684579 Empty message blocked

**Message input** · 主规格

- **WHEN** user attempts to submit an empty or whitespace-only message
- **THEN** the message is not sent

### S-09920e98426c47b8.2eba3fd9aa06235e Indicator shows during generation

**Streaming indicator** · 主规格

- **WHEN** user sends a message and the assistant begins generating
- **THEN** a streaming indicator appears in the message list until the response completes

### S-069f78255e18778e.5cc565c1930c36ef Indicator clears on completion

**Streaming indicator** · 主规格

- **WHEN** the assistant finishes generating (on_done callback)
- **THEN** the streaming indicator is removed

### S-05a3a141f9991ae3.86e1548ba81faaff Tool call card appears

**Tool call display** · 主规格

- **WHEN** the model requests a tool invocation (on_tool_call callback)
- **THEN** a tool call card is inserted into the message list showing the tool name and input parameters, positioned directly before the assistant message that triggered the tool call (interleaved with messages, NOT appended after all messages)

### S-d43f131828bd64d7.c09956df0eff1cac Tool result displayed — structured search results

**Tool call display** · 主规格

- **WHEN** a web_search or web_fetch tool execution completes with a structured result
- **THEN** the tool call card updates to show a minimal summary when collapsed, and all individual result items when expanded

### S-f806a6af01fa7fee.3e713cff5296465f Tool result displayed — error state

**Tool call display** · 主规格

- **WHEN** a tool execution completes with an error (network timeout, rate limit, API error)
- **THEN** the tool call card header SHALL show "Error" status with error icon, and the result area SHALL display the error message (collapsible if long)

### S-ddca578b562d4674.6c0166bb096bd7ef Tool result displayed — non-search tools

**Tool call display** · 主规格

- **WHEN** a non-search tool execution (read_file, list_dir, get_current_time) completes with a result
- **THEN** the tool call card updates to show the result summary (collapsible for long results) using the existing string-based display

### S-c162e9528ba4e393.424ba490a50688b6 No empty bubble when model directly calls tool

**Tool call display** · 主规格

- **WHEN** the model issues a tool call before generating any text (tool_use-only response), without any preceding text delta, in both live conversation and session reload
- **THEN** no empty assistant bubble (ChatStreamingItem or ChatMessageItem) SHALL appear before or around the tool call card; only the tool call card SHALL be visible. The intermediate assistant message SHALL still be persisted to the database for API context reconstruction.

### S-7350528f74f1d5c9.b41b79a93a3bec39 Streaming bubble appears on first text

**Tool call display** · 主规格

- **WHEN** the model generates text output (onChunk callback fires for the first time in a turn)
- **THEN** a streaming assistant bubble SHALL be created and display the accumulating text

### S-4a81912fe7bcdb24.4512adf4cd070d29 No empty bubble for tool-only messages on session reload

**Tool call display** · 主规格

- **WHEN** a persisted assistant message has empty content with tool calls (tool_use-only response), and the session is reloaded
- **THEN** no empty ChatMessageItem bubble SHALL be rendered for that message; only the corresponding ToolCallCard items SHALL be displayed

### S-34cef31923e4fafa.f122952817bfc092 Tool cards persist in session history

**Tool call display** · 主规格

- **WHEN** the user switches to a different session and back, or restarts the application
- **THEN** all tool call cards from previous conversation turns are still rendered in their original positions within the message list (interleaved between user and assistant messages according to conversation turn order; NOT appended at the end of the list)

### S-5d149d7f0b60db32.608a3fd7a4e3c12c Switch session

**Session list sidebar** · 主规格

- **WHEN** user clicks on a different session in the sidebar
- **THEN** the message list updates to show that session's messages

### S-d027d73114744e59.911bc155074dd24c Create new session

**Session list sidebar** · 主规格

- **WHEN** user clicks "New Chat" button
- **THEN** a new session is created with default title, and appears at top of session list

### S-8847ed84bfeafda6.70d2727f559c2cb8 Session list updates on new message

**Session list sidebar** · 主规格

- **WHEN** a new message is added to the current session
- **THEN** that session moves to the top of the session list

### S-f2e78c4e7d385aa4.9f80087d3ef65064 Thinking card appears inline

**Thinking card display** · 主规格

- **WHEN** an `on_thinking` callback fires with a complete thinking block and a `ChatThinkingItem` is added to `_chatItems`
- **THEN** a `ThinkingCard` widget appears at its chronological position in the chat list, styled distinctly from both `ToolCallCard` and `MessageBubble`, default collapsed

### S-dea5bf6de82e5458.067b9ac57fdde599 Thinking card header during turn

**Thinking card display** · 主规格

- **WHEN** a thinking block has been received but the overall turn is still in progress
- **THEN** the thinking card header shows an animated "Thinking..." indicator with dots

### S-dd0ea9ce90632a2c.59fa3d867ffa3e35 Thinking card header after turn completion

**Thinking card display** · 主规格

- **WHEN** the turn completes (on_done callback fires)
- **THEN** all thinking card headers switch from animated dots to "· N chars" character count; expand/collapse state is unchanged

### S-48fd7505cd4162a6.68dca8b479e6fcea Click to toggle expansion

**Thinking card display** · 主规格

- **WHEN** user clicks a thinking card header
- **THEN** the card toggles between expanded (showing full thinking text) and collapsed (header only)

### S-6b80e338a919d821.ec7aad4607260cba Multiple thinking cards interleaved

**Thinking card display** · 主规格

- **WHEN** a turn produces thinking → tool_use → thinking → text
- **THEN** the chat list renders in order: ThinkingCard → ToolCallCard → ThinkingCard → MessageBubble

### S-59c5fb945e365753.4e91911369d57845 Visual style

**Thinking card visual distinction** · 主规格

- **WHEN** a `ThinkingCard` is rendered
- **THEN** it uses a muted background color (distinct from tool card blue and message bubble), smaller or italic body text, and a thinking-specific icon

### S-f6f2cc91950e6dcd.b24300a85c19ddf0 Long thinking content

**Thinking card visual distinction** · 主规格

- **WHEN** thinking content exceeds the body max-height (e.g., 400px)
- **THEN** the body uses a scrollable container to prevent layout overflow, matching existing `ToolCallCard` scroll pattern

### S-cec1b8e344179e8c.5385402a16568efe First delta creates card

**Thinking card incremental updates** · 主规格

- **WHEN** the first `thinking_delta` event with a new index arrives in the current turn
- **THEN** a ChatThinkingItem with that index is created and a ThinkingCard renders with the partial text, header showing the streaming indicator

### S-92c082cc877d8ba3.d1e0e4613e47600b Subsequent deltas append content

**Thinking card incremental updates** · 主规格

- **WHEN** a `thinking_delta` event arrives for an existing index in the current turn
- **THEN** the ChatThinkingItem at that index is replaced with a new instance whose content is the previous content plus the delta

### S-b499cc5af8a4a004.e835575e5dead86b Final block replaces content

**Thinking card incremental updates** · 主规格

- **WHEN** the final `type:"thinking"` event arrives for an index
- **THEN** the card content is set to the complete thinking text and the signature is stored

### S-5c8e5bfccc32ea05.d8a670eba236d022 No cross-turn index collision

**Thinking card incremental updates** · 主规格

- **WHEN** a new turn (e.g., a tool-loop follow-up message) streams a thinking delta with index 0
- **THEN** the delta updates the current turn's card only; cards from the previous turn are not modified

### S-4e1917c2c614f420.0ff571215470b63d Switch mid-stream

**Session-switch cancellation does not persist error cards** · 主规格

- **WHEN** a request is streaming in session A and the user switches to session B (cancelRequest issued, cancel context recorded for A)
- **THEN** the cancelled done is processed without storing any error card into session A's history

### S-3c3626995857c792.ea235806ab56ec13 Rapid switch back before cancel completes

**Session-switch cancellation does not persist error cards** · 主规格

- **WHEN** the user switches A→B→A before the cancellation done arrives
- **THEN** the done is still recognized as a switch-cancellation (context captured at switch time) and no error card is stored

### S-988c97f3632b7c72.7f03b497d0af4536 Cancelled request completes successfully

**Session-switch cancellation does not persist error cards** · 主规格

- **WHEN** a switch-cancelled request finishes with doneCode 0 (lost-cancel window)
- **THEN** the cancel context is cleared (a later real error in that session is still surfaced) and the stale request's completion does not tear down a newer request's streaming state

### S-4886cb6008b5a5a7.2ca142dcca84e812 User collapses a streaming card

**Collapse state stays user-controlled during streaming** · 主规格

- **WHEN** the user collapses a card while its thinking is still streaming
- **THEN** it stays collapsed until the user expands it; content continues to accumulate

### S-c966a04f078ab580.6acd0ba0d2ce79b9 Turn completion does not change state

**Collapse state stays user-controlled during streaming** · 主规格

- **WHEN** a turn completes (streaming indicator switches to character count)
- **THEN** each card keeps the exact collapsed/expanded state it had before

### S-27d8368ebeccc6e1.9240aa42cd08631f A send that triggers compaction

**Compaction-in-progress status indicator** · 主规格

- **WHEN** the user sends a message and this send must produce new summaries before its request goes out
- **THEN** the conversation view shows the compaction indicator naming the stage and progress, and keeps showing it (updated as segments complete) until compaction ends

### S-44c5235ddae23a85.feb73f1c028ad2fc A send that does not trigger compaction

**Compaction-in-progress status indicator** · 主规格

- **WHEN** the user sends a message and the accumulated history has not crossed the threshold, so no compaction work runs
- **THEN** the indicator never appears for that send

### S-18e0e899209eb0b5.a97402322d2ceb60 Background compaction is visible and announced as retaining progress

**Compaction-in-progress status indicator** · 主规格

- **WHEN** a background compaction starts in the idle gap after a turn and is about to issue its first compaction-related model request
- **THEN** the indicator appears in the conversation view, states that a new message can proceed while started work retains its progress, and stays until that background compaction ends

### S-d0d6716e957e52e0.88d9a503bc72c42b Indicator clears when compaction ends

**Compaction-in-progress status indicator** · 主规格

- **WHEN** compaction ends by succeeding, failing, throwing, or being explicitly cancelled
- **THEN** the indicator is removed and the view is repainted

### S-ba112e28bdf73fc5.fdeab7fc8f6d0d2c Idle renders nothing

**Compaction-in-progress status indicator** · 主规格

- **WHEN** no compaction is running
- **THEN** the indicator renders no content and occupies no layout space, leaving the existing layout unchanged

### S-06b006fe56ddf6c8.738a80dda4a17102 Status readable by tests

**Compaction-in-progress status indicator** · 主规格

- **WHEN** a test drives a send that triggers compaction
- **THEN** it reads a non-idle compaction status from `ChatScreenState` while compaction runs, and an idle status after compaction ends

### S-afd655587a2a3a47.dbef1df028b8b377 Bubble shows the attached image

**User message images in the bubble** · 主规格

- **WHEN** a user message with one PNG attachment is displayed
- **THEN** an `Image.file` for that path is present in the bubble, and the enclosing constrained box has `maxWidth <= 600` and `maxHeight <= 400`

### S-f12235f6418573eb.047e535b2c1eafd6 Missing file shows the visible fallback

**User message images in the bubble** · 主规格

- **WHEN** a user message's attachment path no longer exists on disk
- **THEN** the bubble contains the text `[图片已丢失：<path>]` and does not throw

### S-44930b335b4c96a7.d5e773777b4c3905 Text-only model shows the notice

**User message images in the bubble** · 主规格

- **WHEN** a user message with an image is displayed while `input_modalities` excludes `image`
- **THEN** the bubble contains the text `模型未声明图片输入，本次没有发送图片`
