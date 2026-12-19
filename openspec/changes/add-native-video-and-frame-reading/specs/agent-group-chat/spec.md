## MODIFIED Requirements

### Requirement: 单一共享原文

组内全部公开消息与各成员的私有活动 SHALL 存为**同一个会话下的一份原文**，SHALL 共用单一 per-session `seq` 序列。每条消息 SHALL 记录 `author`（**稳定成员 id**；用户消息为空）与 `visibility`（`public` / `private-to-author`）。

系统 SHALL NOT 按成员把原文拆成多份存储（不按成员分会话、不按成员拆原文表或 lane）：视图是投影，不是存储分区。原文 SHALL NOT 因任何视图差异而被复制或改写；同一段对话在库里只有一份。

组成员回合的最终公开行 SHALL 保存交卷正文和显式公开的生成图片或视频引用：`tool_calls` 与 `thinking_json` 均 SHALL 为 NULL，仅允许交卷时已核准的生成图片或视频引用随公开行持久化。私有证据（thinking、工具调用、工具结果）SHALL 只存在于 `visibility = private-to-author` 的行；这条约束使隐私不依赖「映射时记得过滤」。单 agent 会话的最终行行为 SHALL 保持不变（该会话不存在跨成员投影）。

#### Scenario: 两个成员的发言落在同一 seq 序列

- **WHEN** 成员「甲」与「乙」先后在同一个组里发言
- **THEN** 两条回复行的 `session_id` 相同，`seq` 严格递增，中间没有为成员切出来的第二套序列

#### Scenario: 私有活动按作者与可见性落库

- **WHEN** 成员「甲」在回合里做了 thinking 与两次工具调用
- **THEN** 这些中间行带 `author = <甲的成员 id>`、`visibility = private-to-author`，且与公开行同处这一份原文

#### Scenario: 用户消息没有成员作者

- **WHEN** 用户在组里发一条消息
- **THEN** 该行 `visibility = public` 且 `author` 为空（用户标记）

#### Scenario: 最终公开行不含工具与思考

- **WHEN** 成员「甲」一轮里调用了两次工具并产生 thinking，最后给出未附图的公开回复
- **THEN** 该公开行的 `tool_calls` 与 `thinking_json` 均为 NULL、附件为空；同一轮的工具调用与 thinking 只出现在 private 行里

#### Scenario: 原文唯一

- **WHEN** 同一个组被两个不同成员的视图分别渲染
- **THEN** 库中消息行数与内容不因视图不同而变化（换投影实现不改存储）

### Requirement: 反应轮与结构化 PASS 标记（group_react 工具）

反应轮 SHALL 是完整 Agent 轮：成员 MAY 调用工具；思考与工具过程 SHALL 落 `private-to-author` 行；最终公开行仅存交卷正文和经校验的公开图片或视频引用（`tool_calls` / `thinking_json` 为 NULL）。**沉默判定 SHALL 读结构化标记，MUST NOT 靠文本匹配**：

- 每个反应轮（开启态自愿轮、开启态 speaker 强制轮、两态 `@mention` 强制轮）的请求 SHALL 注入一个**终态控制工具** `group_react`，`input_schema` 为 `{pass: boolean, message: string, attachment_ids?: string[]}`（前两项必填；`pass=true` 时 `message` 可空且被忽略）。
- 模型 MUST 在结束本轮时调用 `group_react` **恰好一次**，作为终态调用；Agent 模型循环 SHALL 拦截该调用并结束本轮，MUST NOT 把它当普通工具执行、MUST NOT 为它写 tool 行。
- `pass=true` ⇒ 本轮沉默：SHALL NOT 写公开行、SHALL NOT 发 `assistant.message`；`attachment_ids` 被忽略，无论 `message` 写了什么（包括「我这回合不发言，等其它模型」这类元话术）都 SHALL 被吞掉。
- `pass=false` ⇒ 本轮发言：公开行 SHALL 写 `message` 字段内容（不是模型正文里的解释），提交的图片及视频引用按生成附件的群与作者归属校验；正文为空且无附件才走空输出分支。
- 反应轮模型正文里的叙述（包括「我选择 PASS」「[PASS]」）SHALL NOT 直接进入公开时间线；只有 `message` 和交卷中明确提交的合法图片或视频引用能公开。
- 普通成员仅输出正文时 SHALL 使用「请以 group_react 收尾。」私下提醒；非法或重复交卷按工具协议紧跟同 id 的一行 is_error 结果（原因和重新调用提示）。两者共用「群聊步骤的有界交卷纠正」预算。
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

- **WHEN** 成员反应轮只回正文、没有调用任何工具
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

**开启态自愿反应轮** SHALL 在成员系统提示词末尾追加代码常量 `kGroupReactionPrompt`；**开启态 speaker 强制轮**与**两态下 `@mention` 强制轮** SHALL 追加代码常量 `kGroupMustRespondPrompt`。两段提示词都 SHALL 指示模型**用 `group_react` 工具**返回 `{pass, message}` 和可选的 `attachment_ids` 作为本轮终态决定，MUST NOT 让模型用正文叙述决定。`kGroupReactionPrompt` MUST 采用「**默认沉默**」框架并覆盖：

1. **沉默是常态、发言是例外**：大多数轮应返回 `group_react {pass: true, message: ""}`；只有当你有一条**非说不可、别人没说过的实质新信息**时才返回 `pass: false` 并提交正文、图片或视频；`pass=true` 不是失败，是群聊礼仪。
2. **few-shot 的 pass=true 情形（3–4 个）**：别人已表达过类似观点；你只是纯表态、没有新依据；对话已经充分收尾；这条消息与你的角色/职责无关。
3. **相关性门槛**：只反应真正新的、与你相关的信息；其余 `pass=true`。
4. **名点识别**：如果最新消息是在点名**其他成员**（`@别人` 或直接叫别人名字），除非你有别人没说过的实质性补充，否则 `pass=true`；如果点名的是**你**（叫你的名字或 `@你`），你应当回应：`pass=false` 并给出实质内容。成员凭系统提示词里的自我身份锚判断名点属于谁。
5. **结构化纪律**：本轮必须调用 `group_react` 恰好一次；仅公开 `message` 及显式提交的 `attachment_ids`（`pass=true` 时忽略）；不要在正文里写「我 PASS / 我不发言」之类元话术；发言时 `message` 自包含（结论 + 文件指针）；有依据的同意 / 反对 / 补充 / 提问才算贡献。
6. **第一人称发言**：用「我」直接说内容；MUST NOT 在 `message` 开头写自己的名字或「某某：」「某某（作者本人）：」「作为某某，我…」这类归属标签；公开行由系统自动署名；引用别人可用「甲说…」，说自己一律用「我」。
7. **不替其它成员发言**：公开回复只代表你自己，不要替其它成员发言或编造他们的观点；不要抢答点名其它成员的问题；**可以**引用、回应、反驳别人实际说过的话（这是实质贡献，不是替发言）；不要模拟多个成员的对话。
8. **对象未出现先等待**：如果被要求评价/回应/处理的对象尚未出现（别人还没讲笑话、还没给方案、还没贴正文），返回 `pass=true` 等待它出现；MUST NOT 凭空编造对象、假装读了不存在的文件、自己造一份再评。该纪律优先于名点识别：即使点名的是你，对象未出现也先 `pass=true`。

`kGroupMustRespondPrompt` MUST 说明用户点名了该成员、本轮必须给出实质回应，并指示调用 `group_react {pass: false, message: "..."}`；它 SHALL NOT 包含「没有话说就 pass=true」这类沉默授权；**本 change 不修改它的必应口径**。它 SHALL 要求：对象还没出现时如实说「还没看到 X，请 X 先给出」，MUST NOT 编造对象或假装读过不存在的文件。

**关闭态纯 speaker（无 @）的普通轮 SHALL NOT 追加这两段、也不注入 `group_react`**；单会话与其它非反应普通轮同样不追加。安静态的 `@mention` 强制轮 SHALL 追加 `kGroupMustRespondPrompt`（并做结构化判定防漏），它是「被点名轮」而不是普通轮。两段常量 SHALL 有逐字断言（测试断言常量全文实际出现在请求的系统提示词里），且断言默认沉默、few-shot 情形、`group_react`、「正文不要写元话术」与名点识别纪律都在常量里。

#### Scenario: 自愿轮提示词逐字含默认沉默与 group_react

- **WHEN** 一个开启态自愿反应轮的请求被捕获
- **THEN** 它的系统提示词包含 `kGroupReactionPrompt` 全文（沉默是常态、发言是例外、多数轮 `pass=true`、`pass=true` 不是失败、非说不可的新信息、3–4 个 pass=true 情形、相关性门槛、必须调用 `group_react`、只公开交卷正文和显式提交的图片或视频、正文不要写元话术）

#### Scenario: 提示词含名点识别纪律

- **WHEN** 检查 `kGroupReactionPrompt` 常量全文
- **THEN** 其中逐字包含「点名**其他成员**时除非有实质补充否则 `pass=true`」「点名的是**你**时应当回应」「`pass=false` 给出实质内容」等表述

#### Scenario: 反应提示词含不替别人发言纪律

- **WHEN** 检查 `kGroupReactionPrompt` 常量全文
- **THEN** 其中逐字包含「只代表你自己」「不要替其它成员发言」「编造他们的观点」「不要抢答点名其它成员的问题」「可以引用、回应、反驳别人实际说过的话」「不要模拟多个成员的对话」

#### Scenario: 反应提示词含第一人称纪律

- **WHEN** 检查 `kGroupReactionPrompt` 与 `kGroupMustRespondPrompt` 常量全文
- **THEN** 两者都逐字包含「第一人称」「开头写自己的名字」「归属标签」「系统自动署名」，且 `message` 由系统自动署名、不需要模型自己写名字

#### Scenario: 评价对象未出现时等待而不编造

- **WHEN** 自发反应开启，用户发送「丙讲个笑话，甲和乙评价一下」，丙还没有公开讲笑话
- **THEN** 甲、乙应当 `pass=true` 等待；它们 MUST NOT 凭空编造一个笑话来评价、MUST NOT 引用不存在的文件；等丙的公开笑话出现后，后续轮再评价丙实际讲的那段

#### Scenario: 强制轮遇到对象不存在

- **WHEN** 用户 `@乙` 要求评价，但被评价的对象还没出现
- **THEN** 乙必须回应，但回应内容是如实说「还没看到 X，请 X 先给出」，不得编造对象或假装读过不存在的文件

#### Scenario: 必应轮提示词要求 group_react pass=false

- **WHEN** 一个开启态 speaker 强制轮或 `@mention` 强制轮被捕获
- **THEN** 它的系统提示词包含 `kGroupMustRespondPrompt` 全文，指示 `group_react {pass: false, message}`，且不含「没有话说就 pass=true」这类许可

#### Scenario: 普通轮不追加反应提示词

- **WHEN** 捕获单会话轮、关闭态纯 speaker 轮（无 `@mention`）或其它非反应轮的系统提示词
- **THEN** 其中不含 `kGroupReactionPrompt` 或 `kGroupMustRespondPrompt`，也不含 `group_react` 工具定义

#### Scenario: 成员角色说明仍在

- **WHEN** 捕获任一成员轮（含反应轮）的系统提示词
- **THEN** 其中仍包含 `kGroupMemberRolePrompt` 全文（反应提示词是追加，不是替换）

### Requirement: group_route 合并轮工具与危险区守卫

`group_route` SHALL 是**合并轮的终态控制工具**（与 `group_react` 同口径的终态工具）：只在群主合并轮作为控制工具注入 `toolsJson`，MUST NOT 进入 `ToolCatalog`、MUST NOT 进入模板工具清单、MUST NOT 写 tool 行、MUST NOT 产生工具活动卡片；模型调用它即本轮终点。

**工具契约（三必填）**：名字 `group_route`；`input_schema` 为对象，必填 `pass`（boolean）/ `message`（string）/ `members`（string[]），可选 `attachment_ids`（string[]）。`pass`/`message` 与显式提交的合法图片或视频是群主**自己作为普通成员**的反应（`pass=true` 忽略正文与附件；`pass=false` 且正文或合法附件非空 ⇒ 公开回复；`pass=false` 且正文和附件均空 按既有 `empty` 口径）；`members` 是**有序**（= 起跑优先级）的显示名数组，与未移除成员显示名**空白不敏感匹配**（两侧去掉全部空白后相等即命中，按名单**规范名**收敛），重复按规范名去重，`members: []` 合法。**包含群主自己的规范名 ⇒ MUST 剔除并写一行核心日志**（群主说不说只由 `pass` 决定）。结论 MUST 只来自该工具的参数，MUST NOT 解析正文。

**群主轮工具面**：群主合并轮的 `toolsJson` SHALL 含该成员**生效工具** + `group_route`，且 MUST NOT 注入 `group_react`（本轮的终态控制工具是 `group_route`）。普通成员轮的 `group_react` 工具面与提示词逐字不变。`group_route` 调用**恰好一次**：多次 / 形状非法 / 未知名字 ⇒ 该次调用收 `is_error` `tool_result`（极简一行，含原因 + 名单 + 重调），与纯文本提醒共用步骤纠正预算。纯文本轮追加「请以 group_route 收尾。」；仅含普通工具的工作轮先执行并回投结果。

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

- **WHEN** 群主合并轮返回纯文本、没有调用任何工具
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
- **THEN** 外部成员的反应轮 SHALL 通过 MCP 工具 `group_react` 表达沉默/发言（见「作为 MCP server 的 group_react 桥」），语义与内置完全一致：`pass=true` ⇒ 不写公开行；`pass=false` 且正文或合法附件非空 ⇒ 公开交卷正文与所选图片或视频；两者均空 ⇒ `empty` / `forced_empty`；强制轮 `pass=true` ⇒ `forced_pass`；交卷 SHALL 遵守同一有界预算，非法调用回一行 isError 结果，缺交卷时的私有提醒为「请以 group_react 收尾。」。最终公开行 SHALL 存交卷正文与已核准的公开图片或视频引用、`author` 为该成员 id、`visibility=public`；思考与工具过程 SHALL 落 `private-to-author` 行。MUST NOT 回退到文本 `[PASS]` 匹配。

#### Scenario: 外部成员详情与生效值
- **WHEN** 用户查询群列表、查看成员或编辑覆盖
- **THEN** **界面（覆盖既有「成员卡必须有占用环」「成员视图按快照显示」的适用范围）**：外部成员的成员卡 MUST NOT 画占用环（紧凑环与完整环都不画），SHALL 显示可读的「外部」徽标（文本，非仅颜色）；工作状态徽标照旧。`group.view` 对外部成员 MUST NOT 返回用历史拼的假快照，也 MUST NOT 复用「本次运行内没发过言」的文案；它 SHALL 返回外部占位（`external: true` 与一段可读说明：上下文由外部 harness 原生 thread 管理、本视图不显示占用环、thread 丢失后更早的 native 历史不可恢复）。`group.list` 的成员 `effective` 对外部成员 SHALL 给 `{providerKind, model, thinkingEffort}` 一类可读字段，MUST NOT 声称它使用本产品的工具清单或窗口；成员编辑面板的「生效结果」对外部成员 MUST NOT 渲染本产品的工具清单/思考模式，SHALL 改为显示 provider 类型、模型、思考强度与一句「工具由外部 harness 自带」。

#### Scenario: 覆盖层与成员释放
- **WHEN** 用户调整成员覆盖或销毁成员实例
- **THEN** 外部成员的覆盖层 SHALL 应用「提示词追加」「思考强度」与「`tools` 子集」三项，与内置成员同语义（2026-12-05 用户裁定；`tools` 子集收窄该成员经 MCP 桥暴露的应用工具面）；成员编辑面板 SHALL 对外部成员提供该控件。移除外部成员、删除组、删除会话与应用停机 SHALL 按实例生命周期回收其外部进程（见 `external-harness-agent`），MUST NOT 留下孤儿。

#### Scenario: 任命与主持
- **WHEN** 群主变更或进入群主合并轮
- **THEN** 外部成员可担任群主。`group.update {ownerMemberId}` 对外部成员与内置成员**同语义**接受。外部群主的合并轮 SHALL 由其 runner 执行：turn 输入带路由纪律与群名册，`group_route` 经 MCP 桥交卷（三项必填与可选附件字段的 schema 与内置逐字一致；交卷纪律与 `group_react` 同款——闩锁 / `isError` 一行 / 有界纠正，提醒句为「请以 group_route 收尾。」）；自我提名过滤、空白不敏感名单匹配、波次屏障、预算计次全部复用 `group_service` 既有逻辑，MUST NOT 因群主是外部成员而特判或跳过。群主选择入口 SHALL 对外部成员照常可选。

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

- **WHEN** 外部成员一个 turn 结束时没有合法 `group_react` 交卷，随后在提醒 turn 里交卷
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

### Requirement: 成员可以随公开发言分享自己的生成图

成员视图 SHALL 展示本成员调用生成的图片和视频。总视图沿用工具活动折叠摘要，只在成员显式随公开发言提交合法生成附件引用时展示成品。`group_react` 和群主的 `group_route` SHALL 支持相同的可选附件引用列表 `attachment_ids: string[]`（省略等价于空列表）。宿主 SHALL 按群与成员验证归属并持久化公开附件关联；省略列表时保持原交卷语义。

#### Scenario: 两个成员交错出图

- **WHEN** 普通网关成员和 Codex 成员交错完成生成，甲随公开发言提交自己的图片，乙沉默
- **THEN** 总视图在甲的发言上展示甲的图，乙的图只在乙的成员视图可见；重新打开群后归属、顺序和可见范围保持一致

#### Scenario: 群主分享图片并分派任务

- **WHEN** 群主用有效的公开发言和自己的附件引用提交路由，同时点名一个成员
- **THEN** 公开发言展示图片并按原规则触发被点名成员；后续成员收到公开图片引用，有视觉能力且启用了 read_image 的成员可主动读取

#### Scenario: 非法引用和沉默不会泄露图片

- **WHEN** 成员在 `attachment_ids` 中填入别群、别人的私有附件或文件路径，或本轮只沉默
- **THEN** 非法引用返回可纠正的交卷错误，沉默按原协议处理，两种情况都不产生公开图片

#### Scenario: 直接在群发言中附本机图片

- **WHEN** 具有本机文件读取能力的成员或群主在公开正文中使用 Markdown 图片或链接指向可读取的本机图片，包括工作区之外的文件
- **THEN** 宿主校验图片字节，保存归属于该成员的附件，并在链接原位置展示；原文件移动后仍可回放，代码示例保持字面含义

#### Scenario: 仅交图片也可以回复

- **WHEN** 自愿成员、被点名的成员或群主以 `pass=false, message=""` 交卷，并显式提交至少一个合法图片 ID
- **THEN** 该步为 `replied`，产生一个带作者和图片的公开序号；正文与附件均空才按原规则记空回复。群主的成员名单独立生效

#### Scenario: 沉默优先于附件

- **WHEN** 成员或群主以 `pass=true` 提交正文和附件列表
- **THEN** 两者都被忽略，不解析或公开图片或视频；群主的合法派单照常生效

#### Scenario: 公开提交的原子性

- **WHEN** `pass=false` 的附件列表混有合法和无权公开的 ID
- **THEN** 整次交卷可纠正，公开行、附件关联及本次群主派单均未提交；修正后一次生效

#### Scenario: 成员或群主只分享视频

- **WHEN** 该成员通过 group_react 或 group_route 以 pass=false 提交自己的有效视频附件 ID，正文为空
- **THEN** 公开一次可播放的视频回复，重开仍可定位。pass=true 时忽略附件。混合图片和视频时任何非法引用都使整次提交失败，不能泄露其他成员的附件

### Requirement: 生成附件在读取时遵守视图可见性

宿主 SHALL 按已绑定的运行身份与当前会话核验读取。私有图片和视频仅供作者的成员视图和相应成员运行读取，群总视图和其他成员只能凭本群已提交的公开消息关联读取。桌面用户可照常切换成员视图查看该成员过程。生成附件 SHALL 使用不暴露路径的 ID 和受控存储；预览、上下文重放和后续引用 SHALL 走同一可见性检查。通用路径附件读取入口 MUST NOT 返回生成图片或视频私有存储中的字节。

#### Scenario: 已知私图 ID 也须检查读权限

- **WHEN** 甲生成图片但尚未公开，乙拿到其 ID 并通过附件读取、后续上下文引用或伪造请求成员字段尝试使用
- **THEN** 甲的成员视图可查看，乙和群总视图均取不到字节或路径；通过普通附件路径读取同一文件也被拒绝

#### Scenario: 权限来自已提交的公开消息

- **WHEN** 甲公开该图，群会话随后重开
- **THEN** 本群成员与总视图可按该公开消息读取同一成品；其他群持有同一 ID 仍被拒绝，甲的私有调用参数仍仅在成员视图中可见
