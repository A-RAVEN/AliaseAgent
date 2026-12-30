## MODIFIED Requirements

### Requirement: 通过 CLI 定位编辑器与核对草稿状态

本机 CLI SHALL 可通过 `workspace.show` 定位模板编辑（含按既有 `id` 打开编辑，以及 `action = "create"` 无 `id` 打开新建模板表单，可选指定已配置或本机外部 `provider` 与允许聚焦字段 `focus`）、建群、邀请成员和群输入框并选择允许聚焦的字段。`workspace.inspect` SHALL 只读查询同一核心下唯一已连接工作区的即时状态（含 `templateEditor` `action = "create"` 的匹配与焦点核对），不发送消息、不保存修改、不返回用户输入正文。生产移动端 MUST NOT 获得这些管理能力。

#### Scenario: 定位并核对
- **WHEN** 调用方指定已有模板或群以及允许的字段，再查询对应目标
- **THEN** 导航回执仅表示已请求。核对显示目标匹配情况、实际字段焦点和草稿摘要，不以已发送推断界面结果

#### Scenario: 通过纯 CLI 打开并核对新建外部模板表单
- **WHEN** 本机调用方发送 `workspace.show { "target": "templateEditor", "action": "create", "provider": "@local/codex", "focus": "toolSearch" }`（本机已检测到可用 Codex 或存在引用模板、当前无未保存脏草稿），再发送 `workspace.inspect { "target": "templateEditor", "action": "create" }`
- **THEN** 核心按与 `template.list` 同源的 provider 可用性校验参数合法并向唯一桌面窗口派发导航，窗口打开新建模板表单（非派生表单、且不误判为脏草稿）、预选 `@local/codex` 并带齐其推荐工具勾选、展开并聚焦 `toolSearch`；`workspace.inspect` 返回 `matched: true` 且不保存任何草稿；若传入未知/不可用 `provider`、同时传 `id`/`modelId`、`inspect` 附带 `provider`，或由移动端调用，则核心拒绝请求且前端绝不静默回退到其他 provider

#### Scenario: 保护未保存内容
- **WHEN** 另一个编辑器（或已有模板表单）仍有未保存修改，或核对时窗口离线、存在歧义或响应过期
- **THEN** 不覆盖原草稿，不采用其他窗口或旧请求的状态，不自动执行保存或发送
