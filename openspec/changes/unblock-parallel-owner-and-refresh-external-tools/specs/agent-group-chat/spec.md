## MODIFIED Requirements

### Requirement: 群主与发言路由

每个可派工的群（含子群） SHALL 有且仅有一个群主。`sessions.owner_member_id` 和 `ownerMemberId` 指向本群有效的内部成员 ID 或外部参与 ID，ownerKind 明确区分两者。`group.update` 省略该字段保持不变，显式 null、外群或已移除成员一律拒绝。无有效群主的旧群仅可修复或查阅，MUST NOT 退回全员发布或全员反应。内部主持时，唯一内部成员自动担任群主并直接响应。外部主持时，只有外部群主拥有工作发布、标完成和撤回权，目标群禁止为其生成模型步骤。一位内部成员直接响应，多位内部成员须明确指定接收人。外部主持用跨群请求记录实际选择，不伪造群主模型用量。以下群主合并轮及模型路由约束适用于内部主持。

**合并轮（群主判断与发言同体）**：自发反应开启且组有群主时，符合反应条件的公开消息触发反应前的**候选规划** SHALL 先由群主的**成员实例**跑**一轮**（change `persistent-group-owner` 2026-12-03 重新设计）。该实例 SHALL 是群主**发言所用的同一个实例**（`ensureMemberAgent` 的既有实例、句柄 `<groupId>::<memberId>`）；MUST NOT 另起第二个实例、MUST NOT 使用一次性自拼输入的无实例调用。该轮 MUST NOT 是独立的「只判断不发言」轮型：需要安排下一波或在合并轮显式交卷时，它调用结构化工具 `group_route`（非空合法正文可以省略 `pass`，单人群可以省略 `members`，见「group_route 合并轮工具与危险区守卫」），其中 `pass` / `message` 与可选 `attachment_ids` 是群主**自己作为普通成员**的反应（显式布尔值语义与 `group_react` 一致：`pass=true` 忽略 `message`；`pass=false` 且正文或合法附件非空 ⇒ 公开回复行），`members` 是它安排的**下一波**接话成员（有序；`[]` 合法）。群主合并轮 MUST NOT 写私有决策行（该行已删除）：它的记忆 = 下一轮在视图里看到「我点名后谁说了什么」。合并轮是群主实例上的一轮真实请求，**占用群主自己的上下文窗口**（压缩按既有逐成员作用域兜底），并**计入该组的反应轮数预算**（见「预算口径」）。其 token 与 model 计量可观察（见「可归因」）。

**群主永远可以发言；自点名忽略**：群主的 `pass`、`message` 与可选附件决定它这一轮说不说、说什么；`members` 里**包含群主自己 ⇒ MUST 被忽略**（剔除并写一行核心日志）——群主说不说只由 `pass` 决定，MUST NOT 由「它是否把自己写进名单」决定。**群主被 `@显示名` 点名**时 SHALL 沿用 mention 强制语义：该轮必须发言（`pass=false` 且正文或合法附件非空；`pass=true` 按既有 `forced_pass` 记失败），同时照常给出 `members`。

**Wave 屏障（同请求定向屏障）**：在**同一请求内**，群主一轮点名 `members` 后，**该请求的下一波群主轮（`new_wave`）** SHALL 等本波所有被点名成员到达**任一终态 step 状态**（封闭词表 `kReactionStepStatuses` 的全部 7 个：`replied` / `passed` / `forced_pass` / `forced_empty` / `empty` / `failed` / `cancelled`）才起跑；成员之间 MUST NOT 互相等待；中途新公开消息 MUST NOT 打断当前波次成员的执行；`@` 其他成员（用户 mention / `speaker` 定向点名）MUST NOT 被 wave 阻塞，照旧立即起跑。链取消 / 停链 SHALL 清空 wave 状态（不得挂死）。群主自己的公开回复 MUST NOT 推进触发（它属于本波；触发只由被点名成员的公开回复推进），否则串行会在同一轮里先跑群主回复再跑本波成员、破坏 wave。本要求是**同请求定向屏障**，MUST NOT 实现为「所有成员每轮互等」的轮末屏障；在开启并行反应（`parallelEnabled = true`）的多人群中，前序请求已完成群主路由并进入后台异步执行的在途成员 MUST NOT 阻塞**后续新用户请求**启动空闲群主（见「并发群中旧请求在途成员不得阻塞后续请求的空闲群主」）。

**候选收窄与优先级**：有群主时，「公开消息触发反应轮」的成员选择规则收窄为 **群主 `members` 过滤自点名后的有序集合 ∩ 既有规则**（在组、非作者、`lastReactedSeq` < 触发 seq）；「群聊并行反应模式」（`group-parallel-reactions` ADDED）① 规划的选人规则同样收窄——并行规划从本条已收窄的候选集取子集，MUST NOT 绕过群主按「空闲即起跑」全员起跑。**首个反应轮的 `@mention` 点名成员**（本次发送用户文本里被 `@显示名` 点名，与主 spec 的作用域一致：mention 强制只作用首个反应轮、消费一次即清空）SHALL 无条件并入候选且排最前——必应是硬语义，群主无权否决；后续反应轮不再因该次点名强制。`speaker` 定向轮与安静态 `@mention` 定向轮 MUST NOT 经过群主轮。串行与并行模式都适用。每条触发只跑一次群主轮（同一触发的后续规划复用同一结论）。

**收敛**：群主一轮 `pass=true` 且 `members=[]`（过滤后）且无在途成员、在途操作和未恢复失败 ⇒ 群主判断「无人需要回应」：无候选、链以 `all_passed` 收尾，决策记 `selectedMemberIds: []` + `fallback: false` + 说明选空的 `reason`（MUST NOT 当成失败）。若 `pass=false` 且有公开回复，该公开回复**不推进触发**（见 Wave 条款）；触发只由被点名成员的公开回复推进。满足「群聊自动等待和收尾」且无需选人时不强求空路由。宿主没有收到选人决定时不得伪造 routingDecisions、模型用量或成员发言。

群主仍需交卷却仅返回正文时 SHALL 使用「请以 group_route 收尾。」作为私有提醒。多次调用、形状错误或点到无效成员时，SHALL 向每个被拒调用回送匹配 id 的极简错误结果，含原因、名单和修正建议。两条路径共用步骤纠正预算。耗尽时记录为可手动处理的步骤失败，本次不派发。**群主实例不可用**（悬空 / `createMember` 失败 / 模型调用硬失败 / 轮前装配失败）⇒ 仍记 failed 步骤、零接话、不记 `routingDecisions`；失败 MUST NOT 写公开错误行、不加告警条；未恢复的执行错误须在派工和发送结果中反映，下一条触发可重试。**取消不是失败**：链被取消时在途群主轮一并取消，该触发 MUST NOT 记 `routingDecisions`，链按 `cancelled` 收尾。

**预算口径**：群主合并轮是群主作为成员的一次**正常反应**，SHALL 计入该组 `maxRounds`：并行模式每次成员启动计 1（群主轮同样计 1）；串行模式按既有「每反应轮计 1」口径（群主轮所在的一轮计 1）。MUST NOT 保留「群主轮不占 `maxRounds`」的豁免。闸新不闸旧：预算耗尽只停新启动，在途成员（含群主在途轮）跑完；群主无限点名会被轮数上限截停。被点名成员的起跑照旧按既有模式口径计数。

**群主生命周期**：转让 SHALL 原子复核新群主仍在本群、链及执行空闲，仅有任务记录或认领不阻止转让，也不改变负责人。拒绝直接移除群主或最后一人，必须先转让或显式删除整个群。单纯换任不重建任何实例。换群主模板或覆盖层仍走编辑前停链，按新配置重建执行实例，保留原身份下的历史、摘要及依赖，按当前权限接续。

**可归因**：`group.chain` SHALL 保留 additive 字段 `routingDecisions`（数组；每项 `{triggerSeq, ownerMemberId, selectedMemberIds, fallback, reason, model, inputTokens, outputTokens}`，`reason` 为可空字符串——选空说明等）；`group.chain` 既有字段与 `steps` 封闭枚举不变。其中 `selectedMemberIds` SHALL 是群主 `members` **过滤自点名后**的有序名单；`fallback` SHALL 恒为 `false`（失败不记决策、不再有降级路径）；`model` SHALL 是**群主实例的生效 model**；`inputTokens` / `outputTokens` SHALL 是**群主合并轮的增量计量**（前后实例累计计量的差，MUST NOT 直接取实例累计值）。Web SHALL 在过程详情保留最近一次群主选择，普通群头仅在有待回复成员时说明正在等待谁，不把空名单解释为用户无需得到回答，断线重连经 `group.chain` 恢复；成员卡 SHALL 给群主显示「群主」徽标（可读文本，非仅颜色）。

#### Scenario: 多人群开启自发反应时由群主主持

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
- **THEN** 「甲」的合并轮按 mention 强制语义要求发言（`pass=false` 且正文或合法附件非空；`pass=true` 按 `forced_pass` 记失败），同时照常给出 `members`；`members` 里的其他成员照常起跑

#### Scenario: wave 屏障——同请求内群主等本波代表说完再总结

- **WHEN** 同一请求内群主一轮点名 `members: ["乙", "丙"]`，乙、丙各自起跑
- **THEN** **该请求的下一波群主轮**等乙、丙都到达任一终态 step 状态（`kReactionStepStatuses` 封闭词表，含失败 / 取消 / 各沉默形态）后才起跑；乙、丙之间互不等待；中途新的公开消息不打断这一波成员执行

#### Scenario: @ 其他成员不被 wave 阻塞

- **WHEN** 群主刚点名乙、丙，用户又 `@乙` 发了一条消息
- **THEN** 「乙」立即按 mention 强制轮起跑（不等待 wave）；原请求的下一波群主轮仍按 wave 收尾后再起跑

#### Scenario: 群主轮计入预算并被上限截停

- **WHEN** 有群主的并行组 `maxRounds = 1`，一条触发让群主点名两名成员
- **THEN** 群主轮计 1 份预算、被点名成员各自起跑（按并行口径各计 1）；预算耗尽只停新启动，在途跑完；群主继续点名不会突破上限（`stopReason = round_cap`）

#### Scenario: 群主纠正成功或发生运行错误

- **WHEN** 群主合并轮连续 4 次返回非法 `group_route`，第 5 次合法；或群主实例不可用 / provider 错误
- **THEN** 前四次非法调用各收到一行 is_error 结果，第五次合法调用正常收尾；外部失败时记录 failed 和可归因的 error，无路由决定、公开错误行或派发；未恢复的错误导致本次失败

#### Scenario: 群主轮选空且不发言 ⇒ 自然收敛

- **WHEN** 合并轮返回 `pass=true` 且 `members=[]`，且没有在途成员，没有在途操作或未恢复失败
- **THEN** 无成员起跑（除 mention），链以 `stopReason = all_passed` 收尾；`routingDecisions` 记 `selectedMemberIds: []`、`fallback: false`，`reason` 说明「群主判断无人需要回应」

#### Scenario: 群主点名后自己先发言

- **WHEN** 合并轮 `pass=false`（有公开回复）且 `members: ["丙"]`
- **THEN** 群主的公开回复照常落库，但**不推进触发**；「丙」按 `members` 起跑；该请求的下一波群主轮仍受 wave 约束（等丙终态）

#### Scenario: mention 必应在群主点名之上（首个反应轮）

- **WHEN** 用户消息 `@乙`（本次发送用户文本点名）但群主 `members` 只给了「丙」
- **THEN** 首个反应轮「乙」无条件起跑且排最前（mention 强制），「丙」按群主点名起跑；群主无权否决点名；后续反应轮不再因该次点名强制「乙」

#### Scenario: 定向轮不经过群主轮

- **WHEN** 客户端带 `speaker` 点名「甲」发送（或安静态 `@mention` 定向）
- **THEN** 不执行群主合并轮，「甲」直接起跑；`routingDecisions` 不新增记录

#### Scenario: 先转让再移除

- **WHEN** 用户直接移除群主甲，或转让与移除目标成员乙并发发生
- **THEN** 直接移除失败且不停止原链。并发写入后始终保留一名有效群主，失败操作不改变成员、权限或上下文

#### Scenario: 换群主模板仍保留原身份历史

- **WHEN** 用户给群主「甲」换模板（或改覆盖层提示词）并保存
- **THEN** 该编辑按既有停链级联处理，新实例按新配置执行，保留所有历史及摘要，禁止将换模板作为重新摘要的理由

#### Scenario: 旧群缺少群主

- **WHEN** 旧多人群没有有效群主且收到发送请求
- **THEN** 返回 owner_required，保留查阅和选主入口，不写入新消息、不调用模型、不授予任何成员发布权

#### Scenario: 归因形状不变

- **WHEN** 捕获任意一次群主轮的 `routingDecisions` 项
- **THEN** 键集合恰为 `{triggerSeq, ownerMemberId, selectedMemberIds, fallback, reason, model, inputTokens, outputTokens}`；`selectedMemberIds` 是过滤自点名后的有序名单；`inputTokens`/`outputTokens` 是群主合并轮增量

#### Scenario: 外部主持不产生隐藏的选人调用

- **WHEN** A 在来源群显式指定子群 B 和 C 处理一次委托
- **THEN** 目标链只调度 B 和 C，各自在目标群运行，A 无目标群模型请求。两人都不能以自己被点名为由获得发布或执行权限
- **AND** 多人外部主持群收到未指定接收人的普通发送时返回 recipient_required，不写入触发消息，也不回退到全员反应

## ADDED Requirements

### Requirement: 并发群中旧请求在途成员不得阻塞后续请求的空闲群主

在开启并行反应（`parallelEnabled = true`）且启用自发反应的多人群中，宿主调度器 SHALL 将“同请求波次结算检查（`wave_pending`）”与“跨请求群主顺序屏障（`blocks_later_owner`）”分离：仅对“自身群主路由尚未完成”的前序请求（`Routing::Waiting`，或未停止、非 `serial_failed`、非 `private_notice`、群主仍在册且具备计预算或点名资格的 `Routing::Unplanned` 请求）施加面向后续请求的 `owner_barrier`。一旦前序请求的群主合并轮完成并进入已路由状态（`Routing::Ready(...)`），其被选成员在后台异步执行期间 MUST NOT 阻塞后续新用户请求启动空闲群主（`!busy.contains(owner)`）的合并轮，无需用户显式 `@群主`。

该放行 MUST 严格保持以下并发安全不变量：
- **同请求 wave 不变**：同一请求内，只要本波次被选成员仍在途或尚待派发，该请求自身 MUST NOT 提前调用 `new_wave()` 切波次。
- **单成员非重入**：若新请求的群主再次选中了仍持有前序请求活跃租约的成员，宿主 MUST NOT 并发双发该成员，而 SHALL 保留该待派发记录并在前序租约结束后按序派发。
- **未完成路由 FIFO**：若前序请求自身的群主合并轮仍在途（`Routing::Waiting`）或尚未规划，后续未点名群主的请求 MUST 仍按 FIFO 顺序等待前序群主完成路由，避免群主路由乱序。
- **串行群不变**：关闭并行反应（`parallelEnabled = false`）时，既有串行阻塞与轮末语义 MUST 逐字不变。

#### Scenario: 并发群成员后台执行期间无 `@群主` 新消息立即唤醒空闲群主

- **WHEN** `parallelEnabled = true`、`reactionsEnabled = true` 的多人群中，请求 A 已由群主路由给成员「乙」且「乙」正持有活跃租约在后台执行，群主当前空闲，此时用户发送不带 `@群主` 的新消息（请求 B）
- **THEN** 调度器 SHALL 立即为请求 B 派发群主合并轮（不等「乙」完成）；若群主直接回复并给出 `members: []`，请求 B 立即结算完成，同时「乙」的在途任务继续运行不受打断

#### Scenario: 并发群空闲群主可并行派发给其他空闲成员

- **WHEN** 承接上一场景，请求 B 的群主合并轮在「乙」仍在途时选择 `members: ["丙"]`（且「丙」空闲）
- **THEN** 调度器 SHALL 立即派发「丙」，使「乙」（请求 A）与「丙」（请求 B）真正并行执行

#### Scenario: 并发群新群主路由到同一在途成员时安全排队不重入

- **WHEN** 请求 A 的成员「乙」仍在途，请求 B 的空闲群主起跑并选择 `members: ["乙"]`
- **THEN** 调度器 MUST NOT 并发启动第二个「乙」租约，而 SHALL 将请求 B 保持待派状态，待「乙」完成请求 A 的租约后再派发请求 B 给「乙」

#### Scenario: 串行群中旧请求在途成员继续阻塞后续请求群主

- **WHEN** `parallelEnabled = false` 的串行群中，请求 A 的被选成员「乙」仍在途，用户发送不带 `@群主` 的请求 B
- **THEN** 请求 B 的群主合并轮 MUST 继续等待请求 A 完整结束后才起跑，与原有串行语义一致
