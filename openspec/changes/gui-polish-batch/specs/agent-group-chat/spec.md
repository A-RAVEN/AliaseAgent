## ADDED Requirements

### Requirement: 群聊不提供会话级模板选择器

群聊主区的发送区 SHALL 保持既有形态：「发言人」下拉（短标签「发言人」+ `h-7` 小下拉）+ 文本输入 + 发送按钮；**MUST NOT** 因为单聊把模板选择器挪进输入区而给群聊也加一个会话模板下拉。群聊没有会话级模板（每个成员的模板来自成员行），因此群聊主区（含发送区）与会话侧栏 MUST NOT 出现 `template-select`、`composer-template-select` 或 `group-template-note` 节点，MUST NOT 让用户对群聊发起 `session.switchTemplate`；成员模板 SHALL 只在成员卡片/成员视图的成员编辑（`member-template-select`）里改。

群聊发送区的「发言人」下拉形态（短标签 + `h-7` 下拉）SHALL 作为单聊输入区模板下拉的对齐基准：两者 SHALL 同高、同圆角、同字号（样式一致性见 `web-chat-screen` 的「单聊输入区模板选择器与切换失败提示」）。群聊打开时 MUST NOT 为「让界面看起来一致」而在群聊里放一个禁用的会话模板下拉或说明条。

#### Scenario: 群聊发送区只有发言人下拉

- **WHEN** 用户打开一个群聊会话
- **THEN** 发送区有 `speaker-select`（高度 `h-7`）、文本输入与发送按钮；页面上没有会话级模板下拉（`template-select` / `composer-template-select`），也没有 `group-template-note` 说明条；成员模板入口只在成员名单的成员编辑里

#### Scenario: 群聊打开时强制选择模板不发 RPC

- **WHEN** 页面上不存在会话模板下拉，或有人程序化派发 `change` / 选择事件试图对群聊切模板
- **THEN** 客户端不发出 `session.switchTemplate`，群会话的 `agent_type` 与成员配置都不变

#### Scenario: 单聊模板下拉不带到群聊

- **WHEN** 用户从单聊切到群聊，再切回单聊
- **THEN** 群聊主区没有任何会话模板控件；切回单聊后模板下拉只在单聊输入区出现（群聊不会因为共享输入区组件而多出一个下拉）
