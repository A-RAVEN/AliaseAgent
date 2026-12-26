# markdown-render-tests

[全测说明](../README.md) · [规格目录](../specs.md)。禁止额外采集对话数据。以下为用例合同，旧版或在途合同不授权执行与当前规则冲突的操作。

### S-b4d6835daacdaa0e.f03dd9fe2727ae35 Fenced code block with language

**Code block rendering** · 主规格

- **WHEN** an assistant MessageBubble contains a fenced code block with language identifier (e.g., ```旧核心)
- **THEN** the code block is rendered with a monospace font family
- **AND** the code block has a distinct background color from the message text

### S-5859dfb2b94f71fd.558cb2f30fac870d Fenced code block without language

**Code block rendering** · 主规格

- **WHEN** an assistant MessageBubble contains a fenced code block without language identifier (```)
- **THEN** the code block is rendered with monospace font
- **AND** the code block has a distinct background color from the message text

### S-0f9998e59c8f38a9.c71d511e85d71018 Inline code within normal text

**Code block rendering** · 主规格

- **WHEN** an assistant MessageBubble contains `inline code` surrounded by backticks
- **THEN** the inline code is rendered with monospace font, visually distinct from surrounding text

### S-c2780a70025d6c14.f80e08624cca7e09 Bold text

**Markdown formatting** · 主规格

- **WHEN** an assistant message contains **bold** Markdown
- **THEN** the bold text is rendered with FontWeight.bold or equivalent

### S-a3c626259487ef3d.eb84d7f1cbf48ec0 Italic text

**Markdown formatting** · 主规格

- **WHEN** an assistant message contains *italic* Markdown
- **THEN** the italic text is rendered with italic font style

### S-37885e16f7ca2a6f.902daac6d27097f1 Links

**Markdown formatting** · 主规格

- **WHEN** an assistant message contains a Markdown link [text](url)
- **THEN** the link text is rendered as tappable/colored text

### S-3540b1482fc979c9.0d9b2845668531a4 Unordered list

**Markdown formatting** · 主规格

- **WHEN** an assistant message contains `- item1\n- item2`
- **THEN** the items are rendered as a bulleted list
