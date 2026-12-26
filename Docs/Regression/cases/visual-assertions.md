# visual-assertions

[全测说明](../README.md) · [规格目录](../specs.md)。禁止额外采集对话数据。以下为用例合同，旧版或在途合同不授权执行与当前规则冲突的操作。

### S-b17de608911d1070.6c39d5f4bdcf458f App window is visible and PowerShell is available

**Screenshot capture of AliasAgent window** · 主规格

- **WHEN** `alias_agent.exe` is running with a visible window
- **AND** PowerShell `CopyFromScreen` captures the primary screen to a PNG file
- **THEN** a PNG file is saved at the specified path
- **AND** the file size is non-zero

### S-22aa894afa84fa3d.22563235212bbd85 Screenshot capture fails

**Screenshot capture of AliasAgent window** · 主规格

- **WHEN** PowerShell is not available or `CopyFromScreen` fails
- **THEN** the step exits with code 1
- **AND** an error message indicates the capture failure

### S-ef79a57a533fe99b.45c7a6476b443ca5 UI unchanged from reference

**Visual regression comparison** · 主规格

- **WHEN** actual screenshot is compared against reference
- **AND** no significant visual difference exists
- **THEN** MCP tool reports minimal or no differences
- **AND** the verification is considered passed

### S-3ca05b63f3655a07.4b3feb82077e8771 UI has changed

**Visual regression comparison** · 主规格

- **WHEN** actual screenshot differs from reference
- **THEN** MCP tool reports the differences
- **AND** the differences are reviewed to determine if intentional (UI feature change) or unintentional (regression)

### S-d8375b234d20e585.e6d019e60b2628d3 Reference image missing

**Visual regression comparison** · 主规格

- **WHEN** the reference screenshot does not exist at the expected path
- **THEN** the comparison is skipped with a warning
- **AND** the actual screenshot is saved for future use as a reference

### S-f6536d454f1518b7.25a8e19c53445406 App launched with no active conversation

**Empty state visual verification** · 主规格

- **WHEN** the app has sessions but no current conversation content
- **THEN** MCP `extract_text_from_screenshot` detects "New Chat" in the sidebar area
- **AND** detects "No messages yet" in the main content area

### S-8f3cb58abb896ffe.c94777496303e0e7 First message sent

**Auto-title visual verification** · 主规格

- **WHEN** the first user message text is 30 characters or fewer
- **THEN** MCP `extract_text_from_screenshot` detects the full message text as the session title in the sidebar

### S-3d3d35b967f30d5a.9303d55e9923da85 Long first message truncated

**Auto-title visual verification** · 主规格

- **WHEN** the first user message exceeds 30 characters
- **THEN** MCP `extract_text_from_screenshot` detects the first 30 characters followed by "..." as the session title

### S-9ee1014bd9303a31.f797ef966ddd6095 Tool call in conversation

**Tool card visual verification** · 主规格

- **WHEN** the model invokes a tool (e.g., `list_dir` or `read_file`)
- **THEN** MCP `analyze_image` detects a card in the message area that is visually distinct from adjacent message bubbles
- **AND** the card displays the tool name and input parameters

### S-c0470f488130d756.c4dfef5719ab5138 API error occurs

**Error state visual verification** · 主规格

- **WHEN** the model API returns an error (e.g., timeout or authentication failure)
- **THEN** MCP `analyze_image` detects an error bubble in the message area
- **AND** the bubble contains the error message text
