## MODIFIED Requirements

### Requirement: 群主与发言路由

每个组会话 SHALL 有一个可空的群主字段 `owner_member_id`（`sessions` 表列，JSON `ownerMemberId`；NULL = 无群主）。**群主是该组的一名普通未移除成员**，额外承担发言编排职责；**指定群主即开启发言路由**，无群主（含全部迁移组与默认新建组）= 无编排 = 既有「全员可反应」行为逐字不变。群主身份 SHALL 可指定给任意未移除成员；`group.update {ownerMemberId}`：值必须是该组未移除成员 id（否则 `-32602` 点名原因）；显式 `null` = 取消群主；字段缺席 = 不改；链运行中改 SHALL 返回可归因 busy。它是组设置（DB 列），MUST NOT 是 `config.json` 键；一个组 MUST NOT 有多个群主。

**发言路由（群主职责 v1，持久实例）**：自发反应开启且组有群主时，每条公开消息触发反应前的**候选规划** SHALL 先由群主的**成员实例**跑一个**路由轮**（change `persistent-group-owner`）。该实例 SHALL 是群主**发言所用的同一个实例**（`ensureMemberAgent` 的既有实例、句柄 `<groupId>::<memberId>`）；MUST NOT 另起第二个实例、MUST NOT 使用无状态裸调用（原 `GroupRouter` 的独立 `::_router` 句柄与自拼输入已退役）。路由轮的模型请求 = 该实例的**逐成员视图投影**（既有装配与压缩机制；含群主自己的私有行，**不含他人私有行**）+ 一条**不落库**的请求尾轮（路由指令 + 本次触发行的呈现，含触发 `seq`）；工具清单与输出规约见「group_route 工具与路由轮」。路由轮 MUST NOT 写公开行、MUST NOT 触发下一轮；成功时 SHALL 写一条 `private-to-author` 决策行（author = 群主）作为群主的记忆，该行 MUST NOT 进公开时间线、MUST NOT 进 `group.chain.steps`。路由轮是一轮真实请求，因此**占用群主实例自己的上下文窗口**（这是「有记忆」的代价），压缩按既有逐成员作用域兜底；其 token 与 model 计量可观察（见「可归因」）。

**群主是普通成员**：群主 SHALL 照常出现在成员名单、照常参与反应（它自己也是被路由对象，可被选中、可 PASS）、其成员起跑照常计预算；**只有路由轮本身不耗 `maxRounds`**。选中 ≠ 必说：被选中成员仍按结构化 `group_react` 自决。**两种轮型 MUST NOT 混**：群主被 `@` 点名、或被 `speaker` 定向点名时 SHALL 走既有反应轮 / 定向轮（全工具面 + `group_react`），该轮 MUST NOT 注入 `group_route`；路由轮 MUST NOT 注入 `group_react`。

**候选收窄与优先级**：有群主时，「公开消息触发反应轮」的成员选择规则收窄为 **路由轮选中子集 ∩ 既有规则**（在组、非作者、`lastReactedSeq` < 触发 seq）；「群聊并行反应模式」（`group-parallel-reactions` ADDED）① 规划的选人规则同样收窄——并行规划从本条已收窄的候选集取子集，MUST NOT 绕过路由直接按「在组、非作者、lastReactedSeq、当前空闲」全员起跑。本条显式限定上述两条要求的适用范围（前者正被 `group-parallel-reactions` 修改，归档顺序 parallel → 本 change，不做第二重 MODIFIED）。**首个反应轮的 `@mention` 点名成员**（本次发送用户文本里被 `@显示名` 点名，与主 spec 的作用域一致：mention 强制只作用首个反应轮、消费一次即清空）SHALL 无条件并入候选且排最前——必应是硬语义，群主无权否决；后续反应轮不再因该次点名强制。`speaker` 定向轮与安静态 `@mention` 定向轮 MUST NOT 经过路由。串行与并行模式都适用。每条触发只跑一次路由轮（同一触发的后续规划复用同一选中集合）。**路由轮返回空成员列表且无 mention ⇒ 群主判断「无人需要回应」**：无候选、链以 `all_passed` 收尾，记 `selectedMemberIds: []` + `fallback: false` + 说明选空的 `reason`（MUST NOT 当成降级）。

**纠正重试与可见降级**：路由轮缺少 `group_route` 调用、调用多次、参数形状非法、或含不存在 / 已移除成员的显示名 ⇒ SHALL 按既有结构化调用先例回投纠正并重试（上限 `kMaxGroupReactRetries`，既有产品常量，不新造数字）；超限 ⇒ SHALL **可见降级为全员可反应**并记 `fallback: true` + `reason`（点名可归因原因）；**群主实例不可用**（成员行缺失的悬空群主 / `createMember` 失败 / 模型调用硬失败）⇒ 同样可见降级并点名原因。降级 SHALL 在 `routingDecisions.reason` 与核心日志可见，MUST NOT 静默；链 MUST NOT 因路由失败阻塞或进入 `failed`。**取消不是降级**：链被取消时在途路由轮一并取消，该触发 MUST NOT 记 `routingDecisions`、MUST NOT 写 `fallback`，链按 `cancelled` 收尾。

**群主生命周期**：移除群主成员时 SHALL 清空 `owner_member_id`——清空 SHALL 下沉到成员软删（`softRemove`）的同一事务内，覆盖全部软删路径（含加成员失败回滚），不留悬空引用；界面 SHALL 可见提示「群主已被移除，编排已关闭」，后续触发回退全员反应。指定/取消群主 SHALL 用**原子条件写入**（写时复核目标仍是未移除成员，如 `UPDATE ... WHERE EXISTS(...)`），防止与并发移除交错产生悬空。群主换模板/覆盖层 = 链中**编辑成员**，走既有「先停链再执行」级联（不是组设置的 busy 口径）；该编辑会**重建成员实例**，因此群主此前积累的路由记忆（实例上下文）随之丢失，下一次链的路由 SHALL 从空记忆开始、按新生效配置执行。

**预算口径**：路由轮本身 MUST NOT 消耗 `maxRounds`（它不是成员起跑）；它消耗的是群主实例自己的上下文与 token（计量进 `routingDecisions`）。被选中成员的起跑按既有模式口径计数：**并行模式**每起跑一名自愿成员计 1 份；**串行模式**按既有「每反应轮计 1」口径（一轮跑完该批全部选中成员只计 1 轮）——本 change 不改变任何一种既有计数方式。选中 ≠ 必说：被选中成员仍按结构化 `group_react` 自决。

**可归因**：`group.chain` SHALL 保留 additive 字段 `routingDecisions`（数组；每项 `{triggerSeq, ownerMemberId, selectedMemberIds, fallback, reason, model, inputTokens, outputTokens}`，`reason` 为可空字符串——降级原因 / 选空说明等）；`group.chain` 既有字段与 `steps` 封闭枚举不变（路由记录 MUST NOT 进 steps）。其中 `model` SHALL 是**群主实例的生效 model**；`inputTokens` / `outputTokens` SHALL 是**该路由轮的增量计量**（路由轮前后实例累计计量的差，MUST NOT 直接取实例累计值）。web 链活动指示 SHALL 显示最近一次群主路由选择（「群主路由：乙、丙」/「群主路由：全员（降级）」/ 「群主路由：无人需要回应」/ 无群主不显示），断线重连经 `group.chain` 恢复；成员卡 SHALL 给群主显示「群主」徽标（可读文本，非仅颜色）。

#### Scenario: 指定群主即开启路由

- **WHEN** 用户把成员「甲」设为群主（`group.update {ownerMemberId: 甲}`），随后一条只与经济相关的消息触发反应
- **THEN** 先由甲的**成员实例**（与它发言同一个实例）跑一次路由轮；若选中「丙」，只有「丙」起跑，「乙」零调用零预算；`routingDecisions` 记 `{ownerMemberId: 甲, selectedMemberIds: [丙], fallback: false, model: 甲的生效模型}`

#### Scenario: 群主是普通成员

- **WHEN** 群主「甲」被自己的路由选中，且本轮无 `@甲` 点名
- **THEN** 「甲」照常起跑反应（走反应轮：全工具面 + `group_react`）、照常计预算、可照常 `group_react {pass: true}`（选中 ≠ 必说）；它不因是群主而必读每条消息

#### Scenario: 群主被 @ 点名时按 mention 强制口径

- **WHEN** 用户消息 `@甲` 点名身为群主的「甲」
- **THEN** 「甲」按既有 mention 强制语义起跑且排最前（首个反应轮必应；`forced_pass` / `forced_empty` 按既有口径记为失败、不是「已回应」）——mention 支不适用「可照常 PASS」；该轮是反应轮，工具清单里没有 `group_route`

#### Scenario: mention 必应在群主路由之上（首个反应轮）

- **WHEN** 用户消息 `@乙`（本次发送用户文本点名）但路由轮只选了「丙」
- **THEN** 首个反应轮「乙」无条件起跑且排最前（mention 强制），「丙」按路由起跑；群主无权否决点名；后续反应轮不再因该次点名强制「乙」

#### Scenario: 定向轮不经过路由

- **WHEN** 客户端带 `speaker` 点名「甲」发送（或安静态 `@mention` 定向）
- **THEN** 不执行路由轮，「甲」直接起跑；`routingDecisions` 不新增记录

#### Scenario: 路由选空即自然收敛

- **WHEN** 路由轮返回空成员列表（`group_route {members: []}`）且文本无 mention
- **THEN** 无成员起跑，链以 `stopReason = all_passed` 收尾；`routingDecisions` 记 `selectedMemberIds: []`、`fallback: false`，`reason` 说明「群主判断无人需要回应」

#### Scenario: 非法输出重试后降级全员

- **WHEN** 路由轮连续缺少 `group_route` 调用或输出含未知成员名（按 `kMaxGroupReactRetries` 纠正重试后仍非法）
- **THEN** 本触发降级为全员可反应，`routingDecisions` 记 `fallback: true` 与点名原因，核心日志写一行；链正常继续、不进入 `failed`

#### Scenario: 群主实例不可用同样可见降级

- **WHEN** 群主模板/provider 失效导致成员实例创建失败（或群主成员行已不在未移除成员里）
- **THEN** 本触发降级为全员可反应，`routingDecisions` 记 `fallback: true` 与点名原因；链不进入 `failed`、不阻塞

#### Scenario: 路由轮跑在群主自己的实例上（有记忆）

- **WHEN** 同一组连续两条公开消息触发反应，群主「甲」
- **THEN** 两次路由轮都发在甲的成员句柄上（同一实例），第二轮的请求上下文里能看到甲自己第一条路由决策的私有决策行；全程没有独立的路由句柄、没有第二个实例

#### Scenario: 路由轮不写公开行、只写一条私有决策行

- **WHEN** 一次路由轮成功选中「丙」
- **THEN** 公开时间线没有新增任何行；甲的私有行里新增一条 `private-to-author` 的路由结论行（author = 甲，无 tool_calls）；「乙」的成员视图里看不到这条行

#### Scenario: 路由轮与群主的发言轮不并发

- **WHEN** 并行组里群主「甲」正在跑它自己的一条反应轮，此时一条新触发需要路由
- **THEN** 路由轮等甲的在途轮收尾后才起飞（不并发、不因实例正忙而降级）；在途的其他成员照常跑完

#### Scenario: 取消在途路由轮不算降级

- **WHEN** 路由轮在途时用户取消整条链
- **THEN** 路由轮随实例被取消；该触发不新增 `routingDecisions` 记录、不写 `fallback`，链以 `cancelled` 收尾

#### Scenario: 路由失败不影响群主照常发言

- **WHEN** 路由轮因输出非法降级为全员可反应，而群主「甲」在候选里
- **THEN** 甲照常跑反应轮（全工具面 + `group_react`）；它的发言不因路由轮失败而被跳过或改走别的轮型

#### Scenario: 路由不耗预算、成员起跑按模式口径计（并行模式）

- **WHEN** 有群主的**并行**组 `maxRounds = 2`，一次触发经路由选中 2 名成员起跑
- **THEN** 预算消耗 = 2（每次成员起跑计 1），路由轮本身不计；`group.chain.rounds = 2`

#### Scenario: 串行组按既有每轮计 1 口径

- **WHEN** 有群主的**串行**组 `maxRounds = 2`，一次触发经路由选中 2 名成员
- **THEN** 这 2 名成员在同一反应轮内跑完，预算消耗 = 1 轮（`group.chain.rounds = 1`，与并行化前串行口径逐字一致）；路由轮本身不计

#### Scenario: 移除群主级联清空

- **WHEN** 用户移除身为群主的成员「甲」
- **THEN** 链先停（既有级联），`owner_member_id` 同事务清空，界面提示「群主已被移除，编排已关闭」；后续触发回退全员反应，`group.list` 的 `ownerMemberId` 为 null

#### Scenario: 换群主模板即换编排大脑（并丢失路由记忆）

- **WHEN** 用户给群主「甲」换模板（或改覆盖层提示词）并保存
- **THEN** 该编辑按既有「链中编辑成员先停链再执行」级联处理（不是组设置的 busy 口径）；甲的成员实例被重建，此前积累的路由记忆随实例上下文丢失；下一条链的路由从空记忆开始、按甲的新生效配置（新模型/新提示词）执行

#### Scenario: 无群主逐字现状

- **WHEN** 组 `owner_member_id` 为 NULL（含全部迁移组与默认新建组）
- **THEN** 每条触发的候选 = 既有全员规则，无路由轮、无 `routingDecisions` 记录，行为与本功能引入前逐字一致

## ADDED Requirements

### Requirement: group_route 工具与路由轮

路由轮是群主成员实例上的**私有轮**：每个触发消息的候选规划前由该实例执行一次，MUST NOT 另起实例、MUST NOT 使用无状态裸调用。`group_route` SHALL 是**终态控制工具**（与 `group_react` 同口径）：只在该轮作为控制工具注入 `toolsJson`，MUST NOT 进入 `ToolCatalog`、MUST NOT 进入模板工具清单、MUST NOT 写 tool 行、MUST NOT 产生工具活动卡片；模型调用它即本轮终点。

**工具契约**：名字 `group_route`；`input_schema` 为对象，唯一必填参数 `members`（字符串数组，**有序** = 起跑优先级）。每个元素先 `trim`、再 MUST 逐字命中一个**未移除成员**的显示名（模板名 / 角色名 / 成员 id / 已移除成员的名字都不算命中）；重复名字去重（保持首次出现顺序）；`members: []` 合法，语义 = 群主判断**无人需要回应**（见「群主与发言路由」的空数组条款）。路由结论 MUST 只来自该工具的参数，MUST NOT 解析正文（不把正文里的任何文本当结论）。

**每轮恰好一次**：缺少 `group_route` 调用、调用多次、`members` 不是字符串数组、元素为空名字或未知名字 ⇒ 该轮以可归因错误结束（`missing_group_route` / `invalid_group_route`，原因点名具体问题），并在结束前按 `kMaxGroupReactRetries`（既有产品常量）**回投纠正重试**；纠正消息 MUST 说明「本轮必须调用 `group_route` 恰好一次」「参数形状」「名字要与名单逐字一致」「无人需要回应就给 `[]`」，MUST NOT 用正文代替。

**工具面收窄（显式限定适用范围）**：路由轮的 `toolsJson` SHALL **只含** `group_route`——MUST NOT 含该成员生效配置里的工具、MUST NOT 含 `load_skill`、MUST NOT 含已发现的 MCP 工具、MUST NOT 含 `group_react`。本条显式限定 `agent-runtime` 的「Agent 按生效配置过滤实际工具与请求参数」中「请求的工具清单无条件追加 `load_skill` 与 MCP 工具」这一句在**路由轮**上的适用范围：路由轮是分类决策轮，工具面收窄到 1 个；该要求对反应轮 / 定向轮 / 普通轮逐字不变。同时，路由轮里出现**任何非 `group_route` 的工具调用** SHALL 视为非法输出：MUST NOT 执行（不进工具派发器）、MUST NOT 写 tool 行、MUST NOT 产生公开行、MUST NOT 产生工具活动卡片，按上一条的非法输出处理（纠正重试）。

**私有性与落库**：路由轮 MUST NOT 写公开行、MUST NOT 推进触发、MUST NOT 进 `group.chain.steps`。成功时 SHALL 写**一条** `private-to-author` 决策行：`author` = 群主成员 id、`role` = assistant、内容为本次路由结论的紧凑文本、`tool_calls` 与 `thinking` 均为 NULL。该行只对群主本人可见（他人视图整体剔除），且 SHALL 出现在群主的成员视图「私有行」里。路由轮的请求输入 MUST 来自该实例的逐成员视图投影（含群主自己的私有行，不含他人私有行）——路由轮 MUST NOT 手工拼装公开行窗口。

**单飞**：路由轮与群主自己的发言轮共用同一实例，二者 SHALL 串行。群主实例正在跑自己的轮时，路由轮 SHALL 等它收尾后再起飞（`Agent.isStreaming` / `Agent.waitForRounds`），MUST NOT 并发、MUST NOT 因实例正忙而降级。

**取消**：路由轮在途时 SHALL 可被链级取消（登记在链状态的专用字段里，由既有停链路径一起 `cancel()`），MUST NOT 冒充成员起跑出现在 `group.chain.runningMemberIds` 里。被取消的路由轮 MUST NOT 产出一笔 `routingDecisions`、MUST NOT 降级。

**与 add-external-harness-agent 的关系（排队记录，不改该 change 的工件）**：本要求用「群主自己的实例」承载路由之后，`add-external-harness-agent` 里「外部成员 v1 不能担任群主」的原始前提（路由需要一次内置模型调用 / sidecar 裸调用）不再成立——外部成员当群主时，路由轮跑在它自己的 harness thread 上，`group_route` 由其 MCP 桥暴露。本 change 不修改该 change 的任何工件，也不在此预写「外部群主可用」的结论；两者同时落地的顺序由后续 change 决定。

#### Scenario: 路由轮只暴露一个工具

- **WHEN** 捕获任一次路由轮的模型请求
- **THEN** `toolsJson` 里只有 `group_route` 一个工具（没有该成员生效工具、没有 `load_skill`、没有 `mcp__*`、没有 `group_react`）；同一成员同一触发的反应轮请求里没有 `group_route`

#### Scenario: 名字逐字匹配未移除成员

- **WHEN** 成员名单是「甲、乙、丙」（「丁」已移除），路由轮返回 `members: ["乙"]`
- **THEN** 该轮通过校验、选中乙；若返回 `["乙 "]`（渲染出的名字去掉首尾空白后仍等于「乙」）也算命中；若返回 `["丁"]` 或 `["general"]`（模板名）则判非法，纠正消息点名该名字

#### Scenario: 空数组合法且语义明确

- **WHEN** 路由轮返回 `members: []`
- **THEN** 该轮**成功**（不是失败、不是降级），选中集合为空；决策记 `selectedMemberIds: []`、`fallback: false`

#### Scenario: 缺调用先纠正重试、第三次合法即采用

- **WHEN** 路由轮第 1 次只输出正文没调用 `group_route`，第 2 次仍没调用，第 3 次正确调用 `members: ["丙"]`
- **THEN** 回合内发生 2 次纠正重试（上限 `kMaxGroupReactRetries`），第 3 次结果被采用、`routingDecisions` 记 `[丙]`、`fallback: false`；纠正内容出现在请求上下文里（不写库）

#### Scenario: 超限仍未调用 ⇒ 可归因失败

- **WHEN** 路由轮连续 3 次都没有调用 `group_route`
- **THEN** 该轮失败并返回 `missing_group_route`；调度方据此降级全员（`fallback: true` + `reason`），链不 `failed`

#### Scenario: 非 group_route 的工具调用不执行

- **WHEN** 路由轮里模型发出一个 `read_file`（或 `run_command`）的 `tool_use`
- **THEN** 该调用不被执行、不写 tool 行、不产生工具活动卡片、不产生公开行；按非法输出纠正重试

#### Scenario: 私有决策行只对群主可见

- **WHEN** 路由轮成功选中「丙」后，分别装配群主与「乙」的成员视图
- **THEN** 群主视图里有那条路由结论行（`private-to-author`，author = 群主，无 tool_calls）；乙的视图里没有它；公开时间线里也没有

#### Scenario: 路由轮输入是群主自己的投影

- **WHEN** 「乙」有一条 `private-to-author` 私有行，随后一条公开消息触发路由
- **THEN** 群主路由轮的 `messagesJson` 里没有乙的私有行内容（他人的私有行整体剔除），但包含群主自己之前的私有决策行与全部公开行
