## 1. 工具契约层（`lib/services/group_router.dart`：group_route 常量与纯校验）

- [x] 1.1 红先：把 `test/unit/group_router_test.dart` 整体改写为新契约用例（旧的 `parseGroupRouterOutput` / `GroupRouter` 用例一并替换），先看红。断言：`kGroupRouteToolName == 'group_route'`；`kGroupRouteToolDefinition` 的 `input_schema`（`members` 是 `array`/`items.string`、`required: ['members']`、描述逐字含「有序」「空数组」「逐字」）；`parseGroupRouteCalls(calls, rosterNames)` 的成功（名字→有序显示名）、`[]` 合法、重复去重、缺调用（`kMissingGroupRouteError`）、多次调用 / 非数组 / 非字符串项 / 空名字 / 未知名字 / 已移除成员名（`kInvalidGroupRouteError` 且原因点名该名字）；`kGroupRouteInstruction` 逐字含「逐字一致」「无人需要回应」「[]」；`kGroupRouteCorrectionPrompt(error)` 含「恰好一次」「members」「逐字」「[]」与传入的错误原因；`ToolCatalog.instance.nameSet` **不含** `group_route`（它不进工具目录）。【test/unit】
- [x] 1.2 实现 1.1：`lib/services/group_router.dart` 增加 `kGroupRouteToolName` / `kGroupRouteToolDefinition` / `kGroupRouteInstruction` / `kGroupRouteCorrectionPrompt` / `parseGroupRouteCalls` / `kMissingGroupRouteError` / `kInvalidGroupRouteError`（纯函数，显示名→memberId 的映射留给调度方）；文件头注释改为「持久群主的路由轮契约 + 归因记录」。跑 1.1 转绿。【test/unit】

## 2. Agent 路由轮（`lib/services/agent.dart`）

- [x] 2.1 红先：新增 `test/unit/agent_route_round_test.dart`（假 sidecar：`test/integration/helpers/fake_sidecar.dart` 的 `queueChunkFor` / `queueDoneFor` + 本轮新增的 `queueGroupRouteFor` 可先在本任务内加最小版本），先看红。断言：`send('', writeUserMessage: false, routing: true)` 的请求 `toolsJson` **只含** `group_route`（不含该成员生效工具、`load_skill`、`mcp__*`、`group_react`）；系统提示词不追加 `kGroupReactionPrompt` / `kGroupMustRespondPrompt`；请求 `messagesJson` **最后一条是 user**、内容含 `kGroupRouteInstruction` 与「本次触发（seq=N）」与触发正文，且**没有新增用户消息行**（用户行数不变）；成功 ⇒ `AgentRunResult.routeNames == ['丙']`、写一条 `private-to-author` 决策行（role assistant、author = 群主、无 tool_calls）、**没有公开行**；`members: []` ⇒ 成功且 `routeNames` 为空表；缺调用 ⇒ 请求里出现 `kGroupRouteCorrectionPrompt` 文本且第 2 次合法即采用；连续 3 次缺调用 ⇒ failed + `kMissingGroupRouteError`；未知名字 ⇒ 纠正文本点名该名字、超限 ⇒ failed + `kInvalidGroupRouteError`；非 `group_route` 的 `tool_use`（如 `read_file`）⇒ 不执行、不写 tool 行、无公开行、按非法处理；`routing: true` 与 `reaction: true` 同真 ⇒ 显式拒绝（不静默挑一个）。【test/unit】
- [x] 2.2 实现 2.1：`Agent.send` / `_sendMessageRound` / `_callModel` 增加 `routing` 标志——`effectiveToolDefinitions` 三态（`routing` ⇒ 只 `[kGroupRouteToolDefinition]`；否则 `reaction` ⇒ 追加 `kGroupReactToolDefinition`；否则逐字不变）、系统提示词不追加反应段、`onToolCall` 拦截 `group_route`（与 `group_react` 同一处）、非 `group_route` 的 `tool_use` 不进派发器、按 `kMaxGroupReactRetries` 回投纠正（append 到 `apiMessages`，不写库）、`_finishRouteRound` 写私有决策行且不写公开行、`AgentRunResult` 新增 `routeNames`。跑 2.1 转绿。【test/unit】
- [x] 2.3 返工（用户实测缺陷：决策行无 thinking，群主选中自己后下一轮 400）：红先，在 `test/unit/agent_route_round_test.dart` 追加两条用例——①路由轮成功且模型响应带 thinking ⇒ 落库决策行 `thinkingJson` 非空，且 `buildApiMessages` 回放该行时 thinking 块在 content **首位**、结论文本在后；②路由轮无 thinking ⇒ 决策行照写、`thinkingJson` 为 null、回放为纯文本（钉住现状语义）。夹具：`test/integration/helpers/fake_sidecar.dart` 增加 `queueThinkingFor(String handle, String json)`（按句柄排 thinking，与 `queueChunkFor` 同形态）。先看红。【test/unit】
- [x] 2.4 实现 2.3：`_finishRouteRound` 接收本轮 `thinkingJsonStr`（与反应轮最终行同一套 `turnThinkingBlocks` / `thinkingBlockWithoutIndex` 收集口径）并写入决策行 `thinkingJson`；同时在本 change `design.md` 的 Risks / Trade-offs 补一句残余风险（路由轮无 thinking 的边角：行照写、`thinkingJson` 为空；thinking 关闭的模型不触发该 API 规则，adaptive 下偶发无思考的轮次理论可复发，实测未见）。跑 2.3 转绿。【test/unit】
- [x] 2.5 二轮返工红先（缺陷 D / T5：显示名逐字匹配被空格击败）：`test/unit/group_router_test.dart` 增空白不敏感匹配用例——`{"members":["小C"]}` 命中名单里的「小 C」并按**规范名**「小 C」返回；多空格 / 前后空白变体同样命中；规范化后仍不在名单的名字照旧报 `kInvalidGroupRouteError` 且**带原输入名**；`[]` / 去重 / 已移除成员规则不变。先看红。【test/unit】
- [x] 2.6 实现 2.5（缺陷 D）：`parseGroupRouteCalls` 匹配前对两侧做空白归一（去掉全部空白后相等即命中），命中按名单里的**规范名**返回；同步修订 `specs/agent-group-chat/spec.md`「group_route 工具与路由轮」与 `design.md` D2 的措辞（「逐字一致」→「空白不敏感匹配、按名单规范名收敛」，理由 = 2026-12-02 实测事故：显示名是标签不是标识符，模型无法可靠复现空格）。跑 2.5 转绿。【test/unit】
- [x] 2.7 二轮返工红先（缺陷 B / 公开错误行）：`test/unit/agent_route_round_test.dart` 增用例——路由轮 sidecar 返回错误事件（`code != 0`）⇒ 本轮 failed，但**仓储里零新增公开行**（尤其不得写 `Error: …` 行）；先看红。【test/unit】
- [x] 2.8 实现 2.7（缺陷 B）：`_callModel` 的 `doneCode != 0` 分支对 **routing 轮**跳过 `_storeError`（通用「Error: …」公开行只属于非路由轮）；路由失败只体现为调度方的 fallback 决策 + 核心日志。跑 2.7 转绿。【test/unit】
- [x] 2.9 二轮返工红先（缺陷 A / 请求形状）：`test/unit/agent_route_round_test.dart` 的纠正重试用例增断言——第二次请求 `messagesJson` 里**每个 `tool_use` 之后紧跟同 id 的 `tool_result`**（`is_error: true`），不得出现 dangling `tool_use`；先看红。（读 `appendGroupReactCorrection` 确认反应轮同样缺 tool_result —— 两处按同一协议口径修正。）【test/unit】
- [x] 2.10 实现 2.9（缺陷 A）：纠正回显按工具协议补 `tool_result`（error 结果，与回显的 tool_use 同 id），反应轮 `appendGroupReactCorrection` 与路由轮 `appendGroupRouteCorrection` 共用同一口径；不写库、不产生公开行。跑 2.9 转绿。【test/unit】

## 3. 集成夹具与红先集成用例（假 sidecar）

- [x] 3.1 `test/integration/helpers/fake_sidecar.dart` 增加 `queueGroupRouteFor(String handle, {required List<String> members})`（排一个 `group_route` 的 `tool_use` 事件，与 `queueGroupReactFor` 同形态；不改既有 helper 语义）。
- [x] 3.2 红先：把 `test/integration/group_routing_test.dart` 的排队口径从独立 handle `<groupId>::_router` 改成**群主成员的 handle**（新增 `_queueRoute(harness, owner, members)`；`_requestCountOf` 用来数成员请求），并把 3.5①–⑪ 逐条对齐新形态：①指定群主后收窄（其余零调用零预算）、②mention 优先与作用域（首轮必应排最前、后续轮不再强制、路由轮仍会跑）、③定向轮零路由轮、④`members: []` ⇒ `all_passed` 且 `fallback: false`、⑤缺调用/非法 ⇒ 纠正重试失败后降级全员（`reason` 有值）、⑥预算分模式（并行 2 人 rounds=2；串行同批 2 人 rounds=1，路由轮不计）、⑦群主自己被选中照常反应、被 @ 时按 mention 强制口径（反应轮工具面）、⑧移除群主级联清空（含 addMember 回滚不误清）、⑨换群主模板走「先停链」级联且实例重建、⑩无群主走现状（无 `routingDecisions`、无路由轮）、⑪身份锚守卫（路由轮请求里无模板名字符串，名单只含显示名）。先看红。【test/integration】
- [x] 3.3 红先：在 `test/integration/group_routing_test.dart` 追加四条新形态用例，先看红：①**记忆**——连续两条触发，第二次路由轮请求的 `messagesJson` 里含群主第一次的私有决策行内容，且两次请求都发在群主成员 handle 上、`group_chain` 里没有独立路由句柄；②**私有性**——「乙」的 `private-to-author` 行内容不出现在群主路由轮请求里，群主自己的私有决策行出现，公开行全部出现；③**单飞**——并行组里群主正在跑自己的反应轮时新触发到达：路由轮等它收尾（`routingDecisions` 仍只有 2 条、没有 fallback，且该触发没有被跳过）；④**取消**——路由轮在途时 `group.cancel` ⇒ 链 `cancelled`、该触发**不新增** `routingDecisions`、不写 `fallback`。【test/integration】
- [x] 3.4 二轮返工红先集成（缺陷 C / T2 / T6 尾行守卫）：在 `test/integration/group_routing_test.dart` 用「思考开启的模板 + 路由失败降级」造出毒尾行——路由轮被 gate 住时直接写库插入一条**纯文本 assistant**（① 公开错误行 `Error: …`（author = 群主）；② `private-to-author` 旧决策行（author = 群主）），再让路由失败 ⇒ 降级全员；断言群主反应轮请求的 `messagesJson` **最后一条不是无 thinking 的 assistant**、轮次成功、核心日志出现尾行守卫行（点名 seq 与原因）。先看红。【test/integration】
- [x] 3.5 二轮返工红先集成（缺陷 A / T3 + 缺陷 B / T4）：① T3——第一次 `group_route` 带未知名，纠正后第二次请求里每个 `tool_use` 都紧跟同 id 的 `tool_result`，第 2 次合法即成功；② T4——路由轮排错误事件（`code != 0`）⇒ 群里**零新增公开行**（无 `Error:` 行）、`routingDecisions` 记 `fallback: true` + reason，链不 failed。先看红。【test/integration】

## 4. 调度接线（`lib/services/group_service.dart`，串行 + 并行）

- [x] 4.1 `_ensureRoutingForTrigger` 改走群主实例路由轮：`ensureMemberAgent(owner)`（与发言同一实例）→ `_alignMemberWorkspace` → `assembleMemberView` → `send('', writeUserMessage: false, routing: true)`；显示名→memberId 映射用 `allMembers`（只映射未移除成员）；`state.routingSelection` / `routingOrder` / `routedTriggerSeq` 语义不变（串行与并行共用 `_planRoutedRound` 这一个入口，不在两个循环里各写一遍）。跑 3.2 转绿。【test/integration】
- [x] 4.2 三类降级 + 增量归因：路由轮 failed ⇒ `fallback: true` + `reason` 点名原因；群主实例不可用（悬空群主 / `createMember` 抛错 / 模型硬失败）⇒ 同样降级并点名原因；`model` 取 `instance.config.model`；`inputTokens`/`outputTokens` 取路由轮前后 `Agent.metering` 的**差**（MUST NOT 直接取累计值）；降级各写一行核心日志；链 MUST NOT `failed`。跑 3.2⑤ 与 3.3② 转绿。【test/integration】
- [x] 4.3 单飞与取消登记：路由轮起飞前 `while (instance.isStreaming) await instance.waitForRounds();`（`busy` 不当降级；等待期间 `state.cancelled` ⇒ 放弃该次路由、不记 decision）；`_GroupExecutorState` 加专用字段 `routingAgent` 并在 `_stopChain` 里一起 `cancel()`（MUST NOT 复用 `currentAgent` / `runningAgents[memberId]`，也不进 `runningMemberIds`）。跑 3.3③④ 转绿。【test/integration】
- [x] 4.4 不变式回归：路由轮不改变 `rounds` / `reactionStartCount` / `successCount` / `failureCount` / `budgetExhausted`，不进 `steps`（`group.chain.steps` 里没有路由轮）；`pendingForcedIds` 消费一次即清空的语义不变。用 3.2⑥⑩ 与既有 `test/integration/group_reaction_scheduling_test.dart` 全绿作判据。【test/integration】
- [x] 4.5 `web/e2e/group_owner.mjs` 换轨（对抗验证 C4 补漏：该文件的假服务器现靠 `system.includes('你是本群的群主')` 识别路由请求并注入 `routerFail`，4.1 换轨后此识别失效）：路由请求识别改为**请求的 `tools` 含 `group_route`**（D3 工具面收窄保证该判据充分必要，且比文本匹配抗措辞漂移）；`routerFail` 模式的 500 注入点同步改挂到该判据；路由请求的 `handle` 断言从 `<groupId>::_router` 改为群主成员 handle；页面断言（「群主」徽标 /「群主路由：乙、丙」/「全员（降级）」/「无人需要回应」）语义不变应照旧通过。判据：`node web/e2e/group_owner.mjs` 全绿，且把 `kGroupRouteInstruction` 文案任意改动后 e2e 仍绿（证明不再依赖指令文本）。【web e2e】
- [x] 4.6 实现 3.4（缺陷 C / 纯文本 assistant 尾行 → 400 的一般形态）：在 `_callModel` 每次请求发送前加**尾行守卫**——若请求最后一条是 assistant 且 content 无 thinking 块，且本请求思考模式开启（`roundThinking.mode != 'disabled'`），则从**本次请求**丢弃该尾行（DB 不动）并打一行核心日志（点名 seq 与原因）；请求只剩一条时不丢（避免发空 messages，日志说明）。跑 3.4 转绿。【test/integration】

## 5. 无状态路由器删除（含全部引用）

- [x] 5.1 删除 `lib/services/group_router.dart` 的无状态调用整段：`GroupRouter`（`route` / `_callOnce` / `_buildUserBlock` / `_renderLine` / `_degraded` / `static handleFor`）、`GroupRouterOwnerConfig`、`GroupRouterConfigResolver`、`GroupRouterCallResult`、`GroupRouterParse`、`parseGroupRouterOutput`、`_stripSingleCodeFence`、`GroupRouterException`、`kGroupRouterInstruction`、`kGroupRouterCorrectionPrompt`、`kGroupRouterRecentPublicLines`；删 `GroupService` 的 `late final GroupRouter _router` 字段与构造函数里创建它的那段（连带不再为路由调 `factory.resolveCandidate`）；同步修 `integration_test/group_owner_live_support.dart` 的 `GroupRouter.handleFor` / `routerRequestsOf` 引用（改成按群主成员 handle 数请求，断言改写留 8.1）。判据：`flutter analyze` 无新增问题；`grep` 全仓不再出现 `kGroupRouterRecentPublicLines` / `kGroupRouterInstruction` / `_callOnce` / `::_router`（`openspec/changes/archive/` 与 `openspec/specs/` 历史文本不算）。【test/unit】

## 6. 归因字段改接（`routingDecisions` 形状不变）

- [x] 6.1 红先 + 实现：在 `test/unit/group_router_test.dart` 加 `GroupRoutingDecision.toJson()` 形状守卫——键集合恰为 `{triggerSeq, ownerMemberId, selectedMemberIds, fallback, reason, model, inputTokens, outputTokens}`（`reason` 键恒在、可为 null；`selectedMemberIds` 保持顺序）；并断言 `group.chain` 的输出里 `routingDecisions` 是数组且 `steps` 里不出现路由记录。先看红（若形状被动过，这条会红）。【test/unit】
- [x] 6.2 `group_service.dart` 的归因产出改接新路径（4.2 已做计量与 model 口径），本任务只核对 `GroupChainSnapshot.toJson()` 的 `routingDecisions` 输出与 web 契约一致：跑 `web/src/group/model.test.ts` 的 `routingNotice` 三态用例（「群主路由：乙、丙」/「全员（降级）」/「无人需要回应」）不改断言全绿，证明展示与契约都没变。【test/unit】

## 7. 文档同步（同 change，能失败）

- [x] 7.1 `Docs/user-guide/group-chat.md` 群主节（144–175 行那一段）重写：路由跑在群主**自己的成员实例**上、记得以前的判断、判断过程只在它的「私有行」里可见；每次触发多**一轮群主自己的**模型请求、不占反应轮数上限、**吃群主自己的上下文窗口**（成员级压缩兜底）；三类降级与「取消不算降级」；换模板重建实例 ⇒ 路由记忆丢失；已知限制（只看得到群主自己的视图、并行组里群主自己在说话时下一次路由要等它说完、`[]` = 无人需要回应 ⇒ 链自然收敛）。删掉「路由只能看到最近 5 条公开行」的旧说法。
- [x] 7.2 文档守卫（能失败）：在 `test/unit/group_docs_test.dart` 增加群主节的锚点断言——文档含「私有行」「群主自己的实例」「上下文窗口」等新说法，且**不含**「最近 5 条」「最近几条公开行」；同时在 `lib/` 里断言 `kGroupRouterRecentPublicLines` 已不存在（用 grep 式文件扫描，与既有 `界面文案（web）：` 扫描同口径）。判据：在文档里加回旧说法、或把该常量加回 `lib/`，这条守卫即红。【test/unit】

## 8. 真实模型 live（可归因 + 视觉验收）

- [x] 8.1 改写 `integration_test/group_owner_live_support.dart` 的断言：路由请求出现在**群主成员 handle** 上（`::_router` 不再有任何请求）、该请求 `toolsJson` 只含 `group_route`、`routingDecisions.model` = 群主实例的生效模型、`inputTokens/outputTokens` 是该轮增量（远小于实例累计）、第二次触发的路由请求里能看到第一次的私有决策行（记忆证据）；`@` 点名者必起跑；删掉 `routerHandleOf` / `routerRequestsOf` 的旧口径。【integration_test --tags live】
- [x] 8.2 跑 `flutter test --tags live --run-skipped integration_test/group_owner_routing_live_test.dart -d windows` 与 `flutter test --tags live --run-skipped integration_test/group_owner_lifecycle_live_test.dart -d windows`；断言前先打印实际工具调用（含 `group_route` 的完整 input 与结果）与 `routingDecisions` 全文；跑完用 `read_image` 读 `test/live_visual/` 下本轮产物做视觉验收（只看 "All tests passed" 不算过）。【integration_test --tags live】
- [x] 8.3 返工 live 补强（真实事故组合）：在 `integration_test/group_owner_live_support.dart` 的路由 suite 追加第三段——`@甲` 指名群主自己回答财务/预算类问题（真实事故组合：路由选中群主自己 ⇒ 群主紧接着跑反应轮，决策行成为其请求尾行）：断言该段第一条 `routingDecisions` 的 `selectedMemberIds` 含 ownerId、群主随后真的跑过反应轮且 status 不是 failed/cancelled、链不 failed 且错误文本不含 `400` / `thinking`；并断言群主该反应轮请求的**最后一条**若是 assistant，则 content 首块必须是 thinking。断言前打印该段 `routingDecisions` 全文、群主步骤与该反应轮 `messagesJson` 尾部。跑两条群主 live（-d windows）+ `read_image` 视觉验收。【integration_test --tags live】
- [x] 8.4 二轮返工 live 事故复刻（第四段）：在 `integration_test/group_owner_live_support.dart` 的路由 suite 追加第四段——直接写库预置**旧纯文本决策行**（`private-to-author`，无 thinking）与**公开错误行**（`Error: …`，author = 群主）造出事故形状（`core.messageRepo.insert`）→ `@甲` 触发 → 群主路由选中自己 → 群主发言成功、链不 failed、全程无 400、该段无新增 `Error:` 公开行；断言前打印该段 routingDecisions、群主步骤与请求尾行实况。跑两条群主 live（-d windows）+ `read_image` 视觉验收。【integration_test --tags live】

## 9. 全层回归与收尾

- [x] 9.1 `powershell -NoProfile -File scripts\sync_sidecar_dll.ps1` → `flutter analyze`（改动文件无新增问题）→ `flutter test` 全量绿（既有群聊用例除本 change 改写的两处文件外不改断言）。贴实际输出。【test/unit】
- [x] 9.2 `cd web && npm test`（vitest）全绿：本 change **不改 web 代码**，`routingNotice` 三态文案与 `protocol.ts` 类型不变；若该层出现失败，先判定是不是归因形状被破坏（回 6.1），不许改测试断言迁就。【web vitest】
- [x] 9.3 `openspec validate persistent-group-owner --strict` 通过，并把 `openspec status --change persistent-group-owner --json` 的输出贴进交付报告；核对本 change 未改动 `openspec/changes/add-external-harness-agent/`、`TODO.md`、`Docs/RoadMap.md`、`openspec/specs/` 与新代码/测试文件。

## 10. 2026-12-03 重新设计：合并轮 + wave 屏障（改造 / 拆除；第 1–9 节为已实现的历史）

> **保留勾选（仍成立）**：1.1 / 1.2（工具契约与纯校验，10.2 扩展成三字段）、2.5 / 2.6（显示名空白不敏感）、2.7 / 2.8（失败不写公开错误行）、2.9 / 2.10（纠正回显 tool_result）、3.1（夹具）、5.1（无状态路由器删除）、6.1 / 6.2（归因 8 键形状）、9.1–9.3（全层回归流程）。
> **被本设计取代（保留历史、不再按旧断言验收）**：2.1–2.4（独立路由轮 + 私有决策行）、3.2–3.5（旧换轨集成口径）、4.1–4.6（独立路由轮接线 / 预算豁免 / `routingAgent` 双轮单飞 / 守卫 v1 丢弃）、7.1 / 7.2（旧口径文档与文档守卫——「私有决策行」「不占反应轮数上限」等措辞与⑫锚点由 10.15 / 10.16 重写）、8.1–8.4（旧 live 断言）。
> 顺序钉死：先拆旧形态 → 再扩契约 → 再接合并轮 → wave → 预算 → 降级 → 守卫 v2 → 测试 → 文档 → 回归；红先照旧。

- [x] 10.1 拆独立路由轮与私有决策行：`Agent.send` 删除 `routing` 独立轮型语义、`_finishRouteRound` 删除私有决策行写入、`AgentRunResult.routeNames` 旧口径删除；`GroupService` 删除 `routingAgent` 双轮登记；`test/unit/agent_route_round_test.dart` 与 `test/integration/group_routing_test.dart` 的旧口径用例先改写成合并轮口径（先看红，再动实现）。【test/unit】
- [x] 10.2 红先：`group_route` 三字段契约——`kGroupRouteToolDefinition` 的 `input_schema` 改为 `pass`(boolean)/`message`(string)/`members`(string[]) 三必填；`parseGroupRouteCalls` 返回 `pass` / `message` / 过滤自点名后的有序 `members`（空白不敏感、去重、`[]` 合法、错误码不变、自点名日志）；扩 `test/unit/group_router_test.dart`，先看红。【test/unit】
- [x] 10.3 实现 10.2 + 群主轮工具面：群主合并轮 `toolsJson` = 生效工具 + `group_route`（**不注入** `group_react`）、系统提示词追加合并轮说明段、终态拦截换 `group_route`（`pass`/`message` 语义与 `group_react` 一致）、失败只降级不写公开行；普通成员轮逐字不变。跑 10.2 绿。【test/unit】
- [x] 10.4 红先集成：群主合并轮接线（串行 + 并行共用规划入口）——`pass=false` + 非空 `message` 落公开行并推进触发、`members` 收窄候选、自点名过滤 + 日志、mention 强制绕过收窄、`routingDecisions` 记过滤后名单；先看红。【test/integration】
- [x] 10.5 实现 10.4：`_planRoutedRound` 改跑合并轮（`ensureMemberAgent` → 工作区对齐 → 装配 → 群主轮），两个执行器共用同一入口；删除独立路由轮接线。跑 10.4 绿。【test/integration】
- [x] 10.6 红先集成：wave 屏障——群主下一轮等本轮点名成员到达任一终态 step 状态（封闭词表 `kReactionStepStatuses` 全部 7 个，含 forced_pass/forced_empty/empty），成员之间不等待，新公开消息不打断 wave，`@` 其他成员立即起跑，取消清空屏障；先看红。【test/integration】
- [x] 10.7 实现 10.6：链状态加 `waveMemberIds` + 终态登记；规划时 hold 群主下一轮；`_stopChain` / 取消清空屏障。跑 10.6 绿。【test/integration】
- [x] 10.8 红先集成：预算口径——群主轮计 1（并行每次启动 / 串行每轮），废除「群主轮不占 `maxRounds`」；无限点名被上限截停（在途跑完、`round_cap`）；先看红。【test/integration】
- [x] 10.9 实现 10.8：按成员启动计数、删除豁免；`stopReason = round_cap` 场景补断言。跑 10.8 绿。【test/integration】
- [x] 10.10 红先集成：降级路径——群主轮 API 错误 / 超限 / 实例不可用 / 悬空 ⇒ 全员（含群主）普通反应、`fallback: true` + `reason`、**零公开错误行**、链不 failed；先看红。【test/integration】
- [x] 10.11 实现 10.10：降级走普通反应轮（含群主），不写 `Error:` 行。跑 10.10 绿。【test/integration】
- [x] 10.12 红先单元：守卫 v2——尾段（最后一条 user 之后的整段 assistant）内每条无 thinking 的 assistant 改写为 user 注记（内容原样、固定前缀），P1 `[纯文本,THINK]` / P3 `[THINK,纯文本]` / P4 `[纯文本]` 三种形状；尾段之外与带 THINK 不动；非思考模式不动；DB 不动；逐行日志；不再丢弃。在 `test/unit/agent_route_round_test.dart` 追加，先看红。【test/unit】
- [x] 10.13 实现 10.12：把 `_guardPoisonedAssistantTail` 的「丢弃末条」替换为「尾段扫描 + 逐条改写」，作用于所有模型请求。跑 10.12 绿。【test/unit】
- [x] 10.14 红先集成：两次事故形状复刻——①决策行尾行形（尾段末端是带 THINK 的决策行，仍逐条合规）；②回复夹在危险区形（seq 952/954/955：触发 user → 自己纯文本公开回复 → 决策行 THINK）⇒ 反应轮请求尾段全部合规、轮次成功；先看红。【test/integration】
- [x] 10.14a wave 分辨力返工（主循环变异 M2：`if (false && state.waveMemberIds.isNotEmpty …)` 下原 3.3③ 仍全绿 = 假 sidecar 顺序巧合）：在 `test/integration/group_routing_test.dart` 用 per-handle gate 吊住丙的回合，群主点名乙、丙后发第二条触发；断言 gate 未释放前群主第二条 `group_route` 请求不出现（请求计数 + 核心日志「群主轮等待 wave 收尾」），释放后按序出现。判据：打 M2 变异必红、还原后绿。【test/integration】
- [x] 10.14b 自点名分辨力返工（主循环变异 M3：`id == owner.id && false` 下集成层全绿 = 无决策断言）：在 `test/integration/group_routing_test.dart` 给群主轮排 `members=[甲,乙]`；断言 `routingDecisions.selectedMemberIds` **只含乙、不含群主**、过滤日志存在、群主不因自点名额外起跑（群主只有一条合并轮步骤、零 group_react 请求）。判据：打 M3 变异必红、还原后绿。【test/integration】
- [x] 10.15 live：群主 live 改成主持人循环（wave 时序、群主每轮可发言、自点名忽略、收敛）+ **第五段事故复刻**（触发 → 群主选中自己 → 群主发言成功、零 400、零新增错误行）+ `read_image` 视觉验收；旧 live 断言先改写成新媒体轮口径（先看红）。【integration_test --tags live】
- [x] 10.16 文档：`Docs/user-guide/group-chat.md` 群主节按主持人循环重写（每轮可发言 / 点名 / 等代表说完 / 占反应轮数上限 / 降级 / 守卫改写不落库 / 新已知限制；删私有决策行、「不占上限」「幕后调用」旧说法）；同步文档守卫（能失败）。【test/unit】
- [x] 10.17 全层回归：`sync_sidecar_dll.ps1` → `flutter analyze` → `flutter test -j 1` → `cd web && npm test` → 两条群主 live + `read_image` → `openspec validate persistent-group-owner --strict`；核对未改动禁改工件（`openspec/specs/`、`add-external-harness-agent/`、`TODO.md`、`Docs/RoadMap.md`）。【test/unit】

## 11. 2026-12-03 负载遵循率返工（用户群 fddfb996 连续两次 missing_group_route 降级；先可观察、再修、再量化验证）

> **live 汇报纪律（2026-12-03 用户明令）**：live 任务的交付物是**对话实录 + 操作清单 + 主循环判断**，不是通过数字。每条 live 任务完成后必须汇报：每一波群主决策的**原文**（pass/message 内容、点名名单）、每个成员**实际调用了哪些工具**（工具名+关键参数）、成员回复的**正文要点**、群主总结说了什么；主循环亲自读实录后给出「成功/异常」的判断和理由。**禁止**只报「All tests passed」或失败率数字交差——数字只作附件。

- [x] 11.1 红先集成：群主轮可观察性——群主合并轮不合规/失败时，核心日志必须记录模型**实际响应形态**（正文前 200 字符 + 本轮已发生的工具调用名单 + 是正文收尾还是工具收尾）；fake sidecar 排一个「只回正文不调工具」的群主轮触发 `missing_group_route`，断言日志行含形态信息；先看红。【test/integration】
- [x] 11.2 实现 11.1：不合规/失败分支补现场日志（脱敏：不含 system prompt、不含 API key）。跑 11.1 绿。【test/integration】
- [x] 11.3 红先单元：交卷纪律**收敛到返回调用本身**（2026-12-03 用户裁定：不加每轮尾部指令——冗余层 + 每轮噪音 + 破坏缓存前缀；纪律长在三处已有机制上）——① 强化 `kGroupRouteToolDefinition` 的工具描述（交卷纪律写进 schema 描述：「本轮最后一次输出必须恰好是一次 group_route 调用；可以先用工具干活，但没有 group_route 收尾 = 本轮作废」）；② 系统段 `kGroupRouteInstruction` 保留不动；③ `kGroupRouteCorrectionPrompt` 点名行为（「你刚才输出了正文/调用了别的工具，但没有调用 `group_route`」）。断言：工具描述含纪律锚点、纠正文案含点名锚点、合并轮请求**没有**新增尾部指令消息（防未来有人再加冗余层）。先看红。【test/unit】
- [x] 11.4 实现 11.3：工具描述 + 纠正提示改写，不加任何每轮尾部消息。跑 11.3 绿。【test/unit】
- [x] 11.5 红先集成 + spec 修订：删除「降级全员」特殊路径，群主轮套用与 `group_react` **完全同一套硬纪律**（2026-12-03 用户裁定）——必须恰好一次有效 `group_route`（pass/message 自身发言 + members 指定发言人，两缺一不可）；缺调用/参数非法 ⇒ 带理由纠正重试（上限沿用 `kMaxGroupReactRetries`）；超限 ⇒ 群主这一步记 `failed`（steps 里群主步骤 `failed` + `reason` 点名 `missing_group_route`/`invalid_group_route`；**不产生 routingDecisions 条目**——没有决定可记，头部指示条保持上一个状态、不撒谎），**本轮无人接话、无降级、无全员兜底、无静默特殊分支**；链按既有成员失败口径继续（不 failed、不停），下一条触发群主照常再试；改写 3.5②/10.10 等断言「降级全员反应」的旧用例为「超限即 failed、零成员起跑」；**用户不需要看到群主失败**（2026-12-03 用户明令）：不写公开错误行、不加告警条、web 界面零改动——失败只落记录（routingDecisions + 核心日志），供排查归因；spec delta 降级条款整段重写为「与 group_react 同纪律、失败不进用户视野」。先看红。【test/integration】
- [x] 11.6 实现 11.5：删除 `_planRoutedRound` 失败分支的「全员可反应」降级，换成 failed 步骤 + 归因记录 + 链继续；web 一行不改。跑 11.5 绿 + `cd web && npm test` 绿（应无 web 变更）。
- [x] 11.7 live 负载遵循率（先量后修再量）：群主 live 加「负载段」——群主模板带生效工具、预置干活历史（含 tool 行的私有工作记录、中等长度上下文）、触发 = 成员的工作汇报；N=10 次独立链跑群主合并轮（N=5 统计上只是冒烟：0 失败也只能把失败率上限压到 ~45%，N=10 收紧到 ~26%，如实标注这不是统计保证），记录 missing/纠正/成功次数：**修复前基线**（11.3/11.4 前先跑一遍记录数字）与**修复后**各一份，目标修复后 10/10 成功且纠正 ≤1 次/轮；不达标如实报数字，不许调目标。跑完 `read_image` 验收。【integration_test --tags live】
- [x] 11.7a live **真实群状态回放**（主循环覆盖自评缺口①：「用户下一轮能不能通」的最直接判据）：把用户事故群 `fddfb996` 的数据库**副本**（含全部历史毒行：旧纯文本决策行、6+ 条公开错误行、7 万 token 上下文；副本放 `E:\Temp`，绝不碰真实库）作为 live 夹具，对其发一条新触发，断言**完整链跑通**：群主合并轮成功（或按 11.5 纪律 failed 但链不卡死）、被点名成员起跑、无 400、无新增错误行、链到达终态；贴 routingDecisions 与请求尾段实测。【integration_test --tags live】
- [x] 11.7b live **端到端多波对话**（覆盖自评缺口②：「一轮对话跑通」的整链断言）：负载段基础上跑一条**多波**完整对话——触发 → 群主点名 ≥2 人 → 成员带工具干活（真实 tool 行落库）→ wave 收尾 → 群主第二轮（总结或再点名）→ 收敛；断言链 completed、每波决策归因完整、群主 ≥2 轮成功、成员 tool 行正常、零 400；贴各波 routingDecisions。【integration_test --tags live】
- [x] 11.8 全层回归 + 工件收尾：`flutter analyze` → `flutter test -j 1` → `cd web && npm test` → 两条群主 live → `openspec validate --strict`；design D2/D6/D13 补「负载遵循率」与「失败静默」段（基线 vs 修复后数字写进 design）；`Docs/user-guide/group-chat.md` 群主节同步兜底新语义与文档守卫更新（能失败）。【test/unit】

## 12. 2026-12-03 交卷「普通工具化」（用户裁定：错误提示直接从返回值体现，废考试制；取代 11.5/11.6 的上限+failed 语义，旧任务保留作历史）

> 设计口径（用户原话要旨）：错误提示直接从返回值里体现，不另外塞纠正提示词，不搞重试上限——像普通工具错误一样，模型看返回值自然重试，轮只在拿到有效交卷时结束。

- [x] 12.1 红先单元：`group_route` 参数非法（未知名 / 形状错 / 多次调用）⇒ 该次调用收到 `is_error: true` 的 `tool_result`，内容 = **极简一行**「原因 + 名单 + 重调」（2026-12-03 用户明令：提示尽量简短、不浪费上下文），形如「members 含未知名『小D』；名单：甲、乙、丙。修正后重新调用 group_route。」——不复述 schema、不解释规则；同一条 user 消息里**不再附加** `kGroupRouteCorrectionPrompt` 文本块；随后模型重新调用合法 ⇒ 轮正常完成。断言：tool_result 为一行且含错误名与名单锚点、请求里无纠正提示词文本、无重试计数日志；先看红。【test/unit】
- [x] 12.2 红先单元/集成：**无上限**——连续 4 次非法（超过旧上限 2）后第 5 次合法 ⇒ 轮成功、无 failed 步骤、无「超限」日志；「超限记 failed / 本轮无人接话」路径整体删除，`kMaxGroupReactRetries` 不再被 group_route 引用。变异判据：把上限加回去 ⇒ 红。【test/unit】【test/integration】
- [x] 12.3 红先单元：纯文本轮（没调任何工具）⇒ 追加**一句话固定提醒**，文案压到最短（2026-12-03 用户明令：不浪费上下文）：「请以 group_route 收尾。」——不含 schema 复述、不落库，**不断提示直到它返回 group_route 为止**（无次数上限，轮只在有效交卷时结束）；断言：提醒文本恰为此句、仅在此情形出现、连续多次纯文本 ⇒ 每次都被提醒且轮不终止（假 sidecar 连排 3 次纯文本 + 第 4 次交卷 ⇒ 轮成功）。【test/unit】
- [x] 12.4 `group_react`（普通成员）同步同一机制：非法 ⇒ `is_error` tool_result + 补救文案；无上限；纯文本 ⇒ 一句话提醒；`kMaxGroupReactRetries` 超限 failed 语义退休（常量无其它引用则删除）。红先，含与 12.1/12.2 同型的断言。【test/unit】【test/integration】
- [x] 12.5 工件同步：spec delta 重写（合并轮条款与群主路由条款的失败语义 = 「错误走返回值、无上限、轮至有效交卷才结束」；`group_react` 既有条款的 MODIFIED——退休纠正重试上限语义）；design 新增决策（交卷普通工具化，2026-12-03 用户裁定，废除考试制；11.5/11.6 语义标记被取代）；`Docs/user-guide/group-chat.md` 与文档守卫同步（能失败）。【test/unit】
- [x] 12.6 验证：负载段 N=10 复跑（实录 + 数字与 11.7 对比）；故意不交卷的 live 探针一次（实录展示「错误返回值 → 模型自然重试 → 交卷」全过程）；`flutter test -j 1` 全量、`cd web && npm test`、analyze、`openspec validate --strict`。**live 汇报按第 11 节纪律：实录 + 操作清单 + 判断，数字只作附件**。【integration_test --tags live】
