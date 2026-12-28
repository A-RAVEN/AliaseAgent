# independent-agent-access

[全测说明](../README.md) · [规格目录](../specs.md)。禁止额外采集对话数据。以下为用例合同，旧版或在途合同不授权执行与当前规则冲突的操作。

### S-a3c258ad316b66f7.a4bae66194c63c27 首次授权与取消

**独立调用者按群授权** · 主规格

- **WHEN** 已登记的 Codex 尚未加入根群，操作者查看授权范围后取消
- **THEN** 该调用者看不到群内容，也不能发言、委托或订阅该群通知
- **AND** 随后仅授予读取时，只能读授权起点后允许查看的公开内容，读不到成员私有记录、旧引用展开或管理数据

### S-ba8598136b80cfb2.a533782282d240e0 绑定失效

**独立调用者按群授权** · 主规格

- **WHEN** 独立调用者请求缺失有效绑定、目标未授权或权限已撤销
- **THEN** 核心拒绝并说明可采取的处理方法，不生成用户消息、不切换身份、不返回其他群内容或凭据

### S-545363e8ce026400.4fabb5997c95c6ee 撤销后重新加入

**独立调用者按群授权** · 主规格

- **WHEN** 同一调用者重新获准或同名新调用者加入
- **THEN** 使用新的参与 ID 和可见起点，旧回执与事件游标不能被新身份用来获取历史，原署名保留

### S-78ff93035a50abe5.3c9d820860967df2 用户和 Codex 发出相同内容

**根群使用真实外部作者** · 主规格

- **WHEN** 用户与获准的 Codex 分别向根群发送相同文字
- **THEN** 用户保留本人署名，另一条明确显示 Codex 的外部身份。重开仍能区分，成员区显示应用外来源，没有虚构的父群链接、模板或本地模型活动
- **AND** 模型收到的外部发言带外部作者标记，不能作为用户授权

### S-0c0f12b76c939bbb.a23ae15b64e720c9 只有发送权限

**根群使用真实外部作者** · 主规格

- **WHEN** 调用者有发言权限但未获委托权限
- **THEN** 可以按群内顺序发布公开消息，显式委托和正式派工均被拒绝。仅发布消息不会启动本地模型、创建委托或授予来源群执行许可

### S-56fb9f83f809c32e.474fdd0e9532f969 外部参与者头像

**根群使用真实外部作者** · 主规格

- **WHEN** 用户查看外部参与者名单、消息和引用
- **THEN** 系统 SHALL 对同一外部作者显示一致的头像。可见的来源成员沿用现有头像，独立调用者按身份生成，历史记录不会因同名重加换成新作者。不可见的来源不得泄露。

### S-c671bd2cf4765e67.2d8bec08f0a1276a 重试、追问与断线

**独立调用者复用委托和协作事件** · 主规格

- **WHEN** 同一调用者在断线后重试已提交的委托，再对原请求发起独立追问
- **THEN** 原键只取原回执，同键改变内容被拒，追问生成独立关联。目标群主保留派工与决定权，断线不重复执行或改变截止时间

### S-768bfd4b402c2aa0.b6db95ac0e51f363 明确点名与结果提醒

**独立调用者复用委托和协作事件** · 主规格

- **WHEN** 群里明确点名独立调用者，或该调用者发起的请求实际结束
- **THEN** 调用端能收到与原消息或请求关联的事件，没有正文、附件和私有资料，按权限另取正文。重复读取事件标识不变
- **AND** 另一群的成员继续由归属群私下接收，任何参与者都不会同时收到两条投递路径的通知

### S-b78b98cb52a2a422.20d7eec519c9eada 等待期间撤权

**独立调用者复用委托和协作事件** · 主规格

- **WHEN** 调用者在等待事件时被撤销参与关系
- **THEN** 等待终止，既有连接、补读和历史查询均不得继续取得受限内容，其他参与者和原交付不受影响

### S-dfda4038708ae216.0b32a5a4c24aadee Caller with `can_read` receives structured `delivery` summary on explicit `participant receipt`

**Explicit participant receipt queries include read-only public delivery summaries when `can_read` is granted** · 主规格

- **WHEN** an independent caller with `read`, `send`, and `delegate` grants completes a `delegate` request that produces formal work items and public replies, and queries `participant receipt`
- **THEN** the explicit `participant receipt` response includes `delivery.publicSeqs` and `delivery.works` matching the public records, contains zero private member tool arguments or pre-grant messages, and `participant events` continues to emit text-free event metadata only

### S-6f5168a68b3b35e0.c0d1ccb3b6e3d3e7 Caller without `can_read` receives base receipt without `delivery`, and replay equality is preserved

**Explicit participant receipt queries include read-only public delivery summaries when `can_read` is granted** · 主规格

- **WHEN** an independent caller without `read` queries `participant receipt`, OR a caller replays an identical `post`/`delegate` request with the same `clientRequestId`
- **THEN** the caller without `read` receives base delegation status without `delivery` or unauthorized history, and identical `post`/`delegate` replays return the exact original receipt without mutable `delivery` drift

### S-8b2a8a1cdc02c573.b00d54e928c31119 同一参与者可凭服务端 `requestId` 查询委托回执

**`participant receipt` 在严格绑定当前参与身份前提下支持按 `requestId` 查询** · 主规格

- **WHEN** 已获授权的应用外参与者使用当前 `callerId` 对同一群调用 `participant receipt`，仅传入先前委托返回的服务端 `requestId`
- **THEN** 核心 SHALL 返回对应的完整委托回执（与按 `clientRequestId` 查询一致，且在持有 `can_read` 时附带 `delivery`）

### S-b1e9687126df2814.3cd1a67e082f4a61 跨参与者或撤销重授后凭旧 `requestId` 查询被拒绝

**`participant receipt` 在严格绑定当前参与身份前提下支持按 `requestId` 查询** · 主规格

- **WHEN** 其他调用者或被撤销后重新授权的新 `participantId` 传入旧委托的 `requestId` 调用 `participant receipt`
- **THEN** 核心 SHALL 拒绝请求并返回回执不可用错误，不泄露旧回执或投递信息

### S-3c835418829dd7ff.679bc5ffa79b35a0 应用外调用者发起新委托与结算时各广播一次无正文 `delegation.notice`

**应用外独立调用者委托广播无正文瞬态通知事件** · add-background-tray-and-delegation-notifications (ADDED)

- **WHEN** 已授权的应用外调用者向目标群调用 `participant delegate`（新 `clientRequestId`），并在群内执行完成后结算为 `completed`
- **THEN** 核心先广播一次 `kind="started"`、结算时再广播一次 `kind="completed"` 的 `delegation.notice`（含 `groupId`/`groupTitle`/`callerName`/`requestId` 且不含正文与路径，仅本机非配对连接可见），`messages` 表不新增任何通知行；重复提交同一 `clientRequestId` 重放不再广播 `started`

### S-cf8a410c0fa3aba7.3e08f1d92fddae07 普通用户群聊发送不触发 `delegation.notice`

**应用外独立调用者委托广播无正文瞬态通知事件** · add-background-tray-and-delegation-notifications (ADDED)

- **WHEN** 用户通过普通 `group.send` 在群内发言并完成回复
- **THEN** 核心不广播 `delegation.notice` 事件
