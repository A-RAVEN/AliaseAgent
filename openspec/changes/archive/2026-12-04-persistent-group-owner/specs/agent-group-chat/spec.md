## MODIFIED Requirements

### Requirement: 群主与发言路由

每个组会话 SHALL 有一个可空的群主字段 `owner_member_id`（`sessions` 表列，JSON `ownerMemberId`；NULL = 无群主）。**群主是该组的一名普通未移除成员**，额外承担发言编排职责；**指定群主即开启发言路由**，无群主（含全部迁移组与默认新建组）= 无编排 = 既有「全员可反应」行为逐字不变。群主身份 SHALL 可指定给任意未移除成员；`group.update {ownerMemberId}`：值必须是该组未移除成员 id（否则 `-32602` 点名原因）；显式 `null` = 取消群主；字段缺席 = 不改；链运行中改 SHALL 返回可归因 busy。它是组设置（DB 列），MUST NOT 是 `config.json` 键；一个组 MUST NOT 有多个群主。

**合并轮（群主判断与发言同体）**：自发反应开启且组有群主时，每条公开消息触发反应前的**候选规划** SHALL 先由群主的**成员实例**跑**一轮**（change `persistent-group-owner` 2026-12-03 重新设计）。该实例 SHALL 是群主**发言所用的同一个实例**（`ensureMemberAgent` 的既有实例、句柄 `<groupId>::<memberId>`）；MUST NOT 另起第二个实例、MUST NOT 使用一次性自拼输入的无实例调用。该轮 MUST NOT 是独立的「只判断不发言」轮型：它调用一个结构化工具 `group_route`（三必填 `pass` / `message` / `members`，见「group_route 合并轮工具与危险区守卫」），其中 `pass` / `message` 是群主**自己作为普通成员**的反应（语义与 `group_react` 完全一致：`pass=true` 忽略 `message`；`pass=false` + 非空 `message` ⇒ 公开回复行），`members` 是它安排的**下一波**接话成员（有序；`[]` 合法）。群主合并轮 MUST NOT 写私有决策行（该行已删除）：它的记忆 = 下一轮在视图里看到「我点名后谁说了什么」。合并轮是群主实例上的一轮真实请求，**占用群主自己的上下文窗口**（压缩按既有逐成员作用域兜底），并**计入该组的反应轮数预算**（见「预算口径」）。其 token 与 model 计量可观察（见「可归因」）。

**群主永远可以发言；自点名忽略**：群主的 `pass` / `message` 决定它这一轮说不说、说什么；`members` 里**包含群主自己 ⇒ MUST 被忽略**（剔除并写一行核心日志）——群主说不说只由 `pass` 决定，MUST NOT 由「它是否把自己写进名单」决定。**群主被 `@显示名` 点名**时 SHALL 沿用 mention 强制语义：该轮必须发言（`pass=false` + 非空 `message`；`pass=true` 按既有 `forced_pass` 记失败），同时照常给出 `members`。

**Wave 屏障（定向屏障）**：群主一轮点名 `members` 后，**群主自己的下一轮** SHALL 等本轮所有被点名成员到达**任一终态 step 状态**（封闭词表 `kReactionStepStatuses` 的全部 7 个：`replied` / `passed` / `forced_pass` / `forced_empty` / `empty` / `failed` / `cancelled`）才起跑；成员之间 MUST NOT 互相等待；中途新公开消息 MUST NOT 打断 wave（群主下一轮装配时自然看到最新视图）；`@` 其他成员（用户 mention / `speaker` 定向点名）MUST NOT 被 wave 阻塞，照旧立即起跑。链取消 / 停链 SHALL 清空 wave 状态（不得挂死）。群主自己的公开回复 MUST NOT 推进触发（它属于本波；触发只由被点名成员的公开回复推进），否则串行会在同一轮里先跑群主回复再跑本波成员、破坏 wave。本要求是**定向屏障**，MUST NOT 实现为「所有成员每轮互等」的轮末屏障。

**候选收窄与优先级**：有群主时，「公开消息触发反应轮」的成员选择规则收窄为 **群主 `members` 过滤自点名后的有序集合 ∩ 既有规则**（在组、非作者、`lastReactedSeq` < 触发 seq）；「群聊并行反应模式」（`group-parallel-reactions` ADDED）① 规划的选人规则同样收窄——并行规划从本条已收窄的候选集取子集，MUST NOT 绕过群主按「空闲即起跑」全员起跑。**首个反应轮的 `@mention` 点名成员**（本次发送用户文本里被 `@显示名` 点名，与主 spec 的作用域一致：mention 强制只作用首个反应轮、消费一次即清空）SHALL 无条件并入候选且排最前——必应是硬语义，群主无权否决；后续反应轮不再因该次点名强制。`speaker` 定向轮与安静态 `@mention` 定向轮 MUST NOT 经过群主轮。串行与并行模式都适用。每条触发只跑一次群主轮（同一触发的后续规划复用同一结论）。

**收敛**：群主一轮 `pass=true` 且 `members=[]`（过滤后）且无在途成员 ⇒ 群主判断「无人需要回应」：无候选、链以 `all_passed` 收尾，决策记 `selectedMemberIds: []` + `fallback: false` + 说明选空的 `reason`（MUST NOT 当成失败）。若 `pass=false` 且有公开回复，该公开回复**不推进触发**（见 Wave 条款）；触发只由被点名成员的公开回复推进。

**错误走返回值、无上限（12 交卷普通工具化）**：群主轮 `group_route` 调用多次 / 参数形状非法 / 含不存在或已移除成员的显示名 ⇒ SHALL 把被拒调用按工具协议回显，并给每个 `tool_use` 紧跟同 id 的 `is_error: true` `tool_result`，内容为**极简一行**（原因 + 名单 + 「修正后重新调用 group_route。」），MUST NOT 另加纠正提示词文本块、MUST NOT 复述 schema、MUST NOT 计数；纯文本轮（没调任何工具）⇒ SHALL 追加一句话「请以 group_route 收尾。」（不落库、无次数上限）；轮 SHALL 只在**有效交卷**或**用户取消**时结束，MUST NOT 因「超限」记 failed。**群主实例不可用**（悬空 / `createMember` 失败 / 模型调用硬失败 / 轮前装配失败）⇒ 仍记 failed 步骤、零接话、不记 `routingDecisions`；失败 MUST NOT 写公开错误行、不加告警条；链以 `completed/no_members` 收尾（不 failed、不阻塞），下一条触发再试。**取消不是失败**：链被取消时在途群主轮一并取消，该触发 MUST NOT 记 `routingDecisions`，链按 `cancelled` 收尾。

**预算口径**：群主合并轮是群主作为成员的一次**正常反应**，SHALL 计入该组 `maxRounds`：并行模式每次成员启动计 1（群主轮同样计 1）；串行模式按既有「每反应轮计 1」口径（群主轮所在的一轮计 1）。MUST NOT 保留「群主轮不占 `maxRounds`」的豁免。闸新不闸旧：预算耗尽只停新启动，在途成员（含群主在途轮）跑完；群主无限点名会被轮数上限截停。被点名成员的起跑照旧按既有模式口径计数。

**群主生命周期**：移除群主成员时 SHALL 清空 `owner_member_id`——清空 SHALL 下沉到成员软删（`softRemove`）的同一事务内，覆盖全部软删路径（含加成员失败回滚），不留悬空引用；界面 SHALL 可见提示「群主已被移除，编排已关闭」，后续触发回退全员反应。指定/取消群主 SHALL 用**原子条件写入**（写时复核目标仍是未移除成员，如 `UPDATE ... WHERE EXISTS(...)`），防止与并发移除交错产生悬空。群主换模板/覆盖层 = 链中**编辑成员**，走既有「先停链再执行」级联（不是组设置的 busy 口径）；该编辑会**重建成员实例**，群主此前积累的实例上下文（含压缩摘要）随之丢失，下一次链的群主轮 SHALL 从空实例上下文开始、按新生效配置执行（历史公开行仍在，它是记忆的载体）。

**可归因**：`group.chain` SHALL 保留 additive 字段 `routingDecisions`（数组；每项 `{triggerSeq, ownerMemberId, selectedMemberIds, fallback, reason, model, inputTokens, outputTokens}`，`reason` 为可空字符串——降级原因 / 选空说明等）；`group.chain` 既有字段与 `steps` 封闭枚举不变。其中 `selectedMemberIds` SHALL 是群主 `members` **过滤自点名后**的有序名单；`fallback` SHALL 恒为 `false`（失败不记决策、不再有降级路径）；`model` SHALL 是**群主实例的生效 model**；`inputTokens` / `outputTokens` SHALL 是**群主合并轮的增量计量**（前后实例累计计量的差，MUST NOT 直接取实例累计值）。web 链活动指示 SHALL 显示最近一次群主选择（「群主路由：乙、丙」/「群主路由：无人需要回应」/ 无群主不显示），断线重连经 `group.chain` 恢复；成员卡 SHALL 给群主显示「群主」徽标（可读文本，非仅颜色）。

#### Scenario: 指定群主即开启合并轮

- **WHEN** 用户把成员「甲」设为群主（`group.update {ownerMemberId: 甲}`），随后一条只与经济相关的消息触发反应
- **THEN** 先由甲的**成员实例**（与它发言同一个实例）跑一轮合并轮；若它 `members: ["丙"]` 且 `pass=true`，只有「丙」起跑，「乙」零调用零预算；`routingDecisions` 记 `{ownerMemberId: 甲, selectedMemberIds: [丙], fallback: false, model: 甲的生效模型}`

#### Scenario: 群主每轮都可以自己发言

- **WHEN** 合并轮返回 `pass=false` 且 `message` 非空
- **THEN** 群主这一轮作为普通成员产生一条公开回复行（与 `group_react` 的 `pass=false` 同口径），公开时间线可见；同轮的 `members` 照常生效

#### Scenario: 群主把自己写进 members 被忽略

- **WHEN** 群主返回 `members: ["甲", "丙"]`（甲是群主自己）且 `pass=true`
- **THEN** 「甲」从安排列表里被剔除并写一行核心日志；`selectedMemberIds` 记 `[丙]`；群主本轮不发言（只由 `pass=true` 决定）

#### Scenario: 群主被 @ 点名时必须发言

- **WHEN** 用户消息 `@甲` 点名身为群主的「甲」
- **THEN** 「甲」的合并轮按 mention 强制语义要求发言（`pass=false` + 非空 `message`；`pass=true` 按 `forced_pass` 记失败），同时照常给出 `members`；`members` 里的其他成员照常起跑

#### Scenario: wave 屏障——群主等代表说完再总结

- **WHEN** 群主一轮点名 `members: ["乙", "丙"]`，乙、丙各自起跑
- **THEN** 群主**自己的下一轮**等乙、丙都到达任一终态 step 状态（`kReactionStepStatuses` 封闭词表，含失败 / 取消 / 各沉默形态）后才起跑；乙、丙之间互不等待；中途新的公开消息不打断这一波

#### Scenario: @ 其他成员不被 wave 阻塞

- **WHEN** 群主刚点名乙、丙，用户又 `@乙` 发了一条消息
- **THEN** 「乙」立即按 mention 强制轮起跑（不等待 wave）；群主下一轮仍按 wave 收尾后再起跑

#### Scenario: 群主轮计入预算并被上限截停

- **WHEN** 有群主的并行组 `maxRounds = 1`，一条触发让群主点名两名成员
- **THEN** 群主轮计 1 份预算、被点名成员各自起跑（按并行口径各计 1）；预算耗尽只停新启动，在途跑完；群主继续点名不会突破上限（`stopReason = round_cap`）

#### Scenario: 参数非法走 tool_result（无上限）；外部失败才 failed 步骤

- **WHEN** 群主合并轮连续 4 次返回非法 `group_route`，第 5 次合法；或群主实例不可用 / provider 错误
- **THEN** 每次非法调用收 `is_error` `tool_result`（一行：原因 + 名单 + 重调），无纠正提示词、无上限、不 failed；第 5 次合法正常收尾。外部失败才让群主步骤记 `failed` + 可归因 `error`，**不产生 `routingDecisions` 条目**、本轮无成员起跑、不写公开错误行；链 `completed` + `stopReason = no_members`（不 `failed`）；下一条触发再试

#### Scenario: 群主轮选空且不发言 ⇒ 自然收敛

- **WHEN** 合并轮返回 `pass=true` 且 `members=[]`，且没有在途成员
- **THEN** 无成员起跑（除 mention），链以 `stopReason = all_passed` 收尾；`routingDecisions` 记 `selectedMemberIds: []`、`fallback: false`，`reason` 说明「群主判断无人需要回应」

#### Scenario: 群主点名后自己先发言

- **WHEN** 合并轮 `pass=false`（有公开回复）且 `members: ["丙"]`
- **THEN** 群主的公开回复照常落库，但**不推进触发**；「丙」按 `members` 起跑；群主自己的下一轮仍受 wave 约束（等丙终态）

#### Scenario: mention 必应在群主点名之上（首个反应轮）

- **WHEN** 用户消息 `@乙`（本次发送用户文本点名）但群主 `members` 只给了「丙」
- **THEN** 首个反应轮「乙」无条件起跑且排最前（mention 强制），「丙」按群主点名起跑；群主无权否决点名；后续反应轮不再因该次点名强制「乙」

#### Scenario: 定向轮不经过群主轮

- **WHEN** 客户端带 `speaker` 点名「甲」发送（或安静态 `@mention` 定向）
- **THEN** 不执行群主合并轮，「甲」直接起跑；`routingDecisions` 不新增记录

#### Scenario: 移除群主级联清空

- **WHEN** 用户移除身为群主的成员「甲」
- **THEN** 链先停（既有级联），`owner_member_id` 同事务清空，界面提示「群主已被移除，编排已关闭」；后续触发回退全员反应，`group.list` 的 `ownerMemberId` 为 null

#### Scenario: 换群主模板即换编排大脑（并丢失实例上下文）

- **WHEN** 用户给群主「甲」换模板（或改覆盖层提示词）并保存
- **THEN** 该编辑按既有「链中编辑成员先停链再执行」级联处理；甲的成员实例被重建，此前积累的实例上下文（含压缩摘要）丢失；下一条链的群主轮从空实例上下文、按甲的新生效配置执行

#### Scenario: 无群主逐字现状

- **WHEN** 组 `owner_member_id` 为 NULL（含全部迁移组与默认新建组）
- **THEN** 每条触发的候选 = 既有全员规则，无群主轮、无 `routingDecisions` 记录，行为与本功能引入前逐字一致

#### Scenario: 归因形状不变

- **WHEN** 捕获任意一次群主轮的 `routingDecisions` 项
- **THEN** 键集合恰为 `{triggerSeq, ownerMemberId, selectedMemberIds, fallback, reason, model, inputTokens, outputTokens}`；`selectedMemberIds` 是过滤自点名后的有序名单；`inputTokens`/`outputTokens` 是群主合并轮增量

### Requirement: 反应轮与结构化 PASS 标记（group_react 工具）

反应轮 SHALL 是完整 Agent 轮：成员 MAY 调用工具；思考与工具过程 SHALL 落 `private-to-author` 行；最终公开行仍只存正文（`tool_calls` / `thinking_json` 为 NULL）。**沉默判定 SHALL 读结构化标记，MUST NOT 靠文本匹配**：

- 每个反应轮（开启态自愿轮、开启态 speaker 强制轮、两态 `@mention` 强制轮）的请求 SHALL 注入一个**终态控制工具** `group_react`，`input_schema` 为 `{pass: boolean, message: string}`（两者必填；`pass=true` 时 `message` 可空且被忽略）。
- 模型 MUST 在结束本轮时调用 `group_react` **恰好一次**，作为终态调用；Agent 模型循环 SHALL 拦截该调用并结束本轮，MUST NOT 把它当普通工具执行、MUST NOT 为它写 tool 行。
- `pass=true` ⇒ 本轮沉默：SHALL NOT 写公开行、SHALL NOT 发 `assistant.message`；无论 `message` 写了什么（包括「我这回合不发言，等其它模型」这类元话术）都 SHALL 被吞掉。
- `pass=false` ⇒ 本轮发言：公开行 SHALL 写 `message` 字段内容（不是模型正文里的解释），空 `message` 走空输出分支。
- 反应轮模型正文里的叙述（包括「我选择 PASS」「[PASS]」）SHALL NOT 直接进入公开时间线；只有 `message` 字段能成为公开内容。
- **错误走返回值、无上限（12 交卷普通工具化，取代旧的上限语义）**：没有调用 `group_react` 且本轮没有普通工具调用 ⇒ SHALL 追加一句话「请以 group_react 收尾。」（不落库、无次数上限）；调用参数非法 / 同一轮多次调用 ⇒ SHALL 把被拒调用按工具协议回显，并给每个 `tool_use` 紧跟同 id 的 `is_error: true` `tool_result`（极简一行：原因 + 「修正后重新调用 group_react。」），MUST NOT 另加纠正提示词文本块、MUST NOT 复述 schema、MUST NOT 计数；轮 SHALL 只在**有效交卷**或**用户取消**时结束，MUST NOT 因「超限」记 failed。旧的「超限即 failed」机制正式退休。
- 旧的 `isReactionPass` 文本全等逻辑与 `[PASS]` 哨兵主路径 SHALL 废弃（`kGroupPassSentinel` 不再参与判定）；普通轮（关闭态纯 speaker、单会话）不注入 `group_react`，`[PASS]` 按旧行为是普通正文。

**适用面**：开启态 speaker 强制轮、两态 `@mention` 强制轮、开启态自愿反应轮 SHALL 注入并解析 `group_react`；**关闭态纯 speaker（无 @）普通轮 SHALL NOT 注入、不做结构化判定**。强制轮 `pass=true` ⇒ `forced_pass`；强制轮 `pass=false` + `message` 空 ⇒ `forced_empty`；自愿轮 `pass=false` + `message` 空 ⇒ `empty`；三者都 SHALL NOT 写公开行。`forced_pass` / `forced_empty` SHALL NOT 用 `turn.failed` 表达，只在 `group.chain` 的 `steps` 里可观察。私有工具轮在沉默/空输出时 SHALL 照常落库。

#### Scenario: 非法 group_react 走 tool_result、无上限

- **WHEN** 成员反应轮连续 4 次返回非法 `group_react`，第 5 次返回合法 `pass/message`
- **THEN** 每次非法调用的回显紧跟同 id 的 `is_error` `tool_result`（一行：原因 +「修正后重新调用 group_react。」）；不追加纠正提示词、不 failed、无次数上限；第 5 次合法调用正常收尾

#### Scenario: group_react 纯文本轮收到一句话提醒

- **WHEN** 成员反应轮只回正文、没有调用任何工具
- **THEN** 请求上下文追加 user 消息「请以 group_react 收尾。」（不落库、无上限）；模型继续纯文本就继续提醒，直到它返回 `group_react`

## ADDED Requirements

### Requirement: group_route 合并轮工具与危险区守卫

`group_route` SHALL 是**合并轮的终态控制工具**（与 `group_react` 同口径的终态工具）：只在群主合并轮作为控制工具注入 `toolsJson`，MUST NOT 进入 `ToolCatalog`、MUST NOT 进入模板工具清单、MUST NOT 写 tool 行、MUST NOT 产生工具活动卡片；模型调用它即本轮终点。

**工具契约（三必填）**：名字 `group_route`；`input_schema` 为对象，必填 `pass`（boolean）/ `message`（string）/ `members`（string[]）。`pass`/`message` 是群主**自己作为普通成员**的反应（`pass=true` 忽略 `message`；`pass=false` + 非空 `message` ⇒ 公开回复；`pass=false` + 空 `message` 按既有 `empty` 口径）；`members` 是**有序**（= 起跑优先级）的显示名数组，与未移除成员显示名**空白不敏感匹配**（两侧去掉全部空白后相等即命中，按名单**规范名**收敛），重复按规范名去重，`members: []` 合法。**包含群主自己的规范名 ⇒ MUST 剔除并写一行核心日志**（群主说不说只由 `pass` 决定）。结论 MUST 只来自该工具的参数，MUST NOT 解析正文。

**群主轮工具面**：群主合并轮的 `toolsJson` SHALL 含该成员**生效工具** + `group_route`，且 MUST NOT 注入 `group_react`（本轮的终态控制工具是 `group_route`）。普通成员轮的 `group_react` 工具面与提示词逐字不变。`group_route` 调用**恰好一次**：多次 / 形状非法 / 未知名字 ⇒ 该次调用收 `is_error` `tool_result`（极简一行，含原因 + 名单 + 重调），**无纠正提示词、无重试上限**；纯文本轮追加「请以 group_route 收尾。」；轮只在有效交卷或取消时结束。工具轮（调用普通工具）先执行并回投 `tool_result`。

**危险区守卫 v2（思考模式）**：当本次请求的思考模式开启时，请求中「**最后一条 user 消息之后的整段 assistant 连续段**」里的**每一条** assistant 消息都 SHALL 带 thinking 块（实证：P1 `[纯文本, THINK]`⇒400 / P2 `[THINK, THINK]`⇒200 / P3 `[THINK, 纯文本]`⇒400 / P4 `[纯文本]`⇒400；用户真实库 270 条视图原样 POST=400）。守卫 SHALL 对该段内**每一条**无 thinking 的 assistant 改写为 **user 角色注记**：`{'role':'user','content':'（系统注：这是你刚才的公开发言，原样保留）\n<原文>'}`；MUST NOT 丢弃该行内容；MUST NOT 修改数据库；每条改写的行 SHALL 写一行核心日志（点名 seq 与原因）。带 thinking 的 assistant 与尾段之外的历史 MUST NOT 被改写。思考模式关闭时 MUST NOT 改写。守卫作用于**所有**模型请求（普通成员轮 / 群主合并轮 / 工具轮循环里的每一次请求），因为普通成员的并行时序同样会产出危险区形状。

#### Scenario: 三必填 schema

- **WHEN** 读取 `kGroupRouteToolDefinition` 的 `input_schema`
- **THEN** `required` 恰为 `['pass', 'message', 'members']`；`pass` 是 boolean、`message` 是 string、`members` 是 array（items: string）

#### Scenario: pass/message 就是群主自己的反应

- **WHEN** 群主轮返回 `{pass: false, message: "我来总结", members: ["丙"]}`
- **THEN** 群主产生一条公开回复「我来总结」；「丙」按点名起跑；`pass=true` 时 `message` 被忽略、不产生公开行

#### Scenario: 自点名被过滤且留日志

- **WHEN** 名单是「甲、乙、丙」、群主是「甲」，返回 `members: ["甲", "丙"]`
- **THEN** 校验通过，安排列表为 `["丙"]`；`routingDecisions.selectedMemberIds` 为 `[丙]`；核心日志写明「群主把自己写进 members，已忽略」

#### Scenario: 非法调用走 tool_result，无上限直到交卷

- **WHEN** 群主轮连续 4 次返回未知名字 `["小D"]`，第 5 次返回合法 `members: ["丙"]`
- **THEN** 每次非法调用的回显 `group_route` 紧跟同 id 的 `is_error` `tool_result`（一行：原因 + 名单 + 重调）；不追加纠正提示词、不 failed、无次数上限；第 5 次合法调用正常收尾，`fallback: false`

#### Scenario: 纯文本轮得到一句话提醒

- **WHEN** 群主合并轮返回纯文本、没有调用任何工具
- **THEN** 请求上下文追加 user 消息「请以 group_route 收尾。」（不落库、无上限）；模型之后的纯文本轮继续收到同一句提醒，直到它返回 `group_route`

#### Scenario: 危险区 P1 形状被改写

- **WHEN** 请求危险区为 `[纯文本 assistant, 带 thinking 的 assistant]`，思考模式开启
- **THEN** 纯文本那条被改写为 user 注记（内容原样保留、带固定前缀），带 thinking 的那条保持 assistant 原样；请求不再含无 thinking 的 assistant

#### Scenario: 危险区 P3 形状被改写

- **WHEN** 请求危险区为 `[带 thinking 的 assistant, 纯文本 assistant]`
- **THEN** 纯文本那条被改写为 user 注记；带 thinking 的那条保持原样

#### Scenario: 危险区 P4 形状被改写

- **WHEN** 请求危险区只有一条纯文本 assistant
- **THEN** 它被改写为 user 注记（不丢弃、不改库）

#### Scenario: 尾段之外与带 thinking 的历史不动

- **WHEN** 无 thinking 的纯文本 assistant 出现在最后一条 user **之前**，或该 assistant 带 thinking
- **THEN** 它保持原样；守卫只处理最后一条 user 之后的 assistant 连续段

#### Scenario: 思考模式关闭时不改写

- **WHEN** 本请求思考模式为 disabled，危险区里有无 thinking 的 assistant
- **THEN** 请求原样发送（该模式下 API 不要求回传 thinking）

#### Scenario: 群主轮工具面不注入 group_react

- **WHEN** 捕获任一次群主合并轮的模型请求
- **THEN** `toolsJson` 含该成员生效工具与 `group_route`，**不含** `group_react`；普通成员轮的 `toolsJson` 含 `group_react`、不含 `group_route`
