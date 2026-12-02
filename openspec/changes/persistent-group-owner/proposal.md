## Why

群主路由（change `group-smart-routing`）现在是**无状态裸调用**：借群主模板的 provider/model/人格发一次性 HTTP 请求，输入是手工拼的「成员名单 + 最近 5 条公开行 + 触发消息」，无 Agent 实例、无记忆、无工具（`lib/services/group_router.dart` 的 `GroupRouter` / `kGroupRouterInstruction` / `kGroupRouterRecentPublicLines` / `_callOnce`）。用户 2026-12-02 判定这与「群主负责编排」的设想有出入：群主判断时不记得自己上一次怎么判断，也看不到它作为成员经历过的上下文——编排脑与成员脑是两套互不相干的东西。拍板改为**持久群主**：路由跑在群主自己的成员实例上（`GroupService.ensureMemberAgent` 的既有实例），复用既有的逐成员投影与压缩机制，用结构化工具收结论。

本 change 优先级高于 `add-external-harness-agent`（后者排在本 change 之后）：外部成员「v1 不能当群主」的原始理由正是「路由需要一次内置模型调用」；本 change 把路由改成群主自己实例上的轮之后，该前提消失。

## What Changes

- **路由轮 = 群主成员实例上的私有轮**：每个触发消息的候选规划前，由群主**发言用的同一个实例**（不另起实例、不再有独立的 `::_router` 句柄）跑一轮。输入 = 该实例的**逐成员视图投影**（既有装配/压缩机制，含群主自己的私有行、不含他人私有行）+ 一条**不落库**的请求尾轮（路由指令 + 本次触发行的呈现）。不再手工拼「最近 5 条公开行」，`kGroupRouterRecentPublicLines` 删除。
- **结构化输出改用 `group_route` 工具**（镜像 `group_react` 的终态控制机制）：参数 = 选中成员的**显示名**有序列表；名字必须逐字命中未移除成员；`[]` = 群主判断无人需要回应（**保持现状 `all_passed` 语义**，见 design D2）。缺调用 / 多次调用 / 形状非法 / 未知名字 ⇒ 回投纠正重试 ≤ `kMaxGroupReactRetries`（既有常量）⇒ 超限**可见兜底全员**（`fallback: true` + `reason`，沿用现状）。绝不解析正文（台账 #29）。
- **路由轮工具面收窄到一个工具**：`toolsJson` 只含 `group_route`（不含群主生效工具、不含 `load_skill`/MCP、不含 `group_react`）；路由轮里出现非 `group_route` 的工具调用视为非法输出——不执行、不写 tool 行、不产生公开行。群主被 `@` 点名或被 `speaker` 点名时走既有反应轮/定向轮（全工具面 + `group_react`），两种轮型不混。
- **路由轮的落库痕迹只有一条私有决策行**（`private-to-author`，author = 群主，内容 = 本次路由结论的紧凑文本）：这是"有记忆"的物理载体，也是成员视图「私有行」里可查的证据；MUST NOT 写公开行、MUST NOT 进 `group.chain.steps`。
- **无状态路由器整体退役**：`GroupRouter`（`route` / `_callOnce` / `_buildUserBlock` / `_renderLine` / `_degraded` / `handleFor`）、`GroupRouterOwnerConfig`、`GroupRouterConfigResolver`、`GroupRouterCallResult`、`parseGroupRouterOutput`、`GroupRouterException`、`kGroupRouterInstruction`、`kGroupRouterCorrectionPrompt`、`kGroupRouterRecentPublicLines` 删除；`kGroupRouterCorrectionPrompt` 的语义并入 `group_route` 的纠正重试。`GroupRoutingDecision` 与 `group.chain.routingDecisions` **保留且形状不变**（8 个键、`steps` 封闭枚举不动），改由新路径产出：`model` = 群主实例的生效 model，`inputTokens`/`outputTokens` = 该路由轮的**增量**计量。
- **路由轮与群主自己的发言轮单飞串行**：同一实例同一时刻只跑一轮。并行组里群主正在跑自己的反应轮时，路由轮**等它收尾**（`Agent.isStreaming` / `Agent.waitForRounds`），不把 `busy` 当降级；等待期间链被取消 ⇒ 该触发不记决策、链按 `cancelled` 收尾。
- **降级源扩到三类并各自点名原因**：路由轮可归因失败（缺调用/非法/超限）、群主实例不可用（成员行缺失 / 实例创建失败 / 模型硬失败）、悬空群主。三者都落 `fallback: true` + `reason`，链 MUST NOT 因此 `failed`。
- **BREAKING（仅指定了群主的组）**：路由从「一次无状态请求」变成「群主实例上的一轮真实请求」——它出现在群主的成员视图与私有行里，吃掉群主自己的上下文窗口（压缩兜底）。换群主模板/覆盖层会重建实例，**此前积累的路由记忆随之丢失**。

## Capabilities

### New Capabilities

（无——群主仍是 `agent-group-chat` 既有成员/调度能力的角色，路由轮是既有 Agent 轮型的一种新形态。）

### Modified Capabilities

- `agent-group-chat`: **MODIFIED**「群主与发言路由」——把「无状态路由调用」整段改成「群主成员实例上的路由轮」；预算口径保留（路由轮不耗 `maxRounds`）但补上「消耗群主实例上下文与 token」；纠正重试/可见降级按工具契约重述并扩到三类降级源；生命周期补「换模板重建实例 ⇒ 路由记忆丢失」；`routingDecisions` 的 `model` / 计量语义按实例口径写明。**ADDED**「group_route 工具与路由轮」——工具名与 `input_schema`、每轮恰好一次、名字逐字匹配未移除成员、`[]` 语义、工具面收窄到 1 个（显式限定 `agent-runtime` 的「无条件追加 `load_skill` 与 MCP 工具」在本轮型的适用范围）、非 `group_route` 调用按非法处理、纠正重试上限、私有决策行与私有性、单飞/取消、计量与 model 归因。
  - 「成员自我身份锚」**不 MODIFIED**：其中「`agentTypeName` MUST NOT 进入 `systemPrompt`/`messagesJson`/`toolsJson`」的条款在新形态下**仍然成立且更自然**——路由轮走成员实例，模型请求里的身份只来自身份锚（显示名）与每轮现读的名单段（`Agent._groupRosterSection` 只含显示名），模板名本来就不进请求；原先那段「路由调用的名单只含显示名」的措辞已随「群主与发言路由」重写并入了新条款。
  - 「群聊 RPC 面」「web 组视图」「群主管理界面」**不 MODIFIED**：`routingDecisions` 形状与三态文案（「群主路由：乙、丙」/「群主路由：全员（降级）」/「群主路由：无人需要回应」）都不变，web 代码不用改（只跑回归）。
- `user-documentation`: **MODIFIED**「群主与发言路由的用户文档」——群主章节重写：路由跑在群主自己的实例上、有记忆、判断过程只在它的「私有行」里可见、每次触发多一轮**群主自己的**模型请求并吃它自己的上下文、失败兜底三类与「取消不算降级」、换模板重建实例会丢路由记忆、已知限制（看不到别人的私有行；空数组 = 无人需要回应 ⇒ 链自然收敛；并行组里群主自己在说话时下一次路由要等它说完）。删掉旧说法「路由只能看到最近 5 条公开行」（该窗口已删除）。

## Impact

- **代码**：
  - `lib/services/agent.dart`：新增轮型 `routing`（`send(..., routing: true)`）——工具清单只含 `group_route`、系统提示词不追加反应段、`group_route` 在 `onToolCall` 处拦截（与 `group_react` 同一处）、缺调用/非法/未知名字纠正重试、成功后写一条 `private-to-author` 决策行且**不写公开行**、`AgentRunResult` 新增 `routeNames`（`List<String>?`）。
  - `lib/services/group_router.dart`：删无状态调用整段；保留 `GroupRoutingDecision`；新增 `kGroupRouteToolName` / `kGroupRouteToolDefinition` / `kGroupRouteInstruction` / `kGroupRouteCorrectionPrompt` / `parseGroupRouteCalls` / `kMissingGroupRouteError` / `kInvalidGroupRouteError`。
  - `lib/services/group_service.dart`：`_ensureRoutingForTrigger` 改走群主实例路由轮（`ensureMemberAgent` + `_alignMemberWorkspace` + `assembleMemberView` + `send`）、单飞等待、`routingAgent` 取消登记、三类降级、增量计量与 `model` 归因；`_planRoutedRound` 的两模式共用入口、`pendingForcedIds` 消费语义、`steps`/`rounds` 计数都不动。
- **测试**：`test/unit`（`test/unit/group_router_test.dart` 改写为新工具契约、新增路由轮单轮行为用例）、`test/integration`（`test/integration/group_routing_test.dart` 按群主 handle 排队路由轮；新增单飞/取消/实例不可用/记忆证据；`test/integration/helpers/fake_sidecar.dart` 加 `queueGroupRouteFor`）、`integration_test`（`integration_test/group_owner_live_support.dart` 的 handle/`toolsJson`/记忆断言改写 + `read_image` 视觉验收）。
- **文档**：`Docs/user-guide/group-chat.md` 群主节（144–175 行那一段）重写。
- **不动**：DB schema（无迁移，`sessions.owner_member_id` 早已在 v14）、`group.update` 指定/取消与 `softRemove` 同事务清空、mention 与定向轮语义、预算计数口径、`steps` 封闭枚举、串行/并行执行器结构、web 展示与 `protocol.ts`、MCP/压缩算法。
- **依赖**：无新增依赖；无 `config.json` 新键。
- **排队关系**：`add-external-harness-agent` 排在本 change 之后；本 change 只在 design 里记录「外部成员不能当群主」的前提已消失，不改它的任何工件。
