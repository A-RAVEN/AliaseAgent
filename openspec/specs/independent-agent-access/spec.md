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

系统 SHALL 在成员区、公开时间线、历史、引用及模型输入中保留经核心确认的外部参与者身份和来源。应用外的调用者 MUST NOT 被视为用户、托管模型、本群回复者或绕过群权限的替身。

- **普通外部发言（`participant post` 或无委托权）**：核心写入 `history_labels` 并在内置模型投影（`model::projection`）、外部执行器实时投递（`external::delivery`）及恢复重建（`recovery_bootstrap`）中统一标注为 `应用外参与者（非用户授权） <name> [<participantId>]`，不能作为用户授权。
- **已获本群委托权限的正式委托（`participant delegate`）**：仅当未撤销的独立调用者已获目标群显式 `can_delegate = 1` 授权且通过正式 `participant delegate` 提交并在同一数据库事务内写入 `delegations` 记录时，核心 SHALL 在同一事务内将该条消息的不可变 `history_labels` 标注为 `应用外委托方（已获本群委托权限） <name> [<participantId>]`，并在内置模型投影、外部执行器实时投递及恢复重建中一致优先读取 `history_labels` 呈现该标注，使群主能够识别这是经本群授权的正式委托并直接在本群工作区与工具权限边界内开展拆解、派工与执行，而无需阻断等待用户二次确认；外部调用者身份与 `[participantId]` 仍须如实保留且绝不冒充本机用户。既有已落库的历史消息标注 MUST NOT 被批量改写。

#### Scenario: 用户和 Codex 发出相同普通发言内容
- **WHEN** 用户与获准的独立调用者分别向根群发送相同文字（其中独立调用者通过 `participant post` 发言）
- **THEN** 用户保留本人署名，另一条明确显示外部身份。重开仍能区分，成员区显示应用外来源，没有虚构的父群链接、模板或本地模型活动
- **AND** 模型收到的外部普通发言标注为 `应用外参与者（非用户授权） <name> [<participantId>]`，不能作为用户授权

#### Scenario: 已获本群委托权限的独立调用者发起正式 `participant delegate`
- **WHEN** 已获本群 `can_delegate = 1` 权限的未撤销独立调用者发起正式 `participant delegate` 请求，随后内置成员或外部 Codex 群主读取上下文（含正常增量投递与 thread 恢复重建）
- **THEN** 该条消息在同事务内落库的 `history_labels` 与模型输入均标注为 `应用外委托方（已获本群委托权限） <name> [<participantId>]`（仍明确区分于本机用户），群主可直接在本群权限内发布工单与派工而无需二次人工确认；同调用者随后发起的 `participant post` 仍保持 `应用外参与者（非用户授权） <name> [<participantId>]`；后续撤销该调用者后，历史消息标注保持不变且新委托被拒绝

#### Scenario: 只有发送权限
- **WHEN** 调用者有发言权限但未获委托权限
- **THEN** 可以按群内顺序发布公开消息（标注 `应用外参与者（非用户授权）`），显式委托和正式派工均被拒绝。仅发布消息不会启动本地模型、创建委托或授予来源群执行许可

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

### Requirement: 独立调用者建群与自建群归档须经显式最小授权

登记独立调用者（`caller.register`）MUST 继续保持零默认权限（`canCreateGroup=false`、`canArchiveOwnGroup=false`、空工作区白名单、空模板白名单、默认活跃自建群上限 `20`）。系统 SHALL 仅在本机管理入口（`device.is_none()`）提供 `caller.policy.set` 由用户显式授予或部分更新未撤销调用者的建群权、归档自建群权、允许工作区白名单（已存在目录的规范路径）、允许模板白名单（当前配置中存在的模板名）与活跃自建群上限（`1..=200`；省略字段保留现有策略值，显式传空数组清空对应白名单，允许下调配额低于当前活跃数且仅阻断新建不自动归档已有群），并在 `caller.list` 返回每个调用者的策略及当前 `activeOwnedGroups`。对不存在或已撤销的 `callerId` 调用 `caller.policy.set` MUST 被拒绝。

#### Scenario: 新登记调用者默认禁止发现模板、建群与归档
- **WHEN** 管理者通过 `caller.register` 登记一名新调用者且未调用 `caller.policy.set`
- **THEN** 该调用者在受限通道调用 `participant templates`、`participant create` 或 `participant archive` 均被拒绝，且不泄露任何模板、目录或群信息

#### Scenario: 显式配置策略支持部分更新且只开放白名单内窄范围模板发现
- **WHEN** 管理者通过 `caller.policy.set` 为调用者授予 `canCreateGroup: true`、白名单模板 `["general"]` 与白名单工作区 `["E:\\Projects\\AliasAgent"]`，随后仅传 `maxActiveGroups: 5` 做部分更新，最后该调用者调用 `participant templates`
- **THEN** 部分更新保留原有白名单与开关不变，且 `participant templates` 仅返回白名单内仍存在于当前配置的模板窄摘要（名称、工具名、是否外部）、只读 `rolePresets`、获准工作区及配额计数，不返回未授权模板、API 密钥、Provider 地址或其他配置

### Requirement: 独立调用者自建群具备不可伪造归属、配额限制与多调用者隔离

获授 `canCreateGroup` 的未撤销调用者 SHALL 可在受限通道通过严格字段白名单的 `participant create`（须提供 `clientRequestId`）原子创建新群：服务端 MUST 从已验签的当前 `callerId` 写入不可篡改的 `created_by_caller_id` 归属记录（数据库触发器在新建库与既有 v37 库均强制拒绝篡改），强制校验目标工作区严格位于 `allowedWorkspaces` 规范组件边界内（防 `..` 与前缀撞名逃逸）、全部成员模板位于 `allowedTemplates` 内、所有成员最终名称不与当前 `caller.name` 冲突、可选 `rolePreset` 与 `overrides` 只收紧工具集不越权、活跃自建群数未达 `maxActiveGroups`（同调用者同 `clientRequestId` 幂等重放按 `caller/<callerId>` 域隔离且不重复计配额；已删群返回 `group_deleted`，已被撤权返回无授权错误），并在同一事务内仅向当前 `callerId` 授予本群 `read`/`send`/`delegate` 权限。不同外部调用者之间 MUST 天然隔离。

#### Scenario: 两名外部调用者互相隔离且越界或重名参数被拒
- **WHEN** 获权调用者 A 通过 `participant create` 在白名单目录和模板内建群，随后调用者 A 尝试越出工作区白名单（含前缀撞名目录）或以与自身同名的成员名建群，以及另一名独立调用者 B 尝试对该群执行 `read`、`post`、`delegate` 或 `archive`
- **THEN** 调用者 A 的合法建群原子成功并自动获得本群 `read`/`send`/`delegate` 与不可伪造的 `createdByCallerId == A`；越界目录或重名建群均被拒绝且不建群；调用者 B 的全部跨群操作均被拒绝且不泄露该群存在性或内容

#### Scenario: 达到活跃自建群上限后拒绝新建，幂等重放不受阻
- **WHEN** 某调用者的 `maxActiveGroups` 设为 `1` 且已存在 1 个未归档自建群，调用者先用新 `clientRequestId` 请求 `participant create`，再用原群的旧 `clientRequestId` 与相同参数重放
- **THEN** 新建请求因达到活跃群配额上限被拒绝且不建群；原 `clientRequestId` 的幂等重放仍正常返回原群回执

### Requirement: 外部调用者仅可软归档本人自建的空闲群且无损保留历史

获授 `canArchiveOwnGroup` 的未撤销调用者 SHALL 可通过仅接受 `groupId` 的 `participant archive` 软归档满足全部条件的群：① `created_by_caller_id == 当前 callerId`；② 群当前空闲（无运行中链/成员、无暂停重试步骤、无未结束工作或待核销操作、无活跃委托）；③ 不存在未归档子群。同调用者重复归档同一已归档自建群 SHALL 幂等返回 `alreadyArchived: true`。软归档 MUST 保留全部消息、工作、摘要与无损历史原件，不得物理删除任何聊天记录；归档后该群从活跃 `session.list`/`group.list`/`participant whoami.groups` 隐藏并立即释放该调用者的 `activeOwnedGroups` 配额，全面拒绝向已归档群写入或拉起模型（`participant post`、`participant delegate`、`group.send`、`agent.send` 兼容入口、`group_external_send`、`group.step.retry` 以及将其设为新子群/挂载父群）；未撤销调用者仍可按显式 `groupId` 调用只读 `participant read`/`participant receipt` 核对原件。本机管理者（`device.is_none()`）SHALL 可通过 `group.archive` 与 `group.restore` 归档或恢复群，配对移动端 MUST 拒绝归档管理与归档查询且不得收到内部 `createdByCallerId`/`archivedById` 字段；恢复已归档群 MUST NOT 重新授予已撤销调用者的权限。

#### Scenario: 归档自建空闲群释放配额并封堵写入、保留无损历史，用户恢复后继续可见
- **WHEN** 调用者 A 对其创建的空闲群两次调用 `participant archive`（传 `groupId`），随后查询 `whoami`、`session.list`、`participant read`（传 `groupId`）、尝试 `participant post`/`group.send`/`group.child.create` 与 `group.view`，最后由本机管理者调用 `group.restore`
- **THEN** 首次归档成功且第二次幂等返回 `alreadyArchived: true`；归档后该群不出现在默认活跃 `session.list` 与 `whoami.groups`、`archivedCount` 增 1、调用者 A 的 `activeOwnedGroups` 减 1、所有写入与新建子群操作均被拒，但显式 `groupId` 的 `participant read` 与管理端 `group.view` 仍可无损读取原件；执行 `group.restore` 后该群恢复到主列表且历史完好

#### Scenario: 拒绝归档他人群、用户群、忙碌/暂停群或含未归档子群的群
- **WHEN** 调用者尝试通过 `participant archive` 归档用户自建群、其他外部调用者建的群、正在运行或处于暂停重试/活跃工单态的自建群，或仍存在未归档子群的自建群
- **THEN** 核心一律拒绝归档，保持原群活跃状态不变，且对非本人归属的群返回统一无授权错误不泄露群存在性

### Requirement: 独立调用者支持统一长连接监听与实时在线状态广播
系统 SHALL 在受限参与者通道（`?chat=participant`）提供 `participant listen` 动作，复用既有本机调用者身份与 challenge-response 凭据校验（不得引入新的登录弹窗或交互式授权），支持按调用者级单调游标（`caller:<callerId>:<seq>`）监听该调用者全部未撤销且未归档授权房间的新事件（亦支持按单个 `groupId` / `group` 过滤），并支持流式持续监听与单次阻塞等待（`maxWaitMs`）两种模式。核心 SHALL 在内存中按 `(callerId, scope)`（全局无过滤 `None` vs 单群 `Some(participantId)`）实时追踪活跃监听连接与调用者在线状态，默认硬拒作用域冲突的重复监听（见新增冲突防抢答条款），仅允许**不同显式单群**的监听连接并存或经显式 `takeover: true` 原子接管；当调用者活跃连接总数发生 `0 -> 1`（上线）或 `1 -> 0`（离线）切换时，通过控制通道向桌面端与已配对移动端广播无正文瞬态事件 `caller.presence`（已配对移动端须剥离 `callerId`，保留 `online` 与可见 `participantIds`/`sessionIds`）。

#### Scenario: 外部调用者启动统一监听后即时上线并毫秒级接收跨群事件
- **WHEN** 已登记的独立调用者通过 `?chat=participant` 完成 `participant.hello` 与 `participant.invoke(action="listen")` 验签并进入持续监听，随后其已授权的直聊房或群写入新的 `participation_events`
- **THEN** 核心将该调用者标记为在线并广播 `caller.presence(online=true)`，同时在同一 WebSocket 连接上即时推送包含 `groupId`、`groupTitle`、`directExternal`、`event`、`ref` 与更新后调用者级 `cursor` 的无正文事件批次，无需轮询重连

#### Scenario: 同一调用者不同单群多连接并存、全部断开或被撤销时准确切回离线
- **WHEN** 同一调用者先针对两个不同授权群分别建立两条活跃单群监听连接（`groupId=g1` 与 `groupId=g2`），断开其中一条后再断开最后一条，或在监听中由管理员执行 `caller.revoke`
- **THEN** 两条不同单群连接不冲突且并存；断开首条连接时在线状态保持 `online=true`；最后一条连接断开或执行 `caller.revoke` 主动断连时，核心立即将在线状态切为 `online=false` 并广播 `caller.presence(online=false)`

#### Scenario: 单次阻塞等待模式在有事件或超时后干净返回
- **WHEN** 独立调用者携带正整数 `maxWaitMs` 调用 `participant listen`
- **THEN** 若窗口内产生新事件则立即返回 `{ events, cursor, timedOut: false }` 并结束连接；若超时仍无新事件则返回 `{ events: [], cursor, timedOut: true }` 并结束连接

### Requirement: 零内部成员 1 对 1 外部直聊房
系统 SHALL 支持为用户与单个已登记且未撤销的独立调用者建立零内部成员的 1 对 1 外部直聊房（`external_direct` 房间，复用 `sessions` 与 `external_participants`，`0` 个内部 `group_members`、`owner_member_id` 为空，绑定唯一 `@caller` 外部参与者且固定权限 `read=true, send=true, delegate=false`）。管理通道（仅本机桌面与 CLI）提供幂等 `caller.direct.open` 方法获取或创建活跃直聊房；未获用户打开前，受限通道不得自行创建直聊房。用户在直聊房发送文本或图片/通用文件附件消息时，系统 SHALL 直接落库、自动写入 `participation_events(kind='mention')` 并即时唤醒监听中的外部调用者，且不得启动内部群链或调用任何模型。直聊房固定参与者与结构边界，拒绝 `group.member.add`、`group.member.remove`、`group.member.update`、`group.owner.transfer`、`group.update`、`group.participant.grant`、`group.participant.revoke`、`group.parent.set`、`group.child.create` 与 `participant delegate`（改名统一经 `session.rename`）；绑定调用者被撤销后，直聊房自动转为只读并完整保留历史记录；向已配对移动端返回任意包含直聊房或外部参与者的响应时须全深度剥离 `callerId`。

#### Scenario: 幂等打开直聊房并在用户发消息时零模型调用唤醒外部调用者
- **WHEN** 用户或本地 CLI 对未撤销调用者连续两次调用 `caller.direct.open`，随后用户在返回的直聊房发送文本或图片/文件附件消息
- **THEN** 两次 `caller.direct.open` 返回同一活跃直聊房（首次 `created=true`、次次 `created=false`）；发送消息直接落库并自动写入对应外部参与者的 `mention` 事件且即时唤醒其监听连接，不启动内部群链或模型请求

#### Scenario: 直聊房固定参与者边界与调用者撤销后只读保护
- **WHEN** 尝试对直聊房调用 `group.member.add`、`group.participant.grant`、`group.participant.revoke` 或 `participant delegate`，或管理员执行 `caller.revoke` 后再向该直聊房发送消息
- **THEN** 核心拒绝上述破坏直聊边界或向已撤销调用者写入的请求并返回明确错误；调用者撤销后，该直聊房历史消息仍可完整读取

### Requirement: 独立调用者 `participant read` 支持纯附件公开消息与只读附件元数据
系统 SHALL 仅在独立调用者 `participant read` 路径中保留用户发送的纯附件无正文公开消息（`content` 为空但 `attachments` 非空），并在返回的消息对象中附带只读附件元数据列表（`path`、`name`、`mime`、`size`，缺失文件时标记 `missing: true` 而非中断读取），同时继续遵守 `can_read` 与 `after_seq` 权限边界；跨群内部成员工具 `group_external_read` SHALL 保持既有隔离约束，不得返回附件元数据或目标群本机文件路径。

#### Scenario: 读取包含图片或文件附件的用户消息
- **WHEN** 用户在直聊房或授权群发送仅含附件（无正文）或正文加附件的消息，具 `can_read` 权限的独立调用者执行 `participant read`
- **THEN** 返回的 `messages` 包含该条消息，且 `attachments` 数组包含可读的附件路径、文件名、MIME 与字节大小元数据

### Requirement: 独立调用者 `participant post` 主动发言触发无正文桌面完成通知
当独立调用者通过 `participant post` 向直聊房或普通群发布公开消息时，核心 SHALL 在消息落库并广播 `user.message` 后，同步广播携带 `latestPublicSeq` 与无正文 `completionNotice`（`kind = "external_message"`，含 `groupId`、`groupTitle`、`senderName`、`dedupeKey = "external:<seq>"`、`delegationRequestId = null`）的 `session.activity` 控制事件；桌面端自动注入 `viewedInActiveDesktop`，已配对移动端剥离 `completionNotice` 仅保留 `latestPublicSeq` 以更新未读态。

#### Scenario: 外部调用者主动发消息更新未读并通知桌面端
- **WHEN** 独立调用者通过 `participant post` 向活跃直聊房或群发送消息
- **THEN** 桌面端与已配对移动端实时收到 `user.message` 与 `session.activity(latestPublicSeq)`；桌面端额外收到不含正文与路径的 `completionNotice(kind="external_message")`，已配对移动端不接收 `completionNotice`

### Requirement: 按工作区确定性绑定专属外部调用者（`caller.ensure`）

核心 SHALL 提供仅限本机桌面与管理 CLI 调用的 RPC `caller.ensure`（不入 `check_mobile` 白名单，配对移动端调用返回 `-32601`），按规范化本机绝对目录幂等获取或创建该工作区专属的独立外部调用者：
1. 输入仅接受必填 `workspace`（本机存在的绝对目录）与可选 `name`（修剪后非空且无控制字符，纯空白拒绝）；目录不存在或非绝对目录时确定性拒绝；
2. 若 `caller_workspace_bindings` 中已存在该规范化工作区（Windows 大小写不敏感）且关联调用者未撤销，MUST 幂等返回既有 `{callerId, name, workspace, created: false, policy}`（忽略新传 `name`，不覆写管理员已调整的 `policy`）；
3. 若尚无有效绑定（或旧绑定调用者已撤销），在同一事务内先写入 `independent_callers`、`caller_workspace_bindings` 与初始策略 `allowedWorkspaces = [canonical_workspace]`（`canCreateGroup=false`、`canArchiveOwnGroup=false`、`maxActiveGroups=20`、`allowedTemplates=[]`，不得额外提权），再在提交前生成本机凭据绑定（失败即回滚，不残留孤儿凭据）；未传 `name` 时基于目录名（含盘符根回退与碰撞去重后缀）自动生成唯一可读名称；
4. `caller.list` 每项 SHALL 返回可选 `boundWorkspace` 字段以呈现工作区归属。

#### Scenario: 同一工作区幂等复用专属调用者，不同工作区自动隔离为独立调用者

- **WHEN** 依次对目录 `RepoA` 调用两次 `caller.ensure`，再对目录 `RepoB` 调用 `caller.ensure`，最后经配对移动端调用 `caller.ensure`
- **THEN** `RepoA` 两次调用返回同一个 `callerId`（首次 `created: true`、第二次 `created: false`，策略 `allowedWorkspaces` 含 `RepoA`）；`RepoB` 返回另一个不同的 `callerId`（`created: true`，策略 `allowedWorkspaces` 含 `RepoB`）；移动端调用返回 `-32601`

### Requirement: 核心层强制校验外部调用者工作区范围（授权与运行时双拦）

当某外部调用者的 `caller_group_policies.allowed_workspaces_json` 非空时，核心 SHALL 在**群授权（`group.participant.grant`）**与**全部运行时参与入口（`participant read` / `post` / `delegate` / `receipt` / `events` / `listen`）**强制校验目标群归属：
1. 在运行时入口（`access()`）中 MUST 先校验调用者有效性与目标群既有的参与授权（未授权探测他人群继续返回统一 `DENIED`，严禁泄露群存在性或工作区路径），仅在确认已持有该群参与授权后再执行工作区范围校验；
2. 仅当目标群属于该调用者本人的 1 对 1 直聊房（`external_direct_rooms` 同时匹配 `session_id` 与 `caller_id`）时显式放行；
3. 其余群 MUST 绑定工作区，对 `sessions.workspace` 与 `group_workspaces.source_root` 采用「磁盘存在时 `canonical_dir`（消除 8.3 短路径/符号链接）、已回收不存在时词法规范化」后按路径段精确比对（禁止 `Repo2` 绕过 `Repo` 前缀），任一命中 `allowedWorkspaces` 即放行（支持活跃及已回收 `git_worktree` 子群），否则确定性拒绝并返回 `caller_workspace_mismatch`；
4. 事后收紧策略或变更群工作区后，跨群事件查询（`query_caller_events`）MUST 在循环翻页中跳过失配群事件，确保连续 ≥ 100 条失配群事件不会饿死后续合法群事件；
5. 既有 `allowedWorkspaces == []` 的通用旧调用者保持原有行为不变。

#### Scenario: 绑定 RepoA 的外部调用者被服务端硬拒绝接入或操作 RepoB 的群，且未授权探测不泄露路径

- **WHEN** 调用者 `CallerA` 的 `allowedWorkspaces` 为 `[RepoA]`，尝试将其 `group.participant.grant` 加入工作区为 `RepoB`（含前缀相似 `RepoA2`）的群、未获授权直接调用 `participant read` 探测 `RepoB` 群、以及对其已加入的群变更工作区至 `RepoB` 后调用 `participant post` / `delegate` / `read`
- **THEN** `group.participant.grant` 与变更工作区后的运行时调用均被确定性拒绝并返回 `caller_workspace_mismatch`；未获授权探测 `RepoB` 群仍返回统一 `DENIED` 不泄露路径；对 `RepoA`、已回收的 `RepoA` worktree 子群以及 `CallerA` 自身直聊房的合法访问均正常放行

### Requirement: 同一外部调用者并发监听冲突硬拒与显式 `--takeover` 接管

核心监听注册表（`register_caller_listener`）SHALL 按 `(callerId, scope)`（全局无过滤 `None` vs 单群 `Some(participantId)`）检测活跃连接冲突：
1. 若同一 `callerId` 下新监听连接与已有活跃连接作用域冲突（任一方为全局监听，或双方监听同一 `participantId`），且新连接未显式传入 `takeover: true`（`takeover` 仅接受布尔或 `null`，非布尔报错 `-32602`），系统 MUST 确定性拒绝并返回 `caller_listener_conflict`，绝不让多个进程共用同一 `callerId` 同时抢答直聊房或 `@提及`；
2. 同一 WebSocket 连接不得自踢；当不同连接显式传入 `takeover: true` 时，核心 MUST 在同一把锁内原子移除冲突旧连接的监听项与 `by_peer` 索引、插入新连接、并以关闭码 `4008`（`"taken_over"`）关闭旧连接，且在线状态保持 `online: true` 不产生假离线抖动（旧连接退出清理不得误踢新连接）；
3. 同一 `callerId` 下监听两个**不同**显式 `--group-id` 群的连接不构成冲突，可并发在线。

#### Scenario: 同 callerId 重复全局监听被硬拒，带 `--takeover` 接管后旧连接断开且新连接保持在线

- **WHEN** 进程 1 以 `CallerA` 建立全局 `participant listen` 后，进程 2 以同一 `CallerA` 不带 `takeover` 发起全局或单群 `listen`，随后进程 2 带 `takeover: true` 重试
- **THEN** 进程 2 首次请求被确定性拒绝（`caller_listener_conflict`）且进程 1 不受影响；进程 2 带 `takeover: true` 重试后成功接管，进程 1 连接收到 `4008` 关闭帧断开，`CallerA` 全程保持在线不闪烁，后续事件仅送达进程 2

