## MODIFIED Requirements

### Requirement: 成员自我身份锚

系统 SHALL 以当前显示名简要标识成员本人，保留第一人称和自动署名语义。不得将模板名、模型名或模板中的自称当作群身份。保留模板业务提示、成员覆盖与公告。每次装配按加入顺序现读未移除成员，单人群不重复列出本人。显示名和历史署名不得改变授权。

#### Scenario: 署名和成员变动
- **WHEN** 更换成员显示名、加入或移除同伴后生成下一请求
- **THEN** 以当前成员身份和可见名单装配，保留旧消息作者。公开行由核心按成员身份署名，不自动拼接正文前缀

#### Scenario: 单人成员与自定义角色
- **WHEN** 模板自称与唯一成员的显示名不同
- **THEN** 保留模板业务内容，清楚区分群内身份。固定群说明只标识本人一次，不重复讲解自称或名单。模板名仅用于配置和界面归属，不作为额外身份写入正文、工具定义或系统提示

### Requirement: 公开回复自包含与组角色纪律

系统 SHALL 区分本人历史、他人公开发言和仅作者可见的工具过程。成员只代表自己，可引用他人已公开的内容。公开答复应使接收者理解结论及必要依据。用户索要或确需交付文件时提供可用引用，普通问答不强制写文件、列路径或报告工作记录。私有摘要继续保留归属与可见性限制。

#### Scenario: 其他成员需要使用结果
- **WHEN** 同伴得到一项文件交付
- **THEN** 同伴可通过公开内容定位获准交付物，无法读取作者私有调用、参数或思考

#### Scenario: 点名和材料缺失
- **WHEN** 用户点名其他成员或要求评价尚未提供的内容
- **THEN** 按可见身份和点名义务决定接话，不冒充同伴。必答者可明确说明缺少材料，自愿成员可等候，不编造结果

### Requirement: 公开消息触发反应轮

开关开启时，组内符合反应条件的公开消息（用户消息，或成员正常完成的最终公开回复）SHALL 成为反应刺激：用户消息 SHALL 启动反应。单人群主已完成后台交付且无活动工作时，自己的消息不得单独唤醒自己。新用户输入、其他成员回复和工作提醒独立推进。**`parallel_enabled=false`（串行模式）**：同一轮内，后跑成员 SHALL 在视图里看到先跑成员的公开回复（因此每条成员公开回复都被反应，不是只对用户消息反应）；链的下一轮触发 SHALL 取**该轮最后一条公开消息**的 `seq`，MUST NOT 把轮内每条回复再各自排成独立的一轮；成员 SHALL 串行运行。**`parallel_enabled=true`（并行模式）**：反应按「群聊并行反应模式」执行——成员空闲即起跑、无轮结构、同伴回复在下一次装配时可见、触发取最新未反应公开 seq（react-to-latest）。两种模式共用成员选择规则：仍在组里（`removed_at` 为空）、不是该公开消息作者、`lastReactedSeq` 小于该消息 `seq` 的成员；**本次发送用户文本里被 `@显示名` 点名的成员** SHALL 在首个反应批次排在最前（按点名出现顺序；首个批次的触发可以是该用户消息，也可以是 speaker 对该用户消息的公开回复），其余 SHALL 按加入顺序（`created_at`，`rowid` 兜底）。参与成员的范围 SHALL 在链开始时快照：链运行中新加入的成员 SHALL NOT 加入当前链（下一次触发才参与）。没有可反应成员时链 SHALL 直接结束（不是错误、不写占位消息；`group.send` 只返回 `started`，`group.chain` 终态 `steps = []`、`rounds = 0`、`stopReason = no_members`）。**串行模式**成员轮硬失败 SHALL 中止链并回报失败：若失败产生了公开 `Error: …` 行，该行 SHALL NOT 触发下一轮；即使失败没有写任何公开行（未预期异常 / 工具轮上限等路径），也 SHALL 以 `group.chain` 的 failed 状态与 `turn.failed` 可归因。**并行模式**成员轮硬失败按「群聊并行反应模式」的失败隔离处理（不中止整链）。

#### Scenario: 用户消息触发反应轮

- **WHEN** 自发反应开启，用户发一条消息（不点名）
- **THEN** 组内可反应成员各跑一轮（串行组按序、并行组空闲即起跑），各自产生一条公开回复或 PASS

#### Scenario: 成员公开回复触发下一轮（串行模式）

- **WHEN** 串行组里成员「甲」产生一条公开回复，且后面还有可反应成员
- **THEN** 后跑成员在**同一轮**的视图里已经能看到「甲 说：…」并据此反应；这一轮结束后触发取轮末最后一条公开消息的 seq，继续下一轮

#### Scenario: 轮末最后一条决定下一触发（串行模式）

- **WHEN** 串行组同一轮里「甲」先公开回复、「乙」后公开回复
- **THEN** 「乙」的视图包含「甲 说：…」；下一轮触发是「乙」那条回复的 seq（不是甲、乙各再起一轮）

#### Scenario: 作者不反应自己

- **WHEN** 触发公开消息的作者是「甲」
- **THEN** 「甲」不在这一批的可反应成员里，不产生对自己消息的反应轮

#### Scenario: 已移除成员不反应

- **WHEN** 组里有已移除成员「甲」，一条公开消息触发反应轮
- **THEN** 「甲」不被选中、不产生消息行

#### Scenario: 串行可见性（串行模式）

- **WHEN** 串行组同一轮里「乙」先于「丙」反应，且「乙」公开回复了一条评价
- **THEN** 「丙」这一轮的视图（实际请求的 messages）里包含「乙 说：…」那条评价

#### Scenario: 没有可反应成员时直接结束

- **WHEN** 组里只剩消息作者自己（或其他成员都已移除），一条公开消息触发反应轮
- **THEN** 链立即结束：`group.chain` 为 `completed`、`steps = []`、`rounds = 0`、`stopReason = no_members`；`group.send` 只返回 `started`，不返回错误、不写占位消息

#### Scenario: 链中新加入的成员不加入当前链

- **WHEN** 一条反应链运行中，用户新加了一个成员
- **THEN** 当前链的步骤里不出现该新成员；它从下一次公开消息触发起才参与

#### Scenario: 错误行不触发下一轮（串行模式）

- **WHEN** 串行组某个成员的反应轮硬失败，Agent 写入一条公开的 `Error: …` 行
- **THEN** 链中止，不再有成员针对这条错误行反应；`group.send` 结果为 failed 并带错误

#### Scenario: 没有错误行的失败也中止链（串行模式）

- **WHEN** 串行组某个成员的反应轮硬失败但没有写任何公开错误行（例如未预期异常 / 工具轮上限）
- **THEN** 链同样中止，`group.send` 为 failed 并带该成员的 `memberId` 与错误；后续成员不再运行

#### Scenario: speaker 回复或 PASS 都让 mention 在首轮强制

- **WHEN** 自发反应开启，点名「甲」且用户文本里 `@乙`；甲产生公开回复，或甲 `group_react {pass:true}`/空 `message`
- **THEN** 两种情况下「乙」都在首个反应批次被强制（source=`mention`），且必须给出公开回复（status=`replied`、有 publicSeq）

### Requirement: 反应轮与结构化 PASS 标记（group_react 工具）

反应轮 SHALL 是完整 Agent 轮：成员 MAY 调用工具；思考与工具过程 SHALL 落 `private-to-author` 行；最终公开行仅存交卷正文和经校验的公开图片引用（`tool_calls` / `thinking_json` 为 NULL）。**沉默判定 SHALL 读结构化标记，MUST NOT 靠文本匹配**：

- 每个反应轮（开启态自愿轮、开启态 speaker 强制轮、两态 `@mention` 强制轮）的请求 SHALL 注入一个**终态控制工具** `group_react`，`input_schema` 为 `{pass: boolean, message: string, attachment_ids?: string[]}`（前两项必填；`pass=true` 时 `message` 可空且被忽略）。
- 需要通过 `group_react` 声明发言或沉默时，模型 MUST 只提交一次有效调用。宿主拦截终态调用，不作普通工具执行或写 tool 行。满足「群聊自动等待和收尾」时，宿主 SHALL 直接等待或结束，无需另一次模型调用。
- `pass=true` ⇒ 本轮沉默：SHALL NOT 写公开行、SHALL NOT 发 `assistant.message`；`attachment_ids` 被忽略，无论 `message` 写了什么（包括「我这回合不发言，等其它模型」这类元话术）都 SHALL 被吞掉。
- `pass=false` ⇒ 本轮发言：公开行 SHALL 写 `message` 字段内容（不是模型正文里的解释），提交的图片引用按「成员可以随公开发言分享自己的生成图」校验；正文为空且无附件才走空输出分支。
- 反应轮模型正文里的叙述（包括「我选择 PASS」「[PASS]」）SHALL NOT 直接进入公开时间线；只有 `message` 和交卷中明确提交的合法图片引用能公开。
- 仍需显式交卷的普通成员仅输出正文时 SHALL 使用「请以 group_react 收尾。」私下提醒；非法或重复交卷按工具协议紧跟同 id 的一行 is_error 结果（原因和重新调用提示）。两者共用「群聊步骤的有界交卷纠正」预算。
- 旧的 `isReactionPass` 文本全等逻辑与 `[PASS]` 哨兵主路径 SHALL 废弃（`kGroupPassSentinel` 不再参与判定）；普通轮（关闭态纯 speaker、单会话）不注入 `group_react`，`[PASS]` 按旧行为是普通正文。

**适用面**：开启态 speaker 强制轮、两态 `@mention` 强制轮、开启态自愿反应轮 SHALL 注入并解析 `group_react`；**关闭态纯 speaker（无 @）普通轮 SHALL NOT 注入、不做结构化判定**。强制轮 `pass=true` ⇒ `forced_pass`；强制轮 `pass=false` + `message` 空且无附件 ⇒ `forced_empty`；自愿轮 `pass=false` + `message` 空且无附件 ⇒ `empty`；三者都 SHALL NOT 写公开行。`forced_pass` / `forced_empty` SHALL NOT 用 `turn.failed` 表达，只在 `group.chain` 的 `steps` 里可观察。私有工具轮在沉默/空输出时 SHALL 照常落库。

#### Scenario: pass=true 吞掉元话术

- **WHEN** 某成员的反应轮调用 `group_react {pass: true, message: "我这回合不发言，等其它模型"}`
- **THEN** 不写公开消息行、不发 `assistant.message`，步状态为 `passed`；该元话术不出现在时间线

#### Scenario: pass=false 公开 message 内容

- **WHEN** 某成员调用 `group_react {pass: false, message: "我同意，但路径应改成 lib/b"}`
- **THEN** 公开行内容为该 `message` 字段，步状态为 `replied`；模型正文里的其它解释不进入公开行

#### Scenario: 正文说“我 PASS”但 pass=true

- **WHEN** 模型正文写「我选择 PASS，等大家」，但 `group_react.pass = true`
- **THEN** 以结构化标记为准：沉默，不写公开行；文本叙述被忽略

#### Scenario: pass=false 但 message 为空

- **WHEN** 成员调用 `group_react {pass: false, message: ""}`
- **THEN** 不写公开行；自愿轮记 `empty`，强制轮记 `forced_empty`

#### Scenario: 强制轮 pass=true 记 forced_pass

- **WHEN** 开启态 speaker 强制轮或 `@mention` 强制轮调用 `group_react {pass: true, ...}`
- **THEN** 不写公开行，步状态为 `forced_pass`（可归因失败）；`group.chain` 可观察，SHALL NOT 发 `turn.failed`

#### Scenario: 前四次交卷非法后纠正成功

- **WHEN** 成员反应轮连续 4 次返回非法 `group_react`，第 5 次返回合法 `pass/message`
- **THEN** 前四次逐一返回对应 id 的 is_error 结果，第五次合法交卷正常收尾且只提交一次

#### Scenario: group_react 纯文本轮收到一句话提醒

- **WHEN** 成员反应轮只回正文、没有调用任何工具，且仍有未完成的显式答复义务
- **THEN** 在预算内追加一句私有提醒「请以 group_react 收尾。」；预算耗尽时停止自动请求，按步骤范围报告暂停

#### Scenario: 错误返回值不泄漏元话术

- **WHEN** 模型首次只写「我这回合不发言」而没有调用 `group_react`，随后调用 `pass=true`
- **THEN** 不写公开行；首次的元话术与 `pass=true` 的 `message` 都不出现在时间线；提醒与错误返回值也不落库

#### Scenario: 结构化 PASS 的私有工具轮仍落库

- **WHEN** 某成员先调用一次普通工具（产生私有行）后调用 `group_react {pass: true}`
- **THEN** 私有工具行仍在库中（`private-to-author`、作者为该成员），只是没有公开行；`group_react` 本身不写 tool 行

#### Scenario: 反应轮正文里的 [PASS] 不是哨兵

- **WHEN** 某成员正文写 `[PASS]` 但调用的是 `group_react {pass: false, message: "..."}`
- **THEN** 按 `pass=false` 公开 `message`；正文里的 `[PASS]` 不触发沉默，也不进入公开行

#### Scenario: 关闭态纯 speaker 的 [PASS] 是普通正文

- **WHEN** 自发反应关闭，用户点名「甲」且文本里没有 `@mention`；「甲」的输出恰为 `[PASS]`
- **THEN** 不注入 `group_react`、不做结构化判定，该文本按旧行为作为普通公开回复落行并可见

#### Scenario: 普通轮的空白正文保持旧行为

- **WHEN** 单会话轮或关闭态纯 speaker 轮的最终内容是纯空白
- **THEN** 走既有 `isNotEmpty` 路径，行为与本 change 前逐字一致（反应轮的结构化口径不扩散到普通轮）

### Requirement: 反应提示词常量

系统 SHALL 按角色、是否必答和实际能力生成简短说明。固定段仅保留身份、当前职责及需模型判断的目标。协议字段只在工具定义中解释，动态状态按事实提供。不得依赖特定常量、固定句式、字符截断或模型复述来实现权限、调度、验收和去重。

#### Scenario: 单人群收到普通问题
- **WHEN** 单人群没有待办，未启用图片、视频或跨群工具
- **THEN** 实际出站请求不含多人分工、抢答礼仪、无关媒体示例、空任务列表或多处重复的收尾手册。模板、公告及用户请求不被截断

#### Scenario: 需要协作时
- **WHEN** 成员从自愿接话切换到点名必答，或出现有效的派工与退回
- **THEN** 当次请求呈现当前义务、可见来源和必要的交接事实。自愿者无新增内容可静默，必答者不因精简丢失目标。普通轮不注入无关反应说明

### Requirement: 群主与发言路由

每个可派工的群（含子群） SHALL 有且仅有一个群主。`sessions.owner_member_id` 和 `ownerMemberId` 指向本群有效的内部成员 ID 或外部参与 ID，ownerKind 明确区分两者。`group.update` 省略该字段保持不变，显式 null、外群或已移除成员一律拒绝。无有效群主的旧群仅可修复或查阅，MUST NOT 退回全员发布或全员反应。内部主持时，唯一内部成员自动担任群主并直接响应。外部主持时，只有外部群主拥有工作发布和验收权，目标群禁止为其生成模型步骤。一位内部成员直接响应，多位内部成员须明确指定接收人。外部主持用跨群请求记录实际选择，不伪造群主模型用量。以下群主合并轮及模型路由约束适用于内部主持。

**合并轮（群主判断与发言同体）**：自发反应开启且组有群主时，符合反应条件的公开消息触发反应前的**候选规划** SHALL 先由群主的**成员实例**跑**一轮**（change `persistent-group-owner` 2026-12-03 重新设计）。该实例 SHALL 是群主**发言所用的同一个实例**（`ensureMemberAgent` 的既有实例、句柄 `<groupId>::<memberId>`）；MUST NOT 另起第二个实例、MUST NOT 使用一次性自拼输入的无实例调用。该轮 MUST NOT 是独立的「只判断不发言」轮型：需要安排下一波或在合并轮显式交卷时，它调用结构化工具 `group_route`（三必填 `pass` / `message` / `members`，见「group_route 合并轮工具与危险区守卫」），其中 `pass` / `message` 与可选 `attachment_ids` 是群主**自己作为普通成员**的反应（语义与 `group_react` 完全一致：`pass=true` 忽略 `message`；`pass=false` 且正文或合法附件非空 ⇒ 公开回复行），`members` 是它安排的**下一波**接话成员（有序；`[]` 合法）。群主合并轮 MUST NOT 写私有决策行（该行已删除）：它的记忆 = 下一轮在视图里看到「我点名后谁说了什么」。合并轮是群主实例上的一轮真实请求，**占用群主自己的上下文窗口**（压缩按既有逐成员作用域兜底），并**计入该组的反应轮数预算**（见「预算口径」）。其 token 与 model 计量可观察（见「可归因」）。

**群主永远可以发言；自点名忽略**：群主的 `pass`、`message` 与可选附件决定它这一轮说不说、说什么；`members` 里**包含群主自己 ⇒ MUST 被忽略**（剔除并写一行核心日志）——群主说不说只由 `pass` 决定，MUST NOT 由「它是否把自己写进名单」决定。**群主被 `@显示名` 点名**时 SHALL 沿用 mention 强制语义：该轮必须发言（`pass=false` 且正文或合法附件非空；`pass=true` 按既有 `forced_pass` 记失败），同时照常给出 `members`。

**Wave 屏障（定向屏障）**：群主一轮点名 `members` 后，**群主自己的下一轮** SHALL 等本轮所有被点名成员到达**任一终态 step 状态**（封闭词表 `kReactionStepStatuses` 的全部 7 个：`replied` / `passed` / `forced_pass` / `forced_empty` / `empty` / `failed` / `cancelled`）才起跑；成员之间 MUST NOT 互相等待；中途新公开消息 MUST NOT 打断 wave（群主下一轮装配时自然看到最新视图）；`@` 其他成员（用户 mention / `speaker` 定向点名）MUST NOT 被 wave 阻塞，照旧立即起跑。链取消 / 停链 SHALL 清空 wave 状态（不得挂死）。群主自己的公开回复 MUST NOT 推进触发（它属于本波；触发只由被点名成员的公开回复推进），否则串行会在同一轮里先跑群主回复再跑本波成员、破坏 wave。本要求是**定向屏障**，MUST NOT 实现为「所有成员每轮互等」的轮末屏障。

**候选收窄与优先级**：有群主时，「公开消息触发反应轮」的成员选择规则收窄为 **群主 `members` 过滤自点名后的有序集合 ∩ 既有规则**（在组、非作者、`lastReactedSeq` < 触发 seq）；「群聊并行反应模式」（`group-parallel-reactions` ADDED）① 规划的选人规则同样收窄——并行规划从本条已收窄的候选集取子集，MUST NOT 绕过群主按「空闲即起跑」全员起跑。**首个反应轮的 `@mention` 点名成员**（本次发送用户文本里被 `@显示名` 点名，与主 spec 的作用域一致：mention 强制只作用首个反应轮、消费一次即清空）SHALL 无条件并入候选且排最前——必应是硬语义，群主无权否决；后续反应轮不再因该次点名强制。`speaker` 定向轮与安静态 `@mention` 定向轮 MUST NOT 经过群主轮。串行与并行模式都适用。每条触发只跑一次群主轮（同一触发的后续规划复用同一结论）。

**收敛**：群主一轮 `pass=true` 且 `members=[]`（过滤后）且无在途成员、待处理工作和未恢复失败 ⇒ 群主判断「无人需要回应」：无候选、链以 `all_passed` 收尾，决策记 `selectedMemberIds: []` + `fallback: false` + 说明选空的 `reason`（MUST NOT 当成失败）。若 `pass=false` 且有公开回复，该公开回复**不推进触发**（见 Wave 条款）；触发只由被点名成员的公开回复推进。满足「群聊自动等待和收尾」且无需选人时不强求空路由。宿主没有收到选人决定时不得伪造 routingDecisions、模型用量或成员发言。

群主仍需交卷却仅返回正文时 SHALL 使用「请以 group_route 收尾。」作为私有提醒。多次调用、形状错误或点到无效成员时，SHALL 向每个被拒调用回送匹配 id 的极简错误结果，含原因、名单和修正建议。两条路径共用步骤纠正预算。耗尽时记录为可手动处理的步骤失败，本次不派发。**群主实例不可用**（悬空 / `createMember` 失败 / 模型调用硬失败 / 轮前装配失败）⇒ 仍记 failed 步骤、零接话、不记 `routingDecisions`；失败 MUST NOT 写公开错误行、不加告警条；未恢复的执行错误须在派工和发送结果中反映，下一条触发可重试。**取消不是失败**：链被取消时在途群主轮一并取消，该触发 MUST NOT 记 `routingDecisions`，链按 `cancelled` 收尾。

**预算口径**：群主合并轮是群主作为成员的一次**正常反应**，SHALL 计入该组 `maxRounds`：并行模式每次成员启动计 1（群主轮同样计 1）；串行模式按既有「每反应轮计 1」口径（群主轮所在的一轮计 1）。MUST NOT 保留「群主轮不占 `maxRounds`」的豁免。闸新不闸旧：预算耗尽只停新启动，在途成员（含群主在途轮）跑完；群主无限点名会被轮数上限截停。被点名成员的起跑照旧按既有模式口径计数。

**群主生命周期**：转让 SHALL 原子复核新群主仍在本群、链及工作空闲。拒绝直接移除群主或最后一人，必须先转让或显式删除整个群。单纯换任不重建任何实例。群主换模板/覆盖层 = 链中**编辑成员**，走既有「先停链再执行」级联（不是组设置的 busy 口径）；该编辑会**重建成员实例**，群主此前积累的实例上下文（含压缩摘要）随之丢失，下一次链的群主轮 SHALL 从空实例上下文开始、按新生效配置执行（历史公开行仍在，它是记忆的载体）。

**可归因**：`group.chain` SHALL 保留 additive 字段 `routingDecisions`（数组；每项 `{triggerSeq, ownerMemberId, selectedMemberIds, fallback, reason, model, inputTokens, outputTokens}`，`reason` 为可空字符串——选空说明等）；`group.chain` 既有字段与 `steps` 封闭枚举不变。其中 `selectedMemberIds` SHALL 是群主 `members` **过滤自点名后**的有序名单；`fallback` SHALL 恒为 `false`（失败不记决策、不再有降级路径）；`model` SHALL 是**群主实例的生效 model**；`inputTokens` / `outputTokens` SHALL 是**群主合并轮的增量计量**（前后实例累计计量的差，MUST NOT 直接取实例累计值）。web 链活动指示 SHALL 显示最近一次群主选择（「群主路由：乙、丙」/「群主路由：无人需要回应」/ 未发生路由时不显示），断线重连经 `group.chain` 恢复；成员卡 SHALL 给群主显示「群主」徽标（可读文本，非仅颜色）。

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

#### Scenario: wave 屏障——群主等代表说完再总结

- **WHEN** 群主一轮点名 `members: ["乙", "丙"]`，乙、丙各自起跑
- **THEN** 群主**自己的下一轮**等乙、丙都到达任一终态 step 状态（`kReactionStepStatuses` 封闭词表，含失败 / 取消 / 各沉默形态）后才起跑；乙、丙之间互不等待；中途新的公开消息不打断这一波

#### Scenario: @ 其他成员不被 wave 阻塞

- **WHEN** 群主刚点名乙、丙，用户又 `@乙` 发了一条消息
- **THEN** 「乙」立即按 mention 强制轮起跑（不等待 wave）；群主下一轮仍按 wave 收尾后再起跑

#### Scenario: 群主轮计入预算并被上限截停

- **WHEN** 有群主的并行组 `maxRounds = 1`，一条触发让群主点名两名成员
- **THEN** 群主轮计 1 份预算、被点名成员各自起跑（按并行口径各计 1）；预算耗尽只停新启动，在途跑完；群主继续点名不会突破上限（`stopReason = round_cap`）

#### Scenario: 群主纠正成功或发生运行错误

- **WHEN** 群主合并轮连续 4 次返回非法 `group_route`，第 5 次合法；或群主实例不可用 / provider 错误
- **THEN** 前四次非法调用各收到一行 is_error 结果，第五次合法调用正常收尾；外部失败时记录 failed 和可归因的 error，无路由决定、公开错误行或派发；未恢复的错误导致本次失败

#### Scenario: 群主轮选空且不发言 ⇒ 自然收敛

- **WHEN** 合并轮返回 `pass=true` 且 `members=[]`，且没有在途成员，没有待处理工作或未恢复失败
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

#### Scenario: 先转让再移除

- **WHEN** 用户直接移除群主甲，或转让与移除目标成员乙并发发生
- **THEN** 直接移除失败且不停止原链。并发写入后始终保留一名有效群主，失败操作不改变成员、权限或上下文

#### Scenario: 换群主模板即换编排大脑（并丢失实例上下文）

- **WHEN** 用户给群主「甲」换模板（或改覆盖层提示词）并保存
- **THEN** 该编辑按既有「链中编辑成员先停链再执行」级联处理；甲的成员实例被重建，此前积累的实例上下文（含压缩摘要）丢失；下一条链的群主轮从空实例上下文、按甲的新生效配置执行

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

### Requirement: group_route 合并轮工具与危险区守卫

`group_route` SHALL 是**合并轮的终态控制工具**（与 `group_react` 同口径的终态工具）：只在群主合并轮作为控制工具注入 `toolsJson`，MUST NOT 进入 `ToolCatalog`、MUST NOT 进入模板工具清单、MUST NOT 写 tool 行、MUST NOT 产生工具活动卡片；模型调用它即本轮终点。

**多人群工具契约（三必填）**：名字 `group_route`；`input_schema` 为对象，必填 `pass`（boolean）/ `message`（string）/ `members`（string[]），可选 `attachment_ids`（string[]）。单人群无需选人时可省略 `members`，保留旧的空数组输入。多人群工具定义只列出其他内部成员的显示名，执行时仍复核在群身份。`pass`/`message` 与显式提交的合法图片 是群主**自己作为普通成员**的反应（`pass=true` 忽略正文与附件；`pass=false` 且正文或合法附件非空 ⇒ 公开回复；`pass=false` 且正文和附件均空 按既有 `empty` 口径）；`members` 是**有序**（= 起跑优先级）的显示名数组，与未移除成员显示名**空白不敏感匹配**（两侧去掉全部空白后相等即命中，按名单**规范名**收敛），重复按规范名去重，`members: []` 合法。**包含群主自己的规范名 ⇒ MUST 剔除并写一行核心日志**（群主说不说只由 `pass` 决定）。结论 MUST 只来自该工具的参数，MUST NOT 解析正文。

**群主轮工具面**：群主合并轮的 `toolsJson` SHALL 含该成员**生效工具** + `group_route`，且 MUST NOT 注入 `group_react`（本轮的终态控制工具是 `group_route`）。普通成员轮保留 `group_react` 契约。符合自动等待或收尾条件时不要求调用。需要显式交卷时 `group_route` 只接受一次合法调用：多次 / 形状非法 / 未知名字 ⇒ 该次调用收 `is_error` `tool_result`（极简一行，含原因 + 名单 + 重调），与纯文本提醒共用步骤纠正预算。仍需显式交卷的纯文本轮追加「请以 group_route 收尾。」；仅含普通工具的工作轮先执行并回投结果。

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

#### Scenario: 群主在预算内纠正后派发

- **WHEN** 群主轮连续 4 次返回未知名字 `["小D"]`，第 5 次返回合法 `members: ["丙"]`
- **THEN** 前四次各回匹配 id 的 is_error 结果；第五次合法调用正常收尾且仅派发一次，fallback 为 false

#### Scenario: 纯文本轮得到一句话提醒

- **WHEN** 群主合并轮返回纯文本、没有调用任何工具，本轮仍需显式交卷
- **THEN** 在预算内追加私有 user 消息「请以 group_route 收尾。」；耗尽时标明本轮自动纠正已暂停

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

### Requirement: 外部 harness 成员

组会话 SHALL 允许成员使用的模板引用 Codex 或 Antigravity 的已登记或内置执行目标（外部 harness 成员）。外部成员 SHALL 与 HTTP provider 成员走**同一套**调度：候选选择（在组、非作者、`lastReactedSeq`）、`@mention` 强制、群主路由收窄、串行/并行模式、反应轮数预算、`group.chain` 的步骤与封闭状态取值；成员选择逻辑 MUST NOT 因为成员的 provider 是外部类型而特判或跳过。外部成员的一轮 SHALL 由外部 runner 执行（见 `external-harness-agent`），MUST NOT 创建模型投影用途的 sidecar 上下文、MUST NOT 走本产品的工具循环。

#### Scenario: 外部成员首轮与后续触发
- **WHEN** 群成员使用外部执行目标参与多轮对话
- **THEN** 外部成员的上下文 SHALL 按「native-thread 增量上下文与 bootstrap」投递：通过对应协议在原生会话注入人格；首轮 turn 发 bootstrap 情境（群名册 + 触发消息），之后只投递该成员 `external_last_seq` 之后的新公开行，并 MUST 经逐成员投影过滤（他人私有行剔除、他人公开行加「Y 说：」、用户消息原样），且 MUST 去掉作者是本人的公开行。群成员名册 SHALL 每轮现读，成员增删/改名在下一轮外部输入里可见。外部成员 MUST NOT 参与本产品的层级压缩：`summary_nodes` MUST NOT 出现它的成员作用域行；它 MUST NOT 产出 `ContextBreakdown` 或占用环。

#### Scenario: 正常或强制反应轮完成
- **WHEN** 外部成员提交反应结果或遗漏交卷
- **THEN** 外部成员的反应轮需要显式交卷时 SHALL 通过 MCP 工具 `group_react` 表达沉默/发言（见「作为 MCP server 的 group_react 桥」），语义与内置完全一致：`pass=true` ⇒ 不写公开行；`pass=false` 且正文或合法附件非空 ⇒ 公开交卷正文与所选图片；两者均空 ⇒ `empty` / `forced_empty`；强制轮 `pass=true` ⇒ `forced_pass`；交卷 SHALL 遵守同一有界预算，非法调用回一行 isError 结果，仍需交卷却缺交卷时的私有提醒为「请以 group_react 收尾。」。最终公开行 SHALL 存交卷正文与已核准的公开图片引用、`author` 为该成员 id、`visibility=public`；思考与工具过程 SHALL 落 `private-to-author` 行。MUST NOT 回退到文本 `[PASS]` 匹配。

#### Scenario: 外部成员详情与生效值
- **WHEN** 用户查询群列表、查看成员或编辑覆盖
- **THEN** **界面（覆盖既有「成员卡必须有占用环」「成员视图按快照显示」的适用范围）**：外部成员的成员卡 MUST NOT 画占用环（紧凑环与完整环都不画），SHALL 显示可读的「外部」徽标（文本，非仅颜色）；工作状态徽标照旧。`group.view` 对外部成员 MUST NOT 返回用历史拼的假快照，也 MUST NOT 复用「本次运行内没发过言」的文案；它 SHALL 返回外部占位（`external: true` 与一段可读说明：上下文由外部 harness 原生 thread 管理、本视图不显示占用环、thread 丢失后更早的 native 历史不可恢复）。`group.list` 的成员 `effective` 对外部成员 SHALL 给 `{providerKind, model, thinkingEffort}` 一类可读字段，MUST NOT 声称它使用本产品的工具清单或窗口；成员编辑面板的「生效结果」对外部成员 MUST NOT 渲染本产品的工具清单/思考模式，SHALL 改为显示 provider 类型、模型、思考强度与一句「工具由外部 harness 自带」。

#### Scenario: 覆盖层与成员释放
- **WHEN** 用户调整成员覆盖或销毁成员实例
- **THEN** 外部成员的覆盖层 SHALL 应用「提示词追加」「思考强度」与「`tools` 子集」三项，与内置成员同语义（2026-12-05 用户裁定；`tools` 子集收窄该成员经 MCP 桥暴露的应用工具面）；成员编辑面板 SHALL 对外部成员提供该控件。移除外部成员、删除组、删除会话与应用停机 SHALL 按实例生命周期回收其外部进程（见 `external-harness-agent`），MUST NOT 留下孤儿。

#### Scenario: 任命与主持
- **WHEN** 群主变更或进入群主合并轮
- **THEN** 外部成员可担任群主。`group.update {ownerMemberId}` 对外部成员与内置成员**同语义**接受。外部群主的合并轮 SHALL 由其 runner 执行：turn 输入带当前职责与可见群名册，需显式交卷时，`group_route` 经 MCP 桥交卷（三项必填与可选附件字段的 schema 与内置逐字一致；交卷纪律与 `group_react` 同款——闩锁 / `isError` 一行 / 有界纠正，提醒句为「请以 group_route 收尾。」）；自我提名过滤、空白不敏感名单匹配、波次屏障、预算计次全部复用 `group_service` 既有逻辑，MUST NOT 因群主是外部成员而特判或跳过。群主选择入口 SHALL 对外部成员照常可选。

#### Scenario: 混合组里外部成员照常反应

- **WHEN** 一个组里有一个内置成员与一个外部成员，自发反应开启，用户发一条公开消息
- **THEN** 两位成员都按既有候选规则起跑；外部成员的步骤出现在 `group.chain` 里，状态取值与内置成员一致

#### Scenario: @mention 对外部成员同样强制

- **WHEN** 用户消息 `@外部成员甲`
- **THEN** 首个反应轮「甲」无条件起跑且排最前；它的 `group_react` 结果按强制轮口径记 `replied` / `forced_pass` / `forced_empty`

#### Scenario: 并行组外部成员空闲即起跑

- **WHEN** 并行组里外部成员空闲，一条新的公开消息触发
- **THEN** 它按并行语义起跑，不阻塞其它成员；未提交附件时其公开回复只含正文、作者归属正确

#### Scenario: 只投递公开增量

- **WHEN** 外部成员上一轮之后，组里新增了一条用户消息、一条内置成员的公开回复与一条内置成员的私有工具行
- **THEN** 发给外部成员的输入含前两条（带归属）、不含私有工具行；也不含该外部成员自己此前的公开回复

#### Scenario: PASS 走结构化工具

- **WHEN** 外部成员调用 `group_react {pass:true, message:"这轮不补充"}`
- **THEN** 不写公开行、时间线看不到这句话，`group.chain` 该步为 `passed`（强制轮为 `forced_pass`）

#### Scenario: 提醒 turn 中交卷成功

- **WHEN** 外部成员一个 turn 结束时仍有答复义务但没有合法 `group_react` 交卷，随后在提醒 turn 里交卷
- **THEN** 在预算内发送单句私有提醒 turn；合法交卷后正常收尾，pass=true 时不写公开行

#### Scenario: 成员卡不画环且有外部徽标

- **WHEN** 用户打开含外部成员的组视图
- **THEN** 该成员卡没有占用环（紧凑环与完整环都没有），显示可读「外部」徽标；内置成员卡行为不变

#### Scenario: 成员视图给外部占位而非假快照

- **WHEN** 用户在成员视图里选中一个外部成员
- **THEN** 显示「上下文由实际外部执行器的原生会话管理 / 不显示占用环 / 更早的 native 历史在 thread 丢失后不可恢复」的说明；MUST NOT 显示「本次运行内没发过言」，MUST NOT 用历史拼一份 system/messages/tools

#### Scenario: 移除外部成员回收进程

- **WHEN** 用户移除一个外部成员
- **THEN** 组先停链、该成员实例被销毁、其 App Server 进程被关闭（不留孤儿）；历史公开行仍按成员 id 归属

#### Scenario: 覆盖层三项同内置语义

- **WHEN** 用户给外部成员设置提示词追加、思考强度与 `tools` 子集并保存
- **THEN** 下一次外部输入含追加提示词、外部 harness 收到对应思考档，且该成员经桥 `tools/list` 只见到子集内的应用工具；成员编辑面板对外部成员提供工具子集控件

#### Scenario: 外部成员可被设为群主并主持路由

- **WHEN** 用户把一个外部成员设为群主（`group.update {ownerMemberId: 外部成员}`）并发送一条公开消息
- **THEN** 群主合并轮在外部 runner 上执行，`group_route` 经桥交卷；选中成员的收窄起跑、波次屏障与预算计次与内置群主逐字一致

#### Scenario: 混合群轮换群主
- **WHEN** 网关、Codex、两个 Antigravity 成员先按点名、自由反应、串行及并行发言，再依次升任和撤换 Antigravity 群主
- **THEN** 首个非定向触发即可按当前群主路由一次，旧群主恢复普通权限，保持各自原生历史和水位。公开回复、沉默、私有过程、公告和成员覆盖与 Codex 同义

### Requirement: 群聊步骤的有界交卷纠正

系统 SHALL 对每个触发下每个成员步骤单独授予四次自动纠正机会，适用于普通成员、定向成员和群主。首次正常请求不占用机会；漏交卷而需再发提醒、或被拒交卷后需要模型修正，各占一次。网关同一响应批次仅计一次纠正，外部桥同一请求的重传去重，外部 turn 已因非法交卷扣除的最后一次纠正不得在该 turn 结束时重复扣除。普通工具工作不消耗或重置预算。四次纠正后的下一次合规交卷 SHALL 正常提交，仍无效则停止该步骤自动请求，记录 failed、可机器识别原因、成员、触发与已用次数。公开正文及路由只来自合法交卷。合法的自动等待或收尾不属于漏交卷，不消耗纠正机会。模型异常、未解决的非法调用和仍需答复的纯正文不得享受该例外。

#### Scenario: 纯文本与非法调用交替
- **WHEN** 仍需显式交卷的同一成员先返回正文，再交非法参数，随后继续在两类错误间切换，四次纠正后仍无有效交卷
- **THEN** 群总览和成员步骤显示该成员已暂停及已纠正四次，核心停止请求；同一触发不会自动再起此步骤。群主未交卷时不派发；已在途的其他成员可结束各自工作

#### Scenario: 正常使用工具后在最后一次机会成功
- **WHEN** 某成员在本步执行多轮普通工具，并在第四次纠正后的响应提交有效交卷
- **THEN** 普通工具工作不减少纠正机会，公开或沉默按原协议生效一次，其他成员各自的预算独立

#### Scenario: 两端同时重试或选择结束
- **WHEN** PC 和已配对手机同时要求重试同一暂停步骤，或一次重试请求因网络中断被重发
- **THEN** 仅在成员、身份、群、原触发及尝试版本仍有效时新开一个有界尝试，以原步骤展示两端一致的结果；已提交的发言、工具结果和派单不由宿主重放。用户选择结束后旧请求不得复活该尝试

#### Scenario: 取消、重连和历史兼容
- **WHEN** 用户在纠正期间取消，或界面在暂停后重新连接并打开群
- **THEN** 已接受的取消终止后续请求，迟到结果不能再公开或派发。重连从核心读取当前有效操作，过期步骤仅供查看。无纠正字段的历史步骤继续呈现原有状态

### Requirement: 正式群聊统一工作授权入口

群聊 SHALL 在所有调度和兼容路径应用相同的工作授权规则，不要求用户逐项确认。当前群主独占发布、审批与管理权。普通成员可提议、认领、交付或报告本人工作失败。换任后历史发布者不再享有管理特权。既有操作者的应急取消、删除和停止核对权限保持不变。

#### Scenario: 有群主的群
- **WHEN** 群主发布工作或审批成员提议
- **THEN** 群主可在发布后的其他步骤自领或留给成员认领，未领取前群主也不能直接使用受限工具
- **AND** 普通成员可以提议，不能直接发布或审批，群主已有任务时仍可处理管理动作但不可再领

#### Scenario: 单成员群与旧入口
- **WHEN** 唯一成员通过群发送或兼容单聊入口处理工作
- **THEN** 唯一内部群主的直接用户请求符合单人自动工作条件时，由宿主先登记工作并取得唯一执行授权。显式发布的工作仍须在另一步骤认领。无有效群主时禁止新派工，普通成员不得发布。

#### Scenario: 非默认入口
- **WHEN** 群链从用户点名、串行、并行、群主路由、重试或实验兼容路径进入
- **THEN** 使用同一授权检查，既不能借点名跳过认领，也不能以任务授权取得额外发言权

#### Scenario: 外部成员运行器
- **WHEN** 调度到不经过内置工具循环的外部成员
- **THEN** 保持原成员选择与独立上下文，要求等价的执行限制和任务通道
- **AND** 无法保证时在启动前明确报告不兼容并记录失败，不静默跳过或放行全权限运行器

## ADDED Requirements

### Requirement: 群聊自动等待和收尾

在结构化反应轮中，核心 SHALL 根据可信的执行结束信号、待答事项、工作状态、后台作业和实际投递回执决定下一步，不读取自然语言哨兵。只有获准的显式发言动作可创建公开消息。模型正文、私有附件、工具成功和排队回执均不能代替已送达的答复。关闭自发反应时原有普通轮正文语义保持不变。

#### Scenario: 无需再次交卷
- **WHEN** 该次答复已由获准入口实际送达，或自愿成员正常结束且没有必须处理的事项
- **THEN** 无需额外模型轮或空工具调用。保留实际发言和步骤归因，不凭空追加消息、路由或费用

#### Scenario: 仍有责任
- **WHEN** 仍有尚未回答的用户问题、未处理的点名、待选人、待领、在执行、退回、待验收或排队未确认的工作
- **THEN** 核心保留对应义务并按原流程处理，不能报已完成。未解决的错误、截断、失联、非法交卷或异常空响应不得判为正常沉默

#### Scenario: 后台等待让出发言权
- **WHEN** 命令或视频已受理，本成员仅需等待结果
- **THEN** 宿主等待原作业，允许其他成员和新提问继续。结果只通知获准的原成员，同一结果不会再次激活已经完成的交付

#### Scenario: 同一交付经多个入口到达
- **WHEN** 同一发送、成员、交付版本或原作业的同一交付意图经附言、终态工具、重连或队列确认重复到达
- **THEN** 同一投递最多产生一条公开结果，保留真实回执和重复尝试。不能按文案或附件相同跨请求合并，用户要求重发、新版本、独立问题、风险和更正可正常发布
