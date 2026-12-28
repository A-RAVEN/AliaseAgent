## ADDED Requirements

### Requirement: `session.list` 返回轻量会话活动状态并广播无正文 `session.activity`

核心的 `session.list` SHALL 为每个顶级会话与群（`parent_session_id IS NULL`）返回向后兼容的只读状态摘要字段（`busy`、`runningCount`、`latestPublicSeq`、`needsAttention`、`attentionKey`），且 MUST 通过批量聚合查询完成（按 `group_tasks` 的 `MAX(rowid)` 判定最新任务失败状态，不得按会话逐条 N+1 查询，不改动既有数据库 schema）。

当顶级会话或群发生忙碌态/并行成员数变化、新公开消息落库、群对话轮次终态结算（产生新公开回复或失败）或非自动正式 `group_work` 完成时，核心 SHALL 广播不受背压丢弃的瞬态 `session.activity` 事件（委托子会话 `parent_session_id IS NOT NULL` MUST NOT 发出该事件）：

1. **零正文、零持久化与按连接剥离**：事件载荷 MUST NOT 包含消息正文、工具入参/输出、附件路径或凭据，MUST NOT 写入 `messages` 表；向配对移动端连接广播时 MUST 剥离 `completionNotice`。
2. **完成提示元数据、精准委托标识与活跃窗口感知**：群对话轮次完成（包含纯文本、纯附件或 `group_send`/`claim_note` 产生的公开回复）或失败、以及非自动正式 `group_work` 首次标完成时，仅向本机非配对连接附带 `completionNotice`（含 `kind`、`groupId`、`groupTitle`、`dedupeKey`、`delegationRequestId?` 及 `viewedInActiveDesktop`）；`delegationRequestId` MUST 仅在对应请求真实属于 `delegations WHERE source='@caller'` 时填充（普通群发送/工单为 `null`）；`viewedInActiveDesktop` 由兼容扩展的 `workspace.attach`（空 `{}` 保持原值、传 `activeSessionId` 更新）仅按本机非配对桌面连接计算；全员静默 `[PASS]` 且无公开回复、以及 `cancelled`/`superseded` 轮次 MUST NOT 附带 `completionNotice`。

#### Scenario: `session.list` 批量返回忙碌态、最新公开序号与需关注状态

- **WHEN** 存在一个正在运行的群 A、一个刚产生新公开回复的空闲群 B 与一个最新任务失败的群 C，调用 `session.list`
- **THEN** 返回结果中群 A 的 `busy=true` 且 `runningCount>=1`，群 B 的 `busy=false` 且 `latestPublicSeq>0`，群 C 的 `needsAttention=true` 且带有效 `attentionKey`，且不破坏原有字段契约

#### Scenario: 群对话完成与正式任务完成广播无正文 `session.activity`

- **WHEN** 某顶级群完成一轮产生公开回复的对话或非自动正式 `group_work` 标记为 `done`
- **THEN** 核心广播 `session.activity`（含更新后的状态与仅发给本机非配对连接的 `completionNotice`，普通群发送的 `delegationRequestId` 为 `null`，不含正文与路径），`messages` 表不新增通知行；全员 `[PASS]` 无公开回复或 `cancelled`/`superseded` 时不附 `completionNotice`
