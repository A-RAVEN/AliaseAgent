## MODIFIED Requirements

### Requirement: 成员发言调度：用户点名

一次群发送 SHALL 指定**至多一个**发言者（成员 id）。带发言者时后台先运行该成员一轮；不带发言者时按「自发反应开关与默认值」「公开消息触发反应轮」执行（开关开启时以用户消息触发反应链；开关关闭时只有用户消息里的 `@mention` 能指定响应者）。**用户发送永远接受**：`group.send` SHALL NOT 因组内已有链/成员在跑而拒绝；内部用**每组一个执行器**保证调度有序（`parallel_enabled=false` 时同一时刻至多一个成员在写原文；`=true` 时按「群聊并行反应模式」并行起跑、文件写经组级写锁排队），但这是调度细节，MUST NOT 外溢成对用户输入的拒绝。执行器在跑时新请求 SHALL 入队或被吸收（下一轮反应更新的 seq），不丢失。

**异步发送契约**：`group.send` SHALL 在完成同步前置校验（组/成员/两个前置门）、写入用户消息（若有文本）与标题后**立即返回** `status = started`；模型生成、工具、定向轮与反应链 SHALL 在后台执行。**`group.send` 永不返回 busy**；前置门失败时在返回前同步返回可归因错误。发送结果 SHALL NOT 等待链结束，也 SHALL NOT 携带链的 `steps` / `rounds` / `finalText`；链进度只从 `group.chain` 与 `group.chain.completed` 读取。

**发言者的三种语义**（与开关、`@mention` 组合）：① 开关开启 + 有 speaker ⇒ 强制轮（必应）；② 开关关闭 + 有 speaker、无 `@mention` ⇒ **旧普通轮逐字不变**（不追加反应/必应提示词、不做 PASS 判定，`[PASS]` 是普通正文）；③ 开关关闭 + 有 speaker + `@mention` ⇒ speaker 普通轮 + 按点名顺序的 mention 强制轮（两者都跑）。

发送 MAY 携带一条用户消息：携带时该消息作为用户公开消息写入**一次**（`author` 空、`public`），不携带时 SHALL NOT 写入空的用户消息行。两个前置门用于避免发出退化成单轮续写或空请求的上下文，适用于**带发言者且不带用户消息**的定向轮：

- 不带用户消息、且该成员视图为空（没有任何可见项）→ SHALL 返回可归因错误（MUST NOT 发 `messages: []`）；
- 不带用户消息、且该成员视图最后一条可见项是**本人的 assistant 轮** → SHALL 返回可归因错误（那会退化成 prefill 续写），要求带文本或最后可见项非本人 assistant。

未指定发言者的发送：开关关闭且没有 `@mention` → SHALL 返回可归因错误（`no_speaker`）；开关开启且既没有用户文本也没有发言者 → SHALL 返回可归因错误（`no_trigger`，没有可触发的公开消息）。删除/移除成员时 SHALL 先停反应链、再取消其实例。

#### Scenario: 点名谁就只有谁先发言

- **WHEN** 组的自发反应开关关闭，用户在组里发言并点名成员「甲」
- **THEN** 只有「甲」产生一轮回复与私有活动，「乙」不产生任何消息行

#### Scenario: 链运行中再发被接受

- **WHEN** 成员「甲」正在运行或一条链正在跑，客户端点名「乙」发送
- **THEN** `group.send` 返回 `started`（不返回 busy）并写入用户消息（若有文本）；「乙」的请求进入执行器调度，串行组同一时刻只有一个成员在写、并行组按并行语义起跑，原文里不出现交错写入

#### Scenario: 链运行中再发的新消息被反应

- **WHEN** 一条反应链正在跑，客户端再发一条带文本的消息（不点名）
- **THEN** 该消息立即落库并返回 `started`；执行器吸收它，`group.chain` 的 `triggerSeq` 更新、`rounds` 重置，后续反应能看到这条消息

#### Scenario: 用户连发多条都接受

- **WHEN** 客户端在短时间连续发出三条带文本的 `group.send`
- **THEN** 三条都返回 `started`、三条用户消息都写入；执行器有序调度，公开行不交错，没有一条被拒绝

#### Scenario: 两条并发发送不并发写

- **WHEN** 客户端几乎同时发出两条带文本的 `group.send`（都不带 speaker，组内成员可反应）
- **THEN** 两条都返回 `started` 且都写入用户消息；串行组任何时刻至多一个成员在写公开行；并行组多成员可同时反应，但每条公开行完整落库、按完成顺序排列

#### Scenario: 关闭态纯点名是普通轮

- **WHEN** 自发反应关闭，客户端带文本点名「甲」，文本里没有 `@mention`
- **THEN** 「甲」只跑普通轮：不追加 `kGroupReactionPrompt` / `kGroupMustRespondPrompt`，不做 PASS 判定；若它输出 `[PASS]`，该文本按普通正文落公开行

#### Scenario: 不带用户消息的点名

- **WHEN** 客户端只指定发言者「甲」、不带用户消息，且「甲」的视图最后一条可见项是用户的公开消息
- **THEN** 库中 SHALL NOT 新增一条空内容的用户消息行，「甲」直接基于现有原文发言

#### Scenario: 空视图不许发

- **WHEN** 成员「甲」加入后视图为空（没有任何可见项），客户端不带用户消息点名它
- **THEN** 返回可归因错误（指明视图为空），SHALL NOT 发出空 messages 的请求

#### Scenario: 本人 assistant 结尾不许 prefill

- **WHEN** 不带用户消息点名「甲」，而「甲」的视图最后一条可见项是「甲」自己的 assistant 轮
- **THEN** 返回可归因错误，要求带用户文本或让最后可见项不是本人 assistant

#### Scenario: 安静态未点名被拒

- **WHEN** 组的自发反应开关关闭，客户端带文本发送但不带发言者、文本里也没有 `@mention`
- **THEN** 返回可归因错误（`no_speaker`），库中不新增任何消息

#### Scenario: 自发反应下无触发被拒

- **WHEN** 自发反应开启，客户端既不带文本也不带发言者发送
- **THEN** 返回可归因错误（`no_trigger`），库中不新增任何消息

#### Scenario: 带文本的点名后接反应链

- **WHEN** 自发反应开启，客户端带文本并点名「甲」
- **THEN** 用户消息写入一次，「甲」先跑一轮强制轮；它产生公开回复后，其余可反应成员对这条公开回复继续反应

### Requirement: 反应轮数上限可配置（每组）

每个组会话 SHALL 有一个可空的反应轮数上限 `max_reaction_rounds`（`sessions` 表的列，JSON `maxRounds`；`NULL` = 用产品默认值）。产品默认值 SHALL 是代码常量（100（2026-12-01 用户拍板「给个100之类的」；初版 8 见 group-reactive-mode design D13）），允许范围 SHALL 是 **1..100**；`null` / 空值时链使用默认值。它是**组设置，不是 `config.json` 键**（与 `reactions_enabled` 同层）。

- `group.create` / `group.update` SHALL 接受 `maxRounds`（整数 1..100 或 `null`；`group.update` 中显式 `null` = 恢复默认，字段缺席 = 不改；越界 / 非整数 ⇒ `-32602`）。
- `group.list` / `session.list` SHALL 序列化 `maxRounds`（整数或 null）。
- web 组视图 SHALL 在自发反应开关旁提供「反应轮数上限」输入框（`data-testid = group-round-cap`），显示当前值；`null` 时以默认值占位；留空 = 恢复默认；保存走 `group.update`；链运行中禁用。
- `GroupService` SHALL 在执行器每次吸收用户触发时读该组的 `maxRounds ?? 产品默认`；`maxRounds` 是**每条用户触发一份反应预算**——用户新发一条消息（带文本或 speaker-only 的用户动作）重置 `rounds = 0`；agent 自己的公开回复不重置；没有新用户消息的纯 agent 链受同一预算约束。串行模式下被 `@` 点名的强制成员属于首个反应轮，只计一轮；显式 `speaker` 定向轮与安静态 `@mention` 定向轮不计数、不被拦截（并行模式同口径：定向 / 点名轮不计数）。
- **串行模式**：**队列为空**且当前用户触发的反应轮数达上限时，链 SHALL 以 `stopReason = round_cap` 优雅停止（不是报错）；若队列里已有新的用户请求，执行器先吸收它、重置预算，不误报 `round_cap`。**并行模式**：预算耗尽 SHALL 只停**新反应启动**，在途成员 MUST 跑到完成（自动预算 MUST NOT 取消在途成员），drain 完链以 `stopReason = round_cap` 收尾（见「群聊并行反应模式」）。后续点名 / 定向发送照常可用。

#### Scenario: 新建组上限为空时使用默认

- **WHEN** 新建组的 `max_reaction_rounds` 为 NULL，链开始运行
- **THEN** 该链使用产品默认上限（100）；`group.list` 的 `maxRounds` 为 null，界面输入框显示默认占位

#### Scenario: 设置上限后链在达到上限时停（串行模式）

- **WHEN** 串行组把 `maxRounds` 设为 3，链连续每轮都有人回复
- **THEN** 第 3 个反应轮后链以 `stopReason = round_cap` 结束；第 4 轮不开始，不返回错误

#### Scenario: 留空恢复默认

- **WHEN** 客户端把 `maxRounds` 更新为 `null`
- **THEN** 库里 `max_reaction_rounds` 为 NULL，下一次链使用产品默认 100，`group.list` 读回 null

#### Scenario: 非法上限被拒

- **WHEN** 客户端把 `maxRounds` 设为 0、51、负数或非整数
- **THEN** 返回 `-32602`，组设置不变，链仍按原值运行

#### Scenario: 上限不是 config.json 键

- **WHEN** 审阅 `configuration.md`、`group-chat.md` 与配置解析路径
- **THEN** 文档写明 `max_reaction_rounds` / `maxRounds` 是组设置（`sessions` 列），不是 `config.json` 键；配置表里没有它

#### Scenario: 界面上改上限

- **WHEN** 用户在组视图的「反应轮数上限」输入框填 6 并保存
- **THEN** 界面发出 `group.update`，payload 的 `maxRounds` 为 6；重拉后输入框显示 6

### Requirement: 公开消息触发反应轮

开关开启时，组内**每一条公开消息**（用户消息，或成员正常完成的最终公开回复）SHALL 成为反应刺激：用户消息 SHALL 启动反应。**`parallel_enabled=false`（串行模式）**：同一轮内，后跑成员 SHALL 在视图里看到先跑成员的公开回复（因此每条成员公开回复都被反应，不是只对用户消息反应）；链的下一轮触发 SHALL 取**该轮最后一条公开消息**的 `seq`，MUST NOT 把轮内每条回复再各自排成独立的一轮；成员 SHALL 串行运行。**`parallel_enabled=true`（并行模式）**：反应按「群聊并行反应模式」执行——成员空闲即起跑、无轮结构、同伴回复在下一次装配时可见、触发取最新未反应公开 seq（react-to-latest）。两种模式共用成员选择规则：仍在组里（`removed_at` 为空）、不是该公开消息作者、`lastReactedSeq` 小于该消息 `seq` 的成员；**本次发送用户文本里被 `@显示名` 点名的成员** SHALL 在首个反应批次排在最前（按点名出现顺序；首个批次的触发可以是该用户消息，也可以是 speaker 对该用户消息的公开回复），其余 SHALL 按加入顺序（`created_at`，`rowid` 兜底）。参与成员的范围 SHALL 在链开始时快照：链运行中新加入的成员 SHALL NOT 加入当前链（下一次触发才参与）。没有可反应成员时链 SHALL 直接结束（不是错误、不写占位消息；`group.send` 只返回 `started`，`group.chain` 终态 `steps = []`、`rounds = 0`、`stopReason = no_members`）。**串行模式**成员轮硬失败 SHALL 中止链并回报失败：若失败产生了公开 `Error: …` 行，该行 SHALL NOT 触发下一轮；即使失败没有写任何公开行（未预期异常 / 工具轮上限等路径），也 SHALL 以 `group.chain` 的 failed 状态与 `turn.failed` 可归因。**并行模式**成员轮硬失败按「群聊并行反应模式」的失败隔离处理（不中止整链）。

#### Scenario: 用户消息触发反应轮

- **WHEN** 自发反应开启，用户发一条消息（不点名）
- **THEN** 组内可反应成员各跑一轮（串行组按序、并行组空闲即起跑），各自产生一条公开回复或 PASS

#### Scenario: 成员公开回复触发下一轮（串行模式）

- **WHEN** 串行组里成员「甲」产生一条公开回复，且后面还有可反应成员
- **THEN** 后跑成员在**同一轮**的视图里已经能看到「甲 说：…」并据此反应；这一轮结束后触发取轮末最后一条公开消息的 seq，继续下一轮

#### Scenario: 轮末最后一条决定下一触发（串行模式）

- **WHEN** 串行组同一轮里「甲」先公开回复、「乙」后公开回复
- **THEN** 「乙」的视图包含「甲 说：…」；下一轮触发是「乙」那条回复的 seq（不是甲、乙各再起一轮）

#### Scenario: 作者不反应自己

- **WHEN** 触发公开消息的作者是「甲」
- **THEN** 「甲」不在这一批的可反应成员里，不产生对自己消息的反应轮

#### Scenario: 已移除成员不反应

- **WHEN** 组里有已移除成员「甲」，一条公开消息触发反应轮
- **THEN** 「甲」不被选中、不产生消息行

#### Scenario: 串行可见性（串行模式）

- **WHEN** 串行组同一轮里「乙」先于「丙」反应，且「乙」公开回复了一条评价
- **THEN** 「丙」这一轮的视图（实际请求的 messages）里包含「乙 说：…」那条评价

#### Scenario: 没有可反应成员时直接结束

- **WHEN** 组里只剩消息作者自己（或其他成员都已移除），一条公开消息触发反应轮
- **THEN** 链立即结束：`group.chain` 为 `completed`、`steps = []`、`rounds = 0`、`stopReason = no_members`；`group.send` 只返回 `started`，不返回错误、不写占位消息

#### Scenario: 链中新加入的成员不加入当前链

- **WHEN** 一条反应链运行中，用户新加了一个成员
- **THEN** 当前链的步骤里不出现该新成员；它从下一次公开消息触发起才参与

#### Scenario: 错误行不触发下一轮（串行模式）

- **WHEN** 串行组某个成员的反应轮硬失败，Agent 写入一条公开的 `Error: …` 行
- **THEN** 链中止，不再有成员针对这条错误行反应；`group.send` 结果为 failed 并带错误

#### Scenario: 没有错误行的失败也中止链（串行模式）

- **WHEN** 串行组某个成员的反应轮硬失败但没有写任何公开错误行（例如未预期异常 / 工具轮上限）
- **THEN** 链同样中止，`group.send` 为 failed 并带该成员的 `memberId` 与错误；后续成员不再运行

#### Scenario: speaker 回复或 PASS 都让 mention 在首轮强制

- **WHEN** 自发反应开启，点名「甲」且用户文本里 `@乙`；甲产生公开回复，或甲 `group_react {pass:true}`/空 `message`
- **THEN** 两种情况下「乙」都在首个反应批次被强制（source=`mention`），且必须给出公开回复（status=`replied`、有 publicSeq）

### Requirement: 反应链的收敛与生命周期

收敛 SHALL 有两条正常防线 + 一道保险：① 没有产生任何公开消息时，后续成员规划 SHALL 为空（每个可反应成员都已被记为对该 `seq` 反应过），链因此结束（`stopReason = all_passed`；并行模式即 quiescent 收尾）；② **last-reacted-seq**：成员 SHALL 只对 `seq` 更新的公开消息反应，SHALL NOT 对同一条公开消息重复反应；③ **每条用户触发的轮数上限** `max_reaction_rounds`（`sessions` 列，整数 1..100 或 `NULL` = 产品默认 100）：用户新发一条消息 SHALL 重置当前预算（`rounds = 0`），agent 自主回复不重置；串行模式下没有新用户消息的纯 agent 链在预算耗尽且**队列为空**时以 `stopReason = round_cap` **优雅停止**（不是错误）；并行模式下预算耗尽只停**新反应启动**、在途成员跑完 drain 后以 `round_cap` 收尾（见「群聊并行反应模式」）；定向 / 点名轮不计数、不被拦截。系统 SHALL NOT 有其它深度上限或等价配置键。

**内部执行器**：每个组 SHALL 有**一个**执行器；**`group.send` SHALL NOT 因执行器在跑被拒绝**（用户消息照写、返回 `started`）。串行模式：执行器同一时刻至多一条链在写原文、在反应轮边界吸收最新用户触发（更新 `triggerSeq`、重置该用户触发的预算）、队列里的定向 / mention 请求按序串行执行。并行模式：执行器事件驱动（成员空闲即起跑、完成即重规划、quiescent 收尾），吸收与队列语义相同。取消 SHALL 停当前链并清空排队（并行模式同时取消全部在途成员）。`group.list` 的 `busy` / `runningMemberId`（并行模式另加 `runningMemberIds`）只是执行器状态，SHALL NOT 作为发送拒绝条件。

**异步链与可观察状态**：`group.send` SHALL 在起链/入队后立即返回 `started`；链在后台执行并持续更新 `group.chain` 的 `steps` / `rounds`（当前用户触发已消耗轮数/预算）/ `triggerSeq`。链进入终态时 SHALL 写 `status` / `stopReason` 并发 `group.chain.completed`（带 `stopReason`）；`status ∈ {idle, running, completed, cancelled, failed}`，`stopReason ∈ {all_passed, round_cap, cancelled, failed, no_members}`。`group.list` SHALL 暴露 `busy` / `runningMemberId`（并行模式另暴露 `runningMemberIds`），使断线重连后的客户端仍能判断执行器在跑。

`agent.cancel` 的组路由 SHALL 能停整条链（不只是当前成员），回包 SHALL 带 `reactionChainStopped`；带 `memberId` 取消**链中排队成员**时 SHALL 停整条链并返回 `cancelled: false` + `reactionChainStopped: true` + 该 `memberId`（它确实没在运行，不谎报 cancelled）；取消**正在运行**的成员时 `cancelled: true`（并行模式取消该在途成员同时停整链：其余在途成员一并取消、不再启动新成员）。链中移除 / 编辑成员或删组 SHALL 先停链再执行既有动作。串行模式成员轮硬失败 SHALL 中止链并把链状态记为 `failed`（有公开 `Error: …` 行时该行不触发下一轮；没有错误行的失败同样可归因）；并行模式按失败隔离处理。**串行模式**链 SHALL NOT 并行运行成员（同一时刻至多一个成员在跑）；**并行模式**成员并发受「群聊并行反应模式」约束。

#### Scenario: 全 PASS 自然停

- **WHEN** 一条触发让所有可反应成员都调用 `group_react {pass: true}`（没有新公开消息）
- **THEN** 链在后续规划时因没有可反应成员而结束，不再发出新的模型请求；`group.chain` 的 `status = completed`、`stopReason = all_passed`，`rounds` 不再增长

#### Scenario: 同一条不重复反应

- **WHEN** 成员「甲」已经对公开消息 `seq = N` 反应过（无论回复还是 PASS），该消息仍是当前触发
- **THEN** 「甲」不会被再次选中去反应同一条消息

#### Scenario: 达到每组轮数上限优雅停（串行模式）

- **WHEN** 串行组 `maxRounds = 2`，链连续两轮都有成员公开回复且仍有人可反应、队列里没有新的用户消息
- **THEN** 第三轮开始前链以 `stopReason = round_cap` 结束（`status = completed`），不是报错；`group.chain.completed` 带该 `stopReason`，后续点名仍可发送

#### Scenario: 新用户消息重置上限预算

- **WHEN** 某组 `maxRounds = 2`，链已消耗 2 轮预算，用户又发一条新消息
- **THEN** 该消息被接受并写入；执行器吸收它，`group.chain.rounds` 重置为 0，这条新触发重新获得 2 轮自主反应预算（不是直接 `round_cap`）

#### Scenario: 定向轮不受轮数上限影响

- **WHEN** 某组 `maxRounds = 1`，客户端点名一个成员发言
- **THEN** 定向轮照常执行（source=`speaker`），不被上限拦截；上限只约束之后的反应轮

#### Scenario: 上限是组设置不是配置键

- **WHEN** 审阅 `Session`/`sessions` 表、`group.update` 与 `configuration.md`
- **THEN** `maxRounds` / `max_reaction_rounds` 是组设置（`sessions` 列），不是 `config.json` 键；链读取的是该组的值，`NULL` 时用产品默认 100

#### Scenario: 链结束事件

- **WHEN** 一条异步链进入任意终态
- **THEN** 客户端收到一条 `group.chain.completed` 的 `agent.event`，payload 带 `groupId` / `status` / `stopReason` / `rounds` / `triggerSeq`

#### Scenario: 链运行中发送被接受

- **WHEN** 反应链正在运行，客户端再次调用 `group.send`（带文本）
- **THEN** 返回 `started`、写入这条用户消息（不返回 busy）；执行器吸收它，`group.chain` 的 `triggerSeq` 更新、`rounds` 重置，后续反应能看到这条消息

#### Scenario: 取消停整条链

- **WHEN** 反应链运行中客户端对组会话调用 `agent.cancel`
- **THEN** 当前成员被取消、链停止（不再有后续成员运行；并行组全部在途成员一并取消），回包带 `reactionChainStopped: true` 与（若有）当前成员的 `memberId`；链状态 `cancelled`

#### Scenario: 取消链中排队成员

- **WHEN** 反应链运行中，客户端带 `memberId` 取消一个**尚未轮到**的成员
- **THEN** 整条链停止（后续成员不再开始），回包带 `cancelled: false`、`reactionChainStopped: true` 与该 `memberId`；不谎报该成员被取消

#### Scenario: 取消链外未运行成员

- **WHEN** 反应链运行中，客户端带 `memberId` 取消一个既不在链里、也没有在运行的成员
- **THEN** 返回可归因「该成员当前没有在运行」结果；链继续运行（不冒领停链）

#### Scenario: 链中移除成员先停链

- **WHEN** 反应链正在运行，客户端移除一个成员
- **THEN** 链先停止，再做软删；不会在成员被销毁后继续调用它的实例

#### Scenario: 成员失败中止链（串行模式）

- **WHEN** 串行组反应链里某个成员轮硬失败（例如 provider 报错）
- **THEN** 链中止，后续成员不再运行；`group.chain` 的 `status = failed`、`stopReason = failed`，失败步骤带该成员的 `memberId` 与错误

#### Scenario: 无错误行的失败也中止链（串行模式）

- **WHEN** 串行组某个成员轮硬失败但没有写公开错误行（未预期异常 / 工具轮上限等路径）
- **THEN** 链同样中止，`group.chain` 与 `turn.failed` 可归因（带 memberId 与 error），后续成员不再运行

#### Scenario: 不并行运行成员（串行模式）

- **WHEN** 串行组一条反应链连续跑多个成员
- **THEN** 同一时刻至多一个成员处于流式运行（用 `agent.streaming` 事件或实例状态观察）

## ADDED Requirements

### Requirement: 群聊并行反应模式（每组开关）

每个组会话 SHALL 有一个持久布尔开关 `parallel_enabled`（`sessions` 表列，JSON `parallelEnabled`）：开启 = 反应链按本条并行语义运行；关闭 = 既有串行语义逐字不变。**新建组 SHALL 默认开启（true）**；v12→v13 迁移 SHALL 把既有组行回填为关闭（false），升级不改变旧组体验（沿用 `reactions_enabled` 迁移先例）。单会话行带该列但不影响行为。`group.create` MAY 带 `parallelEnabled`；`group.update` SHALL 能改它；反应链运行中改开关 SHALL 返回可归因 busy。它是组设置（DB 列），MUST NOT 是 `config.json` 键。

**事件驱动执行器（并行开启时）**：每组仍只有一个执行器；反应按事件驱动循环运行——① 规划：取最新未反应公开 seq，选出「在组、非作者、`lastReactedSeq` < 该 seq、当前空闲」的成员并**立即起跑**（不等任何其他成员；并发上限 = 当前可反应成员数，不另设数字）；② 成员轮完成（回复 / PASS / 失败）→ 记 `lastReactedSeq`、按完成顺序落 steps（带 memberId）→ 重规划；③ 无可起跑成员、无在途成员、且无未反应新公开消息 ⇒ **quiescent**，链以 `stopReason = all_passed` 收尾。成员视图在**每轮起跑时**快照装配；起跑后同伴产生的公开回复 SHALL NOT 插入在途成员的视图，在该成员下一次起跑装配时可见（queue / catch-up，不做轮中重投影）。

**预算闸新不闸旧**：并行模式下 `maxRounds` 是每条用户触发的「新反应启动预算」——每起跑一个成员消耗 1 份，用户新发消息重置（与串行同）；预算耗尽 SHALL 只停**新反应启动**，在途成员 MUST 跑到完成（自动预算 MUST NOT 取消在途成员），drain 完链以 `stopReason = round_cap` 收尾；只有用户显式 `agent.cancel` 才停在途成员。定向 / 点名轮不计数、不被拦截。

**失败隔离**：并行模式下成员轮硬失败 SHALL 只标记该成员 failed（`turn.failed` 带 memberId 与原因），MUST NOT 中止整链；其 `Error: …` 公开行 SHALL NOT 成为新刺激；其他在途成员不受影响、后续反应照常规划。全部参与者都失败（无可起跑、无在途、无任何成功）时链 SHALL 以 `failed` 收尾（可归因）。**部分失败必须可辨**：并行链收尾时若 steps 含 failed 成员，链终态仍为 `all_passed` / `round_cap`，但 `group.chain` 的 steps SHALL 带成员级失败记录（memberId + 原因），界面 SHALL 在链结束提示中点名失败成员（不静默吞掉，MUST NOT 让「有成员失败」与「全员成功」在界面上不可区分）。

**共享工作区写排队**：同一**工作区**内，跨成员的**文件写工具**（`write_file` / `edit_file`）SHALL 经写锁串行（**锁键 = 规范化工作区路径**——组成员共享组工作区自然同键；成员经 `spawn_subagent` 派生的子 Agent 继承父工作区，同键被覆盖，MUST NOT 逃逸；读类工具不取锁、跨成员并行）；`run_command` MUST NOT 排队（已知限制，写入用户文档）。清单依据：`write_file` / `edit_file` 是既有有状态串行集合（`kSerialToolNames`）中可在 Dart 分发层安全串行化的文件写子集；`browser_*` 已按上下文句柄隔离（各成员独立浏览器会话），无需组级锁。

#### Scenario: 慢成员不挡快成员

- **WHEN** 并行组里「甲」开始一个长任务（如 30 分钟工具轮），「乙」空闲且有未反应消息
- **THEN** 「乙」立即起跑自己的反应轮，不等「甲」完成；`runningMemberIds` 同时含甲乙

#### Scenario: 同伴回复下次装配可见（catch-up）

- **WHEN** 并行组「乙」的反应轮在途时「甲」产生公开回复
- **THEN** 「乙」的在途视图不被插入该回复；「乙」下一次起跑装配时视图包含「甲 说：…」

#### Scenario: quiescent 自然收敛

- **WHEN** 并行组所有可反应成员都对最新公开消息反应过（回复或 PASS），且无在途成员
- **THEN** 链以 `status = completed`、`stopReason = all_passed` 收尾，不再发出新的模型请求

#### Scenario: 预算耗尽只停新反应、在途跑完

- **WHEN** 并行组预算耗尽时「甲」的长任务仍在途
- **THEN** 不再启动新反应；「甲」不被取消、跑到完成；drain 后链以 `stopReason = round_cap` 收尾

#### Scenario: 失败隔离不中止整链

- **WHEN** 并行组「甲」的反应轮硬失败（provider 报错），「乙」在途、「丙」可起跑
- **THEN** 「甲」记 failed（`turn.failed` 可归因）、「乙」继续跑、「丙」照常起跑；链不进入 failed

#### Scenario: 全员失败才 failed

- **WHEN** 并行组全部参与成员的反应轮都硬失败
- **THEN** 链以 `status = failed`、`stopReason = failed` 收尾，steps 带各成员失败原因

#### Scenario: 文件写跨成员排队

- **WHEN** 并行组「甲」「乙」同时调用 `write_file` / `edit_file`（同一组工作区）
- **THEN** 两个写操作经工作区写锁串行执行（不交错）；两人的读类工具照常并行

#### Scenario: 子 Agent 写不逃逸

- **WHEN** 并行组「甲」经 `spawn_subagent` 派生的子 Agent（继承组工作区）调用 `write_file`，同时成员「乙」直调 `write_file`
- **THEN** 两路写经同一工作区写锁串行（锁键 = 工作区路径，子 Agent 与成员同键）

#### Scenario: run_command 不排队（已知限制）

- **WHEN** 并行组两名成员同时调用 `run_command`
- **THEN** 两个命令并发执行（不取组级写锁）；该限制写入用户文档

#### Scenario: 取消停在途成员

- **WHEN** 并行组链运行中客户端对组调用 `agent.cancel`
- **THEN** 全部在途成员被取消、不再启动新成员，回包带 `reactionChainStopped: true`；链状态 `cancelled`

#### Scenario: 开关关闭逐字串行

- **WHEN** 组 `parallel_enabled = false`（含全部迁移回填的旧组）
- **THEN** 轮结构、串行可见性、轮末触发、失败中止链、`runningMemberId` 单数语义与并行化前逐字一致

### Requirement: 并行组的可观察状态与界面

`group.list` 与 `group.chain` SHALL 新增 `runningMemberIds`（字符串数组，无在途成员时为空数组）；`runningMemberId` SHALL 保留并等于 `runningMemberIds` 首元素或 null（兼容既有客户端与串行模式）。并行组的 `group.chain.steps` SHALL 按**完成顺序**记录、每步带 memberId 与结果（replied / pass / failed）。web 组视图成员卡的「正在反应…」徽标 SHALL 按 `runningMemberIds` 集合渲染（并行组可同时多个绿点脉冲 + 可读文本）；头部链活动指示的流式成员名来源不变（`streamingMembers` / 回退 `runningMemberId`）。组设置区 SHALL 提供「并行反应」开关（显示与切换 `parallelEnabled`，走 `group.update`，链运行中禁用），位置与自发反应开关同排。**优先级**：并行组（`parallel_enabled = true`）的成员卡运行中判定以本条 `runningMemberIds` 集合为准；「web 组视图」成员卡片条款中「判定来源是 `group.list` 的 `busy` / `runningMemberId` 与按 `memberId` 归位的 `agent.streaming` 事件」的表述仅适用于串行组（该要求体量大约 150 行、冲突仅此一处判定来源从句，故以本条显式限定其适用范围，不做整块 MODIFIED）。并行链收尾时若 steps 含 failed 成员，界面 SHALL 在链结束提示中点名失败成员（与「群聊并行反应模式」的部分失败可辨条款一致）。

#### Scenario: runningMemberIds 复数暴露

- **WHEN** 并行组「甲」「乙」同时在跑，客户端读 `group.list` 与 `group.chain`
- **THEN** 两处 `runningMemberIds` 都含两个成员 id；`runningMemberId` 等于首元素

#### Scenario: 多成员同时显示运行中

- **WHEN** 并行组两名成员同时在跑
- **THEN** 两张成员卡都显示绿点脉冲 + 「正在反应…」可读文本；完成者变灰点，另一人不受影响

#### Scenario: 断线重连后多成员状态恢复

- **WHEN** 并行组两名成员在跑时 web 客户端断线重连（`streamingMembers` 内存态丢失，靠 `group.list` 恢复）
- **THEN** 两张成员卡都按 `runningMemberIds` 恢复「正在反应…」，不只首元素

#### Scenario: 组设置里切换并行开关

- **WHEN** 用户在组设置区切换「并行反应」并保存
- **THEN** 走 `group.update` 持久化、下一次链生效；链运行中该开关禁用

#### Scenario: 部分失败在链结束提示中可辨

- **WHEN** 并行链收尾（`all_passed` / `round_cap`）且 steps 含 failed 成员
- **THEN** 界面在链结束提示中点名失败成员（计数或名字），不与「全员成功」不可区分
