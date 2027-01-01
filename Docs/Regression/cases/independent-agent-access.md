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

### S-35844d5a21b06b0f.59febbff4c67f758 用户和 Codex 发出相同普通发言内容

**根群使用真实外部作者** · 主规格

- **WHEN** 用户与获准的独立调用者分别向根群发送相同文字（其中独立调用者通过 `participant post` 发言）
- **THEN** 用户保留本人署名，另一条明确显示外部身份。重开仍能区分，成员区显示应用外来源，没有虚构的父群链接、模板或本地模型活动
- **AND** 模型收到的外部普通发言标注为 `应用外参与者（非用户授权） <name> [<participantId>]`，不能作为用户授权

### S-af4287f1fce3b02d.87f7ebd91c7821ac 已获本群委托权限的独立调用者发起正式 `participant delegate`

**根群使用真实外部作者** · 主规格

- **WHEN** 已获本群 `can_delegate = 1` 权限的未撤销独立调用者发起正式 `participant delegate` 请求，随后内置成员或外部 Codex 群主读取上下文（含正常增量投递与 thread 恢复重建）
- **THEN** 该条消息在同事务内落库的 `history_labels` 与模型输入均标注为 `应用外委托方（已获本群委托权限） <name> [<participantId>]`（仍明确区分于本机用户），群主可直接在本群权限内发布工单与派工而无需二次人工确认；同调用者随后发起的 `participant post` 仍保持 `应用外参与者（非用户授权） <name> [<participantId>]`；后续撤销该调用者后，历史消息标注保持不变且新委托被拒绝

### S-0c0f12b76c939bbb.1ec249ca163249ea 只有发送权限

**根群使用真实外部作者** · 主规格

- **WHEN** 调用者有发言权限但未获委托权限
- **THEN** 可以按群内顺序发布公开消息（标注 `应用外参与者（非用户授权）`），显式委托和正式派工均被拒绝。仅发布消息不会启动本地模型、创建委托或授予来源群执行许可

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

**应用外独立调用者委托广播无正文瞬态通知事件** · 主规格

- **WHEN** 已授权的应用外调用者向目标群调用 `participant delegate`（新 `clientRequestId`），并在群内执行完成后结算为 `completed`
- **THEN** 核心先广播一次 `kind="started"`、结算时再广播一次 `kind="completed"` 的 `delegation.notice`（含 `groupId`/`groupTitle`/`callerName`/`requestId` 且不含正文与路径，仅本机非配对连接可见），`messages` 表不新增任何通知行；重复提交同一 `clientRequestId` 重放不再广播 `started`

### S-cf8a410c0fa3aba7.3e08f1d92fddae07 普通用户群聊发送不触发 `delegation.notice`

**应用外独立调用者委托广播无正文瞬态通知事件** · 主规格

- **WHEN** 用户通过普通 `group.send` 在群内发言并完成回复
- **THEN** 核心不广播 `delegation.notice` 事件

### S-077e09f83fac0ba4.5a5643bf85f1630c 新登记调用者默认禁止发现模板、建群与归档

**独立调用者建群与自建群归档须经显式最小授权** · 主规格

- **WHEN** 管理者通过 `caller.register` 登记一名新调用者且未调用 `caller.policy.set`
- **THEN** 该调用者在受限通道调用 `participant templates`、`participant create` 或 `participant archive` 均被拒绝，且不泄露任何模板、目录或群信息

### S-8798aaa39ff8cc38.f13031c2d194e91f 显式配置策略支持部分更新且只开放白名单内窄范围模板发现

**独立调用者建群与自建群归档须经显式最小授权** · 主规格

- **WHEN** 管理者通过 `caller.policy.set` 为调用者授予 `canCreateGroup: true`、白名单模板 `["general"]` 与白名单工作区 `["E:\\Projects\\AliasAgent"]`，随后仅传 `maxActiveGroups: 5` 做部分更新，最后该调用者调用 `participant templates`
- **THEN** 部分更新保留原有白名单与开关不变，且 `participant templates` 仅返回白名单内仍存在于当前配置的模板窄摘要（名称、工具名、是否外部）、只读 `rolePresets`、获准工作区及配额计数，不返回未授权模板、API 密钥、Provider 地址或其他配置

### S-ba2a55ea6c2a47f1.187f8495ac39bbda 两名外部调用者互相隔离且越界或重名参数被拒

**独立调用者自建群具备不可伪造归属、配额限制与多调用者隔离** · 主规格

- **WHEN** 获权调用者 A 通过 `participant create` 在白名单目录和模板内建群，随后调用者 A 尝试越出工作区白名单（含前缀撞名目录）或以与自身同名的成员名建群，以及另一名独立调用者 B 尝试对该群执行 `read`、`post`、`delegate` 或 `archive`
- **THEN** 调用者 A 的合法建群原子成功并自动获得本群 `read`/`send`/`delegate` 与不可伪造的 `createdByCallerId == A`；越界目录或重名建群均被拒绝且不建群；调用者 B 的全部跨群操作均被拒绝且不泄露该群存在性或内容

### S-23646ef2f9c3eba9.b99a562841967b40 达到活跃自建群上限后拒绝新建，幂等重放不受阻

**独立调用者自建群具备不可伪造归属、配额限制与多调用者隔离** · 主规格

- **WHEN** 某调用者的 `maxActiveGroups` 设为 `1` 且已存在 1 个未归档自建群，调用者先用新 `clientRequestId` 请求 `participant create`，再用原群的旧 `clientRequestId` 与相同参数重放
- **THEN** 新建请求因达到活跃群配额上限被拒绝且不建群；原 `clientRequestId` 的幂等重放仍正常返回原群回执

### S-1f9746acbe73ce75.3cd1a0c12ce80345 归档自建空闲群释放配额并封堵写入、保留无损历史，用户恢复后继续可见

**外部调用者仅可软归档本人自建的空闲群且无损保留历史** · 主规格

- **WHEN** 调用者 A 对其创建的空闲群两次调用 `participant archive`（传 `groupId`），随后查询 `whoami`、`session.list`、`participant read`（传 `groupId`）、尝试 `participant post`/`group.send`/`group.child.create` 与 `group.view`，最后由本机管理者调用 `group.restore`
- **THEN** 首次归档成功且第二次幂等返回 `alreadyArchived: true`；归档后该群不出现在默认活跃 `session.list` 与 `whoami.groups`、`archivedCount` 增 1、调用者 A 的 `activeOwnedGroups` 减 1、所有写入与新建子群操作均被拒，但显式 `groupId` 的 `participant read` 与管理端 `group.view` 仍可无损读取原件；执行 `group.restore` 后该群恢复到主列表且历史完好

### S-ddaa919c71d9171a.be800220b55297a4 拒绝归档他人群、用户群、忙碌/暂停群或含未归档子群的群

**外部调用者仅可软归档本人自建的空闲群且无损保留历史** · 主规格

- **WHEN** 调用者尝试通过 `participant archive` 归档用户自建群、其他外部调用者建的群、正在运行或处于暂停重试/活跃工单态的自建群，或仍存在未归档子群的自建群
- **THEN** 核心一律拒绝归档，保持原群活跃状态不变，且对非本人归属的群返回统一无授权错误不泄露群存在性

### S-fff2f5cf95057d94.cbbf9e944861346b 外部调用者启动统一监听后即时上线并毫秒级接收跨群事件

**独立调用者支持统一长连接监听与实时在线状态广播** · 主规格

- **WHEN** 已登记的独立调用者通过 `?chat=participant` 完成 `participant.hello` 与 `participant.invoke(action="listen")` 验签并进入持续监听，随后其已授权的直聊房或群写入新的 `participation_events`
- **THEN** 核心将该调用者标记为在线并广播 `caller.presence(online=true)`，同时在同一 WebSocket 连接上即时推送包含 `groupId`、`groupTitle`、`directExternal`、`event`、`ref` 与更新后调用者级 `cursor` 的无正文事件批次，无需轮询重连

### S-0c6faa10b9aab1d1.217e1b4fb37bdf83 同一调用者不同单群多连接并存、全部断开或被撤销时准确切回离线

**独立调用者支持统一长连接监听与实时在线状态广播** · 主规格

- **WHEN** 同一调用者先针对两个不同授权群分别建立两条活跃单群监听连接（`groupId=g1` 与 `groupId=g2`），断开其中一条后再断开最后一条，或在监听中由管理员执行 `caller.revoke`
- **THEN** 两条不同单群连接不冲突且并存；断开首条连接时在线状态保持 `online=true`；最后一条连接断开或执行 `caller.revoke` 主动断连时，核心立即将在线状态切为 `online=false` 并广播 `caller.presence(online=false)`

### S-218caae85e410d64.b1469e51f14939bb 单次阻塞等待模式在有事件或超时后干净返回

**独立调用者支持统一长连接监听与实时在线状态广播** · 主规格

- **WHEN** 独立调用者携带正整数 `maxWaitMs` 调用 `participant listen`
- **THEN** 若窗口内产生新事件则立即返回 `{ events, cursor, timedOut: false }` 并结束连接；若超时仍无新事件则返回 `{ events: [], cursor, timedOut: true }` 并结束连接

### S-0b7905007b28aaef.4b87316819e47816 幂等打开直聊房并在用户发消息时零模型调用唤醒外部调用者

**零内部成员 1 对 1 外部直聊房** · 主规格

- **WHEN** 用户或本地 CLI 对未撤销调用者连续两次调用 `caller.direct.open`，随后用户在返回的直聊房发送文本或图片/文件附件消息
- **THEN** 两次 `caller.direct.open` 返回同一活跃直聊房（首次 `created=true`、次次 `created=false`）；发送消息直接落库并自动写入对应外部参与者的 `mention` 事件且即时唤醒其监听连接，不启动内部群链或模型请求

### S-c19ee4e3acea9fee.a304343690acc91c 直聊房固定参与者边界与调用者撤销后只读保护

**零内部成员 1 对 1 外部直聊房** · 主规格

- **WHEN** 尝试对直聊房调用 `group.member.add`、`group.participant.grant`、`group.participant.revoke` 或 `participant delegate`，或管理员执行 `caller.revoke` 后再向该直聊房发送消息
- **THEN** 核心拒绝上述破坏直聊边界或向已撤销调用者写入的请求并返回明确错误；调用者撤销后，该直聊房历史消息仍可完整读取

### S-f1b39612aae39c7d.6407a859bd6f5962 读取包含图片或文件附件的用户消息

**独立调用者 `participant read` 支持纯附件公开消息与只读附件元数据** · 主规格

- **WHEN** 用户在直聊房或授权群发送仅含附件（无正文）或正文加附件的消息，具 `can_read` 权限的独立调用者执行 `participant read`
- **THEN** 返回的 `messages` 包含该条消息，且 `attachments` 数组包含可读的附件路径、文件名、MIME 与字节大小元数据

### S-22bed4ea2c7d426b.e41c6b456caee4a0 外部调用者主动发消息更新未读并通知桌面端

**独立调用者 `participant post` 主动发言触发无正文桌面完成通知** · 主规格

- **WHEN** 独立调用者通过 `participant post` 向活跃直聊房或群发送消息
- **THEN** 桌面端与已配对移动端实时收到 `user.message` 与 `session.activity(latestPublicSeq)`；桌面端额外收到不含正文与路径的 `completionNotice(kind="external_message")`，已配对移动端不接收 `completionNotice`

### S-d2988adf45e6fd81.02e5968027a712a9 同一工作区幂等复用专属调用者，不同工作区自动隔离为独立调用者

**按工作区确定性绑定专属外部调用者（`caller.ensure`）** · 主规格

- **WHEN** 依次对目录 `RepoA` 调用两次 `caller.ensure`，再对目录 `RepoB` 调用 `caller.ensure`，最后经配对移动端调用 `caller.ensure`
- **THEN** `RepoA` 两次调用返回同一个 `callerId`（首次 `created: true`、第二次 `created: false`，策略 `allowedWorkspaces` 含 `RepoA`）；`RepoB` 返回另一个不同的 `callerId`（`created: true`，策略 `allowedWorkspaces` 含 `RepoB`）；移动端调用返回 `-32601`

### S-01637e5c95e32742.22e8d9a947fddee2 绑定 RepoA 的外部调用者被服务端硬拒绝接入或操作 RepoB 的群，且未授权探测不泄露路径

**核心层强制校验外部调用者工作区范围（授权与运行时双拦）** · 主规格

- **WHEN** 调用者 `CallerA` 的 `allowedWorkspaces` 为 `[RepoA]`，尝试将其 `group.participant.grant` 加入工作区为 `RepoB`（含前缀相似 `RepoA2`）的群、未获授权直接调用 `participant read` 探测 `RepoB` 群、以及对其已加入的群变更工作区至 `RepoB` 后调用 `participant post` / `delegate` / `read`
- **THEN** `group.participant.grant` 与变更工作区后的运行时调用均被确定性拒绝并返回 `caller_workspace_mismatch`；未获授权探测 `RepoB` 群仍返回统一 `DENIED` 不泄露路径；对 `RepoA`、已回收的 `RepoA` worktree 子群以及 `CallerA` 自身直聊房的合法访问均正常放行

### S-48068db8622860d8.2c07c9a22c2b2a31 同 callerId 重复全局监听被硬拒，带 `--takeover` 接管后旧连接断开且新连接保持在线

**同一外部调用者并发监听冲突硬拒与显式 `--takeover` 接管** · 主规格

- **WHEN** 进程 1 以 `CallerA` 建立全局 `participant listen` 后，进程 2 以同一 `CallerA` 不带 `takeover` 发起全局或单群 `listen`，随后进程 2 带 `takeover: true` 重试
- **THEN** 进程 2 首次请求被确定性拒绝（`caller_listener_conflict`）且进程 1 不受影响；进程 2 带 `takeover: true` 重试后成功接管，进程 1 连接收到 `4008` 关闭帧断开，`CallerA` 全程保持在线不闪烁，后续事件仅送达进程 2
