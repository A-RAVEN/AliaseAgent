## 1. 工具契约层（`lib/services/group_router.dart`：group_route 常量与纯校验）

- [ ] 1.1 红先：把 `test/unit/group_router_test.dart` 整体改写为新契约用例（旧的 `parseGroupRouterOutput` / `GroupRouter` 用例一并替换），先看红。断言：`kGroupRouteToolName == 'group_route'`；`kGroupRouteToolDefinition` 的 `input_schema`（`members` 是 `array`/`items.string`、`required: ['members']`、描述逐字含「有序」「空数组」「逐字」）；`parseGroupRouteCalls(calls, rosterNames)` 的成功（名字→有序显示名）、`[]` 合法、重复去重、缺调用（`kMissingGroupRouteError`）、多次调用 / 非数组 / 非字符串项 / 空名字 / 未知名字 / 已移除成员名（`kInvalidGroupRouteError` 且原因点名该名字）；`kGroupRouteInstruction` 逐字含「逐字一致」「无人需要回应」「[]」；`kGroupRouteCorrectionPrompt(error)` 含「恰好一次」「members」「逐字」「[]」与传入的错误原因；`ToolCatalog.instance.nameSet` **不含** `group_route`（它不进工具目录）。【test/unit】
- [ ] 1.2 实现 1.1：`lib/services/group_router.dart` 增加 `kGroupRouteToolName` / `kGroupRouteToolDefinition` / `kGroupRouteInstruction` / `kGroupRouteCorrectionPrompt` / `parseGroupRouteCalls` / `kMissingGroupRouteError` / `kInvalidGroupRouteError`（纯函数，显示名→memberId 的映射留给调度方）；文件头注释改为「持久群主的路由轮契约 + 归因记录」。跑 1.1 转绿。【test/unit】

## 2. Agent 路由轮（`lib/services/agent.dart`）

- [ ] 2.1 红先：新增 `test/unit/agent_route_round_test.dart`（假 sidecar：`test/integration/helpers/fake_sidecar.dart` 的 `queueChunkFor` / `queueDoneFor` + 本轮新增的 `queueGroupRouteFor` 可先在本任务内加最小版本），先看红。断言：`send('', writeUserMessage: false, routing: true)` 的请求 `toolsJson` **只含** `group_route`（不含该成员生效工具、`load_skill`、`mcp__*`、`group_react`）；系统提示词不追加 `kGroupReactionPrompt` / `kGroupMustRespondPrompt`；请求 `messagesJson` **最后一条是 user**、内容含 `kGroupRouteInstruction` 与「本次触发（seq=N）」与触发正文，且**没有新增用户消息行**（用户行数不变）；成功 ⇒ `AgentRunResult.routeNames == ['丙']`、写一条 `private-to-author` 决策行（role assistant、author = 群主、无 tool_calls）、**没有公开行**；`members: []` ⇒ 成功且 `routeNames` 为空表；缺调用 ⇒ 请求里出现 `kGroupRouteCorrectionPrompt` 文本且第 2 次合法即采用；连续 3 次缺调用 ⇒ failed + `kMissingGroupRouteError`；未知名字 ⇒ 纠正文本点名该名字、超限 ⇒ failed + `kInvalidGroupRouteError`；非 `group_route` 的 `tool_use`（如 `read_file`）⇒ 不执行、不写 tool 行、无公开行、按非法处理；`routing: true` 与 `reaction: true` 同真 ⇒ 显式拒绝（不静默挑一个）。【test/unit】
- [ ] 2.2 实现 2.1：`Agent.send` / `_sendMessageRound` / `_callModel` 增加 `routing` 标志——`effectiveToolDefinitions` 三态（`routing` ⇒ 只 `[kGroupRouteToolDefinition]`；否则 `reaction` ⇒ 追加 `kGroupReactToolDefinition`；否则逐字不变）、系统提示词不追加反应段、`onToolCall` 拦截 `group_route`（与 `group_react` 同一处）、非 `group_route` 的 `tool_use` 不进派发器、按 `kMaxGroupReactRetries` 回投纠正（append 到 `apiMessages`，不写库）、`_finishRouteRound` 写私有决策行且不写公开行、`AgentRunResult` 新增 `routeNames`。跑 2.1 转绿。【test/unit】

## 3. 集成夹具与红先集成用例（假 sidecar）

- [ ] 3.1 `test/integration/helpers/fake_sidecar.dart` 增加 `queueGroupRouteFor(String handle, {required List<String> members})`（排一个 `group_route` 的 `tool_use` 事件，与 `queueGroupReactFor` 同形态；不改既有 helper 语义）。
- [ ] 3.2 红先：把 `test/integration/group_routing_test.dart` 的排队口径从独立 handle `<groupId>::_router` 改成**群主成员的 handle**（新增 `_queueRoute(harness, owner, members)`；`_requestCountOf` 用来数成员请求），并把 3.5①–⑪ 逐条对齐新形态：①指定群主后收窄（其余零调用零预算）、②mention 优先与作用域（首轮必应排最前、后续轮不再强制、路由轮仍会跑）、③定向轮零路由轮、④`members: []` ⇒ `all_passed` 且 `fallback: false`、⑤缺调用/非法 ⇒ 纠正重试失败后降级全员（`reason` 有值）、⑥预算分模式（并行 2 人 rounds=2；串行同批 2 人 rounds=1，路由轮不计）、⑦群主自己被选中照常反应、被 @ 时按 mention 强制口径（反应轮工具面）、⑧移除群主级联清空（含 addMember 回滚不误清）、⑨换群主模板走「先停链」级联且实例重建、⑩无群主走现状（无 `routingDecisions`、无路由轮）、⑪身份锚守卫（路由轮请求里无模板名字符串，名单只含显示名）。先看红。【test/integration】
- [ ] 3.3 红先：在 `test/integration/group_routing_test.dart` 追加四条新形态用例，先看红：①**记忆**——连续两条触发，第二次路由轮请求的 `messagesJson` 里含群主第一次的私有决策行内容，且两次请求都发在群主成员 handle 上、`group_chain` 里没有独立路由句柄；②**私有性**——「乙」的 `private-to-author` 行内容不出现在群主路由轮请求里，群主自己的私有决策行出现，公开行全部出现；③**单飞**——并行组里群主正在跑自己的反应轮时新触发到达：路由轮等它收尾（`routingDecisions` 仍只有 2 条、没有 fallback，且该触发没有被跳过）；④**取消**——路由轮在途时 `group.cancel` ⇒ 链 `cancelled`、该触发**不新增** `routingDecisions`、不写 `fallback`。【test/integration】

## 4. 调度接线（`lib/services/group_service.dart`，串行 + 并行）

- [ ] 4.1 `_ensureRoutingForTrigger` 改走群主实例路由轮：`ensureMemberAgent(owner)`（与发言同一实例）→ `_alignMemberWorkspace` → `assembleMemberView` → `send('', writeUserMessage: false, routing: true)`；显示名→memberId 映射用 `allMembers`（只映射未移除成员）；`state.routingSelection` / `routingOrder` / `routedTriggerSeq` 语义不变（串行与并行共用 `_planRoutedRound` 这一个入口，不在两个循环里各写一遍）。跑 3.2 转绿。【test/integration】
- [ ] 4.2 三类降级 + 增量归因：路由轮 failed ⇒ `fallback: true` + `reason` 点名原因；群主实例不可用（悬空群主 / `createMember` 抛错 / 模型硬失败）⇒ 同样降级并点名原因；`model` 取 `instance.config.model`；`inputTokens`/`outputTokens` 取路由轮前后 `Agent.metering` 的**差**（MUST NOT 直接取累计值）；降级各写一行核心日志；链 MUST NOT `failed`。跑 3.2⑤ 与 3.3② 转绿。【test/integration】
- [ ] 4.3 单飞与取消登记：路由轮起飞前 `while (instance.isStreaming) await instance.waitForRounds();`（`busy` 不当降级；等待期间 `state.cancelled` ⇒ 放弃该次路由、不记 decision）；`_GroupExecutorState` 加专用字段 `routingAgent` 并在 `_stopChain` 里一起 `cancel()`（MUST NOT 复用 `currentAgent` / `runningAgents[memberId]`，也不进 `runningMemberIds`）。跑 3.3③④ 转绿。【test/integration】
- [ ] 4.4 不变式回归：路由轮不改变 `rounds` / `reactionStartCount` / `successCount` / `failureCount` / `budgetExhausted`，不进 `steps`（`group.chain.steps` 里没有路由轮）；`pendingForcedIds` 消费一次即清空的语义不变。用 3.2⑥⑩ 与既有 `test/integration/group_reaction_scheduling_test.dart` 全绿作判据。【test/integration】
- [ ] 4.5 `web/e2e/group_owner.mjs` 换轨（对抗验证 C4 补漏：该文件的假服务器现靠 `system.includes('你是本群的群主')` 识别路由请求并注入 `routerFail`，4.1 换轨后此识别失效）：路由请求识别改为**请求的 `tools` 含 `group_route`**（D3 工具面收窄保证该判据充分必要，且比文本匹配抗措辞漂移）；`routerFail` 模式的 500 注入点同步改挂到该判据；路由请求的 `handle` 断言从 `<groupId>::_router` 改为群主成员 handle；页面断言（「群主」徽标 /「群主路由：乙、丙」/「全员（降级）」/「无人需要回应」）语义不变应照旧通过。判据：`node web/e2e/group_owner.mjs` 全绿，且把 `kGroupRouteInstruction` 文案任意改动后 e2e 仍绿（证明不再依赖指令文本）。【web e2e】

## 5. 无状态路由器删除（含全部引用）

- [ ] 5.1 删除 `lib/services/group_router.dart` 的无状态调用整段：`GroupRouter`（`route` / `_callOnce` / `_buildUserBlock` / `_renderLine` / `_degraded` / `static handleFor`）、`GroupRouterOwnerConfig`、`GroupRouterConfigResolver`、`GroupRouterCallResult`、`GroupRouterParse`、`parseGroupRouterOutput`、`_stripSingleCodeFence`、`GroupRouterException`、`kGroupRouterInstruction`、`kGroupRouterCorrectionPrompt`、`kGroupRouterRecentPublicLines`；删 `GroupService` 的 `late final GroupRouter _router` 字段与构造函数里创建它的那段（连带不再为路由调 `factory.resolveCandidate`）；同步修 `integration_test/group_owner_live_support.dart` 的 `GroupRouter.handleFor` / `routerRequestsOf` 引用（改成按群主成员 handle 数请求，断言改写留 8.1）。判据：`flutter analyze` 无新增问题；`grep` 全仓不再出现 `kGroupRouterRecentPublicLines` / `kGroupRouterInstruction` / `_callOnce` / `::_router`（`openspec/changes/archive/` 与 `openspec/specs/` 历史文本不算）。【test/unit】

## 6. 归因字段改接（`routingDecisions` 形状不变）

- [ ] 6.1 红先 + 实现：在 `test/unit/group_router_test.dart` 加 `GroupRoutingDecision.toJson()` 形状守卫——键集合恰为 `{triggerSeq, ownerMemberId, selectedMemberIds, fallback, reason, model, inputTokens, outputTokens}`（`reason` 键恒在、可为 null；`selectedMemberIds` 保持顺序）；并断言 `group.chain` 的输出里 `routingDecisions` 是数组且 `steps` 里不出现路由记录。先看红（若形状被动过，这条会红）。【test/unit】
- [ ] 6.2 `group_service.dart` 的归因产出改接新路径（4.2 已做计量与 model 口径），本任务只核对 `GroupChainSnapshot.toJson()` 的 `routingDecisions` 输出与 web 契约一致：跑 `web/src/group/model.test.ts` 的 `routingNotice` 三态用例（「群主路由：乙、丙」/「全员（降级）」/「无人需要回应」）不改断言全绿，证明展示与契约都没变。【test/unit】

## 7. 文档同步（同 change，能失败）

- [ ] 7.1 `Docs/user-guide/group-chat.md` 群主节（144–175 行那一段）重写：路由跑在群主**自己的成员实例**上、记得以前的判断、判断过程只在它的「私有行」里可见；每次触发多**一轮群主自己的**模型请求、不占反应轮数上限、**吃群主自己的上下文窗口**（成员级压缩兜底）；三类降级与「取消不算降级」；换模板重建实例 ⇒ 路由记忆丢失；已知限制（只看得到群主自己的视图、并行组里群主自己在说话时下一次路由要等它说完、`[]` = 无人需要回应 ⇒ 链自然收敛）。删掉「路由只能看到最近 5 条公开行」的旧说法。
- [ ] 7.2 文档守卫（能失败）：在 `test/unit/group_docs_test.dart` 增加群主节的锚点断言——文档含「私有行」「群主自己的实例」「上下文窗口」等新说法，且**不含**「最近 5 条」「最近几条公开行」；同时在 `lib/` 里断言 `kGroupRouterRecentPublicLines` 已不存在（用 grep 式文件扫描，与既有 `界面文案（web）：` 扫描同口径）。判据：在文档里加回旧说法、或把该常量加回 `lib/`，这条守卫即红。【test/unit】

## 8. 真实模型 live（可归因 + 视觉验收）

- [ ] 8.1 改写 `integration_test/group_owner_live_support.dart` 的断言：路由请求出现在**群主成员 handle** 上（`::_router` 不再有任何请求）、该请求 `toolsJson` 只含 `group_route`、`routingDecisions.model` = 群主实例的生效模型、`inputTokens/outputTokens` 是该轮增量（远小于实例累计）、第二次触发的路由请求里能看到第一次的私有决策行（记忆证据）；`@` 点名者必起跑；删掉 `routerHandleOf` / `routerRequestsOf` 的旧口径。【integration_test --tags live】
- [ ] 8.2 跑 `flutter test --tags live --run-skipped integration_test/group_owner_routing_live_test.dart -d windows` 与 `flutter test --tags live --run-skipped integration_test/group_owner_lifecycle_live_test.dart -d windows`；断言前先打印实际工具调用（含 `group_route` 的完整 input 与结果）与 `routingDecisions` 全文；跑完用 `read_image` 读 `test/live_visual/` 下本轮产物做视觉验收（只看 "All tests passed" 不算过）。【integration_test --tags live】

## 9. 全层回归与收尾

- [ ] 9.1 `powershell -NoProfile -File scripts\sync_sidecar_dll.ps1` → `flutter analyze`（改动文件无新增问题）→ `flutter test` 全量绿（既有群聊用例除本 change 改写的两处文件外不改断言）。贴实际输出。【test/unit】
- [ ] 9.2 `cd web && npm test`（vitest）全绿：本 change **不改 web 代码**，`routingNotice` 三态文案与 `protocol.ts` 类型不变；若该层出现失败，先判定是不是归因形状被破坏（回 6.1），不许改测试断言迁就。【web vitest】
- [ ] 9.3 `openspec validate persistent-group-owner --strict` 通过，并把 `openspec status --change persistent-group-owner --json` 的输出贴进交付报告；核对本 change 未改动 `openspec/changes/add-external-harness-agent/`、`TODO.md`、`Docs/RoadMap.md`、`openspec/specs/` 与新代码/测试文件。
