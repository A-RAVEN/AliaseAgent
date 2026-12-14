## MODIFIED Requirements

### Requirement: Session storage
The system SHALL persist top-level chats as SQLite groups with stable IDs, titles and timestamps. Each member row owns its template and overrides. Existing single chats SHALL use the stored template during migration, with `general` only for previously absent names. Template names remain immutable. An explicit missing template SHALL produce an attributable error. A single-member template switch SHALL validate and update exactly one current member, reread it before constructing its replacement, and display the persisted selection after failure.

A group SHALL NOT create or restore a separate session-level Agent. All top-level entry points SHALL resolve the current members, including one-member chats. A group with multiple members rejects session-level template changes. Every top-level session remains discoverable in the session list.

#### Scenario: Create new session
- **WHEN** user creates a new chat session
- **THEN** a single transaction creates a group with the default title "New Chat", current timestamps and its first member as owner using the selected or default template

#### Scenario: Update session timestamp
- **WHEN** a message is added to a session
- **THEN** the session's `updated_at` field is set to the current time

#### Scenario: Auto-title from first user message
- **WHEN** the first user message is added to a session with the default title "New Chat"
- **THEN** the session title is updated to the first 30 characters of the message content (truncated with "..." if longer)

#### Scenario: Restore uses stored agent type
- **WHEN** a persisted single-member group with a non-default member template is restored
- **THEN** the member Agent uses the stored member template and its model and execution configuration

#### Scenario: Switch the current session template
- **WHEN** the user selects a different valid template for the sole member
- **THEN** the member template changes and subsequent requests use the replacement member configuration

#### Scenario: Switched template survives restoration
- **WHEN** a session's Agent template has been switched and the application later restores that session
- **THEN** restoration uses the newly persisted template rather than `general` or the previously selected template

#### Scenario: Invalid switch has no side effects
- **WHEN** candidate preflight finds a missing template or provider, an invalid context window, or an unknown tool
- **THEN** the error identifies the candidate and leaves the running Agent, persisted member template and selection unchanged

#### Scenario: Switch requires an existing session row
- **WHEN** the session or its sole active member no longer exists at commit time
- **THEN** the switch fails visibly and does not create or register a replacement Agent

#### Scenario: Failure restores the persisted UI value
- **WHEN** retirement, persistence, or replacement creation fails after preflight
- **THEN** the UI reports the failed stage and candidate, rereads the actual member template and displays its persisted value

#### Scenario: Stored template is missing
- **WHEN** a persisted session names an agent type that no longer exists in the template registry
- **THEN** restoration reports the missing template name and does not silently run the session with `general`

#### Scenario: Delete session
- **WHEN** user deletes a session from the sidebar
- **THEN** the session and all its messages are removed from the database (cascading delete)

#### Scenario: 组会话不创建单 Agent
- **WHEN** 启动恢复或任一单 Agent 入口遇到 `kind = group` 的会话
- **THEN** 不为它解析模板、不创建/恢复单 Agent 实例；入口返回可归因错误或路由到组视图，且没有任何单 Agent 请求使用该组的原文

#### Scenario: 多成员群拒绝会话级切换
- **WHEN** 客户端对一个有多名成员的群调用会话级切换模板
- **THEN** 请求被可归因拒绝（指明组会话没有自己的模板），组会话的 `agent_type` 与成员配置都不变

### Requirement: 群主列（schema v13→v14）

历史 v13→v14 迁移 SHALL 继续幂等添加可空的 owner_member_id 列。升级到统一群模型时 SHALL 按有效成员修复归属，旧列的空值仅可用于历史待修复数据或非顶层子运行。读写接口、序列化和数据库中的群主必须一致。

#### Scenario: 迁移只加可空列

- **WHEN** 用 v13 库（含若干既有组）打开升级后的应用
- **THEN** 中间版本仅添加可空列，不更改原字段。继续迁移时按最终版本修复群主，再次打开不重复加列或创建成员

#### Scenario: 新建群保存有效群主

- **WHEN** 任一顶层建群入口成功返回
- **THEN** owner_member_id 指向同一个群的有效成员，群及群主在同一提交中可见

#### Scenario: 模型序列化双向一致

- **WHEN** 读 `Session` 模型与 `group.list` 输出
- **THEN** `ownerMemberId` 在模型、`sessions` 列与 RPC JSON 三处一致（有群主时为该成员 id，无则为 null）

#### Scenario: 移除群主成员不留悬空引用

- **WHEN** 成员移除与群主转让发生竞争
- **THEN** 在写入事务中复核成员和群主。拒绝移除当前群主，提交后群主始终指向有效成员

## ADDED Requirements

### Requirement: 旧顶层聊天原地升级

升级 SHALL 在验证备份后事务迁移顶层会话，保留原始标识、时间线、工作区、回执和子运行关系，不能重放工具或恢复旧授权。

#### Scenario: 带工具和摘要的单聊升级
- **WHEN** 旧聊天含覆盖层、消息、私有思考、工具、附件、压缩依赖、外部线程或发送记录
- **THEN** 原会话 ID、消息 ID 和 seq、附件及回执链接不变，原模板、工具权限、线程及游标、摘要和私有内容归原成员。旧回执按原 ID 可查，历史证据缺失不得补造
- **AND** 连续打开两次只生成一个成员和一个群主，原子运行仍按原父引用查询

#### Scenario: 旧群缺少有效群主
- **WHEN** 群主缺失、已移除或指向其他群
- **THEN** 仅有一人时自动指定，空群提示添加首位成员，多人群提示选择在册成员。后两者修复前拒绝新派工，保留查阅和安全停止能力
- **AND** 有效的旧群主与既有成员 ID、反应和并行配置不变

#### Scenario: 升级中断
- **WHEN** 写入任一成员映射或摘要依赖时出错
- **THEN** 整体回滚，版本号不前进，记录可归因失败，原备份可独立恢复
