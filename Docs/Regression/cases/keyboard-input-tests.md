# keyboard-input-tests

[全测说明](../README.md) · [规格目录](../specs.md)。禁止额外采集对话数据。以下为用例合同，旧版或在途合同不授权执行与当前规则冲突的操作。

### S-d762e3934d339172.b1d957fa94451bbd Enter submits non-empty input

**Enter key submits message** · 主规格

- **WHEN** the input field has text "Hello" and user presses Enter (without Shift)
- **THEN** the message "Hello" is passed to the onSendMessage callback
- **AND** the input field is cleared

### S-d6b73572d5d99b4b.44bd283b308dca0a Enter on empty input does nothing

**Enter key submits message** · 主规格

- **WHEN** the input field is empty or whitespace-only and user presses Enter
- **THEN** no message is sent
- **AND** the input field remains empty

### S-60c9c5b50382e76e.3c07a3a2330039f0 Shift+Enter adds newline

**Shift+Enter inserts newline** · 主规格

- **WHEN** the input field has text "Line1" and user presses Shift+Enter
- **THEN** a newline is inserted (text becomes "Line1\n")
- **AND** no message is sent

### S-c70d7df453181d28.f54e2e163724a53d Multiple Shift+Enter

**Shift+Enter inserts newline** · 主规格

- **WHEN** user presses Shift+Enter twice in an empty input field
- **THEN** the input contains two newline characters
- **AND** no message is sent
