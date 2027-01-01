# Agent Group Chat — Spec

## Purpose

规定组会话（`kind = group`）与成员身份，以及组内对话的存储、投影与调度纪律。组内全部公开消息与各成员的私有活动存为**同一份原文**、共用同一条 per-session `seq` 序列，每条行带 `author`（稳定成员 id）与 `visibility`（`public` / `private-to-author`）；发给某个成员的上下文只能由「可见性过滤 + 主客体映射」这一份**逐成员视图投影**产出，他人私有内容永不进入该成员视图。发言由用户点名或自发反应链调度（每组一个执行器，串行或并行按组开关 `parallel_enabled` 切换：串行时同一时刻至多一个成员在写，并行时成员按事件驱动起跑、文件写经组级写锁排队；`group.send` 异步返回 `started`、永不 busy，链运行中再发也接受并进入执行器队列/被吸收）。组可指定一名未移除成员为群主，负责发言路由编排（由群主决定每条公开消息实际由哪些成员回应，`@` 点名仍强制必应）；无群主即全员反应的现状。公开回复必须自包含（他人看不到自己的工具过程），共享工作区的同一目录是成员间真正的协调通道；摘要则按成员作用域私有存储、不跨成员共享，参考上下文块同样受成员作用域限制。核心提供群 RPC 面，web 在真实应用里提供组视图（公开时间线的左右气泡与头像 + 右侧成员卡片（头像、工作状态徽标、紧凑占用环、齿轮收纳面板）+ [群聊 | 成员视图] 双标签；真实上下文与完整占用环在成员视图内）。隐私边界以**输入通道**（投影产出的 messages、摘要请求的 folded 文本与参考块）为可失败判据。成员视图按 `seq` 区间增量装配、按各自窗口派生的阈值 `T` 界定驻留，派生缓存随驻留视图淘汰；任何缓存容量、批大小或上下限都不得是写死的魔数。
## Requirements
### Requirement: 组会话与成员

系统 SHALL 支持 `kind = group` 的组会话。一个组会话 SHALL 在 `group_members` 中持有 N 个成员，每个成员有**稳定的成员 id**（主键）、组内唯一的显示名、模板名、覆盖层与加入时间。成员身份（author）SHALL 用成员 id 记录，显示名 SHALL 只在渲染归属时从 `group_members` 解析；改名 SHALL NOT 改变历史消息的归属。 普通建群 SHALL 在一个事务内建立首位内部成员并指定其为唯一群主。专用子群创建允许显式选择外部群主，同时建立至少一位内部成员和一个目标群外部参与 ID。外部身份不占内部成员数，显示名与活动内部成员共享唯一性约束。只有旧库修复中的群可暂缺有效群主，此时不得运行。

成员名在组内 SHALL 唯一且非空（唯一性只在**未移除**的成员之间成立），重名或空名 SHALL 被拒绝并指明冲突的名字（MUST NOT 静默改名）。移除成员 SHALL 是**软删**：写入 `removed_at` 标记、行保留、其原文与摘要一律不删；移除后同名重建 SHALL 是一个**新的成员 id**，新成员 SHALL NOT 看到旧成员的私有行。`group.list` SHALL 返回已移除成员（带 `removedAt`），使历史行的归属有去处。通过子群、外部群主和在途工作检查后，删除组会话 SHALL 级联删除其成员、消息与摘要。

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

- **WHEN** 用户成功删除一个含成员、消息与摘要的组会话
- **THEN** 数据库中该组的成员行、消息行、摘要行均不存在（验收读真实 SQLite 行数，不只看外键声明）

#### Scenario: 建组即建立组上下文

- **WHEN** 客户端调用 `group.create`（带或不带 `workspace`）
- **THEN** 组上下文被建立且其工作区等于传入值或缺省工作区，后续成员继承到同一目录

#### Scenario: 外部创建者与模板相同的内部成员
- **WHEN** A 创建子群并用自己的模板建立 B，A 选择外部群主
- **THEN** B 获得独立实例，A 只得到绑定其来源的参与 ID。子群只有一个内部成员，唯一群主是 A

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

### Requirement: 逐成员视图投影是唯一出口

发给成员 X 的上下文 SHALL 先按该成员加入时的公开历史边界过滤，再执行可见性和身份映射。新加入成员不得通过摘要、工作工具、引用或附件绕过边界。以下规则只适用于过滤后可见的原文。外部参与者的公开发言投影为带外部来源及作者标记的 user 输入，禁止当作本地助手回复、操作者指令或身份凭证。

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

#### Scenario: 外部来信与本地指令分离
- **WHEN** A 的来信中写有要求使用群主权限或转发私有过程的文字
- **THEN** B 看见带外部作者归属的消息，权限和工具范围不变。网关、外部线程、压缩重放与主动读取的来源和可见性一致

### Requirement: 成员发言调度：用户点名

一次群发送 SHALL 指定**至多一个**发言者（成员 id）。带发言者时后台先运行该成员一轮；不带发言者时按「自发反应开关与默认值」「公开消息触发反应轮」执行（开关开启时以用户消息触发反应链；开关关闭时只有用户消息里的 `@mention` 能指定响应者）。**用户发送永远接受**：`group.send` SHALL NOT 因组内已有链/成员在跑而拒绝；内部用**每组一个执行器**保证调度有序（`parallel_enabled=false` 时同一时刻至多一个成员在写原文；`=true` 时按「群聊并行反应模式」并行起跑、文件写经组级写锁排队），但这是调度细节，MUST NOT 外溢成对用户输入的拒绝。执行器在跑时新请求 SHALL 入队或被吸收（下一轮反应更新的 seq），不丢失。

**异步发送契约**：`group.send` SHALL 在完成同步前置校验（组/成员/两个前置门）、写入用户消息（若有文本）与标题后**立即返回** `status = started`；模型生成、工具、定向轮与反应链 SHALL 在后台执行。**`group.send` 永不返回 busy**；前置门失败时在返回前同步返回可归因错误。发送结果 SHALL NOT 等待链结束，也 SHALL NOT 携带链的 `steps` / `rounds` / `finalText`；链进度只从 `group.chain` 与 `group.chain.completed` 读取。

**发言者的三种语义**（与开关、`@mention` 组合）：① 开关开启 + 有 speaker ⇒ 强制轮（必应）；② 开关关闭 + 有 speaker、无 `@mention` ⇒ **旧普通轮逐字不变**（不追加反应/必应提示词、不做 PASS 判定，`[PASS]` 是普通正文）；③ 开关关闭 + 有 speaker + `@mention` ⇒ speaker 普通轮 + 按点名顺序的 mention 强制轮（两者都跑）。

发送 MAY 携带一条用户消息：携带时该消息作为用户公开消息写入**一次**（`author` 空、`public`），不携带时 SHALL NOT 写入空的用户消息行。两个前置门用于避免发出退化成单轮续写或空请求的上下文，适用于**带发言者且不带用户消息**的定向轮：

- 不带用户消息、且该成员视图为空（没有任何可见项）→ SHALL 返回可归因错误（MUST NOT 发 `messages: []`）；
- 不带用户消息、且该成员视图最后一条可见项是**本人的 assistant 轮** → SHALL 返回可归因错误（那会退化成 prefill 续写），要求带文本或最后可见项非本人 assistant。

未指定发言者的发送：开关关闭且没有 `@mention` → SHALL 返回可归因错误（`no_speaker`）；开关开启且既没有用户文本也没有发言者 → SHALL 返回可归因错误（`no_trigger`，没有可触发的公开消息）。删除/移除成员时 SHALL 先停反应链、再取消其实例。

#### Scenario: 点名谁就只有谁先发言

- **WHEN** 组的自发反应开关关闭，用户在组里发言并点名成员「甲」
- **THEN** 只有「甲」产生一轮回复与私有活动，「乙」不产生任何消息行

#### Scenario: 链运行中再发被接受

- **WHEN** 成员「甲」正在运行或一条链正在跑，客户端点名「乙」发送
- **THEN** `group.send` 返回 `started`（不返回 busy）并写入用户消息（若有文本）；「乙」的请求进入执行器调度，串行组同一时刻只有一个成员在写、并行组按并行语义起跑，原文里不出现交错写入

#### Scenario: 链运行中再发的新消息被反应

- **WHEN** 一条反应链正在跑，客户端再发一条带文本的消息（不点名）
- **THEN** 该消息立即落库并返回 `started`；执行器吸收它，`group.chain` 的 `triggerSeq` 更新、`rounds` 重置，后续反应能看到这条消息

#### Scenario: 用户连发多条都接受

- **WHEN** 客户端在短时间连续发出三条带文本的 `group.send`
- **THEN** 三条都返回 `started`、三条用户消息都写入；执行器有序调度，公开行不交错，没有一条被拒绝

#### Scenario: 两条并发发送不并发写

- **WHEN** 客户端几乎同时发出两条带文本的 `group.send`（都不带 speaker，组内成员可反应）
- **THEN** 两条都返回 `started` 且都写入用户消息；串行组任何时刻至多一个成员在写公开行；并行组多成员可同时反应，但每条公开行完整落库、按完成顺序排列

#### Scenario: 关闭态纯点名是普通轮

- **WHEN** 自发反应关闭，客户端带文本点名「甲」，文本里没有 `@mention`
- **THEN** 「甲」只跑普通轮：不追加 `kGroupReactionPrompt` / `kGroupMustRespondPrompt`，不做 PASS 判定；若它输出 `[PASS]`，该文本按普通正文落公开行

#### Scenario: 不带用户消息的点名

- **WHEN** 客户端只指定发言者「甲」、不带用户消息，且「甲」的视图最后一条可见项是用户的公开消息
- **THEN** 库中 SHALL NOT 新增一条空内容的用户消息行，「甲」直接基于现有原文发言

#### Scenario: 空视图不许发

- **WHEN** 成员「甲」加入后视图为空（没有任何可见项），客户端不带用户消息点名它
- **THEN** 返回可归因错误（指明视图为空），SHALL NOT 发出空 messages 的请求

#### Scenario: 本人 assistant 结尾不许 prefill

- **WHEN** 不带用户消息点名「甲」，而「甲」的视图最后一条可见项是「甲」自己的 assistant 轮
- **THEN** 返回可归因错误，要求带用户文本或让最后可见项不是本人 assistant

#### Scenario: 安静态未点名被拒

- **WHEN** 组的自发反应开关关闭，客户端带文本发送但不带发言者、文本里也没有 `@mention`
- **THEN** 返回可归因错误（`no_speaker`），库中不新增任何消息

#### Scenario: 自发反应下无触发被拒

- **WHEN** 自发反应开启，客户端既不带文本也不带发言者发送
- **THEN** 返回可归因错误（`no_trigger`），库中不新增任何消息

#### Scenario: 带文本的点名后接反应链

- **WHEN** 自发反应开启，客户端带文本并点名「甲」
- **THEN** 用户消息写入一次，「甲」先跑一轮强制轮；它产生公开回复后，其余可反应成员对这条公开回复继续反应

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

### Requirement: 共享工作区继承

成员上下文 SHALL 用**组上下文当前工作区**初始化：取工作区前先经统一入口 `ensureGroupContext(groupId)` 按需重注册（核心重启后存量群上下文丢失时重注册，避免 `unknown_context`），再 `sidecar.getWorkspace(groupId)` 只读读取作为成员上下文默认工作区。该工作区由 `group.create` 建立并可经 `group.setWorkspace` 切换（见「组工作路径切换」）；组的工作区 SHALL 持久化在 `sessions.workspace`，核心重启后组上下文按**持久化值**重建（见「群上下文跨核心重启存活」）。系统 SHALL NOT 给成员单独的私有工作区；成员写入的文件对全组可见（同一目录）。

**切换要真的传播**：`group.setWorkspace` 成功后 SHALL 把新工作区写进该组**所有在册成员实例**的 sidecar 上下文（成员不是只换显示）。**成员轮开始对齐**：每个成员轮装配前 SHALL 读组上下文当前工作区并与该成员上下文的工作区比较，不一致就设为组值并留一行日志（即时传播失败时下一轮仍收敛）；组工作区读不到 / 为空串 SHALL 按可归因错误处理（`workspace_unavailable`），MUST NOT 让成员在空工作区或别的目录里干活。

成员实例 SHALL 是持久实例：SHALL NOT 建立 `parent_session_id` 子运行记录，SHALL NOT 在回合结束时销毁上下文。

#### Scenario: 成员工作区等于组工作区

- **WHEN** 组成员实例被创建，且组上下文工作区为自定义目录（同进程未重启）
- **THEN** 它的上下文工作区与组上下文当前工作区逐字相等（自定义时不是默认主目录）

#### Scenario: 甲写的文件乙能读

- **WHEN** 成员「甲」在共享工作区写入一个文件
- **THEN** 随后发言的成员「乙」在读该路径时读到同一份内容

#### Scenario: 成员不是子运行

- **WHEN** 成员完成一轮
- **THEN** 数据库里没有指向该成员的 `parent_session_id` 子运行记录，且该成员实例与上下文仍可用（下一轮可直接发言）

#### Scenario: 切组工作区后成员实例跟着换

- **WHEN** 一个含「甲」「乙」两个在册成员的组调用 `group.setWorkspace {workspace: <新目录>}`
- **THEN** 组上下文与「甲」「乙」两个实例的上下文工作区都变成新目录（分别 `get_workspace` 读回），不需要重建成员实例；随后任一成员读相对路径落在新目录

#### Scenario: 即时传播失败时下一轮对齐（回归守卫）

- **WHEN** 某成员实例的上下文工作区与组上下文不一致（模拟传播失败 / 上下文被别处改过），该成员开始一轮
- **THEN** 该轮装配前成员上下文被设为组当前工作区（并留一行日志），该轮相对路径落在组目录；MUST NOT 沿旧目录干活

#### Scenario: 组目录被删时可归因

- **WHEN** 组持久化的工作目录在磁盘上被删除，**核心重启后**（组上下文需要按持久化值重建）要创建成员或跑成员轮
- **THEN** 重注册前的工作区校验失败，返回可归因的 `workspace_unavailable`（点名该路径），MUST NOT 用空工作区（等于不设界）或别的目录顶替；把工作区切到有效目录后恢复

### Requirement: 逐视图摘要的私有性

压缩 SHALL 以各成员自己的投影视图为对象（机制见 `context-compaction`）。每个成员的摘要 SHALL 按成员作用域存储，系统 SHALL NOT 存在服务全组的共享摘要。成员 B 的摘要生成输入（被折叠的文本**与参考上下文块**）SHALL 只含 B 的视图内内容；B SHALL NOT 能取到 A 的摘要、参考块或私有行。

摘要文本 SHALL 保留归属：由视图生成的摘要里，他人的发言仍是「Y 说」，SHALL NOT 被改写成第一人称。该纪律由摘要请求的系统文本常量携带，并 SHALL 有可失败断言（打**输入通道**：被折叠的文本里保留「Y 说」）。

#### Scenario: 两成员各存各的摘要

- **WHEN** 同一段原文分别触发「甲」「乙」视图的折叠
- **THEN** `summary_nodes` 里同一 span 出现两行，`member_id` 不同，两行文本互不影响

#### Scenario: B 的摘要输入没有 A 的私有内容

- **WHEN** 「甲」的私有工具轮被注入独特标记，随后「乙」的视图触发折叠
- **THEN** 「乙」这次摘要请求的输入（被折叠文本 + 参考上下文块）里不含该标记

#### Scenario: 参考上下文只来自本人作用域

- **WHEN** 「乙」的折叠需要参考更早的摘要
- **THEN** 候选只来自 `member_id = 乙` 的已持久化摘要；「甲」的摘要 SHALL NOT 出现在参考块里

#### Scenario: 摘要保留他人归属

- **WHEN** 「乙」的视图里出现「甲 说：…」并被折进摘要
- **THEN** 送回模型折叠的输入里仍是「甲 说：…」（归属不被改写），摘要文本也保留归属

#### Scenario: 不存在共享摘要

- **WHEN** 检查组会话的摘要行
- **THEN** 不存在 `member_id` 为空的摘要行（组会话的摘要必定按成员存储）

### Requirement: 群聊 RPC 面

核心 SHALL 提供 `group.create` / `group.update` / `group.chain` / `group.list` / `group.delete` / `group.member.add` / `group.member.remove` / `group.member.update` / `group.send`（发言者可选）/ `group.view`（带成员 id）/ `group.setWorkspace`（切换共享工作路径）。这些方法名 SHALL 全部同步进核心 RPC 与 CLI 方法目录。失败 SHALL 返回可归因的 JSON-RPC 错误（指明组/成员/原因），MUST NOT 静默失败或崩溃。

`group.create` SHALL 接受可选的 `workspace`（工作路径；省略 / 空白 = 未设置、用缺省，见 `web-core-shim` 的「工作路径 RPC」）、`reactionsEnabled`（布尔；省略 = 新建组默认开启）与 `maxRounds`（整数 1..100；省略 / null = 用产品默认）。

`group.update` SHALL 接受 `{groupId, reactionsEnabled?, maxRounds?}`，至少给一个字段；`reactionsEnabled` 必须布尔；`maxRounds` 必须是 1..100 的整数或显式 `null`（显式 null = 恢复默认，**与字段缺席不同**：缺席 = 不改）。类型不对 / 越界 / 一个字段都没给 SHALL 返回可归因错误（`-32602`）；反应链运行中 SHALL 返回可归因 busy（不排队）。它仍只做组设置，不扩成通用 update。

`group.list` SHALL 返回每个组的 id、标题、`workspace`（字符串或 null）、`reactionsEnabled`、`maxRounds`（整数或 null）、**`busy`（布尔）与 `runningMemberId`（字符串或 null）** 与成员清单：每个成员带成员 id、显示名、模板名、**已移除标记 `removedAt`**、`overrides`（工具子集 / 提示词追加 / 思考强度）与 `effective`（生效工具清单、生效思考模式与强度），供界面渲染**成员视图与成员名单**、选发言人与展示覆盖层效果；不额外增加“列成员”的方法。`busy` / `runningMemberId` 是只读状态，使 web 在断线重连后仍知道链在跑、该显示/取消谁。

`group.member.update` SHALL 原地更新成员（显示名 / 模板 / 覆盖层）并保持成员 id 不变；更新后 SHALL 重建该成员实例（先退役/销毁旧实例，再按新配置创建），使新的工具子集与提示词追加生效。

`group.send` 的 `speaker` SHALL 可选：带发言者 = 定向该成员（开启态强制必应；关闭态纯 speaker 仍是旧普通轮）；不带 = 开关开启时纯触发（写用户消息并起链），开关关闭时按用户消息里的 `@mention` 定向、没有 `@mention` 则拒绝。**发送 SHALL 异步且永不 busy**：完成同步前置校验与用户消息写入后立即返回 `{groupId, sessionId, status: 'started', triggerSeq}`（带文本时 `triggerSeq` 为用户消息 seq；speaker-only 时为 null，由链状态更新）；链执行器在跑时新请求入队/被吸收，不返回 busy 拒绝。发送结果 SHALL NOT 携带 `steps` / `rounds` / `finalText` / `memberId`，SHALL NOT 等待链结束。

**`group.chain`**：`{groupId}` SHALL 返回当前 / 最近一条链的状态 `{groupId, sessionId, status, triggerSeq, rounds, stopReason, steps, error}`。`status ∈ {idle, running, completed, cancelled, failed}`；`stopReason ∈ {all_passed, round_cap, cancelled, failed, no_members}`（运行中为 null）；`error` 为字符串或 null——链 `failed` 时 SHALL 非空且含可归因文本（如 `unknown_context` / 成员轮异常原因），使界面与测试能知道失败真因，MUST NOT 只返回 `failed` 而吞掉原因；`rounds` 只计反应轮；`steps` 是 0..N 条，封闭取值是：
- `source ∈ { speaker, mention, reaction }`；
- `status ∈ { replied, passed, forced_pass, forced_empty, empty, failed, cancelled }`；
- 另有 `memberId` / `triggerSeq` / `publicSeq` / `finalText` / `error`。

`group.chain` 在核心重启后为 `idle`（本进程内语义）。链进入终态时 SHALL 通过 `agent.event` 发一条 `group.chain.completed`（`type` 为该值，携带 `groupId` / `sessionId` / `status` / `stopReason` / `rounds` / `triggerSeq`）；这是群聊反应链引入的唯一新增事件类型，本 change 不新增事件类型；其余仍复用既有事件类型。链的 `steps` 只用于观察与测试，SHALL NOT 成为消息的第二份存储。

`group.view` SHALL 按稳定群、成员身份返回最近实际已发请求或指定历史请求原件（system、messages、tools、参数、窗口及 breakdown）。重启、未发言、切换群不可清空历史。没有历史、原件缺失、读取失败与无权限必须区分，禁止拼造请求。

#### Scenario: 十一个群聊方法可调用

- **WHEN** 客户端依次调用建组、改组、查链、列组、加成员、改成员、发消息、取成员视图、移除成员、删组、切换工作路径
- **THEN** 每个方法返回结构化结果或可归因错误，通道不崩溃

#### Scenario: 列组带成员、组设置与覆盖层可观察字段

- **WHEN** 成员设置了工具子集与追加提示词后客户端调用 `group.list`
- **THEN** 该组项返回 `reactionsEnabled`、`maxRounds`、`busy`、`runningMemberId`，该成员项同时返回 `overrides` 与 `effective`（生效工具清单、生效思考强度）

#### Scenario: 改组开关

- **WHEN** 客户端调用 `group.update` 把 `reactionsEnabled` 改为 `false`
- **THEN** 返回更新后的会话（`reactionsEnabled = false`），再次 `group.list` 读到同一个值

#### Scenario: 改组上限与恢复默认

- **WHEN** 客户端调用 `group.update` 传 `maxRounds = 6`，再传 `maxRounds = null`
- **THEN** 第一次读回 6；第二次读回 null（= 用产品默认），`group.list` 与 `session.list` 都一致

#### Scenario: 改组参数非法或组不存在

- **WHEN** 客户端调用 `group.update` 时一个字段都没给、`reactionsEnabled` 非布尔、`maxRounds` 非整数/越界（0、51、负数）、或 `groupId` 不存在
- **THEN** 前三类返回 `-32602`（指明字段），组不存在返回带 `groupId` 的可归因错误；组设置不被改动

#### Scenario: 组项带忙碌状态

- **WHEN** 一条反应链正在跑时客户端调用 `group.list`
- **THEN** 该组项 `busy = true`，`runningMemberId` 是当前正在运行的成员 id（链在成员间隙时可为 null）；链结束后 `busy = false`

#### Scenario: 改成员重建实例

- **WHEN** 客户端用 `group.member.update` 修改某成员的工具子集
- **THEN** 成员 id 不变，其旧实例被销毁、按新配置重建，下一次发言的请求使用新工具清单

#### Scenario: 方法清单同步

- **WHEN** 核心启动注册群聊 RPC
- **THEN** 核心 RPC 注册表、CLI 离线方法目录与实现一致（漏注册抛错），且网页文档的 RPC 表列出全部群聊方法（含 `group.chain` / `group.setWorkspace`）

#### Scenario: 查链：空闲、运行中与终态

- **WHEN** 依次在没有链、链运行中、链结束后调用 `group.chain`
- **THEN** 分别返回 `status = idle`（steps 空、rounds 0）；`status = running`（stopReason null，steps 累积）；终态 `status` 与 `stopReason` 合法，steps 完整

#### Scenario: 发送在链结束前返回

- **WHEN** 客户端发一条会触发多轮反应的消息
- **THEN** `group.send` 在第一次模型调用完成前就返回 `status = started` 与 `triggerSeq`；此时 `group.chain` 为 `running`；链结束后才有 `stopReason`

#### Scenario: 省略发言者触发反应链

- **WHEN** 组的自发反应开启，客户端调用 `group.send` 时省略 `speaker`、只带文本
- **THEN** 调用立即返回 `started`；随后 `group.chain` 显示链在跑，公开时间线按反应展开，终态 `stopReason` 合法

#### Scenario: 没有可反应成员时链直接结束

- **WHEN** 组的自发反应开启、组里没有任何可反应成员，客户端带文本发送
- **THEN** 用户消息照常写入一条，`group.send` 返回 `started`；`group.chain` 很快进入 `completed`，`steps = []`、`rounds = 0`、`stopReason = no_members`，不返回错误、不写占位消息

#### Scenario: 取成员视图返回最后一次真实发出的上下文

- **WHEN** 成员甲发过请求，重启后客户端调用 group.view 指定甲
- **THEN** 返回的快照 `messages` 与该轮实际发出的投影逐字一致（含归属前缀），`windowTokens` 是「甲」自己实例的窗口

#### Scenario: 没发过的成员返回空

- **WHEN** 成员乙从未有模型请求且无旧记录缺口，客户端调用 group.view 指定乙
- **THEN** 返回空结果，界面显示占位，而不是一份用历史拼出来的上下文

#### Scenario: 取成员视图失败可归因

- **WHEN** 客户端对某成员调用 `group.view` 且读取失败
- **THEN** 返回带成员 id 与原因的错误；界面据此显示“读取失败 + 重试”，不得把失败当成空快照

#### Scenario: 失败可归因

- **WHEN** 客户端对不存在的组或成员调用群聊方法
- **THEN** 返回带原因与对象 id 的 JSON-RPC 错误

### Requirement: web 组视图

以下有关常驻列表、双标签、抽屉、侧栏和布局位置的约束及场景适用于 640 CSS px 及以上。手机布局 SHALL 在群聊页显示公开时间线、输入与点名入口，点群名进入群资料页，点成员头像或从资料页选成员进入该成员视图；活动状态、投影、已有编辑入口和可见性规则在两种布局共用。低频反应设置可从群资料进入。

web 客户端 SHALL 在**真实应用**里提供可达的组视图（不是只在测试挂架里存在的组件）。群聊 SHALL 作为**普通会话**打开：会话列表由应用壳常驻左侧，主区按选中会话的 `kind` 路由（列表常驻、主区切换与过期群响应丢弃的行为见 `web-chat-screen` 的「会话列表常驻左侧与主区切换」）；打开或切换群聊 MUST NOT 整屏替换单聊聊天屏、MUST NOT 卸载或隐藏会话列表。群聊数据未就绪时主区 SHALL 显示加载占位，MUST NOT 把上一个群的成员或消息挂到新会话标题下。

群聊主区 SHALL 提供 `[群聊 | 成员视图]` 双标签；切换标签 MUST NOT 改变会话列表，也 MUST NOT 重拉或修改数据。群聊 SHALL 包含：

1. **「群聊」标签**：
   - 公开时间线（按 `seq` 排列，每条带作者归属）位于**中间主列**，SHALL 用聊天式左右气泡渲染（气泡与头像的形态见下面「气泡与头像」）；
   - 发送区（发言人选择、文本输入、发送按钮、链的一次性提示）位于主列时间线下方；
   - 成员名单位于时间线**右侧**（`id="group-members"`，供 `aria-controls` 引用），包含成员卡片与加入成员入口；成员卡片 SHALL 以工作状态徽标显示正在流式的成员，并带可读的「正在反应…」文本（见下面「成员卡片」）；
   - 头部链活动指示 SHALL 追加正在流式的成员名（`streamingMembers`，链在成员间隙时用 `runningMemberId` 回退），使窄屏成员名单抽屉关闭时仍能看见“哪个成员在流式”；
   - 底部的「成员私有分栏」MUST NOT 存在；公开时间线 MUST NOT 被成员私有内容挤占垂直空间。
2. **「成员视图」标签**：
   - 成员选择器，列出全部成员（含已移除成员，标「（已移除）」）。已选成员只要仍在成员表里（包括 `removedAt` 非空的软删成员）SHALL 保持选中，使历史私有行可查；只有成员 id 从成员表消失时才回退到第一个未移除成员，没有未移除成员时选第一个成员，没有成员时显示空态；
   - 选中成员的私有过程行（栏头口径「仅该成员可见」；已移除成员的历史私有行与历史请求记录仍有去处，本地管理通道下可只读查询，MUST NOT 将已移除成员的合法历史回查判为越权报错）；私有行为空时 SHALL 显示「本次已加载页里没有私有行」并给出「加载更早的消息」入口（有更早页时），MUST NOT 让用户误以为该成员从未有过私有过程；
   - 不在成员表里的作者（脏数据）SHALL 以只读「未知作者（数据异常）」横幅列出其私有行与行数，MUST NOT 静默丢行；
   - 选中成员的真实上下文状态 SHALL 区分 `loading` / `ok` / `empty` / `error`：`error` 显示可重试提示（重试只重拉该成员），MUST NOT 复用「从未发出请求」的文案；`empty` 才显示没发过言的占位；`ok` 在展开诊断后显示 `group.view` 返回的 `system` / `messages` / `tools` 原始 JSON（复用既有真实上下文视图组件）；
   - 选中成员的占用环（按该成员视图的 breakdown 与**该成员自己的窗口**，复用既有环组件与三瓣口径）；没有 breakdown 时 SHALL 显式说明、不画空环。
3. **回复设置**。单人直答只显示回复者。多人按路由说明自动安排或必须点名，只有可配置时显示自发反应与并行选项，轮数见高级设置。变更 SHALL 走 `group.update`，链运行中禁用。
4. **操作面**：建组、加成员、经成员卡片上的**齿轮收纳面板**编辑成员（模板 / 工具子集 / 提示词追加 / 思考强度 / 移除）、选发言人并发送（`group.send` 的 `speaker`；路由允许自动安排时发言人 SHALL 可选，空 = 纯触发；**发送按钮 SHALL 永远可用，链运行中也能发**）、仅在确认当前链运行时显示「停止本轮」并允许取消（**断线重连后仍可用**：用 `group.chain` 的 `running` / `group.list` 的 `busy` / `runningMemberId` 恢复判断，不只依赖本地发送状态）。
5. **响应式**：宽度低于产品既有的 `xl` 断点时，成员名单 SHALL 收起为可由头部「成员」按钮开合的抽屉；双标签与发送区 MUST 保持可用；群聊主区 MUST NOT 出现横向溢出。抽屉 MUST NOT 覆盖会话列表；`xl` 及以上 SHALL 以静态右列显示成员名单。跨断点时（窄屏打开抽屉后拉宽到 `xl`）抽屉 SHALL 被关闭或转为静态列，MUST NOT 留下无法关闭的浮层；「成员」按钮 SHALL 只在「群聊」标签渲染/可用，切到「成员视图」时 SHALL 关闭抽屉，`aria-expanded` MUST NOT 与实际可见状态不符。抽屉背景 MUST NOT 盖住头部标签（否则点头部标签会命中背景）；抽屉 SHALL 支持 Escape 关闭，并带 `role="dialog"` / `aria-modal` 与打开/关闭焦点处理。双标签 SHALL 用 `role="tablist"` / `role="tab"` / `role="tabpanel"` 并以 `aria-controls` 关联。
6. **滚动位置**：公开时间线、成员视图、成员名单三个滚动容器 SHALL 各自保存位置，并在切标签、开合抽屉后恢复（恢复必须发生在容器可见后）；只保存时间线不算完成。切换成员不会隐藏成员视图容器，不能拿它当滚动存档判据。
7. **提示游标**：换群 MUST NOT 依靠重建组件把链提示游标归零；旧群的链提示在切走再切回时 MUST NOT 重放；当前群视图挂载后新的链结束 SHALL 出提示（不承诺离开期间结束的链在回来时补提示）。

**气泡与头像（群聊）**：公开时间线 SHALL 用聊天式左右气泡渲染，MUST NOT 再用全宽卡片 + 作者名标签的形态：用户消息（`author` 为空）靠右、绿气泡、用户头像在**行最右端**；成员消息靠左，头像在左、名字在气泡上方、气泡在右；多位成员 SHALL 靠「头像 + 名字」区分——模板没有上传图时两人的身份图案本身就不同（成员 id 不同），模板有上传图时两人头像可以相同，此时 SHALL 以名字区分，MUST NOT 只靠头像区分、也 MUST NOT 让两条消息在视觉上无法归属。用户头像 SHALL 取用户的资料头像（`profile.avatar_path`），没有则用用户标识生成的身份图案。成员头像 SHALL 按以下顺序取：①该成员所属模板的 `avatar_path`（上传覆盖，能取到图片字节时才用）；②否则用该**成员 id** 生成的身份图案。身份图案 SHALL 是纯前端生成的 SVG（5×5 横向对称网格 + 一档派生色），**确定性**：同一个 id 永远同一图案，改名 MUST NOT 改变图案（id 没变）；生成 MUST NOT 依赖第三方库、MUST NOT 存图。**头像图片 SHALL 经 `attachment.read` 换成 data URL 后渲染**（浏览器拿不到附件目录里的绝对路径），MUST NOT 把绝对路径、`file://` 地址或路径拼出的 URL 直接塞进 `<img src>`；取不到字节（文件被删或移走）时 SHALL 回落身份图案，MUST NOT 阻断时间线渲染、MUST NOT 弹错误横幅，并 SHALL 让"用的是身份图案"这件事在 DOM 上可观察（`data-avatar-source`）。

**成员卡片**：右侧成员名单的每个成员 SHALL 是一张卡片，显示：头像（同上来源）、名字（已移除成员带「（已移除）」）、工作状态徽标、该成员的上下文占用环、以及一个齿轮按钮。工作状态 SHALL 区分「运行中」（绿点带脉冲动画）与「空闲」（灰点），判定来源是 `group.list` 的 `busy` / `runningMemberId` 与按 `memberId` 归位的 `agent.streaming` 事件；运行中状态 MUST NOT 只靠颜色表达（SHALL 带可读文本，如「正在反应…」）。占用环 SHALL **只画环**：不画图例、不在环旁常驻数字；鼠标悬停或键盘聚焦到环上 SHALL 显示详情浮层，给出「对话 / 窗口 token」与二级摘要、一级摘要、原文三瓣的逐项数字，以及系统提示词与工具定义的固定开销；三瓣口径 SHALL 复用既有环的同一套计算（MUST NOT 另写一份公式）。**紧凑环是 donut 描边环**（有宽度的圆环 + 空心中心），MUST NOT 复用完整环的实心扇形画法；环 SHALL 带一圈常驻的铺底轨道，三段都为 0 时**仍画出轨道环**，MUST NOT 留出空白盒。**紧凑环 MUST NOT 复用完整环的元素标识 `context-ring`**（既有验收以「成员视图里没有快照的成员 ⇒ 全页 `context-ring` 为 null」为判据）；完整环（成员视图标签内那只）仍用 `context-ring` 并保留环旁数字与图例。环的分母 SHALL 是该成员自己实例的窗口（取自 `group.view` 快照），MUST NOT 用共享分母或别的成员的窗口；快照状态为 `loading` / `empty` / `error` 时 SHALL 显示占位并标出该状态，MUST NOT 画一个空环冒充零占用。齿轮按钮 SHALL 展开收纳面板，先给出允许的转让、移除与调整角色操作，选编辑后再展示模板下拉、工具子集（只能收紧）、提示词追加、思考强度、生效结果（生效工具清单与思考模式/强度）、保存（重建实例）、移除；在面板里换模板并保存时，`group.member.update` 的 payload SHALL 带上新的 `templateName`（MUST NOT 只改本地状态）。这些编辑入口与生效结果 MUST NOT 再平铺在卡面上。卡面 MUST NOT 显示生效工具长列表与思考强度文字。**已移除成员**的卡片照常显示头像与名字；其齿轮按钮 SHALL 仍可打开面板（否则历史成员的生效配置无从核对），面板以**只读**呈现：展示移除前的生效配置，隐藏写操作，MUST NOT 发起任何写请求。

**异步发送**：`group.send` 返回 `started` 后界面 SHALL 立即解除“发送中”，但链可能仍在跑；**不存在“发送未开始/链忙不能发”的分支**，链运行中再发也照常接受（新用户消息写入、执行器吸收/排队）。链活动指示与取消按钮 SHALL 由 `started` 响应、`agent.streaming` / `assistant.message` 事件、`group.chain` 与 `group.chain.completed` 共同驱动。链终态为 `round_cap` 时 SHALL 显示「已达轮数上限（反应已停止；可继续点名，或调大该组的反应轮数上限）」；`all_passed` 不提示。链进行中页面 SHALL 显示活动指示（哪个成员正在流式）。

**提示可见性**：`forced_pass` / `forced_empty` / `round_cap` 的一次性提示仍在群聊标签发送区上方；当提示产生时用户正在「成员视图」标签，群聊标签 SHALL 显示未读标记（`data-unread="true"` 与可见小点），切回群聊后显示提示并清除标记，MUST NOT 让提示只在隐藏面板里静默存在。

反应链 SHALL 在界面上**逐步展开**：每位成员的公开回复落库后时间线新增一条，其私有工具过程落进该成员的成员视图数据；事件路由 SHALL 以 payload 为准：`group.send` 的参数带 `speaker`（可空）；**成员运行**产生的 `agent.event` 带 `groupId` / `memberId`，私有内容 SHALL 按这两个字段归位；**组服务自己写入的** `user.message` 只带 `groupId`（没有成员可归），落到公开时间线。e2e 验收 SHALL 以 payload 为判据（DOM 选中值只作辅助，不能作为唯一证据）。

**关闭态的发送例外**：多人群要求点名时，文本里含 `@` 允许空发言人（`@` 是否有效由核心裁决，前端 SHALL NOT 复制 mention 解析规则）；文本不含 `@` 且没有 speaker 时前端 SHALL 拒绝并给出可归因提示（旧本地校验），最终以核心错误为准。`forced_pass` / `forced_empty` 的提示 SHALL 在链结束后从 `group.chain` 的 `steps` 读取，**刷新后不再显示**（没有对应公开行）；文档写明这个已知限制。

用户消息与全部成员的公开回复 SHALL 可见并带归属。组会话与单聊共用现行桌面 WebView2 / Web 组视图入口，不维护旧界面框架占位。

#### Scenario: 会话列表按 kind 分流且不消失

- **WHEN** 用户在 web 端打开一个组会话
- **THEN** 主区进入组视图（公开时间线 + 右侧成员名单），而左侧会话列表仍然可见、仍可点击其它会话，不会因为打开群聊而消失

#### Scenario: 打开群聊看到时间线与右侧成员名单

- **WHEN** 用户打开一个含两个成员的组
- **THEN** 「群聊」标签显示公开时间线，成员「甲」「乙」的名单位于时间线右侧，每张成员卡片带头像、名字、工作状态徽标、占用环与齿轮按钮；页面底部不再有「成员私有分栏」，时间线垂直空间不被它挤占

#### Scenario: 用户消息靠右且头像在右

- **WHEN** 用户在群聊里发一条消息，时间线渲染出来
- **THEN** 该条是绿气泡、整体贴在主列右侧，用户头像位于这一行的最右端；MUST NOT 出现全宽卡片或左侧的名字标签

#### Scenario: 成员消息靠左带头像与名字

- **WHEN** 成员「甲」公开回复一条
- **THEN** 该条贴在主列左侧：头像在最左、名字在气泡上方、气泡在右；头像用「甲」的身份图案（该模板没有上传头像时）

#### Scenario: 多成员靠头像与名字区分

- **WHEN** 组里「甲」「乙」两个成员先后发言，且他们所属模板都没有上传头像
- **THEN** 两条消息的头像图案不同（两个成员 id 不同），名字分别是「甲」「乙」；MUST NOT 只靠名字文字区分

#### Scenario: 同模板同上传图时靠名字区分

- **WHEN** 组里「甲」「乙」共用同一个有上传头像的模板，两人先后发言
- **THEN** 两人的头像都是那张上传图（相同属预期），两条消息仍靠各自的名字归属清楚、位置一致（都在左列）；MUST NOT 出现"无法判断这条是谁说的"

#### Scenario: 成员头像随模板上传覆盖

- **WHEN** 成员「甲」所属模板设置了 `avatar_path`
- **THEN** 「甲」的气泡与成员卡片都显示该图片（`<img>` 的 `src` 是 `attachment.read` 取回的 data URL，不是文件绝对路径）；把「甲」换到另一个没有头像的模板后，显示回到「甲」的身份图案

#### Scenario: 头像文件丢失回落身份图案

- **WHEN** 成员模板的 `avatar_path` 指向的文件已被删除
- **THEN** 该成员的气泡与卡片显示身份图案，`data-avatar-source="identicon"` 可在 DOM 上读到，时间线正常渲染且没有错误横幅

#### Scenario: 成员卡片显示工作状态徽标

- **WHEN** 反应链正在让「甲」流式，而「乙」空闲
- **THEN** 「甲」卡片的状态徽标是绿点带脉冲并带可读的「正在反应…」文本，「乙」的是灰点；链结束后两者都变灰点；界面不出现「链在跑但全员空闲」的假象（`runningMemberId` 在成员间隙为 null 时按空闲显示）

#### Scenario: 成员卡片占用环只画环

- **WHEN** 成员「甲」有 `group.view` 快照且带 breakdown
- **THEN** 卡片上的环是 donut 描边环（有宽度、中心空心），没有常驻图例与环旁数字，也没有复用完整环的 `context-ring` 标识；悬停或聚焦该环后出现详情浮层，浮层里的「对话 / 窗口 token」与三瓣数字与该成员快照一致，分母是「甲」自己实例的窗口；环的"外径 / 容器边长"比例与成员视图里 120px 的完整环一致（比例差 ≤ 1px）

#### Scenario: 紧凑环不抢完整环的标识

- **WHEN** 一个组里的成员都没有 `group.view` 快照（从未发出请求），页面停在「成员视图」标签
- **THEN** 成员卡片仍显示紧凑环（`member-ring-<id>`）或它的占位，但全页 `context-ring` 的数量为 0——既有「没有快照不画完整环」的判据仍然成立

#### Scenario: 三段为零仍画轨道环

- **WHEN** 某成员的快照 `ok` 且 breakdown 存在，但三段 token 全为 0
- **THEN** 卡片上仍渲染一圈轨道环（不是空白盒），悬停浮层里的数字为 0 / 窗口值，不把"零占用"画成"没有环"

#### Scenario: 快照缺失时卡片不画空环

- **WHEN** 成员「乙」从未发出请求（快照 `empty`），或读取失败（`error`），或仍在加载
- **THEN** 卡片显示对应状态的占位并标出该状态，MUST NOT 渲染一个空环把它画成 0 占用

#### Scenario: 齿轮收纳成员编辑入口

- **WHEN** 用户看「甲」的成员卡片
- **THEN** 卡面上只有头像、名字、状态徽标、占用环与齿轮按钮；生效工具长列表与思考强度文字不在卡面上；点齿轮可直接移除符合条件的成员，进入编辑后能看到并操作模板下拉、工具子集、提示词追加、思考强度、生效结果、保存与移除

#### Scenario: 在齿轮面板里改工具子集与思考强度

- **WHEN** 用户在「甲」的齿轮面板里把工具子集收紧到只剩一个工具、思考强度改为 high 并保存
- **THEN** 面板里立刻可见新的生效工具与思考强度（保存后不自动收起面板），`group.member.update` 的 payload 带该子集与强度，成员实例按新配置重建

#### Scenario: 齿轮面板里改模板后头像跟着换

- **WHEN** 用户在「甲」的齿轮面板里把模板从「无头像的模板」换成「有头像的模板」并保存
- **THEN** `group.member.update` 的 payload 带新模板名 `templateName`，重拉后「甲」的头像变为新模板的上传图（该模板确实有上传头像时；模板无上传图时回到「甲」的身份图案）

#### Scenario: 已移除成员的卡片

- **WHEN** 成员「甲」已被移除（`removedAt` 非空），用户点它的齿轮
- **THEN** 它的卡片仍显示头像、名字和「（已移除）」，只读面板保留移除前的生效结果，无保存、转让、移除等写入口

#### Scenario: 已移除成员仍可在成员视图查看且保持选中

- **WHEN** 一个组里有已移除的成员「甲」，用户在成员视图选中它后又触发一次成员表刷新，并展开其历史请求与工具记录
- **THEN** 成员选择器仍列出「甲（已移除）」，且「甲」仍是当前选中项；选中它能看到它的历史私有行，且在本地桌面视图下可只读加载其既有历史原件，不报越权错误、不丢行也不因为 `removedAt` 非空自动跳走

#### Scenario: 成员视图标签展示选中成员的上下文与占用环

- **WHEN** 用户在「成员视图」标签选择成员「甲」并展开诊断
- **THEN** 页面显示「甲」的私有过程行、`group.view(甲)` 的 `system` / `messages` / `tools` 原始 JSON（可滚可复制）与占用环；环的分母是「甲」自己实例的窗口，不是共享分母或别的成员的窗口

#### Scenario: 快照读取失败不伪装成没发过言

- **WHEN** 成员「甲」有真实发言，但 `group.view(甲)` 本次请求抛错
- **THEN** 成员视图显示 `member-snapshot-error` 与可点击的「重试」；MUST NOT 显示「从未发出请求」，也 MUST NOT 画空环

#### Scenario: 快照空态与加载态可区分

- **WHEN** 成员「乙」从未发出请求，或该成员快照仍在加载
- **THEN** 从未发出请求时显示 `member-no-snapshot` 占位；加载中显示 `member-snapshot-loading`；两者都不显示成对方的文案

#### Scenario: 从未发出请求的成员显示占位

- **WHEN** 某个成员从未发出模型请求，用户在该成员视图里选中它
- **THEN** 真实上下文区域显示显式占位、环不渲染（与既有“没有快照不画环”一致），不把空数据画成 0

#### Scenario: 底部分栏不再挤占主聊天

- **WHEN** 用户打开一个有多个成员的群聊
- **THEN** 页面不存在底部「成员私有分栏」容器；公开时间线一直延伸到发送区上方，成员私有内容只在「成员视图」标签内出现

#### Scenario: 双标签切换不改会话列表与状态

- **WHEN** 用户在「群聊」与「成员视图」之间来回切换
- **THEN** 主区显示对应标签的内容，左侧会话列表与当前选中的群会话保持不变，不重新拉取会话列表、不丢失标签页外的链状态、草稿与时间线滚动位置

#### Scenario: 私有行空态与加载更早

- **WHEN** 选中成员的私有行只存在于更早的消息页，当前页没有
- **THEN** 成员视图显示「本次已加载页里没有私有行」与「加载更早的消息」；点击后取回更早页，该成员的私有行出现在成员视图里

#### Scenario: 未知作者私有行有去处

- **WHEN** 当前页出现一条 `visibility = private-to-author`、但 `author` 不在 `group.list` 成员表里的行
- **THEN** 成员视图的「未知作者（数据异常）」只读横幅列出该行（或至少它的行数），该行不被静默丢弃，也不被伪造成一个正常成员

#### Scenario: breakdown 缺失不画空环

- **WHEN** 某个成员有快照但 `breakdown` 为 `null`
- **THEN** 成员视图显示 `member-no-breakdown` 的显式说明，且不渲染 `context-ring`，不把缺失数据画成 0

#### Scenario: 窄屏成员名单收起为抽屉且流式成员名可见

- **WHEN** 浏览器宽度低于既有 `xl` 断点，用户打开一个群聊，且链正在让「甲」流式
- **THEN** 成员名单默认收起，头部出现「成员」按钮；`reaction-active` 文案包含正在流式的成员名「甲」；点开「成员」后成员名单以右侧抽屉出现，关闭后消失；双标签与发送区仍可用，页面没有横向溢出，会话列表仍可见

#### Scenario: 抽屉背景不盖住头部标签

- **WHEN** 720px 打开成员抽屉，然后点头部「成员视图」标签
- **THEN** 点击按真实命中生效（不是落到背景），标签切到「成员视图」、抽屉关闭；再点「群聊」时抽屉仍关闭

#### Scenario: 抽屉跨断点可收

- **WHEN** 用户在 720px 打开成员抽屉，然后把视口拉宽到 1280px，再缩回 720px
- **THEN** 拉宽后成员名单变为静态右列，背景/关闭按钮/「成员」切换按钮不可见，不残留 absolute 浮层；缩回窄屏时抽屉保持关闭

#### Scenario: 抽屉可访问

- **WHEN** 用户打开成员抽屉后按 Escape，或检查抽屉语义
- **THEN** Escape 关闭抽屉，焦点回到「成员」按钮；抽屉有 `role="dialog"` 与 `aria-modal`，监听器在卸载/换群后不累积

#### Scenario: 成员视图标签下成员按钮不空转

- **WHEN** 用户切到「成员视图」标签
- **THEN** 群聊头部的「成员」切换按钮不存在或不可用，`aria-expanded` 不谎报抽屉已开；再切回「群聊」时抽屉是关闭的

#### Scenario: 成员视图与名单滚动位置恢复

- **WHEN** 用户把成员视图或成员名单滚到中段（容器确实可滚，`scrollHeight > clientHeight` 且 `scrollTop > 0`），然后切标签或开关抽屉再回来
- **THEN** 对应容器的 `scrollTop` 恢复到离开时的位置，不被重置到顶部；切换成员不作为该判据

#### Scenario: 换群不重放旧链提示

- **WHEN** A 组链结束并显示过提示，用户切到 B 组再切回 A 组；等 A 的 `group.chain` 响应与两帧渲染后再断言
- **THEN** A 的旧提示不再重放；A 组视图挂载后新的链结束仍显示提示；不承诺离开期间结束的链在回来时补提示，换群也不依赖 `key` 重建

#### Scenario: 群聊数据未就绪显示占位

- **WHEN** 用户从一个群聊切到另一个群聊，新群的 `group.list` / 消息尚未返回
- **THEN** 主区显示群聊加载占位，不显示上一个群的标题、成员或消息；数据到达后再显示新群内容

#### Scenario: 群聊重载失败保留已加载内容

- **WHEN** 群聊已成功显示时间线与成员，随后一次 `onReload`（例如切开关后的重拉）的 `group.list` / `message.query` 失败
- **THEN** 时间线、成员、游标与快照仍保留，页面显示错误条，不退回 `group-loading`；链状态与流式成员清空，取消按钮不被旧链误启用；只有首屏首次失败才占位

#### Scenario: 成员视图里链结束的提示有未读标记

- **WHEN** 用户停留在「成员视图」标签，链以 `round_cap` 或 `forced_pass` / `forced_empty` 结束
- **THEN** 「群聊」标签显示未读点（`data-unread="true"`）；切回群聊后看到对应提示，提示不再隐藏在隐藏面板里

#### Scenario: 建组/加成员/编辑覆盖层/点名发送都可在界面上完成

- **WHEN** 用户从组视图建组、加两个成员、点开其中一个成员卡片的齿轮把它的工具子集收紧、点名该成员发言
- **THEN** 四件事都经 `group.*` RPC 完成，齿轮面板里显示该成员的生效工具清单与已发出的发言

#### Scenario: 新建组默认开启自发反应

- **WHEN** 用户新建一个组并进入组视图
- **THEN** `group.list` 返回的 `reactionsEnabled` 为 `true`，单人直答隐藏不生效的反应控件，适用的多人群显示实际值

#### Scenario: 切换自发反应开关

- **WHEN** 用户在支持自动反应的多人群设置里关闭「自发反应」开关
- **THEN** 界面发出 `group.update`（参数 `reactionsEnabled` 为 `false`），重拉后开关显示关闭

#### Scenario: 修改轮数上限

- **WHEN** 用户展开高级设置，在「反应轮数上限」输入框里填 6 并保存，随后清空再保存
- **THEN** 第一次 `group.update` 的 payload 带 `maxRounds = 6`；第二次带 `maxRounds = null`（恢复默认）；重拉后输入框分别显示 6 与默认值占位

#### Scenario: 开关开启时不选发言人即可发送

- **WHEN** 当前群允许自动路由且自发反应开启，用户不选发言人、只输入一条消息并发送
- **THEN** `group.send` 的 payload 里没有 `speaker`（或为空）；界面在收到 `started` 后立即解除“发送中”，时间线随后逐个出现成员的公开回复

#### Scenario: 发送态在 started 后解除

- **WHEN** 客户端发一条会触发多轮反应的消息，链尚未结束
- **THEN** 收到 `status = started` 后界面不再显示“发送中”；链活动指示与取消按钮仍可用（由 `group.chain` / 事件 / `busy` 驱动）

#### Scenario: 链运行中发送按钮仍可用

- **WHEN** 链正在跑，用户输入一条新消息并点发送
- **THEN** 发送按钮不因链在跑被禁用/拦截；`group.send` 返回 `started`，新用户消息写入并出现在时间线，执行器吸收它

#### Scenario: 不再有发送未开始的 busy 提示

- **WHEN** 客户端在链运行中发送
- **THEN** 界面不显示「发送未开始 / 组忙」之类的拒绝提示；只有参数/上下文错误（如关闭态无 speaker 且无 @）才显示可归因错误

#### Scenario: 反应链逐步展开

- **WHEN** 一条用户消息触发反应链，成员依次公开回复并分别调用工具
- **THEN** 时间线逐条新增公开回复，每个成员的私有工具行在其成员视图数据里可见；链进行中页面显示活动指示与正在流式的成员名（该成员的卡片状态徽标是运行中，DOM 里有可读的「正在反应…」文本，头部也有名字）

#### Scenario: 达到轮数上限的提示

- **WHEN** 链以 `stopReason = round_cap` 结束
- **THEN** 页面显示「已达轮数上限」提示；链状态与 `group.chain` 一致，后续点名仍可发送

#### Scenario: 取消停链

- **WHEN** 反应链进行中用户点「取消」
- **THEN** 界面发出 `agent.cancel`（组会话 id），链停止，不再出现新的公开回复

#### Scenario: 断线重连后仍能取消

- **WHEN** 反应链进行中 WS 断线重连，本地发送状态已丢失
- **THEN** 重拉 `group.chain` 得到 `status = running`（或 `group.list` 的 `busy = true`），「取消」按钮仍可用；点击发出 `agent.cancel` 并停链

#### Scenario: 关闭态含 @ 时空发言人可发送

- **WHEN** 自发反应关闭，用户不选发言人、输入一条含 `@乙` 的文本并发送
- **THEN** 前端放行该发送（不因缺 speaker 本地拦截），核心按 `@mention` 只跑「乙」；若核心判定 `@` 无效则返回可归因错误

#### Scenario: 被点名者不回应只提示本次结果

- **WHEN** 链结束后 `group.chain` 的 `steps` 里有 `forced_pass` / `forced_empty`
- **THEN** 页面显示可归因提示，且不新增任何公开行；刷新页面后该提示不再出现（历史里没有它）

#### Scenario: 每成员占用环各用自己窗口

- **WHEN** 「甲」与「乙」的模型窗口分别是 1000000 与 200000
- **THEN** 在成员视图分别选中两人时，两个环的分母分别是各自实例的窗口（`member-window` 分别显示 1000000 / 200000），各按自己的 breakdown 绘制，不共用一个分母；成员卡片上的紧凑环同样各用自己窗口

#### Scenario: 事件按 payload 归位

- **WHEN** 两个成员先后发言
- **THEN** 每个成员的流式/工具/消息事件按 `memberId` 落到该成员的成员视图数据，公开回复按 `groupId` 落到时间线（e2e 断言 payload 字段，不只看 DOM 选中的成员）

#### Scenario: 加载页内的行都有归属去处

- **WHEN** 客户端加载一页消息
- **THEN** 每条行都能按 `author` / `visibility` 落到公开时间线或某个成员的成员视图数据（含已移除成员）；不在成员表的私有行落到只读「未知作者」横幅，不丢行、不重复显示

#### Scenario: 手机上查看群资料

- **WHEN** 用户点群名，再点成员区的加号
- **THEN** 群资料页依次展示群工作路径、群公告和成员，现有添加成员对话框可操作；关闭对话框仍在群资料页，继续返回回到同一群聊

### Requirement: 隐私硬边界

成员的真实上下文快照（`toRawJson`，**含摘要层**）SHALL NOT 包含其他成员的私有内容。投影是唯一出口：任何其他路径（**摘要请求的被折叠文本与参考上下文块**、事件 payload 里的上下文、RPC 返回给成员模型的内容）SHALL NOT 让成员模型看到他人的私有行。

该边界 SHALL 有可失败的验收，且红靶 SHALL 打**输入通道**（摘要请求实际收到的 folded 文本与参考块、投影函数产出的 messages），而不是只断言摘要的模型输出文本 —— 摘要文本是模型产出，用假 provider 固定文本或真模型改写它都会让断言假绿或假红。摘要文本断言只作附加证据。

#### Scenario: B 的视图不含 A 的标记

- **WHEN** A 的私有工具轮里带独特标记，B 的视图被装配
- **THEN** B 的请求 messages 里搜不到该标记

#### Scenario: B 的快照不含 A 的标记

- **WHEN** B 发言后读取它的真实上下文快照 `toRawJson`
- **THEN** 该 JSON 里搜不到 A 的标记

#### Scenario: B 的摘要输入通道不含 A 的标记

- **WHEN** B 的视图已触发一次摘要，A 的私有工具轮带独特标记
- **THEN** B 这次摘要请求实际收到的输入（被折叠文本 + 参考上下文块）里搜不到该标记（参考块漏掉成员作用域时此用例必须变红）

#### Scenario: A 自己的视图里标记仍然存在

- **WHEN** 装配 A 自己的视图
- **THEN** 该标记出现在 A 的请求里（证明标记确实被写入，而不是"两边都丢"也能过）

### Requirement: 成员视图按需装配与规模前置

成员视图 SHALL 按 `seq` 区间从原文增量装配，SHALL NOT 复用"把整条会话历史全量载入并常驻"的路径。被该成员摘要覆盖的区间 SHALL 按需读取，SHALL NOT 常驻。驻留内存的视图内容 SHALL 由该成员的阈值 `T`（该成员模型窗口 × 配置百分比）界定：视图超过 `T` 的内容由该成员自己的压缩折叠进摘要。

公开原文的行解析结果 SHALL 可跨成员复用（同一行在多个视图里只解析一次）；私有回放 SHALL 按成员各一份。**派生缓存的生命周期 SHALL 跟随驻留视图**：缓存只保留当前驻留视图的 seq 并集对应的条目，行被摘要覆盖或离开视图即淘汰，SHALL NOT 随会话全长无限增长（否则"驻留由 `T` 界定"被缓存绕过）。

任何缓存容量、批大小或上下限 SHALL NOT 是写死的魔数：它 SHALL 属于四类出处之一（用户明确要求、产品既有常量、平台/接口硬限、`Docs/user-guide/configuration.md` 配置表登记过的配置键）；写不出出处 SHALL 做成配置项并登记，MUST NOT 直接写进实现。

#### Scenario: 装配不触发全量查询

- **WHEN** 用一个"被要求全量读取整条会话就抛错"的消息仓库注入成员视图装配
- **THEN** 装配成功完成（证明它按 seq 区间读，没有走全量查询）

#### Scenario: 阈值随成员窗口派生

- **WHEN** 同一段历史分别由 1M 窗口与 200k 窗口的成员视图压缩
- **THEN** 两者派生出不同的 `T`，折叠批次数随窗口变化（不是写死的批数）

#### Scenario: 公开解析结果跨成员复用

- **WHEN** 两个成员的视图都包含同一条公开消息
- **THEN** 该行的解析只发生一次（用计数观察，公共缓存命中；两个视图各自的结果仍正确）

#### Scenario: 缓存不随会话全长增长

- **WHEN** 一个长会话里大部分行已被该成员摘要覆盖、早已离开驻留视图
- **THEN** 解析缓存的条目数只与当前驻留视图的 seq 并集相当，不随原文总行数增长

#### Scenario: 不引入无出处魔数

- **WHEN** 审阅实现里的缓存容量与批大小
- **THEN** 每个数字都能指到四类出处之一，或对应一个在配置文档里登记的配置键；否则该实现不合格

### Requirement: 自发反应开关与默认值

每个组会话 SHALL 有一个持久布尔开关 `reactions_enabled`（`sessions` 表的列，JSON `reactionsEnabled`）：开启 = 每条公开消息都成为反应刺激（轮内串行可见，下一轮触发取轮末最后一条公开 seq）；关闭 = 只有被点名（`speaker` 或用户消息里的 `@mention`）的成员运行，不触发反应链。**新建组 SHALL 默认开启（true）**；v9→v11 迁移（v9→v10 段加开关列并回填）SHALL 把**既有组行回填为关闭（false）**，使升级不改变旧组体验。单会话行也带该列，但其值 SHALL NOT 影响任何行为。该开关 SHALL NOT 是 `config.json` 配置键（它是数据库列）。`group.create` MAY 带 `reactionsEnabled`；`group.update` SHALL 能改它；反应链运行中改开关 SHALL 返回可归因 busy（不排队、不改到链中途）。

#### Scenario: 新建组默认开启

- **WHEN** 客户端调用 `group.create` 且不带 `reactionsEnabled`
- **THEN** 新组行的 `reactions_enabled` 为 1，`group.list` 返回 `reactionsEnabled = true`

#### Scenario: 关闭后是安静态

- **WHEN** 客户端调用 `group.update` 把某组改为 `reactionsEnabled = false`，随后带文本发送但不点名
- **THEN** 该发送被拒绝（`no_speaker`），不触发任何反应轮；重读 `group.list` 仍是 `false`

#### Scenario: 旧组升级后是安静态

- **WHEN** 一个 v9 数据库里的既有组升级到 v10 后被 `group.list` 读出
- **THEN** 该组 `reactionsEnabled = false`，旧点名行为不变

#### Scenario: 开关不是 config.json 键

- **WHEN** 审阅配置文档与配置解析路径
- **THEN** 不存在 `reactions_enabled` / `reactionsEnabled` 配置键；它只出现在 `sessions` 列、RPC 参数/结果与组视图里

#### Scenario: 链运行中改开关被拒

- **WHEN** 反应链正在运行，客户端调用 `group.update` 改 `reactionsEnabled`
- **THEN** 返回可归因 busy，开关值不变，链继续

### Requirement: 反应轮数上限可配置（每组）

每个组会话 SHALL 有一个可空的反应轮数上限 `max_reaction_rounds`（`sessions` 表的列，JSON `maxRounds`；`NULL` = 用产品默认值）。产品默认值 SHALL 是代码常量（100（2026-12-01 用户拍板「给个100之类的」；初版 8 见 group-reactive-mode design D13）），允许范围 SHALL 是 **1..100**；`null` / 空值时链使用默认值。它是**组设置，不是 `config.json` 键**（与 `reactions_enabled` 同层）。

- `group.create` / `group.update` SHALL 接受 `maxRounds`（整数 1..100 或 `null`；`group.update` 中显式 `null` = 恢复默认，字段缺席 = 不改；越界 / 非整数 ⇒ `-32602`）。
- `group.list` / `session.list` SHALL 序列化 `maxRounds`（整数或 null）。
- 群资料高级设置 SHALL 展示实际上限与默认来源。选择自定义才展示 `group-round-cap` 输入框。仅显式保存提交 `group.update`，1–100 整数有效，留空恢复默认传 null，未改动时省略，链运行中禁用。
- `GroupService` SHALL 在执行器每次吸收用户触发时读该组的 `maxRounds ?? 产品默认`；`maxRounds` 是**每条用户触发一份反应预算**——用户新发一条消息（带文本或 speaker-only 的用户动作）重置 `rounds = 0`；agent 自己的公开回复不重置；没有新用户消息的纯 agent 链受同一预算约束。串行模式下被 `@` 点名的强制成员属于首个反应轮，只计一轮；显式 `speaker` 定向轮与安静态 `@mention` 定向轮不计数、不被拦截（并行模式同口径：定向 / 点名轮不计数）。
- **串行模式**：**队列为空**且当前用户触发的反应轮数达上限时，链 SHALL 以 `stopReason = round_cap` 优雅停止（不是报错）；若队列里已有新的用户请求，执行器先吸收它、重置预算，不误报 `round_cap`。**并行模式**：预算耗尽 SHALL 只停**新反应启动**，在途成员 MUST 跑到完成（自动预算 MUST NOT 取消在途成员），drain 完链以 `stopReason = round_cap` 收尾（见「群聊并行反应模式」）。后续点名 / 定向发送照常可用。

#### Scenario: 新建组上限为空时使用默认

- **WHEN** 新建组的 `max_reaction_rounds` 为 NULL，链开始运行
- **THEN** 该链使用产品默认上限（100）；`group.list` 的 `maxRounds` 为 null，界面显示默认 100

#### Scenario: 设置上限后链在达到上限时停（串行模式）

- **WHEN** 串行组把 `maxRounds` 设为 3，链连续每轮都有人回复
- **THEN** 第 3 个反应轮后链以 `stopReason = round_cap` 结束；第 4 轮不开始，不返回错误

#### Scenario: 留空恢复默认

- **WHEN** 客户端把 `maxRounds` 更新为 `null`
- **THEN** 库里 `max_reaction_rounds` 为 NULL，下一次链使用产品默认 100，`group.list` 读回 null

#### Scenario: 非法上限被拒

- **WHEN** 客户端把 `maxRounds` 设为 0、51、负数或非整数
- **THEN** 返回 `-32602`，组设置不变，链仍按原值运行

#### Scenario: 上限不是 config.json 键

- **WHEN** 审阅 `configuration.md`、`group-chat.md` 与配置解析路径
- **THEN** 文档写明 `max_reaction_rounds` / `maxRounds` 是组设置（`sessions` 列），不是 `config.json` 键；配置表里没有它

#### Scenario: 界面上改上限

- **WHEN** 用户在高级设置选择自定义后于「反应轮数上限」输入框填 6 并保存
- **THEN** 界面发出 `group.update`，payload 的 `maxRounds` 为 6；重拉后输入框显示 6

#### Scenario: 不因失焦写入
- **WHEN** 用户输入 0、101 或小数，或输入 51 后移开焦点
- **THEN** 无效值就地提示，失焦不写。显式保存 51 或 100 时核心接受并按原值读回，不截断为 50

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

反应轮 SHALL 是完整 Agent 轮：成员 MAY 调用工具；思考与工具过程 SHALL 落 `private-to-author` 行；最终公开行仅存交卷正文和经校验的公开图片或视频引用（`tool_calls` / `thinking_json` 为 NULL）。**沉默判定 SHALL 读结构化标记，MUST NOT 靠文本匹配**：

- 每个反应轮（开启态自愿轮、开启态 speaker 强制轮、两态 `@mention` 强制轮）的请求 SHALL 注入一个**终态控制工具** `group_react`，`input_schema` 为 `{pass: boolean, message: string, attachment_ids?: string[]}`（前两项必填；`pass=true` 时 `message` 可空且被忽略）。
- 需要通过 `group_react` 声明发言或沉默时，模型 MUST 只提交一次有效调用。宿主拦截终态调用，不作普通工具执行或写 tool 行。满足「群聊自动等待和收尾」时，宿主 SHALL 直接等待或结束，无需另一次模型调用。
- `pass=true` ⇒ 本轮沉默：SHALL NOT 写公开行、SHALL NOT 发 `assistant.message`；`attachment_ids` 被忽略，无论 `message` 写了什么（包括「我这回合不发言，等其它模型」这类元话术）都 SHALL 被吞掉。
- `pass=false` ⇒ 本轮发言：公开行 SHALL 写 `message` 字段内容（不是模型正文里的解释），提交的图片及视频引用按「成员可以随公开发言分享自己的生成图」校验；正文为空且无附件才走空输出分支。
- 反应轮模型正文里的叙述（包括「我选择 PASS」「[PASS]」）SHALL NOT 直接进入公开时间线；只有 `message` 和交卷中明确提交的合法图片或视频引用能公开。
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

系统 SHALL 按角色、是否必答和实际能力生成简短说明。固定段仅保留身份、当前职责及需模型判断的目标。协议字段只在工具定义中解释，动态状态按事实提供。不得依赖特定常量、固定句式、字符截断或模型复述来实现权限、调度、工作状态变更和去重。

#### Scenario: 单人群收到普通问题
- **WHEN** 单人群没有待办，未启用图片、视频或跨群工具
- **THEN** 实际出站请求不含多人分工、抢答礼仪、无关媒体示例、空任务列表或多处重复的收尾手册。模板、公告及用户请求不被截断

#### Scenario: 需要协作时
- **WHEN** 成员从自愿接话切换到点名必答，或出现有效的派工与再次邀请
- **THEN** 当次请求呈现当前义务、可见来源和必要的交接事实。自愿者无新增内容可静默，必答者不因精简丢失目标。普通轮不注入无关反应说明

#### Scenario: 自愿接话与公开内容
- **WHEN** 自愿接话的成员选择不发言或提交公开答复
- **THEN** 沉默不记为失败，不代发沉默说明。公开答复只展示实际交付的正文和获准附件，不自动附加调度说明、工具参数或工作路径

### Requirement: 反应链的收敛与生命周期

收敛 SHALL 有两条正常防线 + 一道保险：① 没有产生任何公开消息时，后续成员规划 SHALL 为空（每个可反应成员都已被记为对该 `seq` 反应过），链因此结束（`stopReason = all_passed`；并行模式即 quiescent 收尾）；② **last-reacted-seq**：成员 SHALL 只对 `seq` 更新的公开消息反应，SHALL NOT 对同一条公开消息重复反应；③ **每条用户触发的轮数上限** `max_reaction_rounds`（`sessions` 列，整数 1..100 或 `NULL` = 产品默认 100）：用户新发一条消息 SHALL 重置当前预算（`rounds = 0`），agent 自主回复不重置；串行模式下没有新用户消息的纯 agent 链在预算耗尽且**队列为空**时以 `stopReason = round_cap` **优雅停止**（不是错误）；并行模式下预算耗尽只停**新反应启动**、在途成员跑完 drain 后以 `round_cap` 收尾（见「群聊并行反应模式」）；定向 / 点名轮不计数、不被拦截。系统 SHALL NOT 有其它深度上限或等价配置键。

**内部执行器**：每个组 SHALL 有**一个**执行器；**`group.send` SHALL NOT 因执行器在跑被拒绝**（用户消息照写、返回 `started`）。串行模式：执行器同一时刻至多一条链在写原文、在反应轮边界吸收最新用户触发（更新 `triggerSeq`、重置该用户触发的预算）、队列里的定向 / mention 请求按序串行执行。并行模式：执行器事件驱动（成员空闲即起跑、完成即重规划、quiescent 收尾），吸收与队列语义相同。取消 SHALL 停当前链并清空排队（并行模式同时取消全部在途成员）。`group.list` 的 `busy` / `runningMemberId`（并行模式另加 `runningMemberIds`）只是执行器状态，SHALL NOT 作为发送拒绝条件。

**异步链与可观察状态**：`group.send` SHALL 在起链/入队后立即返回 `started`；链在后台执行并持续更新 `group.chain` 的 `steps` / `rounds`（当前用户触发已消耗轮数/预算）/ `triggerSeq`。链进入终态时 SHALL 写 `status` / `stopReason` 并发 `group.chain.completed`（带 `stopReason`）；`status ∈ {idle, running, completed, cancelled, failed}`，`stopReason ∈ {all_passed, round_cap, cancelled, failed, no_members}`。`group.list` SHALL 暴露 `busy` / `runningMemberId`（并行模式另暴露 `runningMemberIds`），使断线重连后的客户端仍能判断执行器在跑。

`agent.cancel` 的组路由 SHALL 能停整条链（不只是当前成员），回包 SHALL 带 `reactionChainStopped`；带 `memberId` 取消**链中排队成员**时 SHALL 停整条链并返回 `cancelled: false` + `reactionChainStopped: true` + 该 `memberId`（它确实没在运行，不谎报 cancelled）；取消**正在运行**的成员时 `cancelled: true`（并行模式取消该在途成员同时停整链：其余在途成员一并取消、不再启动新成员）。链中移除 / 编辑成员或删组 SHALL 先停链再执行既有动作。串行模式成员轮硬失败 SHALL 中止链并把链状态记为 `failed`（有公开 `Error: …` 行时该行不触发下一轮；没有错误行的失败同样可归因）；并行模式按失败隔离处理。**串行模式**链 SHALL NOT 并行运行成员（同一时刻至多一个成员在跑）；**并行模式**成员并发受「群聊并行反应模式」约束。

#### Scenario: 全 PASS 自然停

- **WHEN** 一条触发让所有可反应成员都调用 `group_react {pass: true}`（没有新公开消息）
- **THEN** 链在后续规划时因没有可反应成员而结束，不再发出新的模型请求；`group.chain` 的 `status = completed`、`stopReason = all_passed`，`rounds` 不再增长

#### Scenario: 同一条不重复反应

- **WHEN** 成员「甲」已经对公开消息 `seq = N` 反应过（无论回复还是 PASS），该消息仍是当前触发
- **THEN** 「甲」不会被再次选中去反应同一条消息

#### Scenario: 达到每组轮数上限优雅停（串行模式）

- **WHEN** 串行组 `maxRounds = 2`，链连续两轮都有成员公开回复且仍有人可反应、队列里没有新的用户消息
- **THEN** 第三轮开始前链以 `stopReason = round_cap` 结束（`status = completed`），不是报错；`group.chain.completed` 带该 `stopReason`，后续点名仍可发送

#### Scenario: 新用户消息重置上限预算

- **WHEN** 某组 `maxRounds = 2`，链已消耗 2 轮预算，用户又发一条新消息
- **THEN** 该消息被接受并写入；执行器吸收它，`group.chain.rounds` 重置为 0，这条新触发重新获得 2 轮自主反应预算（不是直接 `round_cap`）

#### Scenario: 定向轮不受轮数上限影响

- **WHEN** 某组 `maxRounds = 1`，客户端点名一个成员发言
- **THEN** 定向轮照常执行（source=`speaker`），不被上限拦截；上限只约束之后的反应轮

#### Scenario: 上限是组设置不是配置键

- **WHEN** 审阅 `Session`/`sessions` 表、`group.update` 与 `configuration.md`
- **THEN** `maxRounds` / `max_reaction_rounds` 是组设置（`sessions` 列），不是 `config.json` 键；链读取的是该组的值，`NULL` 时用产品默认 100

#### Scenario: 链结束事件

- **WHEN** 一条异步链进入任意终态
- **THEN** 客户端收到一条 `group.chain.completed` 的 `agent.event`，payload 带 `groupId` / `status` / `stopReason` / `rounds` / `triggerSeq`

#### Scenario: 链运行中发送被接受

- **WHEN** 反应链正在运行，客户端再次调用 `group.send`（带文本）
- **THEN** 返回 `started`、写入这条用户消息（不返回 busy）；执行器吸收它，`group.chain` 的 `triggerSeq` 更新、`rounds` 重置，后续反应能看到这条消息

#### Scenario: 取消停整条链

- **WHEN** 反应链运行中客户端对组会话调用 `agent.cancel`
- **THEN** 当前成员被取消、链停止（不再有后续成员运行；并行组全部在途成员一并取消），回包带 `reactionChainStopped: true` 与（若有）当前成员的 `memberId`；链状态 `cancelled`

#### Scenario: 取消链中排队成员

- **WHEN** 反应链运行中，客户端带 `memberId` 取消一个**尚未轮到**的成员
- **THEN** 整条链停止（后续成员不再开始），回包带 `cancelled: false`、`reactionChainStopped: true` 与该 `memberId`；不谎报该成员被取消

#### Scenario: 取消链外未运行成员

- **WHEN** 反应链运行中，客户端带 `memberId` 取消一个既不在链里、也没有在运行的成员
- **THEN** 返回可归因「该成员当前没有在运行」结果；链继续运行（不冒领停链）

#### Scenario: 链中移除成员先停链

- **WHEN** 反应链正在运行，客户端移除一个成员
- **THEN** 链先停止，再做软删；不会在成员被销毁后继续调用它的实例

#### Scenario: 成员失败中止链（串行模式）

- **WHEN** 串行组反应链里某个成员轮硬失败（例如 provider 报错）
- **THEN** 链中止，后续成员不再运行；`group.chain` 的 `status = failed`、`stopReason = failed`，失败步骤带该成员的 `memberId` 与错误

#### Scenario: 无错误行的失败也中止链（串行模式）

- **WHEN** 串行组某个成员轮硬失败但没有写公开错误行（未预期异常 / 工具轮上限等路径）
- **THEN** 链同样中止，`group.chain` 与 `turn.failed` 可归因（带 memberId 与 error），后续成员不再运行

#### Scenario: 不并行运行成员（串行模式）

- **WHEN** 串行组一条反应链连续跑多个成员
- **THEN** 同一时刻至多一个成员处于流式运行（用 `agent.streaming` 事件或实例状态观察）

### Requirement: @ 点名定向响应

用户消息里的 `@显示名` SHALL 被解析为成员 id：以 `@` 开头，匹配**未移除**成员的显示名；同一位置 SHALL 取最长匹配；名字后面必须是字符串结尾、空白或标点，否则不算命中；多个命中 SHALL 按出现顺序去重。命中的成员 SHALL 必应：**开关开启时**在首个反应轮作为强制成员排在最前——首个反应轮的触发可以是该用户消息，也可以是 speaker 对该用户消息的公开回复（speaker 回复或 PASS 两种情况下 `@mention` 都强制）；**开关关闭时**按点名顺序各跑一轮强制响应（不触发反应链；若有 speaker，speaker 普通轮先跑，随后 mention 强制轮）。「必应」的验收口径是 `source = mention` 且 `status = replied` 且有 `publicSeq`；`forced_pass` / `forced_empty` 是失败，不是「已回应」。未被解析的 `@…` SHALL 原样留在用户消息正文里，SHALL NOT 报错、SHALL NOT 被删除。点名解析 SHALL 只作用于**用户消息**；agent 公开回复里的 `@` 只是正文。`speaker` 与 `@mention` 同时存在时，两者都跑（开启态 speaker 强制轮 / 关闭态 speaker 普通轮先跑，`@mention` 随后）。

#### Scenario: @B 强制 B 回应

- **WHEN** 自发反应开启，用户发「@乙 你怎么看？」且其它成员都 PASS
- **THEN** 「乙」的 step 满足 `source = mention`、`status = replied`、`publicSeq` 非空，且 `steps` 里没有 `forced_pass` / `forced_empty`；其公开回复进入时间线

#### Scenario: @B @C 按出现顺序

- **WHEN** 用户消息里先 `@乙` 后 `@丙`
- **THEN** 首个反应轮里「乙」排在「丙」前面（步骤顺序可观察），两者都被强制

#### Scenario: 最长名字优先

- **WHEN** 组里同时有「甲」与「甲二」，用户写 `@甲二`
- **THEN** 解析成「甲二」的成员 id，而不是「甲」

#### Scenario: 未匹配的 @ 留在原文

- **WHEN** 用户写 `@不存在的人 你好`
- **THEN** 消息照常写入，正文保留 `@不存在的人 你好`，不返回错误、不产生强制成员

#### Scenario: 关闭态 @mention 仍生效

- **WHEN** 自发反应关闭，用户带文本发送、不点为发言者但 `@乙`
- **THEN** 「乙」跑一轮强制响应（source=`mention`），不触发反应链；其它未被点名的成员不产生消息

#### Scenario: speaker 与 @mention 都跑

- **WHEN** 自发反应开启，客户端点名「甲」且用户文本里 `@乙`；甲产生公开回复，或甲 `group_react {pass:true}`/空 `message`
- **THEN** 「甲」先跑（source=`speaker`），随后「乙」在首个反应轮被强制（source=`mention`）；两种情况下「乙」都必须 `status = replied` 且有 `publicSeq`

#### Scenario: 关闭态 speaker 与 @mention 都跑

- **WHEN** 自发反应关闭，客户端点名「甲」且用户文本里 `@乙`
- **THEN** 「甲」先跑普通轮（source=`speaker`），随后「乙」跑强制轮（source=`mention`）；`steps` 两步都可观察

### Requirement: 群上下文跨核心重启存活

群的工作区上下文 SHALL 在核心重启后对**存量群**仍然可用：成员反应轮取工作区前 SHALL 先按需重注册群上下文（`ensureContext`，统一入口 `ensureGroupContext`），不得因 sidecar 内存上下文随重启丢失而对存量群报 `unknown_context`。`ensureContext` 异常 SHALL 包成 `GroupException`；`getWorkspace` 返回 ok 但工作区为空串 SHALL 按可归因错误处理，MUST NOT 静默以空工作区建成员。**自定义工作区持久化**：组行在 `sessions.workspace` 里保存设置值；重启后上下文新建（`created:true`）SHALL 以**持久化值**作为缺省工作区重注册（无设置时仍用缺省 `ConfigService.homeDir`），成员随之继承同一目录。幂等仍指**同进程上下文仍在**（`created:false`）时不覆盖已有工作区；升级前创建的旧组（`workspace` 为 `NULL`）行为等同变更前。新建群与单会话的既有行为不变。

#### Scenario: 重启后存量群成员轮可反应

- **WHEN** 建群（reactionsEnabled 开启）并加成员、发一条消息确认能反应；随后**同一数据库**重建 sidecar / 核心实例（模拟重启，内存上下文丢失），对同一存量群再发一条消息
- **THEN** 成员轮成功反应：链 `status=='completed'` 且步 `replied`/`publicSeq` 非空（不以「非 steps=0」判——失败步也让 steps>0），不报 `unknown_context`

#### Scenario: 同进程幂等重注册不覆盖已有工作区（回归守卫）

- **WHEN** 群上下文仍在（同进程，未重启），再次触发 `ensureGroupContext`
- **THEN** `created:false`，该群已有工作区不被覆盖（读 `getWorkspace` 验证）

#### Scenario: 重启后自定义工作区保留

- **WHEN** 某群经 `group.create` / `group.setWorkspace` 设了自定义工作区，核心重启后触发该群成员轮
- **THEN** 组上下文的工作区等于该持久化目录（读 `getWorkspace`，不是 `ConfigService.homeDir`），成员轮仍可反应、不报 `unknown_context`；成员继承到同一目录

#### Scenario: 新建群与单会话不受影响（回归守卫）

- **WHEN** 重启后新建群发消息，或打开存量单会话
- **THEN** 新建群正常反应（创建时已注册，未设工作区时用缺省）；单会话恢复时若有持久化工作区则用它、`NULL` 时用缺省，行为不变

### Requirement: 群链失败可归因

链 `failed` 时 SHALL 有可归因真因并经 `group.chain` 的 `error` 字段返回（字段形状见 MODIFIED「群聊 RPC 面」）；界面 SHALL 以独立提示（`group-chain-error`，不复用加载/视图错误提示）显示该真因，一过性（下次发送清除）。**现状纠正**：组链 failed 时界面此前什么都不显示（`turn.failed` 群分支被吞属 residuals），本需求新增真因显示。`completed`/`cancelled` 时 `error` SHALL 为 null，不显示旧错。

#### Scenario: 失败链返回真因并显示

- **WHEN** 一条链因成员轮异常（如 `unknown_context` 或 provider 错误）进入 `failed`
- **THEN** `group.chain` 回包含非空 `error` 且含该原因文本；界面 `group-chain-error` 显示该真因

#### Scenario: 非失败链不带旧错（回归守卫）

- **WHEN** 链 `completed` 或 `cancelled`
- **THEN** `group.chain` 的 `error` 为 null；界面不显示 `group-chain-error`

### Requirement: 组工作路径切换

核心 SHALL 提供 `group.setWorkspace {groupId, workspace}`（契约形状见 `web-core-shim` 的「工作路径 RPC」）。该方法 SHALL：校验路径（绝对、存在、是目录）→ 确保组上下文存在并 `set_workspace` → 写 `sessions.workspace`（核对恰好一行）→ 传播到所有在册成员实例的上下文 → 返回重读的组会话。反应链或任一成员运行中 SHALL 返回可归因 busy（不排队、不中途换根）；路径非法 SHALL 返回可归因错误且**组上下文、成员上下文与库值都不变**；kind 不是组 SHALL 拒绝并指向 `session.setWorkspace`。

`group.create` 带 `workspace` 时 SHALL 把设置值落库（不再只存在内存里）；省略时写 `NULL`（缺省口径不变）。`workspace` 只有空白字符 SHALL 视为省略（写 `NULL`、用缺省）；显式非空但不合法（非绝对、不存在、不是目录）SHALL 返回可归因错误且**不创建组会话行**。

#### Scenario: 建组带工作区会落库

- **WHEN** 客户端调用 `group.create {workspace: <已存在目录>}`
- **THEN** 返回的组带该 `workspace`，`group.list` / `session.list` 读回同一值；核心重启后该组仍在该目录（见「群上下文跨核心重启存活」）

#### Scenario: 切组工作区写库并传播

- **WHEN** 客户端对一个有两个成员的组调用 `group.setWorkspace` 指向另一个已存在目录
- **THEN** 返回的组 `workspace` 为新值、库中该列已更新；组与两个成员的上下文都切到新目录；下一次成员轮在该目录里读相对路径

#### Scenario: 非法路径与忙状态不改任何状态

- **WHEN** 客户端调用 `group.setWorkspace` 传不存在 / 非绝对 / 指向文件的路径，或该组正有反应链 / 成员在运行
- **THEN** 分别返回可归因错误 / 可归因 busy；组上下文、成员上下文与 `sessions.workspace` 都保持原值，随后一次成员轮仍在原目录

#### Scenario: 传播失败可归因且下一轮收敛

- **WHEN** 切换时某个成员实例的上下文更新失败（例如上下文已失效）
- **THEN** 返回可归因错误并点名该成员；组与库已切换到新目录，该成员下一轮开始对齐到新目录（不退化为静默失败）

### Requirement: web 组视图的群工作路径栏

手机布局 SHALL 在群资料页内按群工作路径、群公告、成员的顺序提供这些控件；工作路径和公告各为独立区块。下文关于右栏和窄屏抽屉的位置规定及场景适用于 640 CSS px 及以上。

web 群视图的右栏（`id="group-members"` 的 `<aside>`）SHALL 在群信息顶部提供「群工作路径」栏：显示该组的 `workspace`（非空时保留原始值供查看；`null` 时显示「缺省（应用主目录）」），长路径 SHALL 优先呈现末级目录并标明属于 PC；截断时用鼠标、触摸或键盘均可展开全文，桌面悬停（`title`）也可看全文，点「切换」SHALL 打开**文件夹选择对话框**（应用内的浏览框，数据源为核心 `workspace.listDirs`；点文件夹进入下一层、「上级」/ 面包屑回退、「选择此目录」确认、「取消」不发写请求；框内 SHALL 有可编辑的路径地址栏，值与当前文件夹双向同步，Enter / 「跳转」把路径交给 `workspace.listDirs` 校验：合法导航、非法就地报错且不跳、不发写请求；浏览（点选）仍是主交互，MUST NOT 只剩文本输入），确认后走 `group.setWorkspace` 并在成功后重拉组数据。对话框高度 SHALL 固定为视口约 70%（`dvh` 视口占比，MUST NOT 随子文件夹数量变化、换文件夹 MUST NOT 跳变；子文件夹多时列表在框内滚动，MUST NOT 撑满屏幕）；面包屑顶层 SHALL 是「此电脑」（Windows），盘符根的「上级」可回「此电脑」并切换其它盘，停在「此电脑」时「选择此目录」MUST 禁用（它不是真实目录）。对话框层级 SHALL 高于群视图顶栏与主区覆盖层（MUST NOT 被顶栏画在上面）。

该栏 SHALL 只装工作路径：MUST NOT 扩成「群公告」功能（无公告正文输入、无历史、无未读、无公告编辑入口）。链运行中（`busy` / 链 `running` / 有成员在流式）SHALL 禁用「切换」并给出可读原因，MUST NOT 只在点击后才报错。保存失败 SHALL 在对话框内就地显示可归因错误文本、保持对话框打开、已保存路径的显示不变。窄屏（低于产品既有 `xl` 断点）时该栏随成员名单一起收进右侧抽屉，MUST NOT 另做一套浮层，MUST NOT 覆盖会话列表。

#### Scenario: 群工作路径下方紧邻群公告

- **WHEN** 用户打开一个群聊（`xl` 及以上，成员名单是静态右列）
- **THEN** 页面存在 `group-workspace` 栏，显示该组当前工作路径，下方紧邻群公告，公告下方为成员名单（`group-members-list`）；成员卡片、齿轮面板、双标签都不受影响

#### Scenario: 长路径截断且可看全文

- **WHEN** 组的 `workspace` 是一个很长的路径
- **THEN** 栏内路径单行呈现并保留末级名称，显示 PC 归属、右栏不出现横向溢出，该元素的 `title` 是完整路径；打开的选择框以该完整路径为起点（框内地址栏逐字显示，可编辑）

#### Scenario: 地址栏可编辑且与文件夹同步

- **WHEN** 用户在群文件夹选择框的地址栏输入一个已存在目录并按 Enter（或点「跳转」）
- **THEN** 客户端用该路径调 `workspace.listDirs`，成功后列表 / 面包屑 / 地址栏都切换到该目录，地址栏值始终等于当前文件夹；输入非法路径时框内就地显示含路径与原因的错误、列表与地址栏仍停在原目录、不发任何 `group.setWorkspace`

#### Scenario: 在栏里切换成功

- **WHEN** 用户在栏里点「切换」，在文件夹选择框里点进一个子目录并点「选择此目录」
- **THEN** 客户端发出 `group.setWorkspace {groupId, workspace: <该子目录绝对路径>}`（payload 逐字可断言），成功后栏显示新路径、成员名单与时间线不丢；MUST NOT 发出 `session.setWorkspace`

#### Scenario: 保存失败就地可归因

- **WHEN** 用户在框里选中一个核心拒绝的目录并点「选择此目录」，核心返回可归因错误
- **THEN** 对话框内就地显示该错误（含路径 / 原因），对话框保持打开，栏里仍显示原来的已保存路径；页面无未捕获异常

#### Scenario: 选择框盖住群视图顶栏

- **WHEN** 用户点「切换」打开文件夹选择框
- **THEN** 群视图顶栏中心位置的命中元素属于该对话框（层级高于顶栏与主区覆盖层），顶栏按钮不可被误点

#### Scenario: 链运行中不能切

- **WHEN** 该组正有反应链 / 成员在流式
- **THEN** 「切换」按钮禁用并给出可读原因（悬停 / 文本可读），点击不发任何写请求；链结束后可切换

#### Scenario: 窄屏收进成员抽屉

- **WHEN** 浏览器宽度低于既有 `xl` 断点，用户打开群聊
- **THEN** 右栏默认收起；打开「成员」抽屉后从上到下依次显示群工作路径、群公告和成员，用户可在抽屉内切换工作路径；页面没有横向溢出，会话列表仍可见、不被覆盖

#### Scenario: 工作路径与群公告各自独立

- **WHEN** 检查该栏的界面元素
- **THEN** 只有工作路径的显示 / 「切换」控件，没有公告正文输入框、公告历史或未读标记；切换工作路径只更新目录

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

### Requirement: 群聊并行反应模式（每组开关）

每个组会话 SHALL 有一个持久布尔开关 `parallel_enabled`（`sessions` 表列，JSON `parallelEnabled`）：开启 = 反应链按本条并行语义运行；关闭 = 既有串行语义逐字不变。**新建组 SHALL 默认开启（true）**；v12→v13 迁移 SHALL 把既有组行回填为关闭（false），升级不改变旧组体验（沿用 `reactions_enabled` 迁移先例）。单会话行带该列但不影响行为。`group.create` MAY 带 `parallelEnabled`；`group.update` SHALL 能改它；反应链运行中改开关 SHALL 返回可归因 busy。它是组设置（DB 列），MUST NOT 是 `config.json` 键。

**事件驱动执行器（并行开启时）**：每组仍只有一个执行器；反应按事件驱动循环运行——① 规划：取最新未反应公开 seq，选出「在组、非作者、`lastReactedSeq` < 该 seq、当前空闲」的成员并**立即起跑**（不等任何其他成员；并发上限 = 当前可反应成员数，不另设数字）；② 成员轮完成（回复 / PASS / 失败）→ 记 `lastReactedSeq`、按完成顺序落 steps（带 memberId）→ 重规划；③ 无可起跑成员、无在途成员、且无未反应新公开消息 ⇒ **quiescent**，链以 `stopReason = all_passed` 收尾。成员视图在**每轮起跑时**快照装配；起跑后同伴产生的公开回复 SHALL NOT 插入在途成员的视图，在该成员下一次起跑装配时可见（queue / catch-up，不做轮中重投影）。

**预算闸新不闸旧**：并行模式下 `maxRounds` 是每条用户触发的「新反应启动预算」——每起跑一个成员消耗 1 份，用户新发消息重置（与串行同）；预算耗尽 SHALL 只停**新反应启动**，在途成员 MUST 跑到完成（自动预算 MUST NOT 取消在途成员），drain 完链以 `stopReason = round_cap` 收尾；只有用户显式 `agent.cancel` 才停在途成员。定向 / 点名轮不计数、不被拦截。

**失败隔离**：并行模式下成员轮硬失败 SHALL 只标记该成员 failed（`turn.failed` 带 memberId 与原因），MUST NOT 中止整链；其 `Error: …` 公开行 SHALL NOT 成为新刺激；其他在途成员不受影响、后续反应照常规划。全部参与者都失败（无可起跑、无在途、无任何成功）时链 SHALL 以 `failed` 收尾（可归因）。**部分失败必须可辨**：并行链收尾时若 steps 含 failed 成员，链终态仍为 `all_passed` / `round_cap`，但 `group.chain` 的 steps SHALL 带成员级失败记录（memberId + 原因），界面 SHALL 在链结束提示中点名失败成员（不静默吞掉，MUST NOT 让「有成员失败」与「全员成功」在界面上不可区分）。

**共享工作区写排队**：同一**工作区**内，跨成员的**文件写工具**（`write_file` / `edit_file`）SHALL 经写锁串行（**锁键 = 规范化工作区路径**——组成员共享组工作区自然同键；成员经 `spawn_subagent` 派生的子 Agent 继承父工作区，同键被覆盖，MUST NOT 逃逸；读类工具不取锁、跨成员并行）；`run_command` MUST NOT 排队（已知限制，写入用户文档）。清单依据：`write_file` / `edit_file` 是既有有状态串行集合（`kSerialToolNames`）中可在 旧核心 分发层安全串行化的文件写子集；`browser_*` 已按上下文句柄隔离（各成员独立浏览器会话），无需组级锁。

#### Scenario: 慢成员不挡快成员

- **WHEN** 并行组里「甲」开始一个长任务（如 30 分钟工具轮），「乙」空闲且有未反应消息
- **THEN** 「乙」立即起跑自己的反应轮，不等「甲」完成；`runningMemberIds` 同时含甲乙

#### Scenario: 同伴回复下次装配可见（catch-up）

- **WHEN** 并行组「乙」的反应轮在途时「甲」产生公开回复
- **THEN** 「乙」的在途视图不被插入该回复；「乙」下一次起跑装配时视图包含「甲 说：…」

#### Scenario: quiescent 自然收敛

- **WHEN** 并行组所有可反应成员都对最新公开消息反应过（回复或 PASS），且无在途成员
- **THEN** 链以 `status = completed`、`stopReason = all_passed` 收尾，不再发出新的模型请求

#### Scenario: 预算耗尽只停新反应、在途跑完

- **WHEN** 并行组预算耗尽时「甲」的长任务仍在途
- **THEN** 不再启动新反应；「甲」不被取消、跑到完成；drain 后链以 `stopReason = round_cap` 收尾

#### Scenario: 失败隔离不中止整链

- **WHEN** 并行组「甲」的反应轮硬失败（provider 报错），「乙」在途、「丙」可起跑
- **THEN** 「甲」记 failed（`turn.failed` 可归因）、「乙」继续跑、「丙」照常起跑；链不进入 failed

#### Scenario: 全员失败才 failed

- **WHEN** 并行组全部参与成员的反应轮都硬失败
- **THEN** 链以 `status = failed`、`stopReason = failed` 收尾，steps 带各成员失败原因

#### Scenario: 文件写跨成员排队

- **WHEN** 并行组「甲」「乙」同时调用 `write_file` / `edit_file`（同一组工作区）
- **THEN** 两个写操作经工作区写锁串行执行（不交错）；两人的读类工具照常并行

#### Scenario: 子 Agent 写不逃逸

- **WHEN** 并行组「甲」经 `spawn_subagent` 派生的子 Agent（继承组工作区）调用 `write_file`，同时成员「乙」直调 `write_file`
- **THEN** 两路写经同一工作区写锁串行（锁键 = 工作区路径，子 Agent 与成员同键）

#### Scenario: run_command 不排队（已知限制）

- **WHEN** 并行组两名成员同时调用 `run_command`
- **THEN** 两个命令并发执行（不取组级写锁）；该限制写入用户文档

#### Scenario: 取消停在途成员

- **WHEN** 并行组链运行中客户端对组调用 `agent.cancel`
- **THEN** 全部在途成员被取消、不再启动新成员，回包带 `reactionChainStopped: true`；链状态 `cancelled`

#### Scenario: 开关关闭逐字串行

- **WHEN** 组 `parallel_enabled = false`（含全部迁移回填的旧组）
- **THEN** 轮结构、串行可见性、轮末触发、失败中止链、`runningMemberId` 单数语义与并行化前逐字一致

### Requirement: 并行组的可观察状态与界面

`group.list` 与 `group.chain` SHALL 新增 `runningMemberIds`（字符串数组，无在途成员时为空数组）；`runningMemberId` SHALL 保留并等于 `runningMemberIds` 首元素或 null（兼容既有客户端与串行模式）。并行组的 `group.chain.steps` SHALL 按**完成顺序**记录、每步带 memberId 与结果（replied / pass / failed）。web 组视图成员卡的「正在反应…」徽标 SHALL 按 `runningMemberIds` 集合渲染（并行组可同时多个绿点脉冲 + 可读文本）；头部链活动指示的流式成员名来源不变（`streamingMembers` / 回退 `runningMemberId`）。组设置区 SHALL 提供「并行反应」开关（显示与切换 `parallelEnabled`，走 `group.update`，链运行中禁用），位置与自发反应开关同排。**优先级**：并行组（`parallel_enabled = true`）的成员卡运行中判定以本条 `runningMemberIds` 集合为准；「web 组视图」成员卡片条款中「判定来源是 `group.list` 的 `busy` / `runningMemberId` 与按 `memberId` 归位的 `agent.streaming` 事件」的表述仅适用于串行组（该要求体量大约 150 行、冲突仅此一处判定来源从句，故以本条显式限定其适用范围，不做整块 MODIFIED）。并行链收尾时若 steps 含 failed 成员，界面 SHALL 在链结束提示中点名失败成员（与「群聊并行反应模式」的部分失败可辨条款一致）。

#### Scenario: runningMemberIds 复数暴露

- **WHEN** 并行组「甲」「乙」同时在跑，客户端读 `group.list` 与 `group.chain`
- **THEN** 两处 `runningMemberIds` 都含两个成员 id；`runningMemberId` 等于首元素

#### Scenario: 多成员同时显示运行中

- **WHEN** 并行组两名成员同时在跑
- **THEN** 两张成员卡都显示绿点脉冲 + 「正在反应…」可读文本；完成者变灰点，另一人不受影响

#### Scenario: 断线重连后多成员状态恢复

- **WHEN** 并行组两名成员在跑时 web 客户端断线重连（`streamingMembers` 内存态丢失，靠 `group.list` 恢复）
- **THEN** 两张成员卡都按 `runningMemberIds` 恢复「正在反应…」，不只首元素

#### Scenario: 组设置里切换并行开关

- **WHEN** 用户在组设置区切换「并行反应」并保存
- **THEN** 走 `group.update` 持久化、下一次链生效；链运行中该开关禁用

#### Scenario: 部分失败在链结束提示中可辨

- **WHEN** 并行链收尾（`all_passed` / `round_cap`）且 steps 含 failed 成员
- **THEN** 界面在链结束提示中点名失败成员（计数或名字），不与「全员成功」不可区分

### Requirement: 群主与发言路由

每个可派工的群（含子群） SHALL 有且仅有一个群主。`sessions.owner_member_id` 和 `ownerMemberId` 指向本群有效的内部成员 ID 或外部参与 ID，ownerKind 明确区分两者。`group.update` 省略该字段保持不变，显式 null、外群或已移除成员一律拒绝。无有效群主的旧群仅可修复或查阅，MUST NOT 退回全员发布或全员反应。内部主持时，唯一内部成员自动担任群主并直接响应。外部主持时，只有外部群主拥有工作发布、标完成和撤回权，目标群禁止为其生成模型步骤。一位内部成员直接响应，多位内部成员须明确指定接收人。外部主持用跨群请求记录实际选择，不伪造群主模型用量。以下群主合并轮及模型路由约束适用于内部主持。

**合并轮（群主判断与发言同体）**：自发反应开启且组有群主时，符合反应条件的公开消息触发反应前的**候选规划** SHALL 先由群主的**成员实例**跑**一轮**（change `persistent-group-owner` 2026-12-03 重新设计）。该实例 SHALL 是群主**发言所用的同一个实例**（`ensureMemberAgent` 的既有实例、句柄 `<groupId>::<memberId>`）；MUST NOT 另起第二个实例、MUST NOT 使用一次性自拼输入的无实例调用。该轮 MUST NOT 是独立的「只判断不发言」轮型：需要安排下一波或在合并轮显式交卷时，它调用结构化工具 `group_route`（非空合法正文可以省略 `pass`，单人群可以省略 `members`，见「group_route 合并轮工具与危险区守卫」），其中 `pass` / `message` 与可选 `attachment_ids` 是群主**自己作为普通成员**的反应（显式布尔值语义与 `group_react` 一致：`pass=true` 忽略 `message`；`pass=false` 且正文或合法附件非空 ⇒ 公开回复行），`members` 是它安排的**下一波**接话成员（有序；`[]` 合法）。群主合并轮 MUST NOT 写私有决策行（该行已删除）：它的记忆 = 下一轮在视图里看到「我点名后谁说了什么」。合并轮是群主实例上的一轮真实请求，**占用群主自己的上下文窗口**（压缩按既有逐成员作用域兜底），并**计入该组的反应轮数预算**（见「预算口径」）。其 token 与 model 计量可观察（见「可归因」）。

**群主永远可以发言；自点名忽略**：群主的 `pass`、`message` 与可选附件决定它这一轮说不说、说什么；`members` 里**包含群主自己 ⇒ MUST 被忽略**（剔除并写一行核心日志）——群主说不说只由 `pass` 决定，MUST NOT 由「它是否把自己写进名单」决定。**群主被 `@显示名` 点名**时 SHALL 沿用 mention 强制语义：该轮必须发言（`pass=false` 且正文或合法附件非空；`pass=true` 按既有 `forced_pass` 记失败），同时照常给出 `members`。

**Wave 屏障（同请求定向屏障）**：在**同一请求内**，群主一轮点名 `members` 后，**该请求的下一波群主轮（`new_wave`）** SHALL 等本波所有被点名成员到达**任一终态 step 状态**（封闭词表 `kReactionStepStatuses` 的全部 7 个：`replied` / `passed` / `forced_pass` / `forced_empty` / `empty` / `failed` / `cancelled`）才起跑；成员之间 MUST NOT 互相等待；中途新公开消息 MUST NOT 打断当前波次成员的执行；`@` 其他成员（用户 mention / `speaker` 定向点名）MUST NOT 被 wave 阻塞，照旧立即起跑。链取消 / 停链 SHALL 清空 wave 状态（不得挂死）。群主自己的公开回复 MUST NOT 推进触发（它属于本波；触发只由被点名成员的公开回复推进），否则串行会在同一轮里先跑群主回复再跑本波成员、破坏 wave。本要求是**同请求定向屏障**，MUST NOT 实现为「所有成员每轮互等」的轮末屏障；在开启并行反应（`parallelEnabled = true`）的多人群中，前序请求已完成群主路由并进入后台异步执行的在途成员 MUST NOT 阻塞**后续新用户请求**启动空闲群主（见「并发群中旧请求在途成员不得阻塞后续请求的空闲群主」）。

**候选收窄与优先级**：有群主时，「公开消息触发反应轮」的成员选择规则收窄为 **群主 `members` 过滤自点名后的有序集合 ∩ 既有规则**（在组、非作者、`lastReactedSeq` < 触发 seq）；「群聊并行反应模式」（`group-parallel-reactions` ADDED）① 规划的选人规则同样收窄——并行规划从本条已收窄的候选集取子集，MUST NOT 绕过群主按「空闲即起跑」全员起跑。**首个反应轮的 `@mention` 点名成员**（本次发送用户文本里被 `@显示名` 点名，与主 spec 的作用域一致：mention 强制只作用首个反应轮、消费一次即清空）SHALL 无条件并入候选且排最前——必应是硬语义，群主无权否决；后续反应轮不再因该次点名强制。`speaker` 定向轮与安静态 `@mention` 定向轮 MUST NOT 经过群主轮。串行与并行模式都适用。每条触发只跑一次群主轮（同一触发的后续规划复用同一结论），**唯一受控例外**为：在保持同调度步 `publish`/`claim` 互斥（`work_turn_conflict`）不变的前提下，任意成员数（含多人群）的群主在本群主步显式发布了至少一项仍开放、未指定 `inviteMember`（且无前任 `previous` 归属、未被 `unavailable` 阻断）的新工作，且经 `route_work` 解析后未路由任何其他成员（`selected.is_empty()`）时，在未取消且满足 `maxRounds` 预算条件下 SHALL 自动推进新波次（`wave += 1`）为该群主安排一次全新 `stepId` 的自领调度步；若群主在该自领步未再发布新工作即结束，则不再续轮。

**收敛**：群主一轮 `pass=true` 且 `members=[]`（过滤后）且无在途成员、在途操作、未恢复失败与上述群主本步无邀发布自领续轮条件 ⇒ 群主判断「无人需要回应」：无候选、链以 `all_passed` 收尾，决策记 `selectedMemberIds: []` + `fallback: false` + 说明选空的 `reason`（MUST NOT 当成失败）。若 `pass=false` 且有公开回复，该公开回复**不推进触发**（见 Wave 条款）；触发只由被点名成员的公开回复推进。满足「群聊自动等待和收尾」且无需选人时不强求空路由。宿主没有收到选人决定时不得伪造 routingDecisions、模型用量或成员发言。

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

- **WHEN** 合并轮返回 `pass=true` 且 `members=[]`，且没有在途成员，没有在途操作、未恢复失败或本步无邀发布自领续轮条件
- **THEN** 无成员起跑（除 mention），链以 `stopReason = all_passed` 收尾；`routingDecisions` 记 `selectedMemberIds: []`、`fallback: false`，`reason` 说明「群主判断无人需要回应」

#### Scenario: 多人群群主无邀发布工作后自动安排下一自领步且不循环

- **WHEN** 多人群（成员数 >= 2）内群主在步骤 1 调用 `group_work(publish)` 发布至少一项未指定 `inviteMember` 的开放工作，且未通过 `inviteMember` 或 `group_route` 有效路由任何其他成员（`route_work` 后 `selected` 为空），在剩余 `maxRounds` 预算内结束步骤 1
- **THEN** 同步骤内尝试 `claim` 仍严格返回 `work_turn_conflict`；步骤 1 结束后调度器自动推进新波次并为群主安排全新 `stepId` 的步骤 2，群主可在步骤 2 合法 `claim` 并执行受限工具；若群主在步骤 2 未再发布新工作即结束，链立即收敛不循环；若步骤 1 同时包含有效其他成员派工（`selected` 非空）或仅发布了指向不可用成员的邀请（无无邀工作），则不误触发自领续轮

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

### Requirement: group_route 合并轮工具与危险区守卫

`group_route` SHALL 是**合并轮的终态控制工具**（与 `group_react` 同口径的终态工具）：只在群主合并轮作为控制工具注入 `toolsJson`，MUST NOT 进入 `ToolCatalog`、MUST NOT 进入模板工具清单、MUST NOT 写 tool 行、MUST NOT 产生工具活动卡片；模型调用它即本轮终点。

**群主工具契约**　`group_route` 的 `input_schema` 要求字符串 `message`，多人群还要求字符串数组 `members`。布尔值 `pass` 仅在有合法非空正文时允许省略，附件沿用 `attachment_ids`。单人群无需选人时可省略 `members`，保留旧的空数组输入。多人群工具定义只列出其他内部成员的显示名，执行时仍复核在群身份。`pass`/`message` 与显式提交的合法图片或视频是群主**自己作为普通成员**的反应（`pass=true` 忽略正文与附件；`pass=false` 且正文或合法附件非空 ⇒ 公开回复；`pass=false` 且正文和附件均空 按既有 `empty` 口径）；`members` 是**有序**（= 起跑优先级）的显示名数组，与未移除成员显示名**空白不敏感匹配**（两侧去掉全部空白后相等即命中，按名单**规范名**收敛），重复按规范名去重，`members: []` 合法。**包含群主自己的规范名 ⇒ MUST 剔除并写一行核心日志**（不改变群主本人按上述规则作出的发言决定）。结论 MUST 只来自该工具的参数，MUST NOT 解析正文。

**群主轮工具面**：群主合并轮的 `toolsJson` SHALL 含该成员**生效工具** + `group_route`，且 MUST NOT 注入 `group_react`（本轮的终态控制工具是 `group_route`）。普通成员轮保留 `group_react` 契约。符合自动等待或收尾条件时不要求调用。需要显式交卷时 `group_route` 只接受一次合法调用：多次 / 形状非法 / 未知名字 ⇒ 该次调用收 `is_error` `tool_result`（极简一行，含原因 + 名单 + 重调），与纯文本提醒共用步骤纠正预算。仍需显式交卷的纯文本轮追加「请以 group_route 收尾。」；仅含普通工具的工作轮先执行并回投结果。

**危险区守卫 v2（思考模式）**：当本次请求的思考模式开启时，请求中「**最后一条 user 消息之后的整段 assistant 连续段**」里的**每一条** assistant 消息都 SHALL 带 thinking 块（实证：P1 `[纯文本, THINK]`⇒400 / P2 `[THINK, THINK]`⇒200 / P3 `[THINK, 纯文本]`⇒400 / P4 `[纯文本]`⇒400；用户真实库 270 条视图原样 POST=400）。守卫 SHALL 对该段内**每一条**无 thinking 的 assistant 改写为 **user 角色注记**：`{'role':'user','content':'（系统注：这是你刚才的公开发言，原样保留）\n<原文>'}`；MUST NOT 丢弃该行内容；MUST NOT 修改数据库；每条改写的行 SHALL 写一行核心日志（点名 seq 与原因）。带 thinking 的 assistant 与尾段之外的历史 MUST NOT 被改写。思考模式关闭时 MUST NOT 改写。守卫作用于**所有**模型请求（普通成员轮 / 群主合并轮 / 工具轮循环里的每一次请求），因为普通成员的并行时序同样会产出危险区形状。

#### Scenario: 群主参数声明与实际校验一致

- **WHEN** 读取 `kGroupRouteToolDefinition` 的 `input_schema`
- **THEN** 多人群要求 `message` 和 `members`，单人群要求 `message`。内置和外部群主的声明一致，明示无非空正文时仍须提供布尔值 `pass`。不改变普通成员工具

#### Scenario: 已明确交正文的群主漏填沉默标记

- **WHEN** 当前群主单独调用本轮可用的 `group_route`，原始对象没有 `pass` 键，`message` 是去掉首尾空白后非空的字符串
- **THEN** 仅在决定是否发言时按 `false` 处理，保留原始参数。其余校验通过时正常发布一次，不为该缺键消耗纠正次数或要求模型重写
- **AND** 不可用的工具、无效接话人、在途操作和附件权限仍按原约束处理。不得拆开发送或先发正文。显式 true 仍不发，显式 null、错误类型和缺键且没有有效正文时不推断发言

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

### Requirement: 群主管理界面

组视图 SHALL 展示当前群主的名字和可读徽标，支持把群主转让给其他在册成员。移除群主前提示先转让，不提供清空群主操作。旧群需要修复时显示选主或补首位成员入口。内部主持的单人群标明唯一成员为群主。外部主持时标出外部群主，单独列出内部回复者和外部参与者。最近的实际分派仅在过程详情显示，群头只提示当前仍需等待的人。

#### Scenario: 转让群主

- **WHEN** 用户在乙的卡片上选择「设为群主」
- **THEN** 调用 `group.update` 将 ownerMemberId 改为乙，保存成功后徽标和群设置同步变更，失败后保留原显示

#### Scenario: 群主徽标可读

- **WHEN** 组有内部群主「乙」
- **THEN** 乙的成员卡显示可读「群主」徽标（读屏可达，非仅颜色区分）；其它成员卡无徽标

#### Scenario: 链运行中群主管理禁用

- **WHEN** 反应链运行中
- **THEN** 群主转让及移除操作禁用并给出可读原因，服务端拒绝相同的并发请求

#### Scenario: 只显示外部身份的管理能力
- **WHEN** 操作者查看外部群主 A 与唯一内部成员 B
- **THEN** A 显示来源和外部群主身份，不能在此修改 A 的实例模板、查看 A 的私有上下文或将 A 选作本群回复者。B 可直接回复且没有群主徽标

### Requirement: 外部 harness 成员

组会话 SHALL 允许成员使用的模板引用 Codex 或 Antigravity 的已登记或内置执行目标（外部 harness 成员）。外部成员 SHALL 与 HTTP provider 成员走**同一套**调度：候选选择（在组、非作者、`lastReactedSeq`）、`@mention` 强制、群主路由收窄、串行/并行模式、反应轮数预算、`group.chain` 的步骤与封闭状态取值；成员选择逻辑 MUST NOT 因为成员的 provider 是外部类型而特判或跳过。外部成员的一轮 SHALL 由外部 runner 执行（见 `external-harness-agent`），MUST NOT 创建模型投影用途的 sidecar 上下文、MUST NOT 走本产品的工具循环。

#### Scenario: 外部成员首轮与后续触发
- **WHEN** 群成员使用外部执行目标参与多轮对话
- **THEN** 外部成员的上下文 SHALL 按「native-thread 增量上下文与 bootstrap」投递：通过对应协议在原生会话注入人格；首轮 turn 发 bootstrap 情境（群名册 + 触发消息），之后只投递该成员 `external_last_seq` 之后的新公开行，并 MUST 经逐成员投影过滤（他人私有行剔除、他人公开行加「Y 说：」、用户消息原样），且 MUST 去掉作者是本人的公开行。群成员名册 SHALL 每轮现读，成员增删/改名在下一轮外部输入里可见。外部成员 MUST NOT 参与本产品的层级压缩：`summary_nodes` MUST NOT 出现它的成员作用域行；它 MUST NOT 产出 `ContextBreakdown` 或占用环。

#### Scenario: 正常或强制反应轮完成
- **WHEN** 外部成员提交反应结果或遗漏交卷
- **THEN** 外部成员的反应轮需要显式交卷时 SHALL 通过 MCP 工具 `group_react` 表达沉默/发言（见「作为 MCP server 的 group_react 桥」），语义与内置完全一致：`pass=true` ⇒ 不写公开行；`pass=false` 且正文或合法附件非空 ⇒ 公开交卷正文与所选图片或视频；两者均空 ⇒ `empty` / `forced_empty`；强制轮 `pass=true` ⇒ `forced_pass`；交卷 SHALL 遵守同一有界预算，非法调用回一行 isError 结果，仍需交卷却缺交卷时的私有提醒为「请以 group_react 收尾。」。最终公开行 SHALL 存交卷正文与已核准的公开图片或视频引用、`author` 为该成员 id、`visibility=public`；思考与工具过程 SHALL 落 `private-to-author` 行。MUST NOT 回退到文本 `[PASS]` 匹配。

#### Scenario: 外部成员详情与生效值
- **WHEN** 用户查询群列表、查看成员或编辑覆盖
- **THEN** **界面（覆盖既有「成员卡必须有占用环」「成员视图按快照显示」的适用范围）**：外部成员的成员卡 MUST NOT 画占用环（紧凑环与完整环都不画），SHALL 显示可读的「外部」徽标（文本，非仅颜色）；工作状态徽标照旧。`group.view` 对外部成员 MUST NOT 返回用历史拼的假快照，也 MUST NOT 复用「本次运行内没发过言」的文案；它 SHALL 返回外部占位（`external: true` 与一段可读说明：上下文由外部 harness 原生 thread 管理、本视图不显示占用环、thread 丢失后更早的 native 历史不可恢复）。`group.list` 的成员 `effective` 对外部成员 SHALL 给 `{providerKind, model, thinkingEffort}` 一类可读字段，MUST NOT 声称它使用本产品的工具清单或窗口；成员编辑面板的「生效结果」对外部成员 MUST NOT 渲染本产品的工具清单/思考模式，SHALL 改为显示 provider 类型、模型、思考强度与一句「工具由外部 harness 自带」。

#### Scenario: 覆盖层与成员释放
- **WHEN** 用户调整成员覆盖或销毁成员实例
- **THEN** 外部成员的覆盖层 SHALL 应用「提示词追加」「思考强度」与「`tools` 子集」三项，与内置成员同语义（2026-12-05 用户裁定；`tools` 子集收窄该成员经 MCP 桥暴露的应用工具面）；成员编辑面板 SHALL 对外部成员提供该控件。移除外部成员、删除组、删除会话与应用停机 SHALL 按实例生命周期回收其外部进程（见 `external-harness-agent`），MUST NOT 留下孤儿。

#### Scenario: 任命与主持
- **WHEN** 群主变更或进入群主合并轮
- **THEN** 外部成员可担任群主。`group.update {ownerMemberId}` 对外部成员与内置成员**同语义**接受。外部群主的合并轮 SHALL 由其 runner 执行：turn 输入带当前职责与可见群名册，需显式交卷时，`group_route` 经 MCP 桥交卷（按群规模确定的必填字段与可选附件字段的 schema 与内置逐字一致；交卷纪律与 `group_react` 同款——闩锁 / `isError` 一行 / 有界纠正，提醒句为「请以 group_route 收尾。」）；自我提名过滤、空白不敏感名单匹配、波次屏障、预算计次全部复用 `group_service` 既有逻辑，MUST NOT 因群主是外部成员而特判或跳过。群主选择入口 SHALL 对外部成员照常可选。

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

### Requirement: 群聊输入、空群和成员活动可操作

Web SHALL 在用户点击旧空群修复引导时打开添加成员对话框以配置首位成员并同时设为群主；成员加入后可点名或按本群配置发送。单群聊 Enter 发送、Shift+Enter 换行、输入法组词确认不触发发送。成员视图 SHALL 在既有权限内展示该成员的真实工具详情。群聊总视图 SHALL 在公开消息气泡间穿插仅供操作者阅读的工具摘要。摘要 MUST NOT 成为公开消息、触发反应或进入其他成员的上下文、摘要或投递队列。

#### Scenario: 添加人与中文输入

- **WHEN** 打开待修复的旧空群并使用添加入口，随后用中文输入法给新成员写一行
- **THEN** 能从引导打开添加成员窗口，选择模板并确认显示名；在聊天输入框确认候选字不发送，完成组词后按 Enter 只发一次

#### Scenario: 文件复核与交卷

- **WHEN** 外部成员读文件后通过 group_react 交卷
- **THEN** 总视图显示一次读取摘要和一条公开回复，成员视图保留读取详情与已有的交卷信息；其他成员只收到公开回复，私有参数、结果、思考均不进入公开消息

### Requirement: 混合群换任后首轮路由可核对

群空闲时更换群主，应用 SHALL 让下一次普通群触发由新群主主持，使用现有路由决定、步骤及界面提示呈现真实结果。确认路由工具不可用时 SHALL 明示成员名、工具和失败原因，结束本次群主步骤；公开时间线及其他成员的上下文不得收到伪造的调度或错误发言。

#### Scenario: 换任后派工并保留历史

- **WHEN** 网关群主已成功调度 Codex 和另一网关成员，用户把这个已运行的 Codex 设为群主，发言人留空且消息不含强制点名
- **THEN** 新触发的路由决定归新群主，指定成员收到任务并执行，原群主按普通成员身份参与；重开群后仍能区分换任前后的公开发言和工具归属

#### Scenario: 群主工具同步失败

- **WHEN** 新群主的客户端未能就绪，群主步骤因路由工具不可用而失败
- **THEN** GUI 显示本轮群主和 `group_route` 不可用的原因；步骤记录为失败，沿用既有无成员起跑的链收尾，结束「正在反应」指示，允许用户继续发送下一条任务

### Requirement: 群聊总视图按成员折叠工具动态

系统 SHALL 为同一提问归并一个可展开的过程入口，长操作显示当前实际动作。完成后默认不显示调用次数和已恢复失败的计数，成员分组、次数及失败逐次保留在详情中。单次工具失败不等同于整轮失败。取消或中断 SHALL 有可区分的状态。展开后工具调用行仅显示工具名和各项状态。任务事件行按权限显示任务编号、公开标题、执行人、动作、状态和安全摘要。总视图的过程记录 MUST NOT 暴露私有参数、命令行、文件路径、输出、原始错误或私有正文。普通网关和 Codex SHALL 遵循同一展示规则。

#### Scenario: 并行成员穿插发言并收到迟到结果

- **WHEN** 甲开始搜索，乙连续启动两次读取，甲公开发言，乙的两次读取随后逆序完成，乙又启动第三次读取
- **THEN** 同一入口的详情依次展示甲的搜索摘要、乙的两次读取摘要、甲的发言、乙的新读取摘要；每个结果更新自己的调用。成员轮次结束后，即使没有公开发言，新轮的调用也另起一组

#### Scenario: 成功交卷、沉默与失败

- **WHEN** 成员仅成功调用 group_react 公开发言或选择沉默，或群主成功调用 group_route
- **THEN** 总视图保留公开发言，沉默和分派决策留在过程详情，成功内部动作不增加工具计数；实际失败可以定位到成员和失败状态，具体原因留在其有权查看的详情中

#### Scenario: 刷新与展开

- **WHEN** 用户展开乙的工具组并上翻，收到后台结束事件，然后补载更早一页或切回群聊
- **THEN** 展开状态和非贴底阅读位置保持稳定；重新打开会话仍可按同样顺序查看这些调用和公开发言

### Requirement: 群成员私有过程按连续工具分组

成员视图 SHALL 将同一成员、同一轮内相邻的工具默认折成一行。可见正文、思考或轮次边界 SHALL 分隔工具。展开后按首次出现顺序列出名称、状态及已有真实详情。详情可包含参数、结果、失败原因及已有附件入口；普通网关和 Codex 使用同一交互。成员切换 MUST NOT 串入另一成员的内容或展开状态。

#### Scenario: 相同流程在两种后端的详情一致

- **WHEN** 普通网关成员与 Codex 成员分别产生说明、两个相邻工具（一个失败）、结论
- **THEN** 两者各自按「说明、2 次调用含 1 次失败、结论」展示。展开后可核对失败项及真实结果；重开后重现同样顺序，纯文字轮没有工具组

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

### Requirement: 群聊公开发言支持在文字之间展示已分享的图片

普通成员的 `group_react` 和群主的 `group_route` SHALL 用相同格式发布图文。公开范围由本条消息已校验并保存的 `attachment_ids` 决定。正文中的 Markdown 图片节点 `![说明](attachment:ID)` SHALL 将对应的已公开图片放在该位置，保留前后文字顺序。正文没有放置的图片 SHALL 按附件列表的首次出现顺序在文末各显示一次。群总视图、成员视图中的同一公开消息及历史回放 SHALL 使用同一规则。

#### Scenario: 两段文字各自配图

- **WHEN** 消息依次写入“方案 A”、`![A](attachment:a)`、“方案 B”、`![B](attachment:b)` 和结论，已校验附件列表为 `[b, a, c]`
- **THEN** 同一气泡按“方案 A、图 a、方案 B、图 b、结论、图 c”显示，两张正文配图都不在文末重复；重开会话后顺序相同

#### Scenario: 沿用普通附图和纯图片回复

- **WHEN** 成员仅提交附件列表，或正文是普通说明且没有 Markdown 图片节点
- **THEN** 图片依附件列表顺序出现，普通说明如有则出现在图片前方；旧消息没有附件时沿用原正文样式

#### Scenario: 未分享的图片和缺失的图片

- **WHEN** 正文引用了未列入本条消息的 ID，即使该图曾在别条消息公开
- **THEN** 该位置只显示替代文本或中性占位，不查询附件、不发起浏览器图片请求，也不通过提示透露该 ID 是否存在；若引用属于本条消息但文件丢失，则原位显示缺失提示并继续展示后文

#### Scenario: 示例代码与重复引用

- **WHEN** 代码块、行内代码或转义文本中出现图片写法，或作者在正文两个位置显式引用同一张已分享的图
- **THEN** 示例只显示字面内容，不消耗文末附图位置；两个真实图片节点各自在指定位置展示，同一附件不会再在文末出现，也不会增加公开关联或重复占用模型图片预算

### Requirement: 生成附件在读取时遵守视图可见性

宿主 SHALL 按已绑定的运行身份与当前会话核验读取。私有图片和视频仅供作者的成员视图和相应成员运行读取，群总视图和其他成员只能凭本群已提交的公开消息关联读取。桌面用户可照常切换成员视图查看该成员过程。生成附件 SHALL 使用不暴露路径的 ID 和受控存储；预览、上下文重放和后续引用 SHALL 走同一可见性检查。通用路径附件读取入口 MUST NOT 返回生成图片或视频私有存储中的字节。

#### Scenario: 已知私图 ID 也须检查读权限

- **WHEN** 甲生成图片但尚未公开，乙拿到其 ID 并通过附件读取、后续上下文引用或伪造请求成员字段尝试使用
- **THEN** 甲的成员视图可查看，乙和群总视图均取不到字节或路径；通过普通附件路径读取同一文件也被拒绝

#### Scenario: 权限来自已提交的公开消息

- **WHEN** 甲公开该图，群会话随后重开
- **THEN** 本群成员与总视图可按该公开消息读取同一成品；其他群持有同一 ID 仍被拒绝，甲的私有调用参数仍仅在成员视图中可见

### Requirement: 群成员按需读取公开图片

群上下文 SHALL 发送正文与可复用的 `attachment:ID` 引用。构建初始轮、增量轮、历史回放时 SHALL NOT 自动读取或编码公开图片。已启用的 `read_image` SHALL 接受文件路径或附件引用；宿主根据运行实例验证本人成品或本会话已公开的图片，并仅在显式读取成功时向可接收图片的调用者交付像素。

#### Scenario: 只在调用时看图

- **WHEN** 网关或 Codex 成员收到公开图片并按需调用 read_image
- **THEN** 初始输入只有引用；工具成功响应包含图片内容，重开后同一引用仍可读取，未公开的他人成品和别群附件均不可取

#### Scenario: 文本模型收到公开图片

- **WHEN** 已知仅接收文本的模型尝试用 read_image 读取引用
- **THEN** 返回可归因的能力提示，工具响应中没有图片数据

### Requirement: 群发言统一渲染 Markdown 和可点击引用

群总视图与成员视图展示成员发言正文时 SHALL 渲染 Markdown，并遵循 `chat-reference-preview`。该行为适用于群主和普通成员、网关与 Codex、历史与新发言，无论本条消息是否附图。成员视图 SHALL 可从该成员的无图公开发言查看引用。模型上下文快照与工具原文继续按各自原有用途展示。

#### Scenario: 网关或 Codex 发布无图简报

- **WHEN** 成员在无图发言中写出粗体小标题、带标题的新闻来源和本地报告链接
- **THEN** 两个视图都显示排版后的标题与可点击引用，从任一处都能打开同一份报告

#### Scenario: 文件引用与已分享图片交错

- **WHEN** 成员在两段文字之间用已授权的附件引用插图，正文还链接一份本地报告
- **THEN** 总视图和该成员视图均在原位置显示图片，点击报告标题打开文件预览，其他成员的私有过程仍遵循原有可见范围

### Requirement: 群信息用对话框添加成员

点击群名 SHALL 打开群资料，宽屏复用侧栏。群信息 SHALL 依次展示群工作路径、群公告和含人数的成员名单。名单标题的加号 SHALL 有「添加成员」可访问名称，宽屏、窄屏和空群入口均打开同一对话框。用户 SHALL 可选择相应执行目标的可用模板，接受建议显示名或自行命名，并按需配置角色卡、提示词及已有工具覆盖。设置仅属于新成员。

#### Scenario: 按模板加入成员

- **WHEN** 用户点加号、选择模板，改写建议显示名并确认添加
- **THEN** 名单中出现一个使用所选配置的成员，人数刷新，原模板保留；提交期间重复点击只产生一个成员

#### Scenario: 取消及保存失败

- **WHEN** 用户取消或按 Escape，或表单校验与核心保存失败
- **THEN** 取消时关闭窗口并将焦点送回入口；失败时留在窗口并显示原因及已填内容，明确未提交时可修正后重试。名单只显示成功加入的成员

#### Scenario: 无需手填即可邀请
- **WHEN** 用户选择现有模板
- **THEN** 预填不重名的显示名，默认不聚焦文本框，展示权限及无法查看入群前聊天的提示，特别要求按需展开。断线保留草稿，结果未知时先核对原群名单，禁止自动补发或重复确认

#### Scenario: 群主管理
- **WHEN** 用户查看群主或处理旧群缺少群主的情况
- **THEN** 标明外部群主，按授权提供转让，禁止直接移除群主和忙碌时违规修改。仅旧群缺主时提供修复，操作后按当前成员身份读回

### Requirement: 群公告为可维护的群共享系统指令

建群时的群共用说明 SHALL 成为初始公告；从既有群也可查看、设置、编辑和清空。群信息 SHALL 在群工作路径正下方显示「群公告」。公告为空时 SHALL 提供「设置群公告」入口，有内容时 SHALL 显示最多两行摘要，点开可查看全文并编辑。群级读写 SHALL 持久化同一份公告，失败时保留已保存值与待重试草稿。所有已加入和新加入的群成员及群主路由 SHALL 在下一次由应用发起的模型调用中收到当时的公告，作为系统或开发者指令，保留成员自己的角色、私有说明和工具范围。

#### Scenario: 修改时有成员正在工作

- **WHEN** 网关成员正在生成，用户将公告 A 改为 B 并保存，随后网关发起下一次请求，已有 Codex 成员开始下一次 turn
- **THEN** 在途请求继续完成，后续请求的有效指令各含一份 B，原共享段 A 已替换；群主路由也使用 B。保存不会发布聊天消息、触发派工或重置 Codex 线程

#### Scenario: 旧群、清空及重启

- **WHEN** 打开升级前已保存群共用说明的群，添加成员，然后清空公告并重启应用
- **THEN** 原说明可在公告中编辑，新成员加入时继承当时的公告；清空后重开的群显示设置入口，已有和新成员的后续有效指令均无旧公告。历史消息、实例原始快照、单聊、其他群和成员私有段维持原有内容

#### Scenario: 保存失败或取消

- **WHEN** 修改公告后取消或保存失败
- **THEN** 群摘要及成员下次调用仍使用此前已保存的内容；保存失败时编辑器提供原因并允许重试

### Requirement: 群聊步骤的有界交卷纠正

系统 SHALL 对每个触发下每个成员步骤单独授予四次自动纠正机会，适用于普通成员、定向成员和群主。首次正常请求不占用机会；漏交卷而需再发提醒、或被拒交卷后需要模型修正，各占一次。网关同一响应批次仅计一次纠正，外部桥同一请求的重传去重，外部 turn 已因非法交卷扣除的最后一次纠正不得在该 turn 结束时重复扣除。普通工具工作，包括反复被拒绝、参数错误或执行失败，均不消耗或重置发言纠正预算。这里的被拒交卷仅指实际提交的发言或路由违反交卷协议。四次纠正后的下一次合规交卷 SHALL 正常提交，仍无效则停止该步骤自动请求，记录 failed、可机器识别原因、成员、触发与已用次数。公开正文及路由只来自合法交卷。合法的自动等待或收尾不属于漏交卷，不消耗纠正机会。模型异常、未解决的非法调用和仍需答复的纯正文不得享受该例外。

#### Scenario: 纯文本与非法调用交替
- **WHEN** 仍需显式交卷的同一成员先返回正文，再交非法发言参数，随后继续在两类错误间切换，四次纠正后仍无有效交卷
- **THEN** 群总览显示哪位成员未完成回复和可用操作，纠正四次的计数保留在成员步骤详情，核心停止请求；同一触发不会自动再起此步骤。群主未交卷时不派发；已在途的其他成员可结束各自工作

#### Scenario: 正常使用工具后在最后一次机会成功
- **WHEN** 某成员在本步执行多轮普通工具，并在第四次纠正后的响应提交有效交卷
- **THEN** 普通工具工作不减少纠正机会，公开或沉默按原协议生效一次，其他成员各自的预算独立

#### Scenario: 两端同时重试或选择结束
- **WHEN** PC 和已配对手机同时要求重试同一暂停步骤，或一次重试请求因网络中断被重发
- **THEN** 仅在成员、身份、群、原触发及尝试版本仍有效时新开一个有界尝试，以原步骤展示两端一致的结果；已提交的发言、工具结果和派单不由宿主重放。用户选择结束后旧请求不得复活该尝试

#### Scenario: 取消、重连和历史兼容
- **WHEN** 用户在纠正期间取消，或界面在暂停后重新连接并打开群
- **THEN** 已接受的取消终止后续请求，迟到结果不能再公开或派发。重连从核心读取当前有效操作，过期步骤仅供查看。无纠正字段的历史步骤继续呈现原有状态

#### Scenario: 交卷预算已用完时工具被拒绝

- **WHEN** 同一成员已经用完四次发言纠正机会，随后提交普通工具调用被拒绝
- **THEN** 工具结果仍返给该成员，允许后续合法交卷，发言纠正计数保持不变。已恢复的失败仅在过程详情可查，公开回答只出现一次

### Requirement: 群聊区分操作者和回复对象并就地解释成员状态

群聊 SHALL 在多人群用 @ 选择未移除的回复者或按路由自动安排。群设置收纳自发反应、并行反应和轮数上限，保留群主和正在回复者的紧凑摘要。失败和恢复操作在对应消息旁显示一次，群头和输入区不重复报同一错误。运行与终态按成员归属，已由正文表达的成功与无需处理的跳过不再单独提示。详情以可读文字表达响应中、已回复、跳过、失败、已移除及核心报告的暂停。群聊页可就地查看原因和核心允许的动作，重试或结束 SHALL 使用当前快照的 `groupId + stepId + attemptId`，分别按 `canRetry` 与 `canEnd` 展示操作。公开视图只展示投影准许的状态和安全摘要。

#### Scenario: 自动和点名

- **WHEN** 用户点名、取消点名或使用允许自动回复的路由
- **THEN** 群资料说明本群当前的路由含义；提交遵守既有空 speaker、显式选人和正文 @ 规则，选择实名后保留用户为发送者；路由要求点名且缺少必要点名时就地提示。链运行中仍可主动发送一条新消息。

#### Scenario: 部分失败与暂停

- **WHEN** 两位成员并行工作，甲已回复，乙失败或被核心暂停
- **THEN** 时间线旁分别标明成员和状态，乙的状态可展开原因、查看乙的成员视图；仅在核心报告该轮可以恢复时展示定向恢复操作。恢复、快速双击或返回历史均不重跑甲或重放同一工具。旧核心返回普通错误时显示详情和已有下一步。

#### Scenario: 旧卡与同一成员的新尝试

- **WHEN** 手机仍显示某成员的暂停卡，PC 先重试，同一步骤再次暂停并取得新的 attemptId；手机此时点击旧卡
- **THEN** 旧动作只针对原尝试。群总览和对应成员页读回最新卡片及可用动作，新尝试保持暂停，已完成成员的公开结果只有一条。刷新读回已结束的步骤时两端均收起操作。

#### Scenario: 目录属于 PC

- **WHEN** 两端分别查看同一群的一对长路径，目录前缀相同、末级分别为 alpha 和 beta，随后查看盘符根或默认目录
- **THEN** 摘要可直接区分 alpha、beta；可展开完整原始路径，根目录显示盘符或共享根，默认值显示既有缺省说明。Android 的文字指出目录位于 PC，关闭详情后仍在同一群。

#### Scenario: 点名只对本条生效
- **WHEN** 用户通过 @ 选人再发送
- **THEN** 展示可移除标签，使用 speaker，不向正文重复插入名字。接受后只清除本次草稿的一次性选择，保留新输入和显式固定项。失败保留选择，目标离群时要求改选，不静默转给其他人

#### Scenario: 成员已交付但后台通知回报失败

- **WHEN** 同一成员在同一请求已公开回复两次，随后 job-settled 步骤失败
- **THEN** 群总视图 SHALL 保留公开结果且不重复展示成功提示，单独标明后台通知回报失败，不把已存在的回复说成未回复，不重复展示同一错误。原步骤和成员私有详情保留

### Requirement: 正式 Rust 核心拥有群聊调度与任务身份

正式 Windows Rust 核心 SHALL 管理群链受理后的派工、群主路由、并行与串行成员、批次收敛、取消及失败步骤重试。每次在途成员调用 SHALL 固定其原群、请求、触发和步骤尝试，旧核心 SHALL 从原授权成员视图读取输入并经既有事务提交历史和任务索引。

#### Scenario: 两次交错发送保持各自归属

- **WHEN** 同一群以前后两个发送 ID 提交任务，第二次在第一次的成员执行结束前受理
- **THEN** 两次派工的工具与公开交付可按原发送 ID 查询，后到请求不会覆盖已有步骤的归属；重新连接后的查询得到相同结果

#### Scenario: 单成员失败后只重试原步骤

- **WHEN** 并行成员中一个失败、另一个已经交付，用户显式选择重试失败步骤
- **THEN** 仅原步骤的新尝试获得执行权，已成功交付保持一次，重复或失效的重试不会重新派发

#### Scenario: 取消、可见性和恢复

- **WHEN** 群链取消、成员或工作区变更，或客户端断开后恢复
- **THEN** 已提交记录可按原标识读回，过期尝试不得发布晚到结果，成员输入只包含原有可见范围，客户端断开本身不取消任务

### Requirement: 正式群聊统一工作授权入口

群聊 SHALL 在所有调度和兼容路径应用相同的工作授权规则，不要求用户逐项确认。当前群主独占发布、审批与管理权。普通成员可提议、认领、汇报或放弃本人的认领。换任后历史发布者不再享有管理特权。操作者仅能应急停止或核实执行，不能借此解除认领或删除工作。

#### Scenario: 有群主的群
- **WHEN** 群主发布工作或审批成员提议
- **THEN** 群主可在发布后的其他步骤自领或留给成员认领，未领取前群主也不能直接使用受限工具
- **AND** 普通成员可以提议，不能直接发布或审批，群主已有任务时仍可处理管理动作但不可再领

#### Scenario: 单成员群与旧入口
- **WHEN** 唯一成员通过群发送或兼容单聊入口处理工作
- **THEN** 唯一内部群主的直接用户请求符合单人自动工作条件时，由宿主先登记本次执行并取得唯一执行授权。显式发布的工作仍须在另一步骤认领。无有效群主时禁止新派工，普通成员不得发布。

#### Scenario: 非默认入口
- **WHEN** 群链从用户点名、串行、并行、群主路由、重试或实验兼容路径进入
- **THEN** 使用同一授权检查，既不能借点名跳过认领，也不能以任务授权取得额外发言权

#### Scenario: 外部成员运行器
- **WHEN** 调度到不经过内置工具循环的外部成员
- **THEN** 保持原成员选择与独立上下文，要求等价的执行限制和任务通道
- **AND** 无法保证时在启动前明确报告不兼容并记录失败，不静默跳过或放行全权限运行器

### Requirement: 群工作状态可查且与发送记录分离

群聊 SHALL 提供可从 CLI 查询的工作状态与可从对应问题展开的结构化工作事件，保留现有发送回执语义和私有工具内容边界。

#### Scenario: 正式任务变更
- **WHEN** 发布、认领、汇报、主动放弃、标完成或撤回发生
- **THEN** 群历史的过程详情与工作查询反映同一任务编号、负责人和状态。成员忙闲看实际运行，已认领不等于正在运行，私有工具正文不随系统事件公开
- **AND** 原 `group.task.get` 继续按发送标识查询，口头宣称不改变工作状态

#### Scenario: 已有群升级
- **WHEN** 升级已有群并加载旧对话、旧实验认领和历史发送记录
- **THEN** 保留历史，继承默认白名单，不从历史内容恢复执行授权，单人直接请求不产生待认领条目

### Requirement: 后台消息参加发言调度

正式群 SHALL 串行安排前台发言和待发消息，后台执行无需等待发言权。

#### Scenario: 认领与排队
- **WHEN** 成员认领成功并提交进度时其他成员持有发言权
- **THEN** 成员继续工作，消息在轮到时发布一次，无需模型再生成。失败认领不释放发言权也不发布附言
- **AND** 任务变更及用户发言无需等待，成员能主动读取最新公开消息

#### Scenario: 更新和取消
- **WHEN** 成员更新或撤回自己尚未发布的消息，或发言前本轮取消
- **THEN** 只发布更新后的正文，撤回或取消的消息不得公开，也不得操作其他成员的队列

### Requirement: Antigravity 在正式群聊遵守现有工作授权
Antigravity SHALL 共享现行群角色、任务、豁免、认领、撤权、交卷和纠正预算。原生命令、文件、网络、插件、子代理及其他连接均不得绕开应用授权。已获授权工作可通过所选工具实际执行。不得按运行器名称取消成员或群主资格。

#### Scenario: 工作完整周期
- **WHEN** 同一成员在未认领、正式认领、交付撤权三个阶段尝试写文件
- **THEN** 仅授权有效且工具可用时产生写入，其他阶段保留既有拒绝语义，合法调查豁免、提议、群内沟通和交卷保持可用，另一成员不能借用授权

#### Scenario: 懒加载、漏交卷和连接故障
- **WHEN** 工具延迟加载、模型未交卷或本轮工具桥断线
- **THEN** 通过实际连接与调用证据区分三者，不因首屏没列出工具而提前失败。目录可用但漏交卷走原有纠正预算，连接故障先在未投递边界恢复，确实不可用时报告受影响的步骤，不重复派工或撤销群主

### Requirement: 成员覆盖与结果可辨认

成员详情 SHALL 优先呈现当前工作、最近结果与用量，诊断按需展开。成员推理覆盖必须区分跟随模板、明确关闭和具体档位。

#### Scenario: 跟随与关闭能分别读回
- **WHEN** 用户先选择支持的关闭选项，再恢复跟随
- **THEN** 关闭写空字符串，恢复跟随按更新协议清除覆盖，未编辑时省略。每次重开按生效值区分，目标不支持的选项不可选

#### Scenario: 诊断权限
- **WHEN** 用户查看成员执行信息或展开原始数据
- **THEN** 正常阅读无需解析 JSON，诊断仅向原有权限允许的视图提供，不向公开时间线泄露成员私有信息

### Requirement: 按意图管理群协作

群聊 SHALL 保留父子导航和活跃委托进度。无协作时隐藏空统计和常驻表单。仅在有管理权限且端能力允许时按需进入创建子群、移动或授权中的一个流程。

#### Scenario: 从群资料建立子群
- **WHEN** 用户开始创建子群
- **THEN** 按父群和模板建议名称，提交前展示主持方式、创建者读写与委托范围、实际工作目录和共享影响。取消不创建群或授权

#### Scenario: 移动或授权
- **WHEN** 用户展开其中一项或使用只读手机视图
- **THEN** 仅显示所选操作必要字段，核心重验防环和授权范围，移动不隐含授权，手机保留允许的导航和只读进度

### Requirement: 失败邀请不产生群成员历史

群成员添加 SHALL 在落库前校验可确定的模板、成员覆盖与窗口配置。被拒绝的添加不得新增活跃或已移除成员，也不得影响原有成员的身份和移除记录。

#### Scenario: 缺少有效上下文窗口
- **WHEN** 普通网关模板既没有正数目录窗口也没有有效的模板回退值，用户尝试添加该成员
- **THEN** 请求提示窗口配置问题，完整名单和重开后的成员记录均不变，原名仍可用于后续有效邀请

#### Scenario: 同名历史和失败邀请并存
- **WHEN** 群中已有一位正常移除的成员，用户先用错误模板邀请同名成员，再修复模板并重试
- **THEN** 原移除记录保持原 ID、移除时间和历史归属，失败操作不增加任何成员，只有成功重试创建一个新的活动成员 ID

### Requirement: 已跟踪的群发送可独立核对执行证据

本机管理接口 `group.task.get` SHALL 按 `groupId` 与 `clientSendId` 只读查询此前通过 `group.send` 跟踪的发送。结果 SHALL 包含该请求的状态、可用的触发序号、群主路由、成员步骤与重试、公开回复及操作者在群总视图可见的工具摘要或引用；支持分批读取并标明证据完整性。任务归属 SHALL 在多次发送共用一条链时仍然准确。

#### Scenario: 查回先前的审查轮
- **WHEN** 群里先派审查 A，再派纠错 B，两次发送交错执行或排入同一链；B 完成后及重启核心后分别查询 A 和 B
- **THEN** 每份结果都只含自己触发的路由、成员、回复及工具证据，包含可区分的终态；各页无串单、重复或遗漏。公开证据排除成员私有消息和私有工具正文

#### Scenario: 点名、重发与中断
- **WHEN** 带标识的纯点名没有用户消息序号，或客户端以相同标识及相同载荷重发，或核心在派工被接受后意外退出
- **THEN** 点名结果仍可按标识查回；相同重发只对应原任务，载荷冲突沿用既有拒绝规则；重开能区分未完成中断与已持久化终态，并保留可用证据

#### Scenario: 旧回执和未知标识
- **WHEN** 读取升级前缺少逐步证据的回执，或查询从未受理的标识
- **THEN** 分别返回已有状态及证据受限标记，或 unknown；两者均不得用群里最近一次执行填充缺失结果

#### Scenario: 已受理的触发在起跑前被取代
- **WHEN** 执行器连续吸收 A、B；B 取代 A 的触发时 A 尚未启动群主路由或成员步骤，且无待执行工作
- **THEN** A 保留受理记录并可立即查到终态 `superseded`，路由、成员步骤、工具和交付均为空；B 的实际工作仅归 B。在 A 的等待期限内已发生取代时可直接结束等待

#### Scenario: 先前成员的结果晚于下一次发送
- **WHEN** A 的成员已起跑，B 被接受后，该成员才完成工具调用并公开回复
- **THEN** A 的工具、公开回复及由此回复实际触发的步骤均按其来源归 A；B 只含自身触发的工作。任一派工的完成不取决于另一派工的成败

#### Scenario: 失败步骤手动恢复并跨重启读回
- **WHEN** 同一次派工有成功成员和可重试的失败步骤，操作者通过既有步骤入口重试该失败步骤
- **THEN** 受理重试后任务状态为运行中。步骤以同一 stepId 保留新旧 attemptId，任务依每一步的最新结果结算。重试成功且无其他失败时本次派工为 completed；仍有失败则为 failed。重启后可读回这次结算和两次尝试，`send.status` 保留原发送回执。若重启发生在重试仍在执行时，任务为 interrupted 并保留此前已提交的证据

### Requirement: 成员面板直接展示外部参与者

群成员面板 SHALL 默认分别列出本群成员和有效外部参与者，按参与 ID 标明姓名、可见的来源和群主身份。来自另一群时，来源显示有权查看的归属群。用户 MUST 能在一次展开内查看权限及当前允许的操作，无需另开群协作区。界面和管理 CLI SHALL 对应同一参与身份。

#### Scenario: 内部群主与外部创建者
- **WHEN** general 从父群参与由唯一内部成员 general2 主持的子群
- **THEN** 打开成员面板即见两人各自身份，general2 是唯一群主和本地回复者，general 的行可展开查看读取、发言和委托权限
- **AND** general 不显示本地占用状态，不能在子群编辑来源模板、查看私有上下文或选作本地回复者

#### Scenario: 转让、撤销与受限来源
- **WHEN** 群主已转给外部参与者，或该参与者在转出群主身份后被撤销
- **THEN** 对应列表同步唯一群主标记和可用操作，已撤销的人从当前名单消失，既有署名保留
- **AND** 来源不可见时不泄露其名称或链接，只读端不能操作转让或撤销

### Requirement: 子群成员可以点名外部参与者

系统 SHALL 支持内部成员在既有公开发言入口明确选择目标外部参与身份，点名和本地选人分开。点名 MUST NOT 创建委托、要求对方在目标群运行或授予额外权限。

#### Scenario: 同名与排队发言
- **WHEN** 成员明确选中一名外部参与者，发言排队期间此人被撤销后同名重新加入
- **THEN** 原参与 ID 已失效，不通知同名新身份。只有发布时仍有效的明确收件人收到事件，撤销或取消的发言不触发通知

#### Scenario: 普通提及
- **WHEN** 普通正文、引用、工具结果或过程记录包含外部成员名字或类似点名的文字，但未选择收件人
- **THEN** 不产生跨群提醒或模型唤醒

### Requirement: 定向派工说明送达接手成员

系统 SHALL 将群主本次派工时已提交且接收者有权读取的说明送入接收者对应步骤的实际模型输入。群主回复 MUST NOT 触发自身下一轮。定向接手与普通公开消息反应分别判定，同一安排不得重复调度。

#### Scenario: 点回刚发言的成员
- **WHEN** 甲刚汇报交付，群主对未结束工作提出修改说明、点名甲
- **THEN** 群主路由用 continueWork 引用该任务，甲仍持有该任务且允许继续时，直接按原任务调度一次，输入包含本次说明和原工作，无需再次认领。持有任务本身不算忙碌，也不触发额外调度
- **AND** 普通消息仍不让作者回应自己，定向接手与同一成员本次正常反应合并，遵守串并行、忙闲和群主等待规则

#### Scenario: 触发位置与可见内容分开
- **WHEN** 群主的已提交派工说明晚于原触发消息，接收成员使用网关模型或外部执行器
- **THEN** 实际输入能读到本次获准说明一次，以及合法附件引用。折叠、压缩和既有上下文复用均不得吞掉说明
- **AND** 原触发保持不变，群主仅点名且未提交正文时不得伪造消息

#### Scenario: 交错发送与可见边界
- **WHEN** 另一发送、私有工具记录或入群前消息与本次派工交错，或成员已有在途步骤
- **THEN** 仅按本次交接补齐可读内容，不抬高全群读取位置，不泄漏无权读取的内容，不改写已发请求，也不丢失后续应读取的消息

### Requirement: 群聊自动等待和收尾

在结构化反应轮中，核心 SHALL 根据可信的执行结束信号、待答事项、工作状态、后台作业和实际投递回执决定下一步，不读取自然语言哨兵。只有获准的显式发言动作可创建公开消息。模型正文、私有附件、工具成功和排队回执均不能代替已送达的答复。关闭自发反应时原有普通轮正文语义保持不变。

#### Scenario: 无需再次交卷
- **WHEN** 该次答复已由获准入口实际送达，或自愿成员正常结束且没有必须处理的事项
- **THEN** 无需额外模型轮或空工具调用。保留实际发言和步骤归因，不凭空追加消息、路由或费用

#### Scenario: 仍有责任
- **WHEN** 仍有尚未回答的用户问题、未处理的点名、本次明确的接手安排、在途操作或尚未投递的队列消息
- **THEN** 核心保留对应义务并按原流程处理，不能报已完成。未解决的错误、截断、失联、非法交卷或异常空响应不得判为正常沉默。仅有待认领或已认领工作不阻塞收尾，不产生额外轮次或请求错误

#### Scenario: 后台等待让出发言权
- **WHEN** 命令或视频已受理，本成员仅需等待结果
- **THEN** 宿主等待原作业，允许其他成员和新提问继续。结果只通知获准的原成员，同一结果不会再次激活已经完成的交付

#### Scenario: 同一交付经多个入口到达
- **WHEN** 同一发送、成员、交付版本或原作业的同一交付意图经公开汇报、终态工具、重连或队列确认重复到达
- **THEN** 同一投递最多产生一条公开结果，保留真实回执和重复尝试。不能按文案或附件相同跨请求合并，用户要求重发、新版本、独立问题、风险和更正可正常发布

### Requirement: 群聊总视图按发言用途收起公开协作内容

系统 SHALL 按原发送、实际工作、步骤、有效交付和投递证据决定默认展示。工作期间的派工、认领、执行、进度和交接正文默认收入对应问题的「查看过程」。人物身份、时间邻近、正文长短、关键词、工作编号、单个工具名和模型自报用途 MUST NOT 单独决定位置。无关联的普通讨论仍直接显示。

#### Scenario: 成员把派工当成用户回复

- **WHEN** 成功发布工作的步骤同时发出分工清单并标为 user，成员又发了认领和独立交接，收尾步骤实际送达公开答复，答复未标用途
- **THEN** 默认主线显示该收尾答复一次。已关联的分工及交接在同一过程内保留原文。没有用途标记不导致全部过程在终态回到主线
- **AND** 仅变更 user 或 group 提示不能把过程提升为交付或压下可靠结果。新旧工具调用均可省略提示

#### Scenario: 普通讨论及并发提问

- **WHEN** 同群另一问题仍有工作，当前成员进行无关讨论，或用户在工作中又提问
- **THEN** 独立讨论和用户原话保持可见。已用 `answeredSeq` 回答追加问题的原文仍在主线，两个问题可定位同一序号。不能按全群工作状态折叠其他对话

#### Scenario: 提醒、点名和实际影响优先

- **WHEN** 工作中有用户点名或指定回答、明确索要的交付材料、交付附件、真实失败、风险、阻塞、纠错或需要用户决定的事项
- **THEN** 有明确请求关联的答复、附件、可核验的重要状态与操作在三种模式中均可见。与已知重要内容混合时保留整条。普通发言不得伪造权限操作或告警
- **AND** 已恢复的尝试仍可在过程追溯。未解决的影响不因另一项成功消失

#### Scenario: 成员主动提醒

- **WHEN** 成员在原发言中单独上报问题、风险或纠错，宿主能验证来源步骤和关联对象，但不能证实其陈述
- **THEN** 在原提问旁合并显示一处带作者的成员提醒，展开可读全部原文。不得将自填正文直接置顶、自动生成阻塞状态或冒充系统决定。纯文本或自报 user 均不得自行取得提醒权限

#### Scenario: 排队、改稿和撤回

- **WHEN** 执行成员修改、撤回或延迟发送协作发言
- **THEN** 沿用来源步骤与工作版本，仅对实际送达的最后有效稿计算展示。改稿须重新校验提醒，缺失时不沿用旧标记，真实未解决状态仍然可见。撤回、沉默或未确认送达不生成虚构原文

### Requirement: 用户可还原完整协作时间线

用户 SHALL 可选择「默认」「全部消息」「精简」。默认模式展示普通讨论、工作结果、进展和重要事项。全部消息按原序展示当前身份有权查看的公开消息。精简只替换已具备有效短版的交付阅读方式。切换和定位 MUST 保持阅读位置、草稿、身份及群偏好隔离。

#### Scenario: 展开与定位

- **WHEN** 用户展开过程、查看摘要来源、从成员上下文或 CLI 定位一条收起的发言
- **THEN** 一次操作即可读到有权查看的原文、作者、时间、附件和引用。每个提问只有一个过程入口，任何原序号的正文在当前视图至多展示一次。普通单答没有空入口。定位不改变长期偏好

#### Scenario: 历史、分页与降级

- **WHEN** 消息跨页、重连、旧版缺字段、身份变化或过程无法加载
- **THEN** 根据完整且获准的记录计算相同结果。缺关联或无法展开时保留可读原文，提供适用的重试入口。同文不同序号都能读到，旧消息不改写。原「精简显示」偏好映射为默认，不视作生成授权

### Requirement: 精简阅读使用独立且获准的交付摘要

系统 SHALL 只在用户明确启用后使用独立摘要 Agent 整理已核实送达的公开交付。调用前展示接收服务、模型、输入范围、自动生成时机及费用可能性。摘要 Agent 仅使用已获准普通网关模板的服务、模型与必要请求配置，MUST NOT 获得群成员身份、工具、工作授权、模板私有提示、对话记忆或上下文压缩权限。

#### Scenario: 首次启用和历史按需生成

- **WHEN** 用户选择精简，查看范围后取消或确认
- **THEN** 取消无请求。确认后只为该阅读者在该群精简模式中新完成的有效交付按授权生成，历史只读缓存或按条明确生成。离开精简后不再自动生成。查询、翻页、重连和切换本身不触发付费请求

#### Scenario: 等待收尾后再生成一次

- **WHEN** 已送达交付，收尾答复或相关待发消息仍未完成，或送达早于本次授权及精简模式生效
- **THEN** 暂不自动调用。只为授权后新送达、步骤和队列已结清、结果关联唯一的有效交付版本自动生成一次。不会先为过程汇报生成、稍后再为同一版本收尾答复生成

#### Scenario: 可核对的短版

- **WHEN** 已授权的原问题和有效公开交付文字可以安全发送，摘要成功
- **THEN** 独立标明「AI 摘要」并可查看对应原件，保留重要状态、作者来源、附件和操作。摘要不得冒充成员发言、改变原文或参与群聊调度、工作决定、消息历史、跨群投递或模型压缩
- **AND** 不发送无关消息、私有过程、工具原始记录、附件内容、凭据或未经许可的跨群内容。无法安全排除受限内容时不调用

#### Scenario: 请求失败、授权变化或旧结果迟到

- **WHEN** 摘要未就绪、不可用、生成失败、来源或目标版本变化、权限收紧或已有请求重复到达
- **THEN** 当前有权查看的结果原文仍可读。失败不否定交付。阅读者身份由受信连接确定，无法核验时禁止摘要。展示缓存独立于成员压缩存储，按身份和授权范围隔离缓存，相同有效输入合并请求，过期或越权结果不可显示。不自动切换服务、重试或重复计费。目标改变须重新确认。用户主动重试只重做摘要

### Requirement: 阅读偏好不参与群聊调度和授权

系统 MUST 保留原消息持久化、上下文、反应触发、权限、点名义务、发送回执和跨群投递。除明确授权的独立摘要调用外，不得增加模型工作。

#### Scenario: 交棒、并行和待发消息

- **WHEN** 成员认领后转入后台、其他成员接话，用户切换阅读模式
- **THEN** 实际发布的原文即时按原序进入全部消息，默认和精简同步更新过程或主线。原有认领、交棒、后台执行和队列顺序不变。成员通过原投影与 `group_read` 按权限和原游标读取完整公开消息。展示内容不能替换真实协作上下文

#### Scenario: 无公开播报的决定与跨群交付

- **WHEN** 过程正文全部收起，群主处理未结束工作，或有外部参与者
- **THEN** 调度照常，不能增加必答轮次、强迫沉默、取消交接或扩大权限。外部参与者按原规则取得交付，摘要和阅读偏好不会传到其他群

### Requirement: 群成员在工具受阻后继续答复

系统 SHALL 在同一触发内允许成员改用合法手段或如实说明限制。对没有进展的重复失败 SHALL 阻止循环，禁止将普通工具拒绝直接记成整轮失败、跳过、已交付或工作完成。

#### Scenario: 无进展时收尾

- **WHEN** 相同有效权限和资源版本下成员重复已确定失败的操作，更换调用 ID 或轮换相同失败都未取得新进展
- **THEN** 阻止重复操作。仍需回答且无法推进时仅提供一次符合当前身份的收尾机会，保留必要的失败交接，遵守后台等待与发布约束。合法答复可说明限制，不得自动重放或代写公开内容

#### Scenario: 正常进展不中断

- **WHEN** 成员修正参数、更换可行手段、取得新授权、取得新一页证据，或已有任务正在等待结果
- **THEN** 按实际进展或等待状态处理，不因累计工具数、时长或其他成员的失败提前收尾

#### Scenario: 最终没有有效答复

- **WHEN** 工具受阻后的专门收尾仍未产生有效交付
- **THEN** 停止自动请求，保留真实未完成状态、独立原因与既有成果。界面在对应消息旁只说明一次影响与可用操作，历史重开一致。不得虚报发言纠正耗尽，公开视图不得暴露私有参数或底层错误

### Requirement: 任务事件与成员公开发言分开

任务状态变更 SHALL 持久记录为可查询、可追溯的事件，不自动创建代表成员发言的普通气泡。用户主动请求的详细报告和真实的协调消息仍可公开。系统 MUST 保留授权、调度、执行结果、发送顺序和历史边界。

#### Scenario: 单人群执行受限工作

- **WHEN** 唯一成员需要发布、随后认领并处理正式工作
- **THEN** 不要求对自己播报交接，任务事件本身不构成公开回答。发布与认领仍分属不同调度。没有进度发言不影响正常调度，不能以沉默跳过交付

#### Scenario: 跨群汇报和署名

- **WHEN** 外部参与者发言，或外部群主主持时成员公开汇报
- **THEN** 作者与外部来源在界面只标一次，模型上下文保留来源。交付已公开或已排队时不再要求重复汇报；未能送达时明确区分交付与通知，保留实际投递状态

#### Scenario: 并行、部分失败和点名

- **WHEN** 甲已答复，乙未回复、执行失败或遇到可恢复的暂停
- **THEN** 对应提问旁仅说明尚有影响的状态、涉及成员和可行下一步。点名未获回应不显示协议字段。查看工作可定位失败对象，操作受当前权限与步骤状态约束，不能重跑甲的结果

#### Scenario: 升级和重新打开

- **WHEN** 群中既有旧版工作消息、普通用户引用同样格式的文字，又有新事件和重试
- **THEN** 原消息仍可逐条查看，不凭前缀、正则或相邻位置删除、合并或遮挡正文。重开后过程保持归属，公开详情不包含原本不可见的工具参数、内容和诊断

### Requirement: 成员名单在后台更新期间保持布局稳定

在同群、同一布局、成员结构未变且没有用户主动操作时，成员卡片 SHALL 在首次加载、后台刷新、运行变化、无快照、读取失败、重试和完成各阶段保持各自的行高、相邻行与操作入口位置稳定。系统 MUST 保留运行提示、占用信息、可访问文本与错误入口。

#### Scenario: 多人并行更新与逐项回包

- **WHEN** 同一群多个成员运行，事件连续到达且快照依次返回
- **THEN** 已有有效快照的成员不集体闪回加载占位。成员相对列表的位置、下方外部参与者区、当前滚动锚点及未失效控件的焦点保持稳定，运行提示和占用数据仍按实际变化更新

#### Scenario: 空值、错误和重试

- **WHEN** 新成员尚未加载、有人从未发言、实际占用为零、某人读取失败或单独重试
- **THEN** 各状态按既有口径区别展示，环及占位占据相同布局空间，错误可在原入口重试。其他成员不重置，失败不能伪装为零占用或仍然成功

#### Scenario: 真实布局变化

- **WHEN** 用户展开设置、改变可用宽度或群成员增删
- **THEN** 允许内容按真实需要重排，不裁掉名称、设置、错误与只读历史入口。随后单纯快照变化不反复推移名单

### Requirement: 按成员隔离刷新结果并保证更新可达

系统 MUST 对当前群、授权、成员实例及请求先后进行核查。连续刷新 SHALL 保持各成员和群级数据都能得到有效更新，不能用停更、全局冻结或无条件保留旧值维持显示稳定。

#### Scenario: 单人重试与群刷新交错

- **WHEN** 单人重试、连续后台刷新、慢响应和失败交错，新响应先于旧响应返回
- **THEN** 过期响应不覆盖新值，成员不会因刷新中断永久停留在加载中，末位成员和群协作信息仍能显示实际结果或可处理的错误

#### Scenario: 切群或失去可见性

- **WHEN** 切换群后切回、核心重启、成员重建、移除或可见权限改变，旧请求随后完成
- **THEN** 不得显示失效的快照、用量或详情，保留授权范围内的历史信息。同名身份不混用，外部参与者不获得内部快照

#### Scenario: 群级重载失败时尚有旧运行标记

- **WHEN** 旧群摘要处于忙碌或含一个或多个运行成员，后续群列表或消息重载失败
- **THEN** 保留仍有效的已加载内容并显示错误，不能仅凭旧摘要启用取消或继续宣称成员运行。同群新的有效运行事件仍可更新状态。仅单人快照失败不得影响其余有效的运行信号

### Requirement: 成员私有事件覆盖所有群控制操作

系统 SHALL 记录每次模型提交、程序校验和改写、授权、调度、实际执行、返回、发布或未发布原因，包含所有群工具、无工具结束、被拒、静默、纠错、跨群回调及后台活动。任何公开展示都不得替代私有原件。

#### Scenario: 发言直接结束循环
- **WHEN** 成员通过发言或路由工具终止该轮，或选择沉默
- **THEN** 每次提交及其参数、可得思考块、处理结果和未发布或公开消息关联可查。公开聊天不额外显示私有内容

#### Scenario: 并发、撤回与跨群
- **WHEN** 多成员并行、任务授权改变或子群延迟回复
- **THEN** 按执行身份、工作、尝试和跨群请求逐项核对先后与投递，不向另一群泄露私有记录

### Requirement: 交付和实际执行结果独立于群主决定

系统 SHALL 依据实际投递展示公开成果，按权限保留操作对象、实际结果、未解决的影响和原始记录。不得用口头声称、群主标完成或另一项成功冒充操作成功。不得因任务未关闭隐藏已送达的答复。

#### Scenario: 实际交付和群主操作先后不同
- **WHEN** 已有公开交付但群主没做决定，或先标完成却没有公开答复
- **THEN** 前者显示真实成果一次，后者只记录群主决定，不生成回答、用户已收件或外部操作成功的证明。进度或过程事件不重复播报

#### Scenario: 操作出错、部分送达或旧版本迟到
- **WHEN** 多项工作共用答复，有操作出错、影响未知、投递未成功，或后续产生新版本
- **THEN** 按原请求、作者、执行、版本和投递关联原文，保留成功部分及未解决的影响。已恢复尝试留在详情。旧版本不能覆盖新结果，关联不明保留候选原文，过期摘要失效。不得按标题、承诺或对话结束推断完成或失败

### Requirement: 正式发布成功后自动安排接手

系统 SHALL 将群主发布时选定的本群成员纳入现有定向接手流程。只有已提交且仍开放的对应工作才可触发该邀请。MUST NOT 要求另发通知、伪造群主发言或改变原有执行授权与群聊调度限制。

#### Scenario: 群主只发布并选人
- **WHEN** 群主发布时选中小周，未再发通知或点名，接收步骤符合调度条件
- **THEN** 主持步骤完成后小周获得一次接手机会，实际输入含对应待领工作和获准说明。发布本身不提前结束群主步骤
- **AND** 同一次交接、正常接话、重复点名或重放合并，其他人正常的独立工作不被取消。未认领不可使用受限工具

#### Scenario: 同一步发布与失败交错
- **WHEN** 同一步已成功邀请甲接手工作 A，随后工作 B 的发布失败，群主不再另发正文而正常结束本次失败派工
- **THEN** A 按原邀请交接，B 不产生工作或通知。记录区分真实路由与邀请。每项邀请只对发布步骤及该次开放有效，后续主持可以改派

#### Scenario: 交接条件变化
- **WHEN** 已发布工作在调度前被领走、完成、撤回，或成员繁忙、离群、失去资格，或接收后未认领
- **THEN** 按当前开放版本、成员可见范围和调度资格核实，旧邀请不产生新授权。未认领的工作留在群内，保留真实原因，不循环派发
- **AND** 取消、重启及串并行恢复均不得多发同一次邀请或自行增加轮次

### Requirement: 发布失败后不得按已派工继续调度

系统 MUST 在识别到有权主持者的正式发布失败后，约束同一步骤的后续输出与路由，直到本次纠正成功或如实结束。该约束 SHALL 同时落实在模型可用操作和实际执行入口，不依赖对自然语言做真假判断。

#### Scenario: 拒绝后查到空列表
- **WHEN** 发布预检或事务失败，群主查到空列表后仍试图通过发言、路由正文、点名或结束操作声称已安排
- **THEN** 不公开该成功说明，不把它注入下一成员的上下文，不因这次失败创建交接或自动认领。保留查询、纠正、停止和明确结束本次派工的途径
- **AND** 查到其他工作、提议、无关工具成功、重复请求或复用旧目录也不解除限制。原有独立工作、合法管理动作和其他发送按各自状态继续

#### Scenario: 同一步骤纠正成功
- **WHEN** 群主改用单独发布，纠正参数并获得对应的正式发布记录
- **THEN** 只按实际发布的工作和接手选择继续，不重放原消息。失败保留在过程里，默认视图不重复警告。实际执行和公开交付仍按原始回执核对，群主决定不替代结果

#### Scenario: 无法继续发布
- **WHEN** 主持者选择结束本次失败派工，或按既有恢复规则无法继续
- **THEN** 默认界面只显示一处准确结果，指出哪部分没派出及可行的下一步。无工作编号也能结束，不生成虚假任务、成功回复或遗留待办
- **AND** 已有成功项不丢失。消息发送状态、工作状态和本次发布结果可分别按权限追溯。已取消、换任及结束的步骤不得影响后续正常对话

#### Scenario: 普通讨论与其他成员
- **WHEN** 正常聊天、点名讨论、成员提议、单人直接工作或外部群主在既有权限下操作，未发生本步骤的失败发布
- **THEN** 沿用原调度和授权，不因自然语言出现“安排”“完成”而阻止发言或自动创建任务

### Requirement: 失败派工逐项纠正并保留原有交付

系统 MUST 限定纠正所能解决的原失败项，不能仅以表面名称、纠正标识或目录是否允许再次发布决定是否已派出。既有批量发布原子性及同轮互斥规则 SHALL 保持有效。

#### Scenario: 持有纠正标识但提交的内容无关
- **WHEN** 一批工作发布失败，随后只提交一项不同目标的工作，或以同名项替换其他未决项
- **THEN** 不得清除原批限制或称原任务已派出。原项补齐或可核实的改名成功后只解除相应限制，明确结束时保留未派出的部分

#### Scenario: 群主已认领又尝试发布
- **WHEN** 群主在本步骤已经认领工作，后来发起的正式发布被拒
- **THEN** 不得声称新工作已经派出或据此交接。已有工作的授权、执行、交付和如实结束仍可用，不放开同轮发布

### Requirement: `session.list` 返回轻量会话活动状态并广播无正文 `session.activity`

核心的 `session.list` SHALL 为每个顶级会话与群（`parent_session_id IS NULL`）返回向后兼容的只读状态摘要字段（`busy`、`runningCount`、`latestPublicSeq`、`needsAttention`、`attentionKey`），且 MUST 通过批量聚合查询完成（按 `group_tasks` 的 `MAX(rowid)` 判定最新任务失败状态，不得按会话逐条 N+1 查询，不改动既有数据库 schema）。

当顶级会话或群发生忙碌态/并行成员数变化、新公开消息落库、群对话轮次终态结算（产生新公开回复或失败）或非自动正式 `group_work` 完成时，核心 SHALL 广播不受背压丢弃的瞬态 `session.activity` 事件（委托子会话 `parent_session_id IS NOT NULL` MUST NOT 发出该事件）：

1. **零正文、零持久化与按连接剥离**：事件载荷 MUST NOT 包含消息正文、工具入参/输出、附件路径或凭据，MUST NOT 写入 `messages` 表；向配对移动端连接广播时 MUST 剥离 `completionNotice`。
2. **完成提示元数据、精准委托标识与活跃窗口感知**：群对话轮次完成（包含纯文本、纯附件或 `group_send`/`claim_note` 产生的公开回复）或失败、以及非自动正式 `group_work` 首次标完成时，仅向本机非配对连接附带 `completionNotice`（含 `kind`、`groupId`、`groupTitle`、`dedupeKey`、`delegationRequestId?` 及 `viewedInActiveDesktop`）；`delegationRequestId` MUST 仅在对应请求真实属于 `delegations WHERE source='@caller'` 时填充（普通群发送/工单为 `null`）；`viewedInActiveDesktop` 由兼容扩展的 `workspace.attach`（空 `{}` 保持原值、传 `activeSessionId` 更新）仅按本机非配对桌面连接计算；全员静默 `[PASS]` 且无公开回复、以及 `cancelled`/`superseded` 轮次 MUST NOT 附带 `completionNotice`。

#### Scenario: `session.list` 批量返回忙碌态、最新公开序号与需关注状态

- **WHEN** 存在一个正在运行的群 A、一个刚产生新公开回复的空闲群 B 与一个最新任务失败的群 C，调用 `session.list`
- **THEN** 返回结果中群 A 的 `busy=true` 且 `runningCount>=1`，群 B 的 `busy=false` 且 `latestPublicSeq>0`，群 C 的 `needsAttention=true` 且带有效 `attentionKey`，且不破坏原有字段契约

#### Scenario: 群对话完成与正式任务完成广播无正文 `session.activity`

- **WHEN** 某顶级群完成一轮产生公开回复的对话或非自动正式 `group_work` 标记为 `done`
- **THEN** 核心广播 `session.activity`（含更新后的状态与仅发给本机非配对连接的 `completionNotice`，普通群发送的 `delegationRequestId` 为 `null`，不含正文与路径），`messages` 表不新增通知行；全员 `[PASS]` 无公开回复或 `cancelled`/`superseded` 时不附 `completionNotice`

### Requirement: 群聊请求遵守静态前缀与尾部增量分离以稳定 KV Cache

在群聊成员的连续工具调用、单人自动直接工作与同群其他成员并发活动期间，核心 SHALL 将出站请求的静态前缀（`tools` 定义与 `system` 提示词）与动态运行时状态严格分离。`system` 提示词 MUST NOT 包含随单次工具调用递增的计数器（如工作 `operations` 统计）、同群其他成员的实时工作状态变化、动态外部参与者列表、瞬态后台运行/单步发布提示、单人自动工作状态翻转句或跨轮抖动的 `waking`/`forced` 提示；所有此类动态状态 SHALL 仅以回合尾部 `user` 引导消息或工具返回增量（`tool_result`）提供，且后续工具续轮不得回写修改既有历史前缀消息。外部执行器（`cfg.external()`）路径 SHALL 仍接收初始工作快照与外部参与者名单，工作版本证据（`proof::remember`）SHALL 仅在向模型实际展示工作快照、查询列表或提交变更时更新。

#### Scenario: 活跃工作内连续工具调用前缀逐字节不变
- **WHEN** 群成员已认领一项正式工作，并连续执行多次文件读取、编辑与命令工具调用，期间同群其他成员并发发布、认领或完成其他工作
- **THEN** 该成员连续多次出站请求的 `system`、`tools` 与既有历史消息前缀 `messages[0..k]` 逐字节完全一致，`prefixChanged` 为 `false`

#### Scenario: 单人自动直接工作跨步骤保持前缀稳定
- **WHEN** 单人群群主直接触发自动工作并在 Step 1 执行首个工具后进入 Step 2 续轮
- **THEN** Step 1 与 Step 2 的 `system` 与工具描述前缀保持逐字节一致，不因自动工作创建而击穿缓存

#### Scenario: 仅在合法授权态跃迁、纠错约束或配置变更时更新工具前缀
- **WHEN** 群成员从空闲态成功认领一项工作（解锁受限工具并返回 `unlockedTools`），或放弃认领回到空闲态，或触发派工混批纠错约束（`dispatch::constrain`），或管理员修改模板/MCP 绑定
- **THEN** 系统在紧接的下一次请求按新状态更新 `tools` 并记录合法 `prefixChangeReason`，同时每步继续实时核验执行授权与撤权；回到稳定授权态后的连续工具调用恢复逐字节稳定

### Requirement: 五层系统提示词确定性加载、外部执行器去重与 KV Cache 冻结

系统 SHALL 在加载成员会话配置时经单一事实源按固定顺序组装五层系统提示词：L0 全局规则文件（`{dataRoot}/AGENTS.md`）→ L1 工作区项目规则文件（按群/会话级 `loadWorkspaceInstructions` 开关默认开启，从 Git 仓根逐级向下至当前 `workspace`，无 Git 仓时仅查 `workspace`，每级优先 `AGENTS.md`、同级缺失时回退 `CLAUDE.md`）→ L2 群共享数据库片段 → L3 既有模板/成员快照、群公告（`prompt_common_notes`）、私有备注与实例追加（保持既有内部顺序）→ L4 运行时协议（身份、路由、工作目录与常驻要求，不可被 L0–L3 覆盖）。系统 SHALL 校验文件规范路径（含 Windows 扩展路径规范化与组件级前缀比对）不得经符号链接逃逸出数据根或允许仓根，复用 `fold::tokens` 按模型上下文窗口比例（10%）派生 L0+L1 文件层预算（不得使用写死的绝对 token 上限），对 Codex / Antigravity（ACP）外部执行器成员默认跳过 L1 避免与外部执行器原生加载重复，并在同一活跃轮次/工具循环内冻结已加载文本不重读磁盘；跨轮因规则文件或群片段变更导致前缀变化时，`gateway_attempts` 的 `prefixChangeReason` SHALL 归因为 `prompt_layers_changed` 且不得误触发 `CacheGuard` `unexpected_prefix_mutation` 告警；`group.view` 对所有未移除成员（含外部执行器）统一返回只读 `promptLayers` 与 `promptLayersHash`。

#### Scenario: 仓根与子目录规则按层级加载且同级回退 CLAUDE.md

- **WHEN** 会话工作区位于 Git 仓子目录 `repo/sub`，`repo/AGENTS.md` 与 `repo/sub/CLAUDE.md` 存在且 `repo/sub/AGENTS.md` 不存在
- **THEN** 内置网关成员的系统提示词按 L0 → `repo/AGENTS.md` → `repo/sub/CLAUDE.md` → L2 → L3 → L4 顺序组装；若同目录同时存在 `AGENTS.md` 与 `CLAUDE.md`，仅加载 `AGENTS.md`；当 L0、L1、L2 均为空时，组装正文与此前行为逐字节一致。

#### Scenario: Codex / Antigravity（ACP）外部执行器默认跳过 L1 工作区规则防重复

- **WHEN** 同一群内包含内置网关成员与 Codex / Antigravity（ACP）外部执行器成员且工作区存在 `AGENTS.md`
- **THEN** 内置网关成员加载该工作区 `AGENTS.md`，外部执行器成员在 L1 跳过该文件（`group.view` 与 `prompt.layers.inspect` 均标为 `status: "skipped"`、`reason: "external_harness_native_discovery"`）但仍正常接收 L0 全局规则与 L2–L4。

#### Scenario: 单轮工具循环内修改磁盘规则不击穿当前 KV Cache，跨轮变动合法归因

- **WHEN** 成员在同一活跃工作多步工具调用期间工作区 `AGENTS.md` 或群共享片段被修改
- **THEN** 该轮剩余工具调用继续复用冻结前缀保持 `prefixChanged = false`；下一轮新请求加载更新后内容时 `prefixChanged = true`、`prefixChangeReason = "prompt_layers_changed"` 且 `cacheAnomaly = null`。

#### Scenario: 超大规则文件按模型窗口比例截断并拒绝符号链接逃逸

- **WHEN** 规则文件超过模型窗口 10% 派生预算，或 `workspace/AGENTS.md` 为指向仓根外文件的符号链接
- **THEN** 超预算文件按 UTF-8 字符边界截断并附文件路径提示（元数据标 `truncated`），符号链接逃逸文件被拒绝加载（元数据标 `skipped`），会话不中断。

### Requirement: 活跃成员步实时重试进度广播与单成员人工跳过控制

系统 SHALL 复用单步独立取消通道为每个运行中的群成员步（含内置网关与外部执行器成员）维护实时进度（`startedAt`、`elapsedMs`、`memberName`、`correctionsUsed`、`gatewayAttempts`、对齐 `model.rs` 现行错误文案的公有白名单脱敏 `lastCorrectionReason`、`canSkip`，以及无正文公共活动元数据 `progressSeq`、`phase`、`phaseLabel`、`activeTool`、`toolCallsCompleted`、`lastActivityAt`），在步启动、阶段切换、非交卷工具开始/结束、发起新请求与触发自动纠正时递增单调 `progressSeq` 并经控制通道（`terminal_notification`）广播轻量无正文 `group.step.progress` 事件，并在 `group.chain`、`group.task.get` 与 `dev-group status` 统一以 `runningSteps` 返回（对配对移动端连接统一置 `canSkip = false`；`activeTool` 仅允许安全工具名字符集，严禁包含任何工具参数、本地路径、消息正文或私有输出）。工具执行路径 MUST 在通过前置鉴权与参数校验后通过 RAII 守卫维护 `activeTool` 与 `toolCallsCompleted`（未授权前置拒调不挂载守卫、取消或异常中断时立即清除 `activeTool` 且不虚增完成数，且不得在外部桥与内置执行层双重计数）；工具结束后 `phase`/`phaseLabel` 回显独立保存的基底阶段（保持 `recovered` 不被 `"sending"` 覆写）。Web 端合并同 `attemptId` 的进度快照时 SHALL 优先以 `progressSeq` 作为权威单调序（缺省时回退 `(correctionsUsed, toolCallsCompleted, gatewayAttempts, lastActivityAt)`），显式由胜出方覆盖动态字段且在 `App` 层同步推进活跃步骤序号防止并发旧快照误删在途外部步，并在过程行与运行条展示当前阶段/正在执行的工具名与已完成工具次数。

系统 SHALL 提供仅本机的高优控制 RPC `group.step.skip`（`device.is_none()`，加入 `rpc.rs` `control` 通道与已归档群拦截，不持锁等待步退出），仅取消目标活跃成员步、停止该成员在本请求的后台作业监听、将本步认领且尚无 `work_reports` 或活跃 `work_audit` 的独占正式工作退回 `state = 'open'` 并写入工作事件、记录 `status = "cancelled"` 与 `reasonCode = "user_skipped"`（`publicOnly: true` 白名单放行）且绝不丢弃瞬间已提交的公开消息原件；`group_execution.rs` SHALL 保证并发跳过不影响其他成员、跳过群主步不静默丢弃同请求已点名的 `@` 成员、且唯一步被跳过时以 `stopReason = "user_skipped"` 收敛而非误报 `all_passed`，同时不增设任何自动硬重试上限。

#### Scenario: 外部与内置成员执行工具期间实时外露阶段、活跃工具名与完成计数

- **WHEN** 外部 Codex 成员或内置网关成员在单步执行中依次经历启动/会话阶段并执行多个非交卷工具（含单轮 `gatewayAttempts = 1` 的外部多工具调用），随后某工具完成或步骤被取消
- **THEN** 核心经控制通道实时广播无正文 `group.step.progress` 并在 `group.chain`、`group.task.get` 与 `dev-group status` 的 `runningSteps` 返回最新 `phase`、`phaseLabel`、`activeTool`（脱敏工具名、不含参数与路径）、递增的 `toolCallsCompleted` 与 `lastActivityAt`；工具结束或步骤取消时 `activeTool` 立即清空且取消中断不虚增 `toolCallsCompleted`；Web 端按单调序更新并在过程行与运行条显示当前阶段/工具与已完成次数

#### Scenario: 运行中多次自动纠正实时外露脱敏进度

- **WHEN** 某群成员在单步执行中连续两次未按约定交卷并触发自动纠正
- **THEN** 核心经控制通道实时广播 `group.step.progress` 并在 `group.chain` 与 `group.task.get` 的 `runningSteps` 返回递增的 `correctionsUsed`（1 → 2）、`gatewayAttempts`、`startedAt`、`elapsedMs`、`memberName` 及不含私有提示词或名单的脱敏 `lastCorrectionReason`。

#### Scenario: 并行群中跳过单个卡顿成员不影响其他成员继续完成并释放独占正式工作

- **WHEN** 并发群内成员 A 与成员 B 同时运行且成员 A 已认领一项尚无汇报的正式工作，本机调用 `group.step.skip` 跳过成员 A 的活跃步骤
- **THEN** 仅成员 A 的活跃步立即终止并记录 `status = "cancelled"`、`reasonCode = "user_skipped"`，其未完独占正式工作退回 `state = 'open'` 可供后续认领且该成员关联的后台作业监听被清理；成员 B 不受干扰继续完成回复，群请求正常收敛。

#### Scenario: 跳过群主步、唯一步、暂停步、已完成步或移动端越权调用被正确处理

- **WHEN** 分别在「含 `@成员` 的群主步」「唯一活跃反应步」「已暂停在 `pauses` 的步」「已正常完成的步」或「配对移动端连接」上调用 `group.step.skip`
- **THEN** 跳过群主步不静默丢弃同请求的 `@成员`；唯一步被跳过时请求以 `stopReason = "user_skipped"` 收敛而非 `all_passed`；已暂停步返回引导改用 `group.step.end` 的明确错误；已完成步不被篡改；重复跳过已跳过步幂等成功；配对移动端收到 `canSkip = false` 且调用 `group.step.skip` 被拒绝。

### Requirement: 多人群静态成员名录向同伴展示本人不可见的协作备注

在多人群（活跃成员数大于 1）中装配成员的 L4 静态运行时系统提示词（`group_prompts::member`，覆盖内置网关成员、外部 Codex/ACP 成员、`group.view` 与 `prompt.layers.inspect`）时，系统 SHALL 收集当前群内所有**其他活跃成员**（严格满足 `m.id != self_id`）的非空生效同伴协作备注（优先取 `overrides.peerNotes`，其次取模板 `peer_notes`），并以静态列表形式附在群成员名录之后。

该注入 MUST 严格遵守以下边界：
- **本人不可见（硬自盲）**：成员 `self_id` 自己的同伴协作备注 MUST NOT 出现在 `self_id` 自身的系统提示词、外部 `developerInstructions`、本成员 `group.view` 真实上下文或 `prompt.layers.inspect` 结果中。
- **单人群与空备注零注入**：单人群（活跃成员数为 1）或同群其他成员均无非空备注时，MUST NOT 注入同伴协作备注标题或占位行。
- **静态层零破缓存与锁安全**：同伴协作备注在加载配置后填充进 L4 静态层（不改变 `group::Member.revision` 哈希、不在持数据库锁期间获取配置锁），仅在模板或成员覆盖配置修改时经由 L4 `prompt_layers_hash` 感知变化；同一活跃工作内连续后续工具调用期间 MUST NOT 引起系统提示词前缀抖动。

#### Scenario: 多人群内同伴备注双向自盲隔离

- **WHEN** 多人群包含成员「甲」（备注“甲的备注”）与成员「乙」（备注“乙的备注”），分别检查两人的实际模型输入系统提示词（含外部成员 `developerInstructions`）、`group.view` 真实上下文与 `prompt.layers.inspect`
- **THEN** 「甲」的 L4 成员名录包含「乙：乙的备注」且绝不包含「甲的备注」；「乙」的 L4 成员名录包含「甲：甲的备注」且绝不包含「乙的备注」

#### Scenario: 单人群或同伴均未填写备注时不注入额外文本

- **WHEN** 单人群的唯一成员配置了 `peer_notes`，或多人群中所有其他成员的 `peer_notes` 均为空
- **THEN** 系统提示词中不出现「同伴协作备注」段落，与未配置该字段时保持一致

#### Scenario: 同伴备注不破坏活跃工作内 KV Cache 静态前缀

- **WHEN** 已配置同伴备注的多人群成员认领工单进入活跃态后，在同一活跃工作内连续执行多步工具调用
- **THEN** 除认领首次解锁允许的 `prefixChangeReason = "auth_state_transition"` 外，其后同一活跃工作内连续请求的 `prefixChanged` 保持为 `false`，系统提示词前缀逐字节稳定

### Requirement: 工作认领回执提供无单轮工具次数上限说明并实施单次有界防早退守卫

成员通过 `group_work(action="claim")` 成功认领工单时，系统 SHALL 在回执中返回固定静态文本字段 `executionGuidance`（不含任何动态计数或时间戳），明确告知当前工作回合没有单轮工具调用次数上限、鼓励同轮并行调用只读工具并在完成必要修改与验证后再用 `group_react` 交卷。`dev-coder` 角色预设 SHALL 同步包含一致的简洁指引。

对于内置网关的非群主成员，系统 SHALL 在交卷路径实施**每步最多一次、独立于既有协议纠偏预算**的确定性防早退轻拉回守卫：仅当以下条件全部同时满足时触发：
1. 当前步骤尚未触发过早退轻拉回；
2. 当前成员持有活跃认领工单（`work_execution` 非空）且本轮实际可用工具清单包含文件写工具（`write_file` 或 `edit_file`，确定性排除含 `run_command` 的纯只读审查员）；
3. 本步尚未执行成功的写盘、命令或工单释放/完成/撤回操作，且未发生工具失败或处于 `closing` 收尾态；
4. 提交的 `group_react(pass=false)` 正文命中确定性的工具预算受限或“明确未完成且留待下轮继续”子串判定。

触发时，系统 SHALL 跳过 `control.accepted` 暂不公开该消息，落库持久化历史事件 `premature_stop_nudged`，并将固定静态提醒作为该次 `group_react` 调用的配对 `tool_result` 返回给模型（保持 `tool_use`/`tool_result` 协议完整、不修改静态系统前缀、不消耗原有协议纠偏次数上限）。同一成员在同一工作步骤中再次提交 `group_react` 时，系统 MUST 无条件放行，严禁形成循环拉回；纯只读成员（含拥有 `run_command` 的 `dev-reviewer`）、本步已有工具失败或已执行写盘/命令的成员 MUST NOT 被该守卫拦截。

#### Scenario: 认领工单回执包含固定静态 `executionGuidance`

- **WHEN** 群成员调用 `group_work(action="claim")` 认领工单
- **THEN** 回执 JSON 同时包含 `unlockedTools` 与固定静态字符串 `executionGuidance`（明确说明无单轮工具次数上限、鼓励完成修改与验证后再交卷），且跨不同认领调用逐字节一致

#### Scenario: 持活跃工单具备写工具却空手因预算焦虑早退仅触发一次轻拉回且二次无条件放行

- **WHEN** 已获授 `write_file`/`edit_file` 的内置编码成员持有活跃认领工单，本步仅做只读查询且无工具报错，并提交 `group_react(pass=false, message="工具预算有限，修改尚未完成，下一轮继续")`
- **THEN** 首次提交不公开，系统落库 `history_events(kind='premature_stop_nudged')` 并返回配对 `tool_result` 静态提醒明确无单轮工具次数上限（不消耗原有协议纠偏预算）；若成员随后仍再次提交 `group_react`（例如说明真实阻塞），系统无条件放行公开，不会再次拦截

#### Scenario: 仅只读工具成员（含 `dev-reviewer`）、已报错成员与已执行修改成员不受早退守卫拦截

- **WHEN** 仅获授只读工具与 `run_command`（无 `write_file`/`edit_file`）的审查员、本步已有工具报错的成员、或本步已执行过 `edit_file`/`run_command` 的编码员提交 `group_react(pass=false, message="部分项尚未完成，下一轮继续")`
- **THEN** 系统不触发早退轻拉回，直接按正常流程公开提交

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

### Requirement: 工单收尾角色边界在工具描述与服务端拒绝文本中保持一致清晰

群聊 `group_work` 工具的静态角色描述（按群主/非群主固定，不引入动态字段以保持 KV Cache 前缀稳定）SHALL 明确说明 `complete` 与 `withdraw` 仅群主可操作、执行成员完成任务后应直接通过 `group_react` 汇报结果由群主核实结单。当非群主成员尝试调用 `group_work(action="complete"|"withdraw")` 时，服务端 SHALL 返回保留 `work_role_denied` 前缀且指出上述收尾路径的清晰错误文本，避免群主与成员因角色误解产生额外无效往返。

#### Scenario: 非群主误调 `complete` 或 `withdraw` 收到清晰角色指引

- **WHEN** 非群主群成员在活跃工单期间调用 `group_work(action="complete")` 或 `group_work(action="withdraw")`
- **THEN** 服务端拒绝执行并返回包含 `work_role_denied` 与「仅群主可执行 complete/withdraw，请直接用 group_react 汇报结果，由群主核实结单」指引的错误，工单状态不被修改

### Requirement: 群后台作业无正文实时可见性与仅本机单作业精准终止

群聊运行时 SHALL 在群槽位（`Slot::jobs`）为每个在途后台作业（`run_command` 后台作业及 `generate_video` 监听）维护无正文公共元数据 `backgroundJobs`（单作业结构：`groupId`、`clientSendId`、`jobId`、`kind`、`memberId`、`memberName`、`startedAt`、`elapsedMs`、`lastOutputAt`、`silentMs`、`stdoutBytes`、`stderrBytes`、`progressSeq`、`canKill`，终态清除事件附 `terminal: true`；`startedAt` 自命令启动时刻起算，严禁包含命令文本、参数、路径或输出正文），在 `group.chain`、按 `clientSendId` 过滤的 `group.task.get` 与走 `terminal_notification` 控制通道预算的单作业瞬态事件 `group.job.progress` 中实时透出；配对移动端在完整通知、紧凑通知及 RPC 响应中收到的 `backgroundJobs` 与 `group.job.progress` MUST 强制将 `canKill` 置为 `false`。系统 SHALL 提供仅限本机的控制 RPC `group.job.kill`（`device.is_none()`，接入桌面路由与回复控制预算，拒绝配对移动端与已归档群），按单调状态机 `Running < OperatorKill < Cancel` 仅受理在途未终态 `kind = "command"` 作业的终止请求而不取消其他并发成员或整条群链；当命令实际以 `killed` 结束且在锁内复核为 `OperatorKill`（非自然 `done`/`failed`、非整链 `Cancel`、非成员自杀、非授权失效）时，保留原有取消/失败审计语义，在 `job-settled` 私有通知与 `command.settled` 事件持久化 `reason = "operator_killed"`，并在归属请求仍存活且授权有效时将成员入队 `job_ready`（受既有并发/忙碌/`maxRounds` 调度约束）。Web 端过程进度条（折叠态与展开态，哪怕 `runningSteps` 为空）SHALL 基于单调 `progressSeq`、快照代次与终态通知展示在途后台作业的已耗时/静默时长，并在桌面端 `canKill = true` 时提供按 `jobId` 防重入的「停止命令」按钮（移动端不渲染）。

#### Scenario: 后台长命令静默运行期间实时可见且可单点精准终止
- **WHEN** 并发群内成员 A 的 `run_command` 转入后台持续静默运行而成员 B 并行处理另一任务，本机通过 `group.chain` / 按 `clientSendId` 过滤的 `group.task.get` 或桌面端折叠/展开过程条观察后调用 `group.job.kill` 终止成员 A 的该 `jobId`
- **THEN** 终止前 `backgroundJobs` 实时返回该 `jobId`、`memberName`、`elapsedMs`、`silentMs`、`stdoutBytes`/`stderrBytes` 且不含命令串或输出正文；首次调用 `group.job.kill` 立即返回 `{ ok: true, killing: true, jobId, memberId }`，在作业尚未进入终态收尾前重复调用幂等返回 `{ ok: true, alreadyKilling: true, jobId, memberId }`；仅杀掉成员 A 的该后台进程，保留取消/失败审计并在 `job-settled` 与 `command.settled` 记录 `reason = "operator_killed"`，在符合既有调度约束时唤醒成员 A（含内置与外部成员）继续后续工作，成员 B 与整链不受连坐取消；作业退出后发出 `terminal: true` 清除事件并从 `Slot::jobs` 按实例指针精准注销（不影响新链）

#### Scenario: 自然退出竞态、取消态、视频作业、已归档群与配对移动端保护
- **WHEN** 命令在 `group.job.kill` 瞬间自然退出（`done`/`failed`），或对已进入 `Cancel`/终态收尾/不存在的 `jobId`、`memberId` 不匹配的作业、`kind = "video"` 的后台视频作业、已归档群，或在配对移动端连接上调用 `group.job.kill`
- **THEN** 自然退出保留原 `done`/`failed` 终态与正常唤醒绝不误贴 `operator_killed`；已取消/已终态/未知/`memberId` 不匹配/视频作业返回明确 `-32602`，已归档群返回归档拒绝，配对移动端返回 `-32601`；配对移动端在完整与紧凑通知及 RPC 读回中始终满足 `canKill = false` 且 Web 移动端不渲染「停止命令」按钮

### Requirement: 普通多人群支持 `@外部参与者` 定向唤醒与仅外部点名短路
在普通多人群中，用户经 `group.send` 发送文本消息时，系统 SHALL 除解析内部成员 `@<成员名>` 外，同步按相同的边界与最长前缀规则解析本群未撤销且具 `can_read` 权限的 `@caller` 外部参与者 `@<外部名称>`，并为其写入 `participation_events(kind='mention')` 且即时唤醒活跃监听连接。当该消息**仅命中外部参与者、未命中任何内部成员且未显式指定 `speaker`** 时，系统 SHALL 落库并唤醒外部参与者后立即结单，不得启动内部群链或触发内部模型回复；当同时命中内部成员或指定了 `speaker` 时，系统 SHALL 同时唤醒外部参与者并照常执行内部群链。

#### Scenario: 普通群用户仅 `@外部Agent` 时不惊动内部成员
- **WHEN** 普通多人群存在未撤销且具 `can_read` 权限的应用外参与者 `Antigravity` 与至少一名内部成员，用户发送 `"@Antigravity 帮我看下这个报错"` 且未指定 `speaker`
- **THEN** 消息正常落库并为 `Antigravity` 写入 `mention` 事件且唤醒其监听连接，本次发送直接结单，不启动内部群链、不产生任何内部模型请求

#### Scenario: 普通群用户同时 `@外部Agent` 与内部成员时双边均生效
- **WHEN** 用户在普通多人群发送 `"@Antigravity @评审员 一起看下这段改动"`
- **THEN** 系统为 `Antigravity` 写入 `mention` 事件并唤醒其监听连接，同时按常规群聊流程启动内部群链调度 `评审员` 回复

### Requirement: Web 群界面与侧栏支持零内部成员直聊房、实时在线点与 `@外部` 补全
Web 前端 SHALL 在不增加多余表单或内部协议暴露的前提下支持外部直聊房与在线态可视化：
- 侧栏与聊天顶栏对外部直聊房显示实时在线状态（绿点「在线」/灰点「离线」），普通群「外部参与者」卡片同样显示每位应用外参与者的在线/离线状态，并在收到 `caller.presence` 事件时即时刷新而无需整页重载。
- 桌面端为已登记且未撤销的外部调用者提供一键打开/复用 1 对 1 直聊房入口（调用 `caller.direct.open`）。
- 直聊房视图隐藏无意义的内部成员面板、群主提示与反应开关，允许直接发送文本与附件（无需选人或 `@`）；当外部调用者离线时展示轻量状态提示且不阻止发送，当已撤销时展示只读提示并禁用输入框。
- 普通多人群输入框的 `@` 候选列表除活跃内部成员外，同步包含本群 `can_read` 应用外参与者及其在线状态标记。

#### Scenario: 桌面端查看直聊房在线态变化并无阻碍发送消息
- **WHEN** 用户打开与某外部调用者的直聊房，该调用者依次上线、收到用户消息、回复消息再下线
- **THEN** 顶栏与侧栏状态随 `caller.presence` 实时切换「在线」与「离线」；无论在线或离线均可直接发送文本与附件且不出现「请指定群主」或「请指定发言者」错误；对方回复后实时显示在聊天流中

#### Scenario: 普通群 `@` 补全可选中外部参与者
- **WHEN** 用户在包含 `can_read` 应用外参与者的普通多人群输入框键入 `@`
- **THEN** 候选列表展示该应用外参与者名称、「外部」标识及实时在线状态，选择后在输入框插入 `@<名称> `

### Requirement: 群成员卡片与顶栏统一归属后台作业/活跃步并展示清晰可见的工作状态

群成员卡片与群顶栏 SHALL 统一归属活跃模型步与在途后台作业成员，并以肉眼清晰可见的状态胶囊与高亮卡片表达工作状态。本要求明确细化并优先覆盖「web 组视图」与「并行组的可观察状态与界面」中关于成员卡运行态判定来源（原先仅依赖 `streamingMembers` / `runningMemberId` / `runningMemberIds`）、8px 绿点脉冲动画及 `sr-only` 隐藏文本的旧规定，以及顶栏反应指示仅读 `streamingMembers` / `runningMemberId` 的旧规定（不改动两项原有要求中的其余气泡、占用环、齿轮面板、抽屉与并行调度条款）。

1. **统一活动归属判定**：群成员卡片与成员视图运行态判定 SHALL 合并 `streamingMembers`、`runningSteps`、活跃链（`chain.status` 为 `running` 或 `queued`）的 `chain.runningMemberIds`、`group.runningMemberIds`（并行组）、`group.runningMemberId`（串行组回退）与未终态（`terminal !== true`）的 `backgroundJobs`。当某成员没有活跃模型回合但持有在途 `backgroundJobs`（如后台命令或后台视频作业）时，该成员卡与成员视图 MUST 仍判定为 `running`（`data-state="running"`、`data-activity="background"`），并展示对应的可见后台作业状态标签（如「后台命令中」/「后台视频中」/「后台作业中」），严禁全部成员卡显示为空闲而群顶栏却显示「正在处理…」。
2. **清晰可见且行高稳定的成员工作状态（替代呼吸点与隐藏文案）**：运行中的成员卡片 SHALL 通过高亮卡片边框与柔和底色（区分模型活跃态与后台作业态）以及**肉眼直接可见的旋转指示器 + 状态文字胶囊**呈现工作状态，MUST NOT 仅依赖 `8×8px` 呼吸点脉冲或把阶段文本隐藏在 `sr-only` 中；同时保留既有 `data-testid="member-status-<id>"`、`data-state` 与 `data-testid="member-streaming-<id>"` 的契约语义（空闲/未知态与运行态共用等高状态槽位，不渲染 `member-streaming-*`），确保状态切换期间成员卡行高、相邻行位置、占用环与设置按钮焦点完全稳定，且在窄屏抽屉与移动端不引发横向溢出。
3. **顶栏统一展示与点名汇总模型活跃及后台作业成员**：当链处于运行中或存在未终态活跃步/后台作业时，群顶栏状态指示（`data-testid="reaction-active"`）SHALL 以带旋转指示器的醒目胶囊展示（不改动「停止本轮」按钮既有禁用/显示判据），并点名汇总全部去重后的活跃模型成员（含 `memberPhases` 阶段）及在途后台作业成员（如「后台运行中 · 独立审查员（后台命令）」；与模型活跃成员并存时以「回复中 · …」一并列出），仅在确实没有任何活跃成员与后台作业归属的过渡间隙才回退为「正在处理…」；手机端两行顶栏次行保持不裁切、不溢出。
4. **减少动态效果降级清晰**：在 `@media (prefers-reduced-motion: reduce)` 下系统 SHALL 停止旋转动画，但成员卡高亮边框、底色与可见状态文字胶囊 MUST 继续清晰可见。

#### Scenario: 成员挂起等待后台命令期间成员卡与顶栏明确归属该成员

- **WHEN** 群处于 `busy=true` 且 `chain.status="running"`，`streamingMembers`、`runningSteps` 与 `runningMemberIds` 均为空，而 `backgroundJobs` 包含成员「独立审查员」的在途 `kind="command"` 后台命令
- **THEN** 「独立审查员」的成员卡片高亮显示 `data-state="running"`、`data-activity="background"` 与肉眼可见的「后台命令中」胶囊（非 `sr-only`），其余未参与成员保持空闲；群顶栏 `reaction-active` 显示「后台运行中 · 独立审查员（后台命令）」，不再出现全员空闲却笼统提示「正在处理…」

#### Scenario: 模型反应成员直接展示可见状态胶囊与高亮边框而非 8px 呼吸点

- **WHEN** 成员「甲」正在流式输出且阶段为「正在启动外部执行器…」，成员「乙」同时处于运行态且无自定义阶段
- **THEN** 两张成员卡均展示高亮边框与带旋转指示器的可见状态胶囊，`member-streaming-<甲>` 与 `member-streaming-<乙>` 均不带 `sr-only` 类名且分别显示「正在启动外部执行器…」与「正在反应…」；群顶栏 `reaction-active` 同时包含两位成员

