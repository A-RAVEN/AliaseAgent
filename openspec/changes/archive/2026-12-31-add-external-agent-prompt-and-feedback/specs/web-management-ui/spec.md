## ADDED Requirements

### Requirement: 桌面端提供一键复制外部 Agent 提示词与统一反馈面板
桌面 Web 界面 SHALL 在左侧栏页脚（仅本机桌面端，远程移动端隐藏，且不改变 `GlobalSettingsMenu` 既有的「Provider 配置 / 模板配置」两项菜单）提供 **「复制 Agent 提示词」** 与 **「反馈问题」** 两个清晰入口：
- 点击「复制 Agent 提示词」SHALL 通过 `external.guide` 获取当前环境的最新提示词并写入系统剪贴板，展示明确复制成功或失败提示；
- 点击「反馈问题」SHALL 打开轻量 `FeedbackPanel` 覆盖层，支持选择分类、填写标题与描述、开关并预览脱敏环境诊断正文、按需配置或清除本机 GitHub Fine-grained PAT（仅展示已配置/未配置状态，绝不回显明文），并根据是否已配置 Token 提供直接提交 GitHub Issue（成功后展示可点击 Issue 链接）或打开预填 GitHub Issue 网页表单 / 复制 Markdown 的操作。

#### Scenario: 一键复制外部 Agent 使用提示词
- **WHEN** 用户在桌面端侧栏页脚点击「复制 Agent 提示词」
- **THEN** 前端请求 `external.guide`，将返回的最新提示词写入剪贴板并在按钮上显示短暂「已复制」反馈；不打开额外弹窗，不中断当前聊天会话

#### Scenario: 通过反馈面板提交 GitHub Issue 或降级为网页预填
- **WHEN** 用户打开「反馈问题」面板填写标题和描述并勾选「附带脱敏环境信息」
- **THEN** 预览区可见完整脱敏 Markdown（仅含版本/系统/环境元数据，不含聊天正文与 Token）；已配置 Token 时点击提交调用 `feedback.submit` 并展示返回的 GitHub Issue 编号与链接；未配置 Token 时可直接点击打开预填好的 GitHub Issue 网页链接或复制 Markdown

#### Scenario: 远程移动端与全局设置菜单边界保持不变
- **WHEN** 页面处于 `remoteMobile` 模式或打开「设置」菜单
- **THEN** 远程移动端不显示本机「复制 Agent 提示词」与「反馈问题」入口；桌面端 `GlobalSettingsMenu` 仍保持恰好两项（「Provider 配置」「模板配置」）

## MODIFIED Requirements

### Requirement: 会话管理 RPC 与侧栏交互
核心 SHALL 提供 `session.create/delete/rename/switchTemplate`，复用 SessionRepository 与 AgentSessionController（组合根须构造其实例并注入回调）。delete SHALL 复刻 旧界面框架 删除序列（cancel→disposeAndRemove→sessionRepo.delete，含「底层未证明排空不许假装删成功」的失败放弃分支）+ beginDelete/endDelete 守卫；rename/delete SHALL 自查存在性，不存在返回可归因错误（不静默 no-op）。web 侧栏 SHALL 支持新建/删除（确认）/重命名（内联）；侧栏（含页脚）MUST NOT 提供模板选择器或群聊模板说明条——模板切换入口归单成员群输入区（见 `web-chat-screen` 的「单聊输入区模板选择器与切换失败提示」），切换失败 SHALL 在**输入区**显示阶段与候选名。

#### Scenario: 新建会话
- **WHEN** 用户从列表打开建群草稿并确认
- **THEN** 通过 group.create 创建并选中完整群，可立即发消息，兼容调用 session.create 仍可使用

#### Scenario: 删除会话需确认且守卫生效
- **WHEN** 用户点删除并确认
- **THEN** 先弹确认；删除走 beginDelete 守卫（删除进行中拒绝切换、等待在途切换），清理上下文，侧栏移除；底层未证明排空时不假装删成功

#### Scenario: 删除进行中切换被拒
- **WHEN** session.delete 进行中调用 session.switchTemplate
- **THEN** 返回 deleting 阶段可归因拒绝，删除不得先于在途切换返回

#### Scenario: 重命名/删除不存在会话可归因
- **WHEN** 对不存在的 sessionId 调 rename/delete
- **THEN** 返回可归因错误，不静默 no-op

#### Scenario: 切换模板失败可归因
- **WHEN** 用户从单聊输入区切换到预检失败的模板
- **THEN** 输入区显示失败阶段与候选名，旧实例与数据库不变，不静默退回 general

#### Scenario: 侧栏页脚职责分明
- **WHEN** 用户打开任意会话（单聊或群聊）并查看会话侧栏页脚
- **THEN** 页脚保留设置与用户头像，连接入口独立于设置菜单，按终端显示「连接手机」或「当前电脑」；桌面本机模式额外提供独立的「复制 Agent 提示词」与「反馈问题」轻量入口（远程移动端隐藏）。没有切换模板的常驻控件或群聊模板说明条
