## Context

现状（change `group-smart-routing` 已归档并同步进 `openspec/specs/agent-group-chat/spec.md` 的「群主与发言路由」）：

- 群主是组的一名普通未移除成员（`sessions.owner_member_id`，JSON `ownerMemberId`，v14 已有，本 change **不做 DB 迁移**）；指定即开启路由，`group.update {ownerMemberId}` 走原子条件写入，`softRemove` 在同一事务里清空（`lib/services/group_member_repository.dart`）。
- 路由调用**无状态**：`lib/services/group_router.dart` 的 `GroupRouter.route` 自己装配 `_buildUserBlock`（成员名单只含 `member.name` + 最近 `kGroupRouterRecentPublicLines = 5` 条公开行 + 触发消息），用 `<groupId>::_router` 这个**独立 handle** 调 `sidecar.sendMessage`（`toolsJson: '[]'`、`thinkingMode: 'summary'`），`_callOnce` 里自己解析 `{"react": [...]}`、自己回投 `kGroupRouterCorrectionPrompt`、自己写 `fallback` 降级。完全没有 Agent 实例、没有记忆、没有工具。
- 调度接线：`GroupService._planRoutedRound` 是串行 `_executorLoop` 与并行 `_executorLoopParallel` 的**唯一**规划入口（现状已共用），里面有群主时先 `_ensureRoutingForTrigger`（每条触发一次，`state.routedTriggerSeq` 防重复）→ 把 `state.routingSelection` / `routingOrder` 作为 `allowedMemberIds` / `preferredOrder` 传给纯函数 `planReactionRound`；`@mention` 的 forced 支**绕过**收窄并排最前；空集合 ⇒ 链 `all_passed`。
- 归因：`GroupChainSnapshot.routingDecisions`（`_GroupExecutorState.routingDecisions`，每次执行器运行清空）的项类型 `GroupRoutingDecision`，8 个键 `{triggerSeq, ownerMemberId, selectedMemberIds, fallback, reason, model, inputTokens, outputTokens}`；`steps` 封闭枚举 `{speaker, mention, reaction}` 不动。web 侧 `web/src/group/model.ts` 的 `routingNotice` 把最近一次决策渲染成三态文案。

用户 2026-12-02 拍板改向**持久群主**：路由跑在群主自己的成员实例上（有记忆、有它自己的上下文），并且明确指出这是「群主负责编排」的应有形态。本 change 就是把这个核心决策重做一遍，其余（候选收窄、mention 优先、降级可见、归因、生命周期、预算口径）尽量逐条保留。

既有可复用事实（已核代码）：

- `Agent` 的轮型标志 `send(text, {reaction, mustRespond})`：`reaction` 只影响 ① `_callModel` 里 `effectiveToolDefinitions`（`[...toolDefinitions, kGroupReactToolDefinition]`）与 ② 系统提示词末尾追加 `kGroupReactionPrompt` / `kGroupMustRespondPrompt`；`group_react` 在 `onToolCall` 回调里被**拦截**（`reactCalls.add`，不进工具执行器、不写 tool 行），随后按 `parseGroupReactDecision` 收尾。
- 纠正重试先例：`kMaxGroupReactRetries = 2`（`lib/services/group_reaction.dart`，产品常量，出处是用户 2026-11-23 的拍板与一次纠正覆盖两类失败的判断）；`appendGroupReactCorrection` 把模型上一轮内容与纠正要求 append 到 `apiMessages`——**只存在于本次请求上下文，不写库**。
- `Agent._sendMessageRound`：`writeUserMessage: false` 时**完全不使用 `text`**（text 只在写用户消息那条分支用到）。所以「路由指令 + 触发消息」不可能靠传 text 进请求。
- `Agent.send` 对同一实例是**单飞**：`_streaming` 为真时直接返回 `AgentRunResult.busy`；`Agent.waitForRounds()` 可等本实例在途轮收尾。
- `Agent.metering` 公开；`AgentRunResult.metering` 是 `_meteringSnapshot()` = 实例**累计**快照（不是单轮）。
- `Agent.config`（`ResolvedAgentConfig`）公开 ⇒ 群主实例的生效 model 可读。
- 成员视图唯一出口 `GroupViewProjection.project` / `mapParsedRow`（他人私有行整体剔除、自己的私有行原样保留）+ `attributionPrefix(displayName)`（`'$displayName 说：'`，唯一格式来源）。
- 群主实例的创建/重建：`GroupService.ensureMemberAgent` → `AgentFactory.createMember`（身份锚 `kGroupMemberIdentityPrompt` + `kGroupMemberRolePrompt` + `assembleMemberView`）；`updateMember` 先 `_stopChain` 再 `disposeAndRemove` 再重建。
- 链级取消 `_stopChain` 只 cancel `runningAgents` 与 `currentAgent`——路由轮如果不登记，取消就够不到它。

## Goals / Non-Goals

**Goals:**

- 群主路由跑在**群主发言用的同一个成员实例**上：同一份上下文、同一套投影与压缩、同一个人格与模型；不另起实例、不再有无状态裸调用。
- 路由结论改由**结构化工具 `group_route`** 收口（镜像 `group_react`）：缺调用/非法/未知名字先纠正重试，超限可见兜底全员，绝不解析正文。
- 路由轮的工具面显式收窄到 1 个工具（路由是分类决策，不许借路由轮干活）；两种轮型（路由轮 vs 反应/定向轮）严格不混。
- 归因形状不变（`routingDecisions` 8 键、web 三态文案），但语义按实例口径写准（model = 实例生效 model，tokens = 该轮增量）。
- 失败安全照旧：任何路由失败都不让链 `failed`、不阻塞；取消与降级是两件事，不互相冒充。

**Non-Goals:**

- 不做任务分解 / 依赖排序 / 群主公开主持（后续档，群主身份届时直接复用）。
- 不改候选收窄规则、mention 强制语义、定向轮豁免、预算计数口径、`steps` 封闭枚举、串行/并行执行器结构。
- 不做 DB 迁移、不加 `config.json` 键、不改 `group.update` / `softRemove` / `updateMember` 的既有生命周期语义。
- 不改 web 代码与 `web/src/protocol.ts`（归因形状不变即展示不变）。
- 不改 `add-external-harness-agent` 的任何工件；只在本 design 记录排队关系。
- 不为「路由轮」新造超时 / 重试 / 窗口数字（纠正重试沿用 `kMaxGroupReactRetries`；在途请求的超时由既有网关 `timeout_secs` 约束）。

## Decisions

### D1 — 路由轮 = 群主成员实例上的私有轮

`GroupService._ensureRoutingForTrigger` 不再构造无状态调用，改为：

1. `final owner = _findActiveMember(...)`（沿用现状：从 `memberRepo.listByGroup` 里找 `group.ownerMemberId`，找不到 ⇒ 悬空群主降级）；
2. `final instance = await ensureMemberAgent(owner)` —— **就是**发言用的那个实例（`agents.lookup(member.handle)` 命中即复用，`<groupId>::<memberId>` 句柄）；
3. `await _alignMemberWorkspace(group: group, member: owner, instance: instance)` + `await instance.assembleMemberView()`（与 `_runMemberRound` 同一套轮前动作）；
4. `final result = await instance.send('', writeUserMessage: false, routing: true)` —— 请求输入 = 该实例的逐成员投影 + 一条**不落库**的请求尾轮（见 D2 / D13）。

**理由**：只有共用实例才有「记忆」——群主下一次判断时看到的是它自己经历过的上下文（含它自己历次路由结论，见 D7 的私有决策行），不是每次从零拼的五条行。同时复用既有的装配、压缩、身份锚、模型与人格解析（`AgentFactory.createMember` 那条路），不引入第二套解析。

**被否决的备选**：
- 继续无状态裸调用：无记忆、无工具、复用不了压缩——这正是本 change 要改的东西（用户 2026-12-02 判定）。
- 另起一个「路由专用实例」（同模板第二实例）：与「群主负责编排」的身份绑定断裂（记忆分家、两套上下文互不同步、成本翻倍），且要再解决一套生命周期。
- 共用实例但把路由指令写进公开行：污染公共时间线，且成员视图里会出现一条谁都没说过的"公告"。

### D2 — 结构化输出 = `group_route` 终态控制工具（镜像 `group_react`）

- 工具名常量 `kGroupRouteToolName = 'group_route'`；定义 `kGroupRouteToolDefinition`：`input_schema {type: object, properties: {members: {type: array, items: {type: string}}}, required: ['members']}`；描述里写清「有序 = 回应优先级」「`[]` = 无人需要回应」「名字必须与成员名单逐字一致」。
- **不进** `ToolCatalog`、**不进**模板工具清单、**不写** tool 行、**不产生**工具活动卡片（与 `kGroupReactToolDefinition` 同口径：只在该轮作为控制工具注入 `toolsJson`）。
- 拦截点：`Agent._callModel` 的 `onToolCall`，与 `group_react` **同一处**——`if (routing && tc['name'] == kGroupRouteToolName) { routeCalls.add(tc); return; }`；本轮的 `routeCalls` 在模型请求结束后按 `parseGroupRouteCalls` 收口。
- 校验（`parseGroupRouteCalls(calls, rosterNames)`，纯函数，放 `group_router.dart`）：恰好一次调用；`input.members` 是字符串数组；每个名字 `trim` 后逐字命中**当前未移除成员显示名**（名单来自 `Agent.groupRosterProvider`，与系统提示词的名单段同源，每轮现读）；`[]` 合法；重复名字去重（保持首次出现顺序）。
- 失败语义：缺调用 ⇒ `kMissingGroupRouteError`；多次调用 / 形状非法 / 未知名字 ⇒ `kInvalidGroupRouteError`（原因点名具体问题，例如「未知成员名「丁」」）。两者都先**回投纠正**（`kGroupRouteCorrectionPrompt(error)`，append 到 `apiMessages`，不写库），重试上限 `kMaxGroupReactRetries`（既有常量，**不新造数字**）；超限 ⇒ `AgentRunResult.failed(error)`，由 `GroupService` 转成可见兜底全员。
- **空数组语义（本 change 的拍板，与简报的建议不同）**：`members: []` = 群主判断「无人需要回应」⇒ **保持现状**：无候选（除 mention）⇒ 链 `all_passed`，决策记 `selectedMemberIds: []`、`fallback: false`、`reason` 说明选空。

  **为什么不采纳简报建议的「空 = 无人适合 ⇒ 可见兜底全员」**：
  1. 现状已经"可见"：`GroupRoutingDecision` 记 `selectedMemberIds: []` + `reason: '群主判断无人需要回应（选空）'`，web `routingNotice` 显示「群主路由：无人需要回应」，主 spec 还有场景「路由选空即自然收敛」。用兜底来表达「没人需要回应」是把一条**正常结论**降级成**异常兜底**，反而丢信息。
  2. 兜底全员会把两种完全不同的事压成同一个界面文案（`群主路由：全员（降级）`）：分不清「群主说不必要」与「群主判断失败」。
  3. 与路由指令自相矛盾：`kGroupRouterInstruction`（现将被 `kGroupRouteInstruction` 取代）明确写「没有相关成员就选空数组，这比让无关成员陪聊更好」。若空 = 全员，则该指令必须改成「必须至少选一个」，而「无关成员零调用零预算」这一核心收益在最常见的闲聊场景直接消失——与本 change 的目的相反。

  **若用户坚持要兜底**：改动面已定位（`Agent._finishRouteRound` 的成功分支把 `[]` 当失败 + `GroupService` 的 `routingSelection` 空集分支走降级 + 主 spec 的场景「路由选空即自然收敛」改写成 fallback），3 处、约 3 行级；挂 Open Questions ⑤，本 change 不预写。
- **绝不解析正文**（台账 #29：曾把 `[PASS]` 文本当沉默哨兵而模型不遵守）：路由结论只来自 `group_route` 的参数，正文（`turnText`）一律不看、不写库。

**被否决的备选**：继续用严格 JSON 文本（现状）——正是本次要退役的形态；工具化后"要求模型输出格式"这件事由 schema 承担，比提示词更硬。

### D3 — 路由轮的工具面显式收窄到一个工具

- `Agent._callModel` 里 `effectiveToolDefinitions` 三态：`routing` ⇒ `[kGroupRouteToolDefinition]`（**覆盖**，不是追加）；否则 `reaction` ⇒ `[...toolDefinitions, kGroupReactToolDefinition]`；否则 `toolDefinitions`（逐字不变）。
- **强制点不只是广告**：`routing` 轮里出现任何**非** `group_route` 的 `tool_use` SHALL 视为非法输出——**不执行**（不进 `_dispatchToolCall`）、**不写 tool 行**、**不产生**公开行、**不产生**工具活动卡片，直接走 D2 的纠正重试。理由：只在 `toolsJson` 里收窄挡不住模型幻觉出一个别的工具名；不堵派发路径，「路由轮不许干活」就只是注释里的一句话。
- **两种轮型不混**：群主被 `@` 点名 / 被 `speaker` 点名时走既有反应轮 / 定向轮（全工具面 + `group_react`），那个轮里 MUST NOT 出现 `group_route`；路由轮里 MUST NOT 出现 `group_react`（`routing` 与 `reaction` 互斥，`Agent.send` 对两者同真直接拒绝）。
- **理由**：路由是分类决策，不是干活。给工具会让模型在路由轮里顺手读文件、跑命令（既慢又可能有副作用、还可能把公开行写出来），也会破坏「群主两种轮型各自可归因」的边界。
- **被否决的备选**：给「全工具面 + 最后 `group_route`」（与 `group_react` 同构）——否决：路由轮会被当成"顺手干点活"的一轮，成本与副作用不可控，而且它写出来的私有行会掺进工具细节。

### D4 — 无状态路由器退役

- **删除**：`GroupRouter`（`route` / `_callOnce` / `_buildUserBlock` / `_renderLine` / `_degraded` / `static handleFor`）、`GroupRouterOwnerConfig`、`GroupRouterConfigResolver`、`GroupRouterCallResult`、`parseGroupRouterOutput`、`_stripSingleCodeFence`、`GroupRouterException`、`kGroupRouterInstruction`、`kGroupRouterCorrectionPrompt`、`kGroupRouterRecentPublicLines`；`GroupService` 构造函数里创建 `_router` 的那段与 `late final GroupRouter _router` 字段一并删（连带不再为路由调 `factory.resolveCandidate`）。
- **保留并扩展**（同一文件 `lib/services/group_router.dart`，不改文件名——避免为改名再造一次大 diff；文件头注释改成「持久群主的路由轮契约 + 归因记录」）：`GroupRoutingDecision`（形状不变）+ 新增 `kGroupRouteToolName` / `kGroupRouteToolDefinition` / `kGroupRouteInstruction` / `kGroupRouteCorrectionPrompt` / `parseGroupRouteCalls` / `kMissingGroupRouteError` / `kInvalidGroupRouteError`。
- `kGroupRouterCorrectionPrompt` 的语义（点名错误 + 明确形状 + 明确"只输出 JSON"）**并入** `kGroupRouteCorrectionPrompt`：改为「你没有正确调用 group_route（原因）。本轮必须调用 group_route 恰好一次，参数 `{members: [显示名, ...]}`；名字必须与成员名单逐字一致；无人需要回应就给 `[]`；不要用正文代替」。
- **被否决的备选**：把 `group_route` 放进 `group_reaction.dart`——那是反应轮纯原语的地盘（`kGroupReactToolDefinition` 等），路由轮与反应轮是两种轮型，混在一处会让「工具面收窄」的边界更难读，也会让 `group_reaction.dart` 的"只碰反应"注释失真。

### D5 — 预算口径不变，但上下文成本换了个承担者

- 路由轮**不占** `maxRounds`（现状语义保留：并行 = 每名自愿成员起跑计 1；串行 = 每反应轮计 1）。`state.rounds`、`reactionStartCount`、`successCount`、`failureCount`、`budgetExhausted` 都**不因路由轮变化**；路由轮**不进** `steps`（封闭枚举不动）。
- 代价如实写：路由轮是群主实例上的**一轮真实请求** ⇒ 吃群主自己的上下文窗口与 token（`routingDecisions.inputTokens/outputTokens` 记增量），并在群主视图里留下一条私有决策行。这是"有记忆"的必然代价，进 Risks、进用户文档。
- 计量口径：路由轮前后各读一次 `Agent.metering`（`AgentMeteringSnapshot.of(instance.metering)`），`inputTokens = after.inputTokens - before.inputTokens`，`outputTokens` 同理（因为 `AgentRunResult.metering` 是**累计**快照，不是单轮——直接用会把该实例历史token算进这一轮，归因造假）。
- `model` = `instance.config.model`（群主实例的生效 model，与它发言用的是同一个）。

### D6 — 两种执行器都接（结构上已共用入口）

- `_planRoutedRound` 是串行 `_executorLoop` 与并行 `_executorLoopParallel` 的**唯一**规划入口（现状已如此），所以"两种模式都改走 D1"只需改 `_ensureRoutingForTrigger` 内部；本 change 不在两个循环里各写一遍路由。
- 每条触发只路由一次：`state.routedTriggerSeq` 判重保留（同一触发的后续规划复用同一个选中集合，不重复烧路由轮）。
- `pendingForcedIds` 的消费语义原样保留：串行在 `_planRoutedRound` 返回后立即清空；并行用局部 `forcedIds` + 同步清空 `state.pendingForcedIds`。
- **真实先后（按代码核过，与简报措辞对齐）**：路由**先跑**（`_ensureRoutingForTrigger` 在 `_planRoutedRound` 里先执行，位置在 `planReactionRound` 之前），mention 是在**同一规划**里由 `planReactionRound` 的 forced 支**绕过收窄并排最前**。所以"mention 优先于路由"准确说是「mention 不被路由否决」，而不是「mention 短路路由」——有 mention 时路由轮仍然会跑（它的选中集合仍用于非点名成员）。

### D7 — 隐私与可见性

- 路由轮的请求输入来自 `GroupViewProjection`（唯一出口）：他人私有行**整体剔除**、群主自己的私有行**原样保留**、他人公开行带 `attributionPrefix(name)`、用户消息原样。不手工拼行 ⇒ 不会新开一条"路由输入漏过滤"的面。
- **私有决策行**：路由轮成功时写一条 `role: 'assistant'`、`author = 群主成员 id`、`visibility = private-to-author` 的行，`content` = 本次结论的紧凑文本（如 `路由：丙、丁` / `路由：无人需要回应`），`tool_calls` 与 `thinking` 都为 NULL（不把工具细节塞进记忆；也避免下一次投影把它当可回放的工具轮）。这条行：① 是"记忆"的物理载体（群主下一轮的投影里会出现它）；② 在成员视图「私有行」里可查（现有私有行渲染按 role/content/tool_calls 渲染，无 tool_calls 的 assistant 行是普通私有文本）；③ 他人视图整体剔除（`mapParsedRow` 的 `row.author == memberId ? row : null`）；④ 不触发下一轮（触发只认公开行）。
- **归因不变**：`routingDecisions` 的 8 个键、`steps` 封闭枚举、web `routingNotice` 三态文案都不变。`fallback: true` 现在覆盖三类（D8），`reason` 必须点名是哪一类。

### D8 — 生命周期

- **群主换模板/改覆盖层** = 链中编辑成员（`updateMember`：`_stopChain` → `disposeAndRemove` → `ensureMemberAgent` 重建）⇒ 实例上下文重建 ⇒ **此前积累的路由记忆丢失**；`owner_member_id` 不动（换脑不换人）。下一次链的路由从空记忆开始、按新生效配置（新模型/新提示词）执行。
- **移除群主**：`removeMember`（停链 + 销毁实例 + `softRemove` 同事务清空 `owner_member_id`）——既有，不动；悬空群主的兜底分支保留（`owner` 不在未移除成员里 ⇒ 降级全员 + reason，不静默）。
- **群主未被指定**（`ownerMemberId == null`）：`_planRoutedRound` 的现状分支逐字不动，不建路由、不记 decision。
- **群主实例不可用**（模板/ provider / 工作区问题导致 `createMember` 抛错）：路由轮拿不到实例 ⇒ **可见降级全员 + 点名原因**，不让触发变成链失败。这是群主实例化失败与"路由输出非法"之外的第三条降级源，spec 显式写出。

### D9 — 与 `add-external-harness-agent` 的排队关系（不改它的工件）

- 它的 `agent-group-chat` delta 写「v1 外部成员 MUST NOT 担任群主」，`design.md` 给的理由原文是「路由需要一次内置模型调用（外部路由是另一条能力）」。本 change 落地后该前提**消失**：外部成员当群主时，路由轮跑在它自己的 harness thread 上，`group_route` 由 external change 的 MCP 桥暴露，不需要 sidecar 裸调用。
- 本 change **只**在 design 写这条排队关系，不改 external 的 proposal / design / specs / tasks；执行顺序：本 change 先，external 排队。
- 给后续 change 的提示（不预写结论）：external 的「外部成员不能当群主」是**它自己的 v1 限制**，与本 change 的「路由轮 = 群主实例上的轮」并不冲突；两者同时存在时要不要解锁，由 external 落地时重新决定。

### D10 — 单飞：路由轮与群主自己的发言轮串行

- **事实**：`Agent.send` 对同一实例是单飞——`_streaming` 为真时返回 `AgentRunResult.busy`（"本次调用没有开始，也没有产生任何消息"）。并行组里群主可能正在跑自己的一条反应轮，此时新触发的路由轮会**撞 busy**。
- **决策**：路由轮起飞前 SHALL 等群主实例的在途轮收尾：`while (instance.isStreaming) await instance.waitForRounds();`（`waitForRounds` 会等 `_rounds` 清空）。**不把 busy 当降级**。等待期间链被取消（`state.cancelled` / 实例被 `cancel()`）⇒ 该次路由直接放弃：不记 `routingDecisions`、不写 fallback，链按 `cancelled` 收尾。
- **理由**：busy 不是路由错误，用降级表达会把"群主正忙"变成"群主不靠谱"，而并行组里的群主恰恰可能是最活跃的那个。等待的代价是并行组里群主慢会推迟**下一次规划**（只推迟新起跑，不打断在途成员）。
- **被否决的备选**：① busy ⇒ 降级全员（并行 + 群主话多时会频繁全员起跑，"收窄"名存实亡）；② 路由轮抢占（先 `cancel()` 群主自己的轮再跑）——会打断正在产生的公开行，且丢一次成员轮。
- **不新造超时**：在途轮本身受既有网关硬超时约束（`sidecar` 的 `model_gateway.cpp` `timeout_secs`；live 夹具注释记为 120s，属产品既有常量），路由轮同理——本 change 不引入新的等待上界数字。

### D11 — 取消登记

- 路由轮在途时 SHALL 登记到链状态的一个**专用字段**（`_GroupExecutorState.routingAgent`），由 `_stopChain` 一起 `cancel()`；MUST NOT 复用 `currentAgent` 或 `runningAgents[memberId]`——`_runMemberRound` 的 `finally` 会按 memberId 删除登记，复用会与群主自己的发言轮互相覆盖（同一 key）。
- `runningMemberIds` 不变：路由轮不是成员起跑，不冒充"群主在发言"（界面不该在群主还没说话时显示它在说话）。
- 取消后的语义：路由轮被取消 ⇒ 不记 `routingDecisions`、不降级；执行器下一圈看到 `state.cancelled` 走 `_cancelChain`。

### D12 — 归因形状不新增键

- `GroupRoutingDecision` 的 8 个键保持不变，`toJson` 恒写全 8 键（`reason` 可为 null，但键在）。web `protocol.ts` 的 `GroupRoutingDecision` 类型与 `web/src/group/model.ts` 的 `routingNotice` 不用改。
- **语义补注（进 spec）**：`fallback: true` 覆盖三类——路由轮可归因失败（缺调用/非法/超限）、群主实例不可用（悬空群主 / 实例创建失败 / 模型硬失败）、以及超限后的兜底；`reason` MUST 点名具体是哪一类（现状悬空群主那条 `model: ''` 的写法保留，但属于"不被实例口径污染"的诚实值）。
- 形状守卫：新增一条单测钉住 `toJson()` 的键集合（防止后续顺手加键破坏 web 契约）。

### D13 — 不落库的请求尾轮（替代"手工拼输入"）

- **代码事实**：`Agent._sendMessageRound` 在 `writeUserMessage: false` 时完全不使用 `text`（text 只用于写用户消息那条分支）。所以「路由指令 + 触发消息」必须走**不落库的请求尾轮**：在 `_callModel` 里 append 一条 `{'role': 'user', 'content': ...}` 到 `apiMessages`——先例是 `appendGroupReactCorrection`（同样只活在本次请求上下文，不写库）。
- 尾轮内容 = `kGroupRouteInstruction` + 「本次触发（seq=N）」+ 触发行的呈现；触发行呈现复用 `GroupViewProjection.attributionPrefix`（成员作者）或原样（用户消息），**不另造第二套归属格式**。
- **为什么不在视图尾部"猜"触发**：并行模式规划时，视图里可能已经有**比触发更新**的公开行（同伴对同一触发的新回复、甚至更新的触发），靠"最后一条"推断会路由错对象；显式写 seq 才可复现、可断言（测试直接抓请求 payload 里的 `seq=N`）。

## Risks / Trade-offs

- **[群主上下文增长变快]**（每次触发多一轮 + 一条私有行）→ 压缩按既有逐成员作用域兜底；token 进 `routingDecisions` 可查；文档写明"群主是唯一一个每触发都烧一轮的成员"。
- **[并行组里群主在跑自己的轮 ⇒ 规划被推迟]** → 只推迟新起跑、不打断在途；`routingDecisions` 的时间线可观察；文档写明。
- **[路由轮把群主变成"最贵"的成员]** → 用户可取消群主（回现状）或换一个便宜模型/模板当群主；成本透明是设计选择（D5）。
- **[群主模型弱导致路由质量差]**（既有风险）→ 可换人 / 换模板；文档写明「路由质量 = 群主模型质量」。
- **[降级被当成常态]** → 三类降级都进 `fallback: true` + `reason`，界面「群主路由：全员（降级）」，核心日志各一行；链永不 `failed`。
- **[空数组仍可能让群变安静]**（D2 的取舍）→ `routingDecisions` + 界面「群主路由：无人需要回应」可见；用户可换群主/换模板；不引入兜底（原因见 D2）。
- **[路由记忆随实例重建丢失]**（换模板/移除/重启）→ 如实写进 spec 与文档，不假装持久；记忆的持久载体只有消息行（私有决策行），实例重建后新实例仍能从投影里读到**历史决策行**（这也是为什么决策行要落库，而不是只活在一次请求里）。
- **[归因造假风险]**：`AgentRunResult.metering` 是累计快照，直接塞进 `routingDecisions` 会把该成员历史 token 记成这一轮 → D5 强制"前后差分"，单测与集成用例都断言增量。
- **[Trade-off] 无群主 = 无编排**（既有）→ 默认零成本零行为突变。

## Migration Plan

- **无 DB 迁移**：`sessions.owner_member_id`（v14）已在位；本 change 不加列、不改模型、不改 `group.update`。
- **代码落点顺序**：`group_router.dart` 契约（常量化 `group_route` + 解析/校验纯函数）→ `agent.dart` 轮型 `routing`（工具面收窄 / 拦截 / 纠正重试 / 私有决策行 / `AgentRunResult.routeNames`）→ `group_service.dart` 接线（`_ensureRoutingForTrigger` 改走实例、单飞等待、`routingAgent` 取消登记、三类降级、增量计量）→ 删无状态路由器（含 `_router` 字段与构造段）→ 归因改接（`model`/tokens 实例口径 + 形状守卫单测）→ 测试（红先）→ live → 文档。
- **回退**：取消群主（`group.update {ownerMemberId: null}`）即回全员反应现状（无群主路径逐字未动）；整体回退代码时 `routingDecisions` 形状未变，web 无需跟着回退。
- **验证分层**：`test/unit`（工具定义/解析/校验/纠正重试文案/形状守卫/单轮行为）、`test/integration`（假 sidecar：收窄、mention 优先、选空、三类降级、单飞、取消、串并行、记忆证据、`toolsJson` 只含一个工具）、`integration_test`（`--tags live` 真模型：选人正确性 + 可归因 + `read_image` 视觉验收）、web（不改代码，跑 `npm test` 回归三态文案）。

## Open Questions（①②④⑤ 已于 2026-12-02 由用户拍板确认，按推荐定案）

- ① **群主自己也被触发发言时的先后**（**已定：先路由后发言**，用户 2026-12-02 确认）——由结构决定：候选规划必须先于起跑，所以路由轮一定在群主自己的发言轮之前；群主被选中时它按 `preferredOrder` 排在本轮里跑，两者不会并发（D10 的单飞保证）。`test/integration` 用一条用例钉住"群主被选中且是群主时，路由轮先、发言轮后，两者不重叠"。
- ② **路由轮失败时群主实例是否仍可正常发言**（**已定：不影响**，用户 2026-12-02 确认）——路由轮失败只影响 `state.routingSelection`（降级全员），不碰实例状态；群主作为普通成员照常进候选、照常跑反应轮。用例钉住"降级后群主照常发言（全工具面 + `group_react`）"。
- ③ **`group_route` 指令段的最终措辞**（唯一剩余开放项）：实现时按"逐字匹配显示名 / 宁缺毋滥 / `[]` 合法"写；live 校准后回填（不再有"最近 N 条"窗口需要校准——那个数字已随 `kGroupRouterRecentPublicLines` 删除）。
- ④ **路由决策行在成员视图里的呈现**（**已定：不加专用样式**，用户 2026-12-02 确认）——按既有私有行渲染（普通 assistant 私有文本）；若将来要给"路由结论"专用标识，另开 change。
- ⑤ **空数组语义**（**已定：保持 `all_passed`**，用户 2026-12-02 确认，即采纳 D2 的取舍而非初版简报的建议）——`members: []` = 群主判断「无人需要回应」⇒ 链 `all_passed`、决策记 `selectedMemberIds: []`、`fallback: false`；不改兜底全员。D2 里"若用户坚持要兜底"的改动面清单保留作历史记录，不再生效。
