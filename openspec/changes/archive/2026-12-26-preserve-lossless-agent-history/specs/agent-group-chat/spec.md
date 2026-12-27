## MODIFIED Requirements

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

### Requirement: 群主与发言路由

每个可派工的群（含子群） SHALL 有且仅有一个群主。`sessions.owner_member_id` 和 `ownerMemberId` 指向本群有效的内部成员 ID 或外部参与 ID，ownerKind 明确区分两者。`group.update` 省略该字段保持不变，显式 null、外群或已移除成员一律拒绝。无有效群主的旧群仅可修复或查阅，MUST NOT 退回全员发布或全员反应。内部主持时，唯一内部成员自动担任群主并直接响应。外部主持时，只有外部群主拥有工作发布、标完成和撤回权，目标群禁止为其生成模型步骤。一位内部成员直接响应，多位内部成员须明确指定接收人。外部主持用跨群请求记录实际选择，不伪造群主模型用量。以下群主合并轮及模型路由约束适用于内部主持。

**合并轮（群主判断与发言同体）**：自发反应开启且组有群主时，符合反应条件的公开消息触发反应前的**候选规划** SHALL 先由群主的**成员实例**跑**一轮**（change `persistent-group-owner` 2026-12-03 重新设计）。该实例 SHALL 是群主**发言所用的同一个实例**（`ensureMemberAgent` 的既有实例、句柄 `<groupId>::<memberId>`）；MUST NOT 另起第二个实例、MUST NOT 使用一次性自拼输入的无实例调用。该轮 MUST NOT 是独立的「只判断不发言」轮型：需要安排下一波或在合并轮显式交卷时，它调用结构化工具 `group_route`（非空合法正文可以省略 `pass`，单人群可以省略 `members`，见「group_route 合并轮工具与危险区守卫」），其中 `pass` / `message` 与可选 `attachment_ids` 是群主**自己作为普通成员**的反应（显式布尔值语义与 `group_react` 一致：`pass=true` 忽略 `message`；`pass=false` 且正文或合法附件非空 ⇒ 公开回复行），`members` 是它安排的**下一波**接话成员（有序；`[]` 合法）。群主合并轮 MUST NOT 写私有决策行（该行已删除）：它的记忆 = 下一轮在视图里看到「我点名后谁说了什么」。合并轮是群主实例上的一轮真实请求，**占用群主自己的上下文窗口**（压缩按既有逐成员作用域兜底），并**计入该组的反应轮数预算**（见「预算口径」）。其 token 与 model 计量可观察（见「可归因」）。

**群主永远可以发言；自点名忽略**：群主的 `pass`、`message` 与可选附件决定它这一轮说不说、说什么；`members` 里**包含群主自己 ⇒ MUST 被忽略**（剔除并写一行核心日志）——群主说不说只由 `pass` 决定，MUST NOT 由「它是否把自己写进名单」决定。**群主被 `@显示名` 点名**时 SHALL 沿用 mention 强制语义：该轮必须发言（`pass=false` 且正文或合法附件非空；`pass=true` 按既有 `forced_pass` 记失败），同时照常给出 `members`。

**Wave 屏障（定向屏障）**：群主一轮点名 `members` 后，**群主自己的下一轮** SHALL 等本轮所有被点名成员到达**任一终态 step 状态**（封闭词表 `kReactionStepStatuses` 的全部 7 个：`replied` / `passed` / `forced_pass` / `forced_empty` / `empty` / `failed` / `cancelled`）才起跑；成员之间 MUST NOT 互相等待；中途新公开消息 MUST NOT 打断 wave（群主下一轮装配时自然看到最新视图）；`@` 其他成员（用户 mention / `speaker` 定向点名）MUST NOT 被 wave 阻塞，照旧立即起跑。链取消 / 停链 SHALL 清空 wave 状态（不得挂死）。群主自己的公开回复 MUST NOT 推进触发（它属于本波；触发只由被点名成员的公开回复推进），否则串行会在同一轮里先跑群主回复再跑本波成员、破坏 wave。本要求是**定向屏障**，MUST NOT 实现为「所有成员每轮互等」的轮末屏障。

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

- **WHEN** 合并轮返回 `pass=true` 且 `members=[]`，且没有在途成员，没有在途操作或未恢复失败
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

### Requirement: 成员私有事件覆盖所有群控制操作

系统 SHALL 记录每次模型提交、程序校验和改写、授权、调度、实际执行、返回、发布或未发布原因，包含所有群工具、无工具结束、被拒、静默、纠错、跨群回调及后台活动。任何公开展示都不得替代私有原件。

#### Scenario: 发言直接结束循环
- **WHEN** 成员通过发言或路由工具终止该轮，或选择沉默
- **THEN** 每次提交及其参数、可得思考块、处理结果和未发布或公开消息关联可查。公开聊天不额外显示私有内容

#### Scenario: 并发、撤回与跨群
- **WHEN** 多成员并行、任务授权改变或子群延迟回复
- **THEN** 按执行身份、工作、尝试和跨群请求逐项核对先后与投递，不向另一群泄露私有记录
