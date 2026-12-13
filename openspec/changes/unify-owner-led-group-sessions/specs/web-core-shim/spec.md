## MODIFIED Requirements

### Requirement: 群聊 RPC 面与成员身份事件

核心 SHALL 暴露群聊 RPC：`group.create` / `group.update` / `group.chain` / `group.list` / `group.delete` / `group.member.add` / `group.member.remove` / `group.member.update` / `group.send`（发言者可选）/ `group.view`（带成员 id）。这些方法名、Rust 核心注册表和 CLI 方法清单 SHALL 保持一致。失败 SHALL 返回可归因的 JSON-RPC 错误（指明组/成员与原因），MUST NOT 静默失败或崩溃。

`group.create` SHALL 接受必填 `owner`，其 name、templateName、overrides 沿用 group.member.add 的成员字段。返回 group.id、ownerMemberId 和已提交的首位成员信息。缺少有效 owner 时拒绝且不留下半成品。`group.update` 允许转让给有效成员，禁止传 null 清空。`group.create` SHALL 接受可选的 `reactionsEnabled`（布尔；省略 = 新建组默认 `true`）与 `maxRounds`（整数 1..100；省略 / null = 产品默认）。`group.update` SHALL 接受 `{groupId, reactionsEnabled?, maxRounds?, ownerMemberId?}`（至少一个字段；`reactionsEnabled` 布尔；`maxRounds` 为 1..100 的整数或显式 null，显式 null = 恢复默认，字段缺席 = 不改；类型不对 / 越界 / 空对象返回 `-32602`；组不存在返回带 `groupId` 的可归因错误）；反应链运行中 SHALL 返回可归因 busy。`group.list` SHALL 返回 `reactionsEnabled` 与 `maxRounds`，组项 SHALL 另带 `busy`（布尔）与 `runningMemberId`（字符串或 null，链在成员间隙时可为 null），供断线重连后的客户端恢复「链在跑/谁在跑」的判断。

`session.list` SHALL 对每个顶层会话只返回一次，统一提供 kind=group、ownerMemberId、ownerRequired、reactionsEnabled、maxRounds 和工作区等既有字段。只有待修复旧群的 ownerRequired 为 true。 `group.list` 的每个成员项 SHALL 带成员 id、显示名、模板名、`removedAt`（已移除成员仍返回）、`overrides` 与 `effective`（生效工具清单、生效思考模式与强度）。

通过群主校验后，单成员群省略 speaker 时 SHALL 在通用点名校验前将其解析为唯一成员，只启动一个成员实例。`group.send` 的 `speaker` SHALL 可选（出现时必须是字符串；类型不对返回 `-32602`）；多人群省略 `speaker` 时由组服务按 `reactionsEnabled` 与 `@mention` 决定响应者。**结果 SHALL 异步且永不 busy**：完成同步前置校验与用户消息写入后立即返回 `{groupId, sessionId, status: 'started', triggerSeq}`（带文本时 `triggerSeq` 为用户消息 seq；speaker-only 时为 null）；链执行器在跑时新请求入队/被吸收，不返回 busy 拒绝。结果 SHALL NOT 携带 `steps` / `rounds` / `finalText` / `memberId`，SHALL NOT 等待链结束。

**`group.chain`** SHALL 返回当前 / 最近一条链的状态 `{groupId, sessionId, status, triggerSeq, rounds, stopReason, steps}`：`status ∈ {idle, running, completed, cancelled, failed}`；`stopReason ∈ {all_passed, round_cap, cancelled, failed, no_members}`（运行中 null）；`rounds` 是**当前用户触发已消耗的反应轮数**（执行器吸收新用户消息时重置）；`steps` 是 0..N 条，字段与封闭取值是 RPC 契约：
- `source ∈ { speaker, mention, reaction }`；
- `status ∈ { replied, passed, forced_pass, forced_empty, empty, failed, cancelled }`；
- 另有 `memberId` / `triggerSeq` / `publicSeq` / `finalText` / `error`。

`steps.status` SHALL 由 `group_react` 的**结构化 `pass` 标记**派生：`pass=true` ⇒ `passed`（强制轮 `forced_pass`）；`pass=false` + `message` 非空 ⇒ `replied`；`pass=false` + `message` 空 ⇒ `empty`（强制轮 `forced_empty`）；没有调用/参数非法 ⇒ `failed`。MUST NOT 用正文文本 `[PASS]` 全等匹配来派生状态。

`steps` 只用于观察/测试，SHALL NOT 成为消息的第二份存储；核心重启后 `group.chain` 为 `idle`。

**组成员运行**产生的 `agent.event` notification SHALL 在既有 `sessionId` 之外携带 `groupId` 与 `memberId`；**组服务自己写入的**用户消息 SHALL 也发 `user.message`，但只带 `sessionId` + `groupId`，**SHALL NOT 伪造 `memberId`**；标题变化 SHALL 发 `session.title`。事件类型与语义 SHALL 复用现有模型，**唯一新增的事件类型是 `group.chain.completed`**（链进入终态时发，携带 `groupId` / `sessionId` / `status` / `stopReason` / `rounds` / `triggerSeq`）；其余反应链事件仍是既有类型。`forced_pass` / `forced_empty` SHALL NOT 用 `turn.failed` 表达（它们不是整轮失败），只在 `group.chain` 的 `steps` 里可观察。`message.query` 返回的每条消息 SHALL 序列化 `author` 与 `visibility`（可空字段如实写出，MUST NOT 静默丢弃）。

`group.view` SHALL 返回该成员**本次运行内**最近一次真实发出的上下文快照（`system` / `messages` / `tools` 加窗口与 breakdown）；**反应轮也算真实发出**（PASS/空输出没有发出，不算）；该成员本次运行内从未发言时 SHALL 返回空结果（重启后视图为空属既定语义）。SHALL NOT 用历史拼装一份未真正发出的上下文。

既有分页语义 SHALL 保持不变：尾锚默认、`beforeSeq` 反向游标、`anchor=head` 前向游标与 `pageSize` 必填的行为都不因群聊或反应链而改变。

#### Scenario: 群聊方法注册且清单一致

- **WHEN** 核心启动并注册群聊 RPC
- **THEN** 每个群聊方法（含 `group.update` 与 `group.chain`）都能被调用，且 `kCoreRpcMethodNames` 与实现一致（漏注册抛错）

#### Scenario: 会话列表带 kind、开关与上限

- **WHEN** 升级后列表含原单聊、多人群和待修复旧群
- **THEN** 都按原 ID 返回 kind=group，报告真实群主和修复状态，保留已有开关与上限。新建默认开启自发反应，maxRounds 默认为 null

#### Scenario: 改组开关可回读

- **WHEN** 客户端调用 `group.update` 传 `reactionsEnabled: false`
- **THEN** 返回更新后的会话（该字段为 false），随后 `group.list` / `session.list` 都读到 false

#### Scenario: 改组上限与恢复默认

- **WHEN** 客户端调用 `group.update` 传 `maxRounds: 6`，随后再传 `maxRounds: null`
- **THEN** 第一次 `group.list` / `session.list` 读回 6；第二次读回 null（= 产品默认），链下一次使用默认上限

#### Scenario: 改组参数非法或组不存在

- **WHEN** 客户端调用 `group.update` 时一个字段都没给、`reactionsEnabled` 非布尔、`maxRounds` 非整数/越界（0、51、负数）、或 `groupId` 不存在
- **THEN** 前三类返回 `-32602`（指明字段），组不存在返回带 `groupId` 的可归因错误；组设置不被改动

#### Scenario: 组项带忙碌状态

- **WHEN** 一条反应链正在跑（或刚跑完一个成员、下一个尚未开始）时客户端调用 `group.list`
- **THEN** 该组项 `busy = true`，`runningMemberId` 是当前运行成员（成员间隙为 null）；链结束后 `busy = false`；`busy` 只作状态指示，**不构成发送拒绝**

#### Scenario: 成员事件带身份

- **WHEN** 用户先后点名两个成员各发一轮
- **THEN** 两轮的事件 payload 都带同一个 `groupId`（等于组会话 id）与各自的 `memberId`，`sessionId` 字段保留

#### Scenario: 消息查询带作者与可见性

- **WHEN** 客户端对组会话调用 `message.query`
- **THEN** 返回的每条消息都含 `author` 与 `visibility` 字段，私有行的 visibility 为 private-to-author

#### Scenario: 查链的状态

- **WHEN** 客户端在没有链、链运行中、链结束后分别调用 `group.chain`
- **THEN** 分别得到 `status = idle`（steps 空、rounds 0、stopReason null）、`status = running`（stopReason null、steps 累积）、终态（status 与 stopReason 在封闭枚举内、steps 完整）

#### Scenario: 发送在链结束前返回

- **WHEN** 客户端调用 `group.send` 触发一条多轮反应链
- **THEN** 响应立即为 `{status: 'started', triggerSeq}`（不含 steps/rounds）；随后 `group.chain` 为 `running`，链结束后才有 `stopReason`

#### Scenario: 链运行中再发也接受

- **WHEN** 一条链正在跑，客户端再次调用 `group.send` 带文本
- **THEN** 响应仍为 `started`（**不返回 busy**）、新用户消息写入；执行器吸收新触发，`group.chain.triggerSeq` 更新、`rounds` 重置；同一时刻仍只有一个成员在写

#### Scenario: 旧群无可用群主时拒绝启动

- **WHEN** 群没有有效群主，客户端发送新请求
- **THEN** 返回 owner_required，不写新消息、派工或伪造完成回执。可读取此前的发送结果

#### Scenario: 安静态省略 speaker 返回可归因错误

- **WHEN** 多人组的自发反应关闭，客户端调用 `group.send` 只带 `text` 且文本里没有 `@mention`
- **THEN** 返回 `-32602`，原因指明缺少发言者（`no_speaker`），不写任何消息

#### Scenario: 用户消息事件带 groupId 但不伪造 memberId

- **WHEN** 组服务为一次自发反应发送写入用户消息
- **THEN** 客户端收到一条 `user.message` 的 `agent.event`，payload 带该组 id 与消息字段；`memberId` 缺失或为 null（不伪造成员身份）

#### Scenario: 强制轮失败不用 turn.failed

- **WHEN** `group.chain` 的 `steps` 里出现 `forced_pass` / `forced_empty`
- **THEN** 客户端**不会**收到该步的 `turn.failed` 事件；该步只在链状态的 `steps` 里可观察

#### Scenario: steps 状态由结构化 pass 派生

- **WHEN** `group.chain` 的 `steps` 分别来自 `group_react {pass:true}`、`{pass:false, message:"..."}`、`{pass:false, message:""}`
- **THEN** 对应 step 的 `status` 为 `passed`、`replied`、`empty`（强制轮对应 `forced_pass`/`forced_empty`）；不依赖正文 `[PASS]` 文本匹配

#### Scenario: 链结束事件带 stopReason

- **WHEN** 一条异步链进入任意终态（自然停 / 达上限 / 取消 / 失败 / 无人可反应）
- **THEN** 客户端收到 `group.chain.completed` 的 `agent.event`，payload 带 `groupId` / `status` / `stopReason` / `rounds` / `triggerSeq`；`steps` 通过 `group.chain` 查询

#### Scenario: 取成员视图只给本次运行内真实发出的内容

- **WHEN** 成员「甲」发言后用 `group.view(甲)` 取快照，成员「乙」从未发言也用同样方法取
- **THEN** 「甲」得到该轮实际发出的上下文；「乙」得到空结果（界面显示占位）

#### Scenario: 反应轮也更新成员视图快照

- **WHEN** 一条反应链让成员「乙」跑过一轮（实际发出请求，无论回复还是 PASS）
- **THEN** `group.view(乙)` 返回非空快照，其 `systemPrompt` 含该轮实际追加的反应提示词（`kGroupReactionPrompt` 或 `kGroupMustRespondPrompt`），不是「本次运行内没发过言」

#### Scenario: 群聊方法失败可归因

- **WHEN** 客户端对不存在的组或成员调用群聊方法
- **THEN** 返回带原因与对象 id 的 JSON-RPC 错误，进程继续运行

#### Scenario: 分页语义不回归

- **WHEN** 客户端以 `anchor=head` + `afterSeq`、或以 `beforeSeq`、或不带游标调用 `message.query`
- **THEN** 行为与群聊引入前逐字一致（各自返回对应页与游标）

#### Scenario: 单成员群发送与旧单聊入口汇合
- **WHEN** 用户在单成员群从 agent.send 或 group.send 发送新消息
- **THEN** 使用一个群成员实例和同一派工、授权、取消、回执实现。对同一 clientSendId 按原指纹去重，不得因入口变化重复执行
- **AND** 旧 session.switchTemplate 和 session.setWorkspace 适配到唯一成员及群工作区，多人时拒绝有歧义的旧写入并提示正确方法
