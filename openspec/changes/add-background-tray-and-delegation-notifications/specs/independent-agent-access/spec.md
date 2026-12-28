## ADDED Requirements

### Requirement: 应用外独立调用者委托广播无正文瞬态通知事件

当应用外独立调用者（`source == '@caller'`）通过 `participant delegate` 发起新的委托请求（不含幂等重放）或该委托在群链结算进入终态（`completed` / `failed` / `cancelled` / `superseded`）时，核心 SHALL 向本机非配对 WebSocket 连接广播一条不受背压丢弃的瞬态 `delegation.notice` 事件（仅含 `kind`、`groupId`、`groupTitle`、`callerName`、`requestId` 及终态时的 `stopReason`）：

1. **严格先后顺序**：`kind="started"` SHALL 在委托受理落库之后且群链推进（`advance`）之前发出，保证即使群链同步失败或瞬间结束，`started` 也永远先于终态通知。
2. **零正文、零持久化与本机范围**：该事件 MUST NOT 包含委托正文、群公开回复正文、成员私有工具调用/输出、附件本地路径或任何凭据，MUST NOT 写入 `messages` 表，且 MUST NOT 推送给已配对移动端设备连接。
3. **来源隔离**：普通用户在界面/管理 RPC 发起的 `group.send` 与重复提交同一 `clientRequestId` 的幂等重放 MUST NOT 触发新的 `delegation.notice`。

#### Scenario: 应用外调用者发起新委托与结算时各广播一次无正文 `delegation.notice`

- **WHEN** 已授权的应用外调用者向目标群调用 `participant delegate`（新 `clientRequestId`），并在群内执行完成后结算为 `completed`
- **THEN** 核心先广播一次 `kind="started"`、结算时再广播一次 `kind="completed"` 的 `delegation.notice`（含 `groupId`/`groupTitle`/`callerName`/`requestId` 且不含正文与路径，仅本机非配对连接可见），`messages` 表不新增任何通知行；重复提交同一 `clientRequestId` 重放不再广播 `started`

#### Scenario: 普通用户群聊发送不触发 `delegation.notice`

- **WHEN** 用户通过普通 `group.send` 在群内发言并完成回复
- **THEN** 核心不广播 `delegation.notice` 事件
