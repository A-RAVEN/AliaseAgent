## Why

群主路由最初（change `group-smart-routing`）是**无状态裸调用**；change `persistent-group-owner` 第一版把它改成「群主成员实例上的**独立路由轮**」并落一条**私有决策行**当记忆。用户 2026-12-03 复盘两次真实事故（用户群 `fddfb996`：seq 935 / seq 956 的 400 连锁）后**重新拍板**：群主不需要一个「只判断、不发言、还单独占一轮」的编排脑——**群主的判断和它的发言就是同一轮**：它每轮既决定自己说不说（`pass` / `message`），又安排谁接话（`members`）；安排完，等被点名的人说完，它再在下一轮总结。这是用户对「群主负责编排」的最终形态：一个**主持人循环**，不是两套轮型。

同时，两次事故暴露的两个协议级缺陷必须按完整规则修掉（否则任何轮型都会再 400）：

1. **纠正重试回显 dangling `tool_use`**：回显被拒的结构化调用却不给 `tool_result` ⇒ 接口 400（`tool_use ids were found without tool_result blocks immediately after`）。
2. **思考模式危险区（尾段）规则**：最后一条 user 之后的**整段 assistant 连续段**里，**每一条** assistant 都必须带 thinking 块；任一条不带 ⇒ 400（`The content[].thinking in the thinking mode must be passed back to the API`）。主循环 2026-12-03 用四个网关探针测全：P1 `[纯文本, THINK]` ⇒ 400；P2 `[THINK, THINK]` ⇒ 200；P3 `[THINK, 纯文本]` ⇒ 400；P4 `[纯文本]` ⇒ 400；用户真实库 270 条视图**原样 POST = 400**、按 v2 改写后 **= 200**。旧守卫 v1「只看最后一条 + 丢弃」漏掉 P1/P3 形态，且丢弃会让模型看不到自己刚说的话。

本 change 优先级高于 `add-external-harness-agent`（后者排在本 change 之后）：本设计落地后「外部成员不能当群主」的原始前提继续消失（`group_route` 可由 MCP 桥暴露）。

## What Changes

- **合并轮（BREAKING，推翻独立路由轮）**：每条触发，群主在**自己的成员实例**上跑**一轮**，调用**一个**结构化工具 `group_route`（沿用名字，schema 扩为 `{pass: boolean, message: string, members: string[]}`，**三必填**）：
  - `pass` / `message` = 群主**自己作为普通成员**的反应（语义与 `group_react` 完全一致：`pass=true` 忽略 `message`；`pass=false` + 非空 `message` ⇒ 公开回复行）；
  - `members` = 安排谁接话（**有序** = 起跑优先级；`[]` 合法）；**包含群主自己 ⇒ 忽略并写一行日志**——群主说不说只由 `pass` 决定（用户原话：「群主不需要决定自己是否需要发言，它作为反应者每一轮都能发言」）；
  - 群主被 `@` ⇒ 该轮**必须发言**（`pass=false`，沿用 mention 强制语义），同时照常给 `members`；
  - `pass=true` 且 `members=[]` 且无在途 ⇒ 自然收敛 `all_passed`。
- **Wave 屏障（定向屏障，不是轮末屏障）**：群主点名后，**群主自己的下一轮**等本轮所有被点名成员到达任一终态 step 状态（封闭词表 `kReactionStepStatuses` 全部 7 个终态，含失败/取消）才起跑；成员之间照旧互不等待；中途新公开消息不打断 wave（群主下一轮装配时自然看到最新视图）；`@` 其他成员照旧立即起跑、不等 wave。
- **预算口径反转**：群主这轮就是它作为成员的一次正常反应，按成员启动计数（并行 = 每次启动计 1；串行 = 每轮计 1），**废除**「路由调用不占 `maxRounds`」豁免；闸新不闸旧照旧，群主无限点名会被轮数上限截停（在途跑完）。
- **失败语义（12 交卷普通工具化）**：`group_route` / `group_react` 参数非法 ⇒ 错误走 `is_error` `tool_result`（极简一行）；纯文本轮追加一句话提醒；**无重试上限**，轮只在有效交卷或用户取消时结束；provider / 实例不可用才静默 failed（steps + 核心日志，不写公开错误行、不降级全员）。
- **删除**：独立路由轮型（`Agent.send` 的 `routing` 参数语义并入合并轮）、`routingAgent` 双轮单飞登记（同实例只剩一种轮 ⇒ 普通单飞即可）、**私有决策行**（群主的记忆 = 它下一轮在视图里看到谁接话了，结果即记忆；用户已认可）。`routingDecisions` 归因字段**保留 8 键形状不变**（web 契约不动；`selectedMemberIds` 记过滤后的名单）。
- **危险区守卫 v2（替换 v1 的丢弃判定）**：思考模式下「最后一条 user 之后的整段 assistant 连续段」每条都要 thinking；守卫对该段内**每一条无 thinking 的 assistant** 改写为 user 注记（`（系统注：这是你刚才的公开发言，原样保留）\n<原文>`，与投影「X 说：」同一惯例；**DB 不动**、逐行日志），**不再丢弃**。v1 的「只剩一条不丢」边角随之消失（改写后仍合法）。守卫保留理由：普通成员的并行时序（回复触发 X 时触发 Y 已排队）仍会产出危险区形状，与群主无关。
- **保留的既有修复**：纠正重试回显补同 id `tool_result`（`is_error`，反应轮 / 群主轮同口径）、空白不敏感名字匹配、失败不写公开错误行、mention 绕过收窄、移除群主 / 换模板级联、身份锚（`agentTypeName` 不进请求）。

**BREAKING（仅指定了群主的组）**：① 群主每触发多一轮的自述/点名不再表现为「不可见的幕后调用」——它可能公开说话，且**占预算**；② 私有决策行删除 ⇒ 历史里不再有「路由：丙」这类私有结论行，记忆改由「谁在我点名后说了什么」这条公开事实承载；③ 旧版 `routingDecisions` 的 token 口径从「独立路由轮增量」变为「群主合并轮增量」。

## Capabilities

### New Capabilities

（无——群主仍是 `agent-group-chat` 既有成员/调度能力的角色；合并轮是既有 Agent 轮型的一种新形态。）

### Modified Capabilities

- `agent-group-chat`: **MODIFIED**「群主与发言路由」——把「独立路由轮 + 私有决策行」整段改成「合并轮 + wave 屏障 + 预算计数的群主轮 + 失败降级」；**ADDED**「group_route 合并轮工具与危险区守卫」——三必填 schema、`pass`/`message` 反应语义、`members` 有序/空/自点名过滤、每轮恰好一次与纠正重试协议、工具面（群主轮 = 全工具面 + `group_route`）、危险区守卫 v2（尾段每条都要 thinking、改写为 user 注记、DB 不动、逐行日志、P1–P4 实证）。
  - 「成员自我身份锚」**不 MODIFIED**：`agentTypeName` MUST NOT 进入 `systemPrompt`/`messagesJson`/`toolsJson` 的条款继续成立。
  - 「群聊 RPC 面」「web 组视图」「群主管理界面」**不 MODIFIED**：`routingDecisions` 8 键形状与三态文案（「群主路由：乙、丙」/「群主路由：全员（降级）」/「群主路由：无人需要回应」）不变，web 代码不用改（只跑回归）。
- `user-documentation`: **MODIFIED**「群主与发言路由的用户文档」——群主章节按**主持人循环**重写：每轮可自己发言 + 点名；自点名不算（说不说只看它的回复）；被 `@` 必说；等被点名的人说完再总结（wave）；群主轮占反应轮数上限；失败降级；旧的「私有决策行 / 幕后判断 / 不占轮数上限」说法全部删除；已知限制更新。

## Impact

- **代码（后续实现，本任务只改工件）**：
  - `lib/services/group_router.dart`：`group_route` schema 三必填；`parseGroupRouteCalls` 返回 `pass` / `message` / 过滤后的有序 `members`（自点名过滤 + 日志由调度方/调用方落）；空白不敏感匹配与纠正文案沿用。
  - `lib/services/agent.dart`：删除 `send(..., routing)` 独立轮型语义（并入合并轮：群主轮的终态控制工具换成 `group_route`，工具面 = 全工具面 + `group_route`，不再注入 `group_react`）；删除 `_finishRouteRound` 的私有决策行写入与 `AgentRunResult.routeNames` 的旧口径（改为回传合并轮结论）；守卫 v2（尾段扫描 + 改写为 user 注记 + 逐行日志）。
  - `lib/services/group_service.dart`：`_ensureRoutingForTrigger` 改成「群主合并轮」并接入两个执行器；wave 状态（本轮点名集合 + 等它终态）；预算计数（群主轮计入）；降级路径；删除 `routingAgent` 专用登记。
  - **测试**：`test/unit`（三字段契约 / 自点名过滤 / 合并轮请求形状 / 守卫 v2 四种尾段 / 纠正 tool_result）、`test/integration`（wave 时序、自点名忽略、每轮可发言、收敛、预算截停、降级、**两次事故形状复刻**：决策行尾行形、回复夹在危险区形）、`integration_test`（群主 live 主持人循环 + 事故复刻 + `read_image`）。
- **文档**：`Docs/user-guide/group-chat.md` 群主节按主持人循环重写。
- **不动**：DB schema（无迁移，`sessions.owner_member_id` 早已在 v14）、`group.update` 指定/取消与 `softRemove` 同事务清空、mention 与定向轮语义、`steps` 封闭枚举、串行/并行执行器结构、web 展示与 `protocol.ts`、MCP/压缩算法。
- **依赖**：无新增依赖；无 `config.json` 新键。
- **排队关系**：`add-external-harness-agent` 排在本 change 之后；本 change 只在 design 记录前提变化，不改它的任何工件。
