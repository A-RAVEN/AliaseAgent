## MODIFIED Requirements

### Requirement: 会话管理 RPC 与侧栏交互
核心 SHALL 提供 `session.create/delete/rename/switchTemplate`，复用 SessionRepository 与 AgentSessionController（组合根须构造其实例并注入回调）。delete SHALL 复刻 Flutter 删除序列（cancel→disposeAndRemove→sessionRepo.delete，含「底层未证明排空不许假装删成功」的失败放弃分支）+ beginDelete/endDelete 守卫；rename/delete SHALL 自查存在性，不存在返回可归因错误（不静默 no-op）。web 侧栏 SHALL 支持新建/删除（确认）/重命名（内联）；侧栏（含页脚）MUST NOT 提供模板选择器或群聊模板说明条——模板切换入口归单聊输入区（见 `web-chat-screen` 的「单聊输入区模板选择器与切换失败提示」），切换失败 SHALL 在**输入区**显示阶段与候选名。

#### Scenario: 新建会话
- **WHEN** 用户点新建按钮
- **THEN** session.create 创建并选中，可立即发消息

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

#### Scenario: 侧栏页脚只剩设置与用户头像
- **WHEN** 用户打开任意会话（单聊或群聊）并查看会话侧栏页脚
- **THEN** 页脚里只有全局设置菜单与用户头像块，没有模板选择器、没有群聊模板说明条；模板切换只能从单聊输入区发起
