## MODIFIED Requirements

### Requirement: 组会话与成员

系统 SHALL 支持 `kind = group` 的组会话。一个组会话 SHALL 在 `group_members` 中持有 N 个成员，每个成员有**稳定的成员 id**（主键）、组内唯一的显示名、模板名、覆盖层与加入时间。成员身份（author）SHALL 用成员 id 记录，显示名 SHALL 只在渲染归属时从 `group_members` 解析；改名 SHALL NOT 改变历史消息的归属。 新建群 SHALL 在一个事务内建立首位成员并指定其为唯一群主。只有旧库修复中的群可暂缺有效群主，此时不得运行。

成员名在组内 SHALL 唯一且非空（唯一性只在**未移除**的成员之间成立），重名或空名 SHALL 被拒绝并指明冲突的名字（MUST NOT 静默改名）。移除成员 SHALL 是**软删**：写入 `removed_at` 标记、行保留、其原文与摘要一律不删；移除后同名重建 SHALL 是一个**新的成员 id**，新成员 SHALL NOT 看到旧成员的私有行。`group.list` SHALL 返回已移除成员（带 `removedAt`），使历史行的归属有去处。删除组会话 SHALL 级联删除其成员、消息与摘要。

组会话 SHALL 在创建时建立自己的上下文（`ensureContext(groupId, defaultWorkspace: workspace)`）：`workspace` 由 RPC 可选传入，缺省用产品既有缺省工作区口径（`Agent.ensureContext` 的 `defaultWorkspace ?? ConfigService.homeDir`），SHALL NOT 发明第二个缺省值。

#### Scenario: 建组并加入两个成员

- **WHEN** 用户以甲的模板和显示名创建群，再邀请乙
- **THEN** `group.list` 返回该组（`kind = group`）并带两条成员记录（各带稳定成员 id、显示名、模板名、removedAt 为空）

#### Scenario: 重名成员被拒

- **WHEN** 用户向已有未移除成员「甲」的组再加入一个名为「甲」的成员
- **THEN** 请求被拒绝并返回可归因错误（含冲突名「甲」），成员表不发生任何改动

#### Scenario: 成员改名不改变历史归属

- **WHEN** 把成员「甲」改名为「甲二」后查看它此前发的公开回复
- **THEN** 该行仍归属同一个成员 id，只显示名变成「甲二」

#### Scenario: 组会话不创建单 Agent 实例

- **WHEN** 应用或核心重启后加载顶层会话列表
- **THEN** 组会话出现在列表中，但不为它创建单 Agent 实例、不套用任何模板、不把它的原文当单会话历史恢复

#### Scenario: 移除成员不删原文且历史有归属

- **WHEN** 用户移除非群主成员「甲」，然后上翻包含「甲」发言的历史页
- **THEN** 「甲」的发言入口与实例消失，而它此前产生的消息行与摘要行仍在库中，且每条历史行仍能按成员 id 归属到 `group.list` 里带 `removedAt` 的「甲」

#### Scenario: 移除后同名重建是新身份

- **WHEN** 移除「甲」后在同一组再建一个同名「甲」
- **THEN** 新成员拿到新的成员 id，它看不到旧「甲」的私有行；旧「甲」的公开行仍归旧 id 并显示为已移除成员

#### Scenario: 删除组级联清理

- **WHEN** 用户删除一个含成员、消息与摘要的组会话
- **THEN** 数据库中该组的成员行、消息行、摘要行均不存在（验收读真实 SQLite 行数，不只看外键声明）

#### Scenario: 建组即建立组上下文

- **WHEN** 客户端调用 `group.create`（带或不带 `workspace`）
- **THEN** 组上下文被建立且其工作区等于传入值或缺省工作区，后续成员继承到同一目录

### Requirement: 逐成员视图投影是唯一出口

发给成员 X 的上下文 SHALL 先按该成员加入时的公开历史边界过滤，再执行可见性和身份映射。新加入成员不得通过摘要、工作工具、引用或附件绕过边界。以下规则只适用于过滤后可见的原文。

- 用户消息 → user 轮，原样；
- X 自己的公开回复 → assistant 轮，第一人称，**不带**「X 说：」归属前缀；
- X 自己的私有活动（thinking / 工具调用 / 工具结果）→ 按现有 replay 机制回放（assistant 的 thinking 与 `tool_use`，随后合成的 user `tool_result`）；
- 其他成员 Y 的公开回复 → user 轮 + 文本归属前缀「Y 说：…」（Y 用显示名，含已移除成员的显示名）；
- 其他成员的私有活动 → 整体剔除，SHALL NOT 以任何形式出现在 X 的视图里。

**归属只能进文本**：Anthropic 的 `MessageParam` 只有 `role` 与 `content` 两个字段（`Docs/AnthropicAPIDoc.md` §1.3.2 官方原文「Each input message must be an object with a `role` and `content`」），没有 `name`；DeepSeek 兼容页未记载 `name` 可用于 Messages。因此「谁说的」SHALL 以文本前缀表达，SHALL NOT 依赖不存在的字段。

**连续同角色轮**：`Docs/AnthropicAPIDoc.md` §1.3.2 明示相邻同角色轮会被合并；DeepSeek 兼容端点**未记载**该行为。装配层 SHALL 直接发出相邻同角色轮（不插填充、不改 role、不造空 text 块），并在 live 验收里断言相邻 user 轮不导致接口报错。

**投影不变量**（结构约束，不是风格约定）：

- 成员自己的 `tool_use` 与其对应的 `tool_result` 之间 SHALL NOT 夹入其他成员的公开行 —— 该工具轮按现有 replay 机制作为一个原子单元回放；
- `tool_result` SHALL 放在其所在 user 轮 `content` 数组的**最前**（与该轮其它被合并的 user 内容块相比），与现行 replay 的形态一致；
- 每条可见项 SHALL 恰好出现一次（不重复、不遗漏）。

SHALL NOT 存在第二条把原文行（尤其是他人私有活动）交给成员模型的路径。

#### Scenario: 他人公开回复进 user 轮并带前缀

- **WHEN** 成员「乙」的视图里出现「甲」的公开回复「已改完 `lib/a`」
- **THEN** 该条在请求里是 role user，正文以「甲 说：」开头

#### Scenario: 自己的回复是第一人称

- **WHEN** 成员「甲」的视图里出现自己刚才的公开回复
- **THEN** 该条是 role assistant，正文不带任何「甲 说：」前缀

#### Scenario: 自己的工具轮按 replay 回放且不夹他人行

- **WHEN** 成员「甲」回放自己上一轮「thinking + 两次 tool_use + 两条 tool_result」
- **THEN** 请求里该工具轮是连续的 assistant 工具轮 + 一条 user(tool_result)，中间没有他人公开行，`tool_result` 位于该 user 轮 content 数组最前

#### Scenario: 他人私有活动整体消失

- **WHEN** 成员「甲」有私有的 thinking、工具调用与工具结果，成员「乙」的视图被装配
- **THEN** 乙的请求里不存在这些内容块的任何形式（正文、tool_use、tool_result、摘要、参考块都没有）

#### Scenario: 连续同角色直接交给接口

- **WHEN** 两个其他成员先后公开回复，而 X 自己没有发言（视图里出现两条相邻 user 轮）
- **THEN** 装配层原样发出这两条 user 轮，不插入 assistant 填充、不改写 role

#### Scenario: 只有一个装配入口

- **WHEN** 代码审查或结构断言检查「成员请求的消息来自哪里」
- **THEN** 所有成员请求的 messages 都由同一个投影函数产出（不存在绕过投影直接读原文行的第二条装配路径）

### Requirement: 群聊不提供会话级模板选择器

群聊 SHALL 不提供会话级模板选择器。以下多人群使用「请谁回复」下拉。单成员群提供唯一成员的模板快捷操作，切换目标限定为该成员。

多人群主区的发送区 SHALL 保持既有形态：「请谁回复」下拉（短标签「请谁回复」+ 下拉）+ 文本输入 + 发送按钮；**MUST NOT** 因为单聊把模板选择器挪进输入区而给群聊也加一个会话模板下拉。群聊没有会话级模板（每个成员的模板来自成员行），因此多人群主区（含发送区）与会话侧栏 MUST NOT 出现 `template-select`、`composer-template-select` 或 `group-template-note` 节点，MUST NOT 让用户对群聊发起 `session.switchTemplate`；成员模板 SHALL 只在成员卡片/成员视图的成员编辑（`member-template-select`）里改。

群聊发送区的「请谁回复」下拉形态（短标签 + 下拉）SHALL 作为单聊输入区模板下拉的对齐基准：两者 SHALL 沿用同一圆角和字号；桌面视觉高度均为 28 CSS px，手机分别提供至少 44 × 44 CSS px 的独立命中区域（样式一致性见 `web-chat-screen` 的「单聊输入区模板选择器与切换失败提示」）。群聊打开时 MUST NOT 为「让界面看起来一致」而在群聊里放一个禁用的会话模板下拉或说明条。

#### Scenario: 群聊发送区只有回复对象下拉

- **WHEN** 用户打开一个多人群聊会话
- **THEN** 发送区有 `speaker-select`（桌面高度 `h-7`，手机可独立点按）、文本输入与发送按钮；页面上没有会话级模板下拉（`template-select` / `composer-template-select`），也没有 `group-template-note` 说明条；成员模板入口只在成员名单的成员编辑里

#### Scenario: 群聊打开时强制选择模板不发 RPC

- **WHEN** 页面上不存在会话模板下拉，或有人程序化派发 `change` / 选择事件试图对多人群聊切模板
- **THEN** 客户端不发出 `session.switchTemplate`，群会话的 `agent_type` 与成员配置都不变

#### Scenario: 单聊模板下拉不带到群聊

- **WHEN** 用户从单聊切到群聊，再切回单聊
- **THEN** 群聊主区没有任何会话模板控件；切回单聊后模板下拉只在单聊输入区出现（群聊不会因为共享输入区组件而多出一个下拉）

### Requirement: 群主与发言路由

每个可派工的顶层群 SHALL 有且仅有一个群主。`sessions.owner_member_id` 和 `ownerMemberId` 指向本群未移除成员。`group.update` 省略该字段保持不变，显式 null、外群或已移除成员一律拒绝。无有效群主的旧群仅可修复或查阅，MUST NOT 退回全员发布或全员反应。唯一成员自动担任群主并直接响应。多人群的自发反应按下列规则主持。

**合并轮（群主判断与发言同体）**：自发反应开启且组有群主时，每条公开消息触发反应前的**候选规划** SHALL 先由群主的**成员实例**跑**一轮**（change `persistent-group-owner` 2026-12-03 重新设计）。该实例 SHALL 是群主**发言所用的同一个实例**（`ensureMemberAgent` 的既有实例、句柄 `<groupId>::<memberId>`）；MUST NOT 另起第二个实例、MUST NOT 使用一次性自拼输入的无实例调用。该轮 MUST NOT 是独立的「只判断不发言」轮型：它调用一个结构化工具 `group_route`（三必填 `pass` / `message` / `members`，见「group_route 合并轮工具与危险区守卫」），其中 `pass` / `message` 与可选 `attachment_ids` 是群主**自己作为普通成员**的反应（语义与 `group_react` 完全一致：`pass=true` 忽略 `message`；`pass=false` 且正文或合法附件非空 ⇒ 公开回复行），`members` 是它安排的**下一波**接话成员（有序；`[]` 合法）。群主合并轮 MUST NOT 写私有决策行（该行已删除）：它的记忆 = 下一轮在视图里看到「我点名后谁说了什么」。合并轮是群主实例上的一轮真实请求，**占用群主自己的上下文窗口**（压缩按既有逐成员作用域兜底），并**计入该组的反应轮数预算**（见「预算口径」）。其 token 与 model 计量可观察（见「可归因」）。

**群主永远可以发言；自点名忽略**：群主的 `pass`、`message` 与可选附件决定它这一轮说不说、说什么；`members` 里**包含群主自己 ⇒ MUST 被忽略**（剔除并写一行核心日志）——群主说不说只由 `pass` 决定，MUST NOT 由「它是否把自己写进名单」决定。**群主被 `@显示名` 点名**时 SHALL 沿用 mention 强制语义：该轮必须发言（`pass=false` 且正文或合法附件非空；`pass=true` 按既有 `forced_pass` 记失败），同时照常给出 `members`。

**Wave 屏障（定向屏障）**：群主一轮点名 `members` 后，**群主自己的下一轮** SHALL 等本轮所有被点名成员到达**任一终态 step 状态**（封闭词表 `kReactionStepStatuses` 的全部 7 个：`replied` / `passed` / `forced_pass` / `forced_empty` / `empty` / `failed` / `cancelled`）才起跑；成员之间 MUST NOT 互相等待；中途新公开消息 MUST NOT 打断 wave（群主下一轮装配时自然看到最新视图）；`@` 其他成员（用户 mention / `speaker` 定向点名）MUST NOT 被 wave 阻塞，照旧立即起跑。链取消 / 停链 SHALL 清空 wave 状态（不得挂死）。群主自己的公开回复 MUST NOT 推进触发（它属于本波；触发只由被点名成员的公开回复推进），否则串行会在同一轮里先跑群主回复再跑本波成员、破坏 wave。本要求是**定向屏障**，MUST NOT 实现为「所有成员每轮互等」的轮末屏障。

**候选收窄与优先级**：有群主时，「公开消息触发反应轮」的成员选择规则收窄为 **群主 `members` 过滤自点名后的有序集合 ∩ 既有规则**（在组、非作者、`lastReactedSeq` < 触发 seq）；「群聊并行反应模式」（`group-parallel-reactions` ADDED）① 规划的选人规则同样收窄——并行规划从本条已收窄的候选集取子集，MUST NOT 绕过群主按「空闲即起跑」全员起跑。**首个反应轮的 `@mention` 点名成员**（本次发送用户文本里被 `@显示名` 点名，与主 spec 的作用域一致：mention 强制只作用首个反应轮、消费一次即清空）SHALL 无条件并入候选且排最前——必应是硬语义，群主无权否决；后续反应轮不再因该次点名强制。`speaker` 定向轮与安静态 `@mention` 定向轮 MUST NOT 经过群主轮。串行与并行模式都适用。每条触发只跑一次群主轮（同一触发的后续规划复用同一结论）。

**收敛**：群主一轮 `pass=true` 且 `members=[]`（过滤后）且无在途成员、待处理工作和未恢复失败 ⇒ 群主判断「无人需要回应」：无候选、链以 `all_passed` 收尾，决策记 `selectedMemberIds: []` + `fallback: false` + 说明选空的 `reason`（MUST NOT 当成失败）。若 `pass=false` 且有公开回复，该公开回复**不推进触发**（见 Wave 条款）；触发只由被点名成员的公开回复推进。

群主纯文本收尾时 SHALL 使用「请以 group_route 收尾。」作为私有提醒。多次调用、形状错误或点到无效成员时，SHALL 向每个被拒调用回送匹配 id 的极简错误结果，含原因、名单和修正建议。两条路径共用步骤纠正预算。耗尽时记录为可手动处理的步骤失败，本次不派发。**群主实例不可用**（悬空 / `createMember` 失败 / 模型调用硬失败 / 轮前装配失败）⇒ 仍记 failed 步骤、零接话、不记 `routingDecisions`；失败 MUST NOT 写公开错误行、不加告警条；未恢复的执行错误须在派工和发送结果中反映，下一条触发可重试。**取消不是失败**：链被取消时在途群主轮一并取消，该触发 MUST NOT 记 `routingDecisions`，链按 `cancelled` 收尾。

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

### Requirement: 群主管理界面

组视图 SHALL 展示当前群主的名字和可读徽标，支持把群主转让给其他在册成员。移除群主前提示先转让，不提供清空群主操作。旧群需要修复时显示选主或补首位成员入口。单人群标明唯一成员为群主。链活动显示最近的实际路由。

#### Scenario: 转让群主

- **WHEN** 用户在乙的卡片上选择「设为群主」
- **THEN** 调用 `group.update` 将 ownerMemberId 改为乙，保存成功后徽标和群设置同步变更，失败后保留原显示

#### Scenario: 群主徽标可读

- **WHEN** 组有群主「乙」
- **THEN** 乙的成员卡显示可读「群主」徽标（读屏可达，非仅颜色区分）；其它成员卡无徽标

#### Scenario: 链运行中群主管理禁用

- **WHEN** 反应链运行中
- **THEN** 群主转让及移除操作禁用并给出可读原因，服务端拒绝相同的并发请求

### Requirement: 群聊输入、空群和成员活动可操作

Web SHALL 在用户点击旧空群修复引导时打开添加成员对话框以配置首位成员并同时设为群主；成员加入后可点名或按本群配置发送。单群聊 Enter 发送、Shift+Enter 换行、输入法组词确认不触发发送。成员视图 SHALL 在既有权限内展示该成员的真实工具详情。群聊总视图 SHALL 在公开消息气泡间穿插仅供操作者阅读的工具摘要。摘要 MUST NOT 成为公开消息、触发反应或进入其他成员的上下文、摘要或投递队列。

#### Scenario: 添加人与中文输入

- **WHEN** 打开待修复的旧空群并使用添加入口，随后用中文输入法给新成员写一行
- **THEN** 能从引导打开添加成员窗口，选择模板并确认显示名；在聊天输入框确认候选字不发送，完成组词后按 Enter 只发一次

#### Scenario: 文件复核与交卷

- **WHEN** 外部成员读文件后通过 group_react 交卷
- **THEN** 总视图显示一次读取摘要和一条公开回复，成员视图保留读取详情与已有的交卷信息；其他成员只收到公开回复，私有参数、结果、思考均不进入公开消息

### Requirement: 正式群聊统一工作授权入口

群聊 SHALL 在所有调度和兼容路径应用相同的工作授权规则，不要求用户逐项确认。当前群主独占发布、审批与管理权。普通成员可提议、认领、交付或报告本人工作失败。换任后历史发布者不再享有管理特权。既有操作者的应急取消、删除和停止核对权限保持不变。

#### Scenario: 有群主的群
- **WHEN** 群主发布工作或审批成员提议
- **THEN** 群主可在发布后的其他步骤自领或留给成员认领，未领取前群主也不能直接使用受限工具
- **AND** 普通成员可以提议，不能直接发布或审批，群主已有任务时仍可处理管理动作但不可再领

#### Scenario: 单成员群与旧入口
- **WHEN** 唯一成员通过群发送或兼容单聊入口处理工作
- **THEN** 必须先发布，在另一调度步骤认领后才可使用受限工具。无有效群主时禁止新派工，普通成员不得发布。

#### Scenario: 非默认入口
- **WHEN** 群链从用户点名、串行、并行、群主路由、重试或实验兼容路径进入
- **THEN** 使用同一授权检查，既不能借点名跳过认领，也不能以任务授权取得额外发言权

#### Scenario: 外部成员运行器
- **WHEN** 调度到不经过内置工具循环的外部成员
- **THEN** 保持原成员选择与独立上下文，要求等价的执行限制和任务通道
- **AND** 无法保证时在启动前明确报告不兼容并记录失败，不静默跳过或放行全权限运行器
