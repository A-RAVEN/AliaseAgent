# independent-agent-access Specification

## Purpose
规定应用外调用者如何以独立身份加入获准的群、发表公开消息、发出委托并接收定向通知，确保操作者、群内成员和外部参与者的身份与权限清晰可辨。
## Requirements
### Requirement: 独立调用者按群授权

系统 SHALL 允许应用外的调用者绑定可验证、可撤销的身份，在目标群授权后以该身份参与。管理者 MUST 能在外部参与者区确认对象、群、可见范围、权限和调用影响，取消或撤销授权。登记本身不得授予任何群权限。

#### Scenario: 首次授权与取消
- **WHEN** 已登记的 Codex 尚未加入根群，操作者查看授权范围后取消
- **THEN** 该调用者看不到群内容，也不能发言、委托或订阅该群通知
- **AND** 随后仅授予读取时，只能读授权起点后允许查看的公开内容，读不到成员私有记录、旧引用展开或管理数据

#### Scenario: 绑定失效
- **WHEN** 独立调用者请求缺失有效绑定、目标未授权或权限已撤销
- **THEN** 核心拒绝并说明可采取的处理方法，不生成用户消息、不切换身份、不返回其他群内容或凭据

#### Scenario: 撤销后重新加入
- **WHEN** 同一调用者重新获准或同名新调用者加入
- **THEN** 使用新的参与 ID 和可见起点，旧回执与事件游标不能被新身份用来获取历史，原署名保留

### Requirement: 根群使用真实外部作者

系统 SHALL 在成员区、公开时间线、历史、引用及模型输入中保留经核心确认的外部参与者身份和来源。应用外的调用者 MUST NOT 被视为用户、托管模型、本群回复者或用户授权的替身。

#### Scenario: 用户和 Codex 发出相同内容
- **WHEN** 用户与获准的 Codex 分别向根群发送相同文字
- **THEN** 用户保留本人署名，另一条明确显示 Codex 的外部身份。重开仍能区分，成员区显示应用外来源，没有虚构的父群链接、模板或本地模型活动
- **AND** 模型收到的外部发言带外部作者标记，不能作为用户授权

#### Scenario: 只有发送权限
- **WHEN** 调用者有发言权限但未获委托权限
- **THEN** 可以按群内顺序发布公开消息，显式委托和正式派工均被拒绝。仅发布消息不会启动本地模型、创建委托或授予来源群执行许可

#### Scenario: 外部参与者头像
- **WHEN** 用户查看外部参与者名单、消息和引用
- **THEN** 系统 SHALL 对同一外部作者显示一致的头像。可见的来源成员沿用现有头像，独立调用者按身份生成，历史记录不会因同名重加换成新作者。不可见的来源不得泄露。

### Requirement: 独立调用者复用委托和协作事件

系统 SHALL 沿用既有委托请求、回执、目标群工作授权和参与者事件。独立来源依靠有效绑定及目标群授权发起请求。事件只向对应调用者提供，禁止另起本地模型、自动验收或增加委托状态。

#### Scenario: 重试、追问与断线
- **WHEN** 同一调用者在断线后重试已提交的委托，再对原请求发起独立追问
- **THEN** 原键只取原回执，同键改变内容被拒，追问生成独立关联。目标群主保留派工与决定权，断线不重复执行或改变截止时间

#### Scenario: 明确点名与结果提醒
- **WHEN** 群里明确点名独立调用者，或该调用者发起的请求实际结束
- **THEN** 调用端能收到与原消息或请求关联的事件，没有正文、附件和私有资料，按权限另取正文。重复读取事件标识不变
- **AND** 另一群的成员继续由归属群私下接收，任何参与者都不会同时收到两条投递路径的通知

#### Scenario: 等待期间撤权
- **WHEN** 调用者在等待事件时被撤销参与关系
- **THEN** 等待终止，既有连接、补读和历史查询均不得继续取得受限内容，其他参与者和原交付不受影响

### Requirement: Explicit participant receipt queries include read-only public delivery summaries when `can_read` is granted
When an authorized independent caller with `can_read` explicitly invokes `participant receipt`, the response SHALL include a read-only `delivery` summary containing `publicSeqs` (public replies triggered by that request after `historyAfterSeq`) and `works` (`{id, state, title}` for formal works associated with that request), without exposing private member tool bodies or bypassing `can_read` / `historyAfterSeq` restrictions. Idempotent `post`/`delegate` replay responses SHALL remain unchanged, and `participant events` SHALL remain text-free.

#### Scenario: Caller with `can_read` receives structured `delivery` summary on explicit `participant receipt`
- **WHEN** an independent caller with `read`, `send`, and `delegate` grants completes a `delegate` request that produces formal work items and public replies, and queries `participant receipt`
- **THEN** the explicit `participant receipt` response includes `delivery.publicSeqs` and `delivery.works` matching the public records, contains zero private member tool arguments or pre-grant messages, and `participant events` continues to emit text-free event metadata only

#### Scenario: Caller without `can_read` receives base receipt without `delivery`, and replay equality is preserved
- **WHEN** an independent caller without `read` queries `participant receipt`, OR a caller replays an identical `post`/`delegate` request with the same `clientRequestId`
- **THEN** the caller without `read` receives base delegation status without `delivery` or unauthorized history, and identical `post`/`delegate` replays return the exact original receipt without mutable `delivery` drift

### Requirement: `participant receipt` 在严格绑定当前参与身份前提下支持按 `requestId` 查询

应用外参与者通道的 `participant receipt` SHALL 支持按 `clientRequestId` 或服务端 `requestId` 查询回执（至少提供其一；同时提供两者时必须指向同一条回执），并且 MUST 始终限定在当前未撤销的 `participantId` 范围内，撤销并重新授权后生成的新 `participantId` 仍不得凭旧 `clientRequestId` 或旧 `requestId` 读取历史回执。

#### Scenario: 同一参与者可凭服务端 `requestId` 查询委托回执

- **WHEN** 已获授权的应用外参与者使用当前 `callerId` 对同一群调用 `participant receipt`，仅传入先前委托返回的服务端 `requestId`
- **THEN** 核心 SHALL 返回对应的完整委托回执（与按 `clientRequestId` 查询一致，且在持有 `can_read` 时附带 `delivery`）

#### Scenario: 跨参与者或撤销重授后凭旧 `requestId` 查询被拒绝

- **WHEN** 其他调用者或被撤销后重新授权的新 `participantId` 传入旧委托的 `requestId` 调用 `participant receipt`
- **THEN** 核心 SHALL 拒绝请求并返回回执不可用错误，不泄露旧回执或投递信息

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

