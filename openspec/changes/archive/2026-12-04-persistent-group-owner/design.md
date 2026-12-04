## Context

群主编排经历了三次形态（本 change 内合并）：

1. 现状基线（change `group-smart-routing`，已归档）：无状态裸调用 —— 借群主模板的 provider/model/人格发一次性 HTTP 请求，输入手工拼「成员名单 + 最近 5 条公开行 + 触发消息」，无实例、无记忆、无工具；独立 `<groupId>::_router` handle。
2. 本 change 第一版（2026-12-02，已实现）：**独立路由轮**跑在群主成员实例上、结论落一条 `private-to-author` 私有决策行当记忆、路由轮不占 `maxRounds`、`routingAgent` 双轮单飞登记；两次线上事故后补了「决策行写 thinking」「路由失败不写公开错误行」「纠正回显补 `tool_result`」「显示名空白不敏感」与守卫 v1（只看最后一条、丢弃）。
3. **本设计（2026-12-03 用户重新拍板，推翻第 2 版的「路由轮与发言轮分离」）**：**合并轮 + wave 屏障**。群主不需要一个「只判断、不发言」的独立脑：它每轮既决定自己说不说（`pass` / `message`），又安排谁接话（`members`）；安排完，等被点名的人说完，它再在下一轮总结——一个**主持人循环**。

事故事实（主循环 2026-12-03 用四个网关探针 + 两次真实事故核对，全部吻合）：

- 思考模式下，**最后一条 user 消息之后的整段 assistant 连续段**里，**每一条** assistant 都必须带 thinking 块；任一条不带 ⇒ 400 `The content[].thinking in the thinking mode must be passed back to the API`。
- P1 尾段 `[纯文本, THINK]` ⇒ 400；P2 `[THINK, THINK]` ⇒ 200；P3 `[THINK, 纯文本]` ⇒ 400；P4 `[纯文本]` ⇒ 400。
- 用户真实事故形状（群 `fddfb996`，seq 952/954/955）：触发 user → 小C 公开行（user）→ 小A 公开行（user）→ **小B 自己的公开回复（纯文本 assistant）** → **新决策行（THINK assistant）** ⇒ 纯文本回复夹在危险区里，守卫 v1 只查最后一条 ⇒ 放行 ⇒ 400（错误行 956）。
- 同一事故链里另一次 400：纠正重试回显被拒的 `group_route` 却**不给 `tool_result`** ⇒ `tool_use ids were found without tool_result blocks immediately after`（错误行 935）。

既有可复用事实（已核代码）：

- `Agent` 的轮型标志 `send(text, {reaction, mustRespond})`：`reaction` 决定 ① `effectiveToolDefinitions`（追加 `kGroupReactToolDefinition`）与 ② 系统提示词追加反应段；`group_react` 在 `onToolCall` 处被拦截，不进工具执行器、不写 tool 行。
- 纠正重试先例：`kMaxGroupReactRetries = 2`（既有产品常量；**12 交卷普通工具化后已退休**，见 D14）。纠正只改 `apiMessages`、不写库。
- `Agent.send` 对同一实例是**单飞**（`_streaming` 时返回 busy）；`waitForRounds()` 可等在途轮收尾。
- 成员视图唯一出口 `GroupViewProjection.project` / `mapParsedRow` + `attributionPrefix(displayName)`。
- 执行器：串行 `_executorLoop` 与并行 `_executorLoopParallel` **共用** `_planRoutedRound` 这一个规划入口；`routingDecisions` 是 `group.chain` 的 additive 字段（8 键）。
- 组主生命周期：`ensureMemberAgent` 复用实例；`updateMember` 先 `_stopChain` 再 `disposeAndRemove` 再重建；`softRemove` 同事务清空 `owner_member_id`。

## Goals / Non-Goals

**Goals:**

- 群主每触发只跑**一轮**，同时产出「自己说不说」与「谁接话」——判断与发言同体，永远可以说话。
- 点名后的因果顺序由 **wave 屏障**保证：主持人等这一波代表说完，再在下一轮总结；成员之间不互相等（并行原则不破）。
- 预算回归常识：群主轮就是一次成员启动，占 `maxRounds`；无限点名被轮数上限截停。
- 删除独立路由轮 / `routingAgent` 双轮登记 / 私有决策行；`routingDecisions` 形状不变（web 不动）。
- 思考模式危险区按**完整规则**治理：尾段每条 assistant 都要 thinking，否则改写为 user 注记（不丢内容、DB 不动、逐行日志）。
- 任何失败都不写公开错误行、不让链 `failed`；降级可见、可归因。
- 测试矩阵覆盖两次真实事故形状与主持人循环的时序（自点名、wave、预算、收敛）。

**Non-Goals:**

- 不改候选收窄的既有规则、mention 强制语义、定向轮豁免、`steps` 封闭枚举、串行/并行执行器结构。
- 不做 DB 迁移、不加 `config.json` 键、不改 `group.update` / `softRemove` / `updateMember` 的既有生命周期语义。
- 不改 web 代码与 `web/src/protocol.ts`（`routingDecisions` 8 键形状不变）。
- 不改 `add-external-harness-agent` 的任何工件；只记录排队关系。
- 不为合并轮新造超时 / 重试 / 窗口数字（12 后连纠正重试上限也退休，见 D14）。
- 本任务只改工件（proposal / design / specs / tasks），**一行产品代码都不动**；实现落到 tasks.md 的新任务里。

## Decisions

### D1 — 合并轮：群主判断与发言是同一轮

每条公开消息触发时，群主在**自己的成员实例**上跑**一轮**（与普通成员同一套装配、投影、压缩、单飞）。这一轮：

- 调用**一个**结构化工具 `group_route`（三必填：`pass` / `message` / `members`）；
- `pass` / `message` 就是群主**自己**作为普通成员的反应（与 `group_react` 语义逐字一致）；
- `members` 是它安排的**下一波**接话成员（有序；可以空）；
- 结论 = 「我这一轮说不说 + 说这个」+「谁接话」。

**理由**：用户原话——「群主不需要决定自己是否需要发言，它作为反应者每一轮都能发言」。两套轮型（路由脑 + 成员脑）会让群主永远只能在幕后判断，且要额外维护「这一轮不许说话」的约束；合并后它就是主持人：既能说，也能点名。

**被否决的备选**：保留独立路由轮再把它的结论喂给发言轮（两轮、双份上下文、双份延迟）；把 `pass/message` 塞进路由轮的正文（回到「解析正文」，台账 #29 禁止）。

### D2 — `group_route` 三字段契约与校验

- `kGroupRouteToolDefinition` 的 `input_schema`：`{pass: boolean, message: string, members: string[]}`，**三必填**。
- 校验（`parseGroupRouteCalls(calls, rosterNames)`，纯函数）：
  - 恰好一次调用；缺少 ⇒ `missing_group_route`；多次 / 形状非法 / 未知名字 ⇒ `invalid_group_route`（原因点名具体问题）；
  - `pass` 必须是布尔；`pass=false` 时 `message` 必须是字符串（可为空串 ⇒ 该轮「发言但空」按既有 `empty` 口径）；`pass=true` 时 `message` 忽略（但必须存在，schema 三必填）；
  - `members` 是有序显示名数组：与未移除成员显示名**空白不敏感匹配**、按名单**规范名**收敛、去重、`[]` 合法；
  - **自点名过滤**：若 `members` 含群主自己的规范名 ⇒ 从安排列表里剔除并写一行核心日志（群主说不说只由 `pass` 决定）；`routingDecisions.selectedMemberIds` 记**过滤后**的名单；
  - 结论只来自工具参数，**绝不解析正文**（台账 #29）。
- **先干活再交卷**（11.7 实测补钉）：合并轮允许先调用普通工具；只有「本轮没有任何普通工具调用」或「已经调用了 `group_route`」时才进入终态校验。工具轮必须先执行并把 `tool_result` 回投，下一轮再要求 `group_route` 收尾——MUST NOT 把工具轮误判成 missing。
- 失败语义（12 后被 D14 取代）：参数非法不再 failed；只有 provider / 实例不可用仍记 failed 步骤（零接话、不记决策，见 D6）。
- **被 @ 的群主**：该轮沿用 mention 强制语义（`mustRespond`）。`pass=true` 视为强制轮沉默（按既有 `forced_pass` 记失败）；`pass=false` + 非空 `message` ⇒ 公开回复。

### D3 — 轮型与工具面

- **群主合并轮**：工具面 = 该成员**生效工具** + `group_route`（**不注入** `group_react`）；系统提示词追加「主持人/合并轮」说明段（本轮必须调用一次 `group_route`，`pass`/`message` 是它自己的反应，`members` 是安排谁接话）。
- **普通成员轮**（含无群主组）：维持既有 `group_react` 口径，工具面与提示词逐字不变。
- 两种轮型的**唯一**区别是终态控制工具与提示词段；`group_route` 不进 `ToolCatalog`、不写 tool 行、不产生工具活动卡片。
- 群主被 `@` 时仍走合并轮（它必须发言 + 照常点名），不是 `group_react` 轮。

### D4 — Wave 屏障（定向屏障，不是轮末屏障）

- 群主一轮点名 `members = [X, Y]` 后，**只有群主自己的下一轮**被屏障挡住：等 X、Y 都到达**任一终态 step 状态**（封闭词表 `kReactionStepStatuses` 全部 7 个：`replied` / `passed` / `forced_pass` / `forced_empty` / `empty` / `failed` / `cancelled`）才起跑。
- 成员之间**不等待**：X 说完，Y 照常并行/串行推进；新公开消息不打断 wave（群主下一轮装配时自然看到最新视图）。
- `@` 其他成员（用户 mention / `speaker` 定向）**不经过 wave**，立即起跑。
- 屏障状态挂在链状态上：`waveMemberIds`（本轮点名）+ 每个成员的终态登记；`_stopChain` / 取消清空屏障（不让链挂死）。
- 屏障只约束「群主下一轮」，不引入被否决的「轮末屏障」（成员之间仍互不等待）。
- **实现取舍（2026-12-03）**：群主自己的公开回复**不推进触发**——它属于本波；触发只由被点名成员的公开回复推进，否则串行会在同一轮里先跑群主回复再跑本波成员，破坏 wave。

**理由**：主持人要「等代表发言完再总结」，但并行原则不能被破坏；用户明确定义这是**定向屏障**。

**被否决的备选**：轮末屏障（所有成员每轮互等）——已在本项目被否（并行反应 change）；群主轮不等待直接再点名——会在成员还没说话时重复点名、浪费预算。

### D5 — 预算：群主轮就是一次成员启动

- 群主合并轮**计入** `maxRounds`：并行模式每次启动计 1；串行模式每反应轮计 1（与既有口径一致）。
- 废除「路由调用不占 `maxRounds`」的豁免（第一版遗留）。
- 闸新不闸旧：预算耗尽只停新启动，在途成员（含群主在途轮）跑完；群主无限点名会被轮数上限截停。

### D6 — 失败静默：群主轮失败 ⇒ failed 步骤 + 零接话（无降级）

- 触发条件（12 后收窄）：群主轮 API / provider 错误 / 群主实例不可用（悬空 / `createMember` 失败）/ 轮前装配失败。参数非法与缺调用不再进入失败路径（错误走 tool_result、无上限，见 D14）。
- 行为（2026-12-03 用户裁定，11.5/11.6）：该触发**本轮零接话**——不跑任何成员、**不再降级全员**、不产生 `routingDecisions`（没有决定可记，头部指示条保持上一个状态、不撒谎）；steps 里群主步骤记 `failed` + 可归因 `error`，核心日志留响应形态（正文前 200 / 工具名单 / 收尾类型）。
- **用户不需要看到群主失败**：不写公开错误行、不加告警条、web 一行不改；失败只落在 steps 与核心日志里供排查。
- 链以 `completed` + `stopReason = no_members` 收尾，MUST NOT 进入 `failed` 或阻塞；下一条触发群主照常再试。
- **取消不是失败**：被取消的群主轮不记决策，链按 `cancelled` 收尾。

### D14 — 交卷普通工具化（2026-12-03 用户裁定，取代 11.5/11.6 的考试制）

- **错误走返回值**：`group_route` / `group_react` 参数非法（未知名 / 形状错 / 多次调用）⇒ 该次调用收 `is_error: true` 的 `tool_result`，内容**极简一行**（原因 + 名单 + 「修正后重新调用 group_route。」式），不复述 schema、不解释规则；**删除**单独的纠正提示词文本块（`kGroupRouteCorrectionPrompt` / `groupReactCorrectionPrompt` 的追加逻辑）。
- **无上限**：删除「超限记 failed / 本轮无人接话」整套路径；`kMaxGroupReactRetries` 不再被这两个工具引用（无其它引用则删除）。轮只有两种结束：**有效交卷**、**用户取消**。
- **纯文本轮**：追加固定一句话「请以 group_route 收尾。」（`group_react` 版「请以 group_react 收尾。」），不落库，**不断提示直到交卷**。
- 两种工具一套纪律，成员与群主同型；**先干活再交卷**（工具轮先执行/回投）保持不变。
- 11.5/11.6 的「超限 failed + 零接话」只保留给 **provider / 实例不可用**（外部失败，重试无意义）；参数类错误不再进入该路径。

### D7 — 删除：独立路由轮、双轮单飞登记、私有决策行

- 删除 `Agent.send(..., routing: true)` 的独立轮型语义（并入合并轮：群主轮走 `reaction` 通道 + 终态工具换成 `group_route`）。
- 删除 `routingAgent` 专用取消登记：同一实例只剩一种轮，`currentAgent` / `runningAgents` 的既有单飞口径即可。
- 删除**私有决策行**：群主的记忆 = 它下一轮在视图里看到「我点名后谁说了什么」——结果即记忆（用户已认可）。
- **保留**：`GroupRoutingDecision` 与 `routingDecisions` 8 键形状不变；`selectedMemberIds` = 过滤后的名单；`model` = 群主实例生效 model；`inputTokens` / `outputTokens` = 群主合并轮的**增量**（前后 `Agent.metering` 差）。
- `steps` 封闭枚举不动；群主轮是成员起跑 ⇒ 它**进** `steps`（与普通成员轮同口径），不再有「不进 steps 的路由轮」。

### D8 — 危险区守卫 v2（完整规则；替换 v1 的丢弃判定）

- **规则**：思考模式开启时，请求中「最后一条 user 消息之后的整段 assistant 连续段」里的**每一条** assistant 都必须带 thinking 块；任何一条不带 ⇒ 400（P1–P4 实证、真实库 270 条 POST 实证）。
- **处理**：对这些无 thinking 的 assistant 行，逐条**改写为 user 角色注记**：
  `{'role':'user','content':'（系统注：这是你刚才的公开发言，原样保留）\n<原文>'}`（与投影把他人公开行渲染成「X 说：…」user 行同一习惯用法）。
  - **DB 不动**；只改本次请求；每条改写的行写一行核心日志（seq + 原因）。
  - 带 thinking 的行原样保留；尾段之外的历史不动（规则只管尾段）。
  - **不再丢弃**（v1 的丢弃会让模型看不到自己刚说的话、下一轮容易复读）；v1 的「只剩一条不丢」边角随之消失（改写后仍合法）。
  - 极端：守卫后整个请求仍没有任何 user 消息（只可能是空请求）⇒ 保留现状并打日志（发空 / 全 assistant 更非法）。
- **保留理由**：合并轮之后，普通成员的并行时序仍会产出危险区形状（回复触发 X 时触发 Y 已排队）——与本设计无关，必须保留。
- 守卫作用于**所有**模型请求（普通成员轮、群主合并轮、工具轮循环里的每一次请求）。

### D9 — 保留的既有修复（不得回退）

- 纠正重试回显补同 id `tool_result(is_error)`（反应轮 / 群主轮同口径）。
- 显示名**空白不敏感匹配**、按名单规范名收敛（2026-12-02 事故）。
- 失败**不写公开错误行**（缺陷 B）。
- mention 强制语义：被 `@` 的成员（含群主）无条件并入、排最前、只作用首个反应轮；**群主无权否决点名**；`speaker` 定向轮与安静态 `@mention` 定向轮不经过群主轮。
- 移除群主级联清空、换模板重建实例（路由记忆随实例上下文丢失）、身份锚（`agentTypeName` 不进请求）。

### D10 — 规划与执行器结构

- 串行 `_executorLoop` 与并行 `_executorLoopParallel` 继续**共用** `_planRoutedRound` 规划入口；群主合并轮在规划阶段先跑，产出 `pass/message/members` 后：
  - `members`（过滤后）作为本轮候选集合的收窄（∩ 既有规则）；
  - 群主自己的公开回复（`pass=false` + 非空 `message`）按普通公开行落库、推进触发；
  - mention 强制成员仍绕过收窄、排最前；
  - `routingDecisions` 记一条（该触发，过滤后名单）。
- 每个触发只跑一次群主轮（`routedTriggerSeq` 语义保留为「本触发的群主轮已跑」）。
- **wave 状态**：`waveMemberIds`（本轮点名）+ 在途/终态登记；群主下一轮起跑前检查「上一 wave 的成员是否全部终态」，未完成就 hold（只挡群主，不挡其他成员）。
- 群主通过 `@` 或 `speaker` 被点名时：走合并轮且 `mustRespond`（见 D2），仍产出 `members`。
- `pendingForcedIds` 消费一次即清空的语义不变。

### D11 — 归因（形状不变）

- `group.chain.routingDecisions` 仍是数组，项仍为 8 键：`{triggerSeq, ownerMemberId, selectedMemberIds, fallback, reason, model, inputTokens, outputTokens}`；`reason` 键恒在（可 null）。
- 语义：`selectedMemberIds` = 群主 `members` 过滤自点名后的**有序**名单（降级 = 全员）；`model` = 群主实例生效 model；`inputTokens` / `outputTokens` = 群主合并轮的前后差分。
- web `routingNotice` 三态文案（「群主路由：乙、丙」/「群主路由：全员（降级）」/「群主路由：无人需要回应」）不变；无群主不显示。
- 私有决策行删除后，`routingDecisions` 仍是**唯一**的结构化归因载体；群主的记忆由公开时间线（谁在它点名后说了什么）承载。

### D12 — 生命周期与排队关系

- **移除群主**：既有级联（停链 + 销毁实例 + `softRemove` 同事务清空 `owner_member_id`）不变；悬空群主兜底（降级全员 + reason）保留。
- **群主未被指定**：`_planRoutedRound` 的无群主分支逐字不动（不建群主轮、不记 decision）。
- **换模板 / 改覆盖层**：重建实例 ⇒ 上下文与压缩摘要丢失；历史公开行仍在，下一轮从空实例上下文按新生效配置跑合并轮。
- **排队关系**：`add-external-harness-agent` 在本 change 之后；合并轮让「外部成员不能当群主」的原始前提（需要一次内置模型调用）继续不成立，`group_route` 可由 MCP 桥暴露。本 change 不改其工件。

### D13 — 迁移 / 回退 / 验证分层

- **无 DB 迁移**：`sessions.owner_member_id`（v14）已在位。
- **代码落点顺序（后续实现）**：`group_router` 三字段 schema/校验 → `agent.dart` 合并轮（工具面/终态/删除私有行/守卫 v2）→ `group_service` 接线（两个执行器、wave、预算、失败静默、删除 `routingAgent`）→ 删除旧 `routing` 轮型 → 测试改造 → 文档。
- **回退**：取消群主即回全员反应现状（无群主路径逐字未动）；整体回退代码时 `routingDecisions` 形状未变，web 无需跟着回退。
- **验证分层**：`test/unit`（三字段契约/自点名过滤/守卫 v2 四种尾段/纠正协议/先干活再交卷）、`test/integration`（wave 时序、自点名忽略、每轮可发言、收敛、预算截停、失败静默、两次事故形状复刻）、`integration_test --tags live`（主持人循环 + 负载遵循率 + 事故群回放 + 多波 + 截图）、web（不改代码，跑 `npm test` 回归三态）。
- **分辨力（2026-12-03 主循环变异测试补钉）**：wave 与自点名的集成判据靠**门控时序**（per-handle gate 吊住本波成员，断言群主下一条 `group_route` 请求在 gate 释放前不出现）与**决策断言**（`selectedMemberIds` 不含群主），不靠假 sidecar 瞬时顺序巧合；M2（屏障短路）/ M3（过滤短路）变异会分别把这些用例打红。
- **负载遵循率（2026-12-03 用户群 fddfb996 两次 missing_group_route 事故）**：根因不在措辞，而是**终态校验发生在工具执行之前**——模型先调 `read_file` 就被当成 missing 纠正，工具永远不执行。修复 = 工具轮先执行/回投，只有「无普通工具」或「已调 group_route」才校验；纪律写进工具描述与纠正提示（不加每轮尾部指令）。同场景 N=10 独立链实测：**修复前 9/10 成功、1 次 missing、最大纠正 2 次/轮**（`load_baseline.log`）；只改工具描述/纠正提示后反而 **2/10**（`load_after.log`，证明措辞不是根因）；把终态校验挪到工具执行之后 **10/10 成功、missing 0、纠正 0 次/轮**（`load_after3.log`）。N=10 的 0 失败只把失败率上界压到约 26%（不是统计保证）。真实事故群回放：436 行 / 9 条历史公开错误行 / 群主 133,906 input tokens，链 `completed/all_passed`、错误行 9→9、被点名成员起跑（`replay_117a2.log`）；多波段两轮群主决策、乙丙各用 `read_file` 干活、链 `completed`（`multiwave_117b2.log`）。

## Risks / Trade-offs

- **[群主成为主持人 ⇒ 每触发多一轮自述]**：群主轮计入预算后，有群主的组每触发至少消耗 1 份预算用于主持人轮；无限点名会被轮数上限截停（在途跑完）。文档如实写。
- **[wave 会推迟群主的总结]**：群主的下一轮必须等本轮点名成员全部终态；成员多/慢时总结被推迟，但**不打断在途**、不阻塞其他成员。取消/失败也算终态，不会挂死（`_stopChain` 清空屏障）。
- **[群主永远可以发言 ⇒ 可能话多]**：`pass` 由群主自己决定；文档写明「说与不说只由它这一轮的 `pass` 决定，`members` 里写自己会被忽略」。
- **[删除私有决策行 ⇒ 显式记忆消失]**：记忆改为「谁在我点名后说了什么」的公开事实；换模板仍丢实例上下文；不假装持久。
- **[守卫 v2 改写而非丢弃]**：改写后的 user 注记会占用少量上下文并可能影响模型对自身历史的解读；换来的是不丢信息、DB 干净、逐行可归因。
- **[危险区仍可能出现于普通成员并行时序]**：合并轮不消除该规则的必要性；守卫对所有请求生效。
- **[自点名过滤可能让用户困惑]**：群主把「自己」写进 `members` 不生效（它说不说只看 `pass`）；日志留痕、文档写明。
- **[降级仍可能被当成常态]**：三类降级都进 `fallback: true` + `reason` + 核心日志，界面「群主路由：全员（降级）」；链永不 `failed`。
- **[归因口径变化]**：`inputTokens/outputTokens` 从「独立路由轮」改为「群主合并轮」，历史决策与新版不可直接比；`selectedMemberIds` 为过滤后名单。

## Migration Plan

- **无 DB 迁移**；无 `config.json` 新键。
- **工件先行（本任务）**：proposal / design / 两份 spec delta / tasks 全部改成合并轮 + wave + 守卫 v2；旧任务保留为历史，新改造任务按执行顺序插入并标注红先。
- **实现顺序（见 tasks 第 10 节）**：拆独立路由轮与私有决策行 → `group_route` 三字段扩展 → 群主合并轮接线（两个执行器）→ wave 屏障 → 预算口径 → 降级路径 → 守卫 v2 → 测试改造（单测/集成/live，含两次事故形状）→ 文档 → 全层回归。
- **回退**：取消群主；或整体回退本 change（`routingDecisions` 形状未变，web 不动）。

## Open Questions

- ① **`pass`/`message` 的必填性**（**已定：三必填**，2026-12-03 用户拍板）——`pass=true` 时 `message` 也必须在（schema 三必填），内容忽略。
- ② **自点名**（**已定：过滤 + 日志**，用户原话「群主不需要决定自己是否需要发言」）——群主说不说只看 `pass`。
- ③ **wave 的范围**（**已定：只挡群主下一轮**，成员互不等待；新消息不打断；@ 别人立即起跑）。
- ④ **预算**（**已定：群主轮计 1，废除豁免**）。
- ⑤ **私有决策行**（**已定：删除**；记忆 = 公开时间线的结果）。
- ⑥ **守卫实现方式**（**已定：改写为 user 注记，不丢弃**；P1–P4 + 真实库 270 条实证）。
