## Purpose

> **禁止额外采集对话数据。** 涉及真实对话时，只用现有 CLI 逐一核对原群相关成员的「真实上下文」与已有记录。禁止另开监听、轮询抓取、埋点、另存快照、导出正文或复制数据库。截图只验界面，禁止只凭前端消息或截图判断对话过程。

验证聊天输入框的键盘行为：Enter 提交非空消息并清空输入，空白输入不发送；Shift+Enter 插入换行，连续按键可保留多个换行且不触发发送。

## Requirements

### Requirement: Enter key submits message
The system SHALL submit the input text as a message when the Enter key is pressed without Shift.

#### Scenario: Enter submits non-empty input
- **WHEN** the input field has text "Hello" and user presses Enter (without Shift)
- **THEN** the message "Hello" is passed to the onSendMessage callback
- **AND** the input field is cleared

#### Scenario: Enter on empty input does nothing
- **WHEN** the input field is empty or whitespace-only and user presses Enter
- **THEN** no message is sent
- **AND** the input field remains empty

### Requirement: Shift+Enter inserts newline
The system SHALL insert a newline character in the input field when Shift+Enter is pressed, without submitting.

#### Scenario: Shift+Enter adds newline
- **WHEN** the input field has text "Line1" and user presses Shift+Enter
- **THEN** a newline is inserted (text becomes "Line1\n")
- **AND** no message is sent

#### Scenario: Multiple Shift+Enter
- **WHEN** user presses Shift+Enter twice in an empty input field
- **THEN** the input contains two newline characters
- **AND** no message is sent
