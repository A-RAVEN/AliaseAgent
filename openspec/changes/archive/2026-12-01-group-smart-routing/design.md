## Context

群聊发言调度现状（group-reactive-mode + group-parallel-reactions，后者已实现待归档）：每条公开消息触发**全员**反应（在组/非作者/`lastReactedSeq` < seq），成员各自用结构化 `group_react` 自决说/不说；并行组空闲即起跑、quiescent、预算 = 每条用户触发的成员起跑份数（默认 100）；schema v13。

用户方向演进（2026-12-01）：先提「隐藏的编排 agent」，本 change 初版按「无状态隐藏选择器 + 首个成员模型」出稿；用户随即拍板更好的形态——**「群主」：负责编排，身份可指定给任意 agent**。这解决了初版两个弱点：路由模型 arbitrary（首个成员）→ 群主模型可配（指定谁、配什么模板）；编排无人格/无落点 → 群主是普通成员，后续档（任务分解、依赖排序）有天然载体。

关键既有事实（已核）：成员 = 模板 + 会话级覆盖层，生效 provider/model/提示词由 `agent_factory` 解析（群主路由直接复用这套生效配置）；`@mention` 强制与 `speaker` 定向是硬语义；纠正重试先例 `kMaxGroupReactRetries=2`；`group.chain.steps` 封闭枚举 `{speaker, mention, reaction}`（路由记录走 additive 字段，不进 steps）；成员软删（`removedAt`）与「移除先停链」已有级联。

## Goals / Non-Goals

**Goals:**
- 群主 = 普通成员 + 编排职责：**指定即开启**，任何成员可担任；编排大脑 = 群主的生效模型与人格（换模板/覆盖层即换编排风格）。
- 路由开启的组：每条触发只让群主选中的相关成员起跑，无关成员零调用零预算；每个决策可归因。
- 失败安全：路由出错/输出非法 ⇒ 可见降级全员反应；链永不因路由或群主缺席而阻塞。
- `@mention` 必应与 `speaker` 定向不被路由削弱；群主移除有明确级联。

**Non-Goals:**
- 不做任务分解 / 依赖排序 / 群主公开主持发言（第二、三档，留后续；届时群主身份直接复用）。
- 群主不因为是群主而豁免普通成员规则（它照常反应、照常计预算、照常可被移除）。
- 不改成员自决 PASS、并行/串行执行器机制、quiescent、预算机制、失败隔离。
- 不新增 `config.json` 键（群主是 `sessions` 列）；不允许一群多群主。

## Decisions

**D1 — 群主 = `sessions.owner_member_id`（可空列），指定即开启。** v13→v14 `ADD COLUMN owner_member_id TEXT`（NULL = 无群主 = 现状，迁移无需回填）。`group.update {ownerMemberId}`：值必须是该组**未移除成员** id（否则 `-32602` 点名原因）；显式 `null` = 取消群主（回到无编排）；字段缺席 = 不改；链运行中改 ⇒ 可归因 busy（同既有组设置先例）。**不设独立的 routing 开关**——群主存在即路由开启（一个概念一个控制点，用户原话「群主负责编排」）。新建组默认无群主（opt-in 语义与初版一致）。

**D2 — 路由调用：以群主的生效 provider/model + 人格执行的无状态调用。** 系统提示 = 群主模板的生效提示词（模板 + 覆盖层追加，复用 `agent_factory` 的生效配置解析）+ 路由指令段（「你是本群群主，判断这条消息该由哪些成员回应：只选与该消息实质相关的成员，宁缺毋滥；输出严格 JSON `{"react": ["显示名", ...]}`，可空数组」）；输入 = 触发消息正文 + 成员名单（**只含显示名**——对抗验证修订：模板名/角色名 MUST NOT 进入模型请求，与主 spec「成员自我身份锚」的 `agentTypeName` 禁入 `systemPrompt`/`messagesJson`/`toolsJson` 一致；显示名足够路由判断）+ 最近若干条公开行（**实现起点 5 条**——无既有出处，live 校准后回填依据，校准前不当定论；Open Questions 挂账）。**无状态**：每次决策独立，不复用群主成员的会话视图/历史（群主的路由脑与它的成员脑分离——成员脑照常走逐成员投影）。调用经 sidecar 网关、token 计量入 `routingDecisions`。**句柄注意**（对抗验证 C2 提示）：路由调用用**独立 handle**（如 `<groupId>::_router`），不复用群主成员 handle——避免与群主在途成员轮共享 `_chains[handle]` 串行闸门与 `cancelRequest(handle)` 的误伤面。
- 备选「路由复用群主成员的会话上下文」：否决——把路由决策混进成员记忆会污染它的成员视角（路由过程不该成为它发言的上下文），且需要额外投影；无状态调用干净、可重放。
- 备选「初版的隐藏选择器 + 首成员模型」：被用户群主概念取代（模型可配性 + 概念落点）。

**D3 — 触发点与候选收窄（mention/定向优先，作用域按对抗验证修订）。** 自发反应开启且有群主时：每条公开消息触发 → 先跑群主路由 → 候选 = 路由选中 ∩ 既有规则（在组/非作者/lastReactedSeq）；**首个反应轮的 `@mention` 点名成员**（本次发送用户文本点名，与主 spec 作用域一致：mention 强制只作用首个反应轮、`pendingForcedIds` 消费一次即清空）无条件并入且排最前，后续反应轮不再因该次点名强制；`speaker` 定向轮与安静态 mention 定向轮不经过路由。串行/并行两态都适用；**并行模式的规划同样从已收窄候选取子集**（`group-parallel-reactions` 的「群聊并行反应模式」① 规划选人规则一并被本条款收窄，见 D8）。路由返回空且无 mention ⇒ 无候选 ⇒ 链 `all_passed`（记 routingDecision：selected=[]）。**群主自己也是被路由对象**：它作为普通成员参与候选（可被选中、可 PASS），不因为是群主而必读每条消息；**被 @ 点名时按既有 mention 强制口径**（forced_pass/forced_empty 记为失败，不是「已回应」），PASS 权只属于路由选中支。

**D4 — 纠正重试与可见降级（同初版）。** 输出解析失败/含未知成员名 ⇒ 纠正重试（≤2 次，`kMaxGroupReactRetries` 出处）⇒ 仍非法 ⇒ 降级全员（`fallback: true` + `reason`）；群主模型调用失败（provider 错误/超时）⇒ 同样降级。降级在 `routingDecisions`（`reason` 字段）与核心日志可见；链 MUST NOT 因路由失败阻塞或 `failed`。

**D5 — 预算口径（分模式，对抗验证修订）。** 群主的路由调用不耗 `maxRounds`（外部类比：AutoGen selector 不计入 max_round——本地文档未验证，仅作类比不作依据）。被选中成员的计数**沿用各模式既有口径、本 change 不改任何一种**：并行模式每起跑一名自愿成员计 1 份；串行模式按既有「每反应轮计 1」（一轮跑完该批全部选中成员只计 1 轮）。token 成本经 metering/`routingDecisions` 透明。

**D6 — 群主生命周期级联（对抗验证修订）。** ① **移除群主成员**：清空 `owner_member_id` **下沉到成员软删（`softRemove`）的同一事务内**——覆盖全部软删路径（含加成员失败回滚的第二个 softRemove 调用点），不留悬空 owner；界面可见提示「群主已被移除，编排已关闭」，后续触发回退全员反应。② **指定/取消群主用原子条件写入**（`UPDATE ... WHERE EXISTS(该组未移除成员)`），防止与并发移除交错产生「校验通过但写入时已移除」的 TOCTOU 悬空。③ **群主换模板/覆盖层** = 链中**编辑成员**，走既有「链中移除/编辑成员或删组先停链再执行」级联（不是组设置的 busy 口径——对抗验证纠正初版 scenario 的错植）；下一次链的路由按新生效配置执行。④ **群主被指定/取消时正在跑的链**：改 owner（组设置）走链中 busy 拒绝（D1），不存在半途换脑。

**D7 — 可归因：`group.chain.routingDecisions`。** additive 数组：`{triggerSeq, ownerMemberId, selectedMemberIds, fallback, reason, model, inputTokens, outputTokens}`（`reason` 可空字符串——降级原因 / 选空说明；对抗验证补：初版承诺记「原因」但字段清单无承载）；steps 封闭枚举不动。web 链活动指示显示「群主路由：乙、丙」/「群主路由：全员（降级）」/ 无群主不显示；断线重连经 `group.chain` 恢复。成员卡加**群主徽标**（名字旁「群主」标记，可读文本非仅颜色）。

**D8 — 优先级条款而非第二重 MODIFIED（对抗验证扩写）。** 「公开消息触发反应轮」正被 `group-parallel-reactions` MODIFIED；本 change 以 ADDED 要求里的显式优先级条款收窄（有群主时 = 群主路由子集 + mention 强制），归档顺序 parallel → 本 change。**条款同时覆盖并行规划**（对抗验证 C6 修订）：`group-parallel-reactions` ADDED 的「群聊并行反应模式」① 规划自带选人规则（在组/非作者/lastReactedSeq/当前空闲立即起跑）——有群主时并行规划 MUST 从已收窄候选取子集，不绕过路由；初版只点名「公开消息触发反应轮」，并行+群主下会留下两条相反的 SHALL。

## Risks / Trade-offs

- **[每次触发多一次群主模型调用]** → 用一次轻量调用换 N 次无关成员起跑；成本透明（metering/routingDecisions）；无群主即零成本。
- **[群主模型弱导致路由质量差]** → 用户可换群主（指定别的成员）或给群主换模板；文档写明「路由质量 = 群主模型质量」。
- **[群主双重角色混淆]**（路由脑 vs 成员脑）→ D2 无状态调用 + 不写任何消息行，路由过程不进群主的成员上下文；文档用一句话向用户讲清「群主判断谁回应是一次幕后调用，不会出现在聊天里」。
- **[降级被当成常态]** → `fallback: true` 入记录 + 日志 + 界面「全员（降级）」可见。
- **[Trade-off] 无群主 = 无编排** → 新功能发现成本（用户要指定群主）；换来默认零成本零行为突变。

## Migration Plan

- schema v13→v14：`sessions` `ADD COLUMN owner_member_id TEXT`（可空，无回填；既有行 NULL = 无群主）。
- 任务序：DB 迁移 + 模型 → RPC（`group.update {ownerMemberId}`、list/chain 字段）→ `group_router.dart`（人格化提示词/解析/重试/降级/计量）→ 执行器接入（候选收窄 + mention 覆盖 + 定向豁免 + 移除级联）→ `routingDecisions` → web（设为群主/徽标/路由显示）→ 测试（红先）→ live → 文档。
- 回退：取消群主（置 null）即回现状；列留存无害。
- 验证分层：test/unit（迁移/指定取消/解析/重试/降级/移除级联）、test/integration（收窄/mention/定向豁免/降级/预算/群主自反应/串并行）、web vitest + e2e、live（真模型路由 + 截图）。

## Open Questions

- 群主路由指令段的最终措辞（实现时按「宁缺毋滥」写；live 校准后回填）。
- 最近公开行窗口 5 条是否够（live 观察后回填，调整须有实测依据）。
- 群主徽标与「设为群主」入口的最终位置（成员卡齿轮面板内 vs 卡面快捷项；实现时按既有面板形态落，不新造交互范式）。
- 归档时主 spec `agent-group-chat` 的 Purpose 补群主一句（随 group-parallel-reactions 的 Purpose 重写一并，落 tasks）。