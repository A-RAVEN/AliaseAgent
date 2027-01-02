# web-chat-screen Specification

## Purpose

规定 AliasAgent web 聊天屏的完整 UI 行为契约：live 与 history 共用统一渲染路径下的消息/工具轮/思考渲染与默认单行折叠、贴底自动跟随与悬浮跳底、会话列表虚拟滚动、消息分页加载（首屏尾锚 + 上翻更早）、WebSocket 自动重连与心跳、应用壳层常驻左侧会话列表与主区按 kind 切换、单聊消息的左右气泡与头像（用户右 / agent 左，与群聊同一套组件；头像按模板上传覆盖或身份图案渲染，字节经附件接口取回），以及设计系统约束与渲染审计。
## Requirements
### Requirement: 消息与工具轮渲染一致且不产生空气泡

Web 单聊 SHALL 在所属用户轮内按首次可见顺序渲染 Markdown 正文、可见思考和工具活动。连续工具 SHALL 默认折为一个单行摘要，支持展开全部调用、名称、状态、输入及结果。摘要显示总数和失败数（有失败时），运行中显示当前动作。正文、可见思考或用户轮边界分隔工具组。工具按活动 id 去重，状态更新保留所属组与位置，思考按所属段及 index 归一。分页和虚拟列表更新 SHALL 保持已展开项和阅读锚点。

#### Scenario: 工具轮不产生空气泡
- **WHEN** 工具开始和结果之间只有空白文本、计量或心跳
- **THEN** 页面只有同一个工具摘要，不插入空助手气泡

#### Scenario: 多工具消息每工具可见
- **WHEN** 连续 19 次调用中有 5 次失败
- **THEN** 默认呈现一行含 19 次调用、5 次失败的摘要；展开后可以按开始顺序检查每次的详情及失败原因

#### Scenario: 真回复可见且不重复
- **WHEN** A 之后发生工具 T1、T2，随后出现 B，再调用 T3，最终消息重复携带整轮工具清单
- **THEN** 页面顺序始终为 A、含 T1 与 T2 的组、B、含 T3 的组；各工具和各段正文只显示一次

#### Scenario: live 与 history 一致
- **WHEN** 同一段 A → 工具 → B 经历实时增量、最终消息落定和重开历史
- **THEN** 三处的相对顺序一致，结束时和刷新后的摘要计数与终态一致

#### Scenario: 普通网关与 Codex 单聊共用界面结构
- **WHEN** 普通网关经多次模型请求、Codex 经多个 item，分别产生正文 A、工具 T1 和 T2、正文 B，其中 T2 失败，且 T1 和 T2 之间没有新的可见正文或思考
- **THEN** 两种单聊 SHALL 都显示 A → 一个默认收起的工具组（2 次调用、1 次失败）→ B。网关的中间消息、请求边界与 Codex 的完成通知均不拆组。展开后两者按相同交互显示各自实际收到的工具名、状态、参数和结果；流式结束和刷新后保持相同结构。

#### Scenario: 工具卡归属不随上翻漂移
- **WHEN** 用户已展开某组的详情，较早页补入本组或上一轮的活动，或旧工具的结果迟到
- **THEN** 新信息合入原来的轮和组，已展开项与阅读锚点保持稳定

#### Scenario: 单消息轮工具不丢
- **WHEN** 旧记录仅有最终助手消息及聚合工具清单，没有可用的段落顺序
- **THEN** 正文后提供一个可展开的工具摘要，每项只出现一次；重新打开得到相同顺序

### Requirement: 工具与思考卡片默认折叠且折叠态单行
工具调用卡与思考卡 SHALL 默认折叠；折叠态 SHALL 严格只占一行高度（单行截断），MUST NOT 折叠后仍占多行。展开 SHALL 能看全文（折叠不等于丢弃内容）。

#### Scenario: 默认折叠单行
- **WHEN** 工具卡或思考卡首次渲染
- **THEN** 处于折叠态且高度为单行（工具名/状态/摘要单行截断）

#### Scenario: 展开看全文
- **WHEN** 用户点击折叠卡
- **THEN** 展开显示完整输入/结果/思考内容，内容可滚，无丢失

### Requirement: 流式语义正确

聊天屏 SHALL 将 `assistant.chunk` 累积到所属文本段，收到 `assistant.message` 时就地落定相应内容。早先段落、后续段落与已出现工具的位置 SHALL 保留。整轮流式状态 SHALL 以 `agent.streaming` 为准。

#### Scenario: 中间轮落定不串轮
- **WHEN** 工具轮的中间助手消息落定 A，随后开始输出 B，最后到达完整的 B
- **THEN** A 留在原位，B 的增量和完成文本形成同一段，工具保留在两段之间

#### Scenario: 工具执行期间仍在生成
- **WHEN** 一次模型请求已发出 `turn.completed`，整轮仍在调用工具
- **THEN** 页面继续显示执行状态；完成、失败或取消时已有内容不因状态切换整组换位

### Requirement: 贴底自动跟随
消息列表处于底部时，新内容（消息/工具卡/流式增量）到达 SHALL 自动滚到底；用户上翻阅读历史（非贴底）时 SHALL NOT 自动滚动打扰。贴底判定 SHALL 用滚动位置阈值（bottomThreshold 为设计 token，取自间距 scale，不发明魔数）。

#### Scenario: 贴底时跟随
- **WHEN** 列表已在底部且新消息到达
- **THEN** 自动滚到底，用户无需手动拖

#### Scenario: 上翻时不打扰
- **WHEN** 用户上翻离开底部后有新消息到达
- **THEN** 不自动滚动，保持用户阅读位置

### Requirement: 悬浮跳底按钮
非贴底时 SHALL 显示悬浮"回到底部"按钮（圆形 chevron-down，参照 DSH，位于输入框上方）；点击 SHALL 滚到底并恢复贴底跟随；贴底时 SHALL 隐藏该按钮。

#### Scenario: 非贴底显示并可跳底
- **WHEN** 用户上翻离开底部
- **THEN** 显示跳底按钮，点击后滚到底并恢复贴底跟随

#### Scenario: 贴底隐藏
- **WHEN** 列表处于底部
- **THEN** 跳底按钮隐藏

### Requirement: 会话列表虚拟滚动
会话列表 SHALL 虚拟化渲染，数百~数千会话时只渲染可视区，MUST NOT 因全量渲染 DOM 卡顿。

#### Scenario: 大量会话不卡
- **WHEN** 会话列表含数百条以上会话
- **THEN** 只渲染可视区项，滚动流畅，DOM 节点数受控

### Requirement: 消息分页加载（首屏尾锚 + 上翻更早）
聊天屏 SHALL 用 message.query 游标分页加载历史：**首屏锚定最新一页**（anchor=tail），上翻到顶用反向游标（prevCursor/beforeSeq）加载更早一页，加载更早页 SHALL 保持滚动位置不跳。MUST NOT 一次性把整条历史载入渲染。message.query 的尾锚与反向游标能力由 web-core-shim 分页能力的 additive 扩展提供（见该能力 MODIFIED delta）。**加载页 SHALL 以轮次为完整单位**：一个轮次 = 一条 user 消息 + 其后直到下一条 user 消息之前的 assistant 消息；一页的最早消息若落在某轮次中段（assistant），SHALL 继续加载更早页直到纳入该轮次的 user 消息（或已无更早），使任何轮次 MUST NOT 被切在已加载/未加载边界上。pageSize 是页大小下限而非硬切点（长轮次作为整体加载）。

#### Scenario: 首屏最新一页
- **WHEN** 打开一个会话
- **THEN** 首屏加载最新一页消息（anchor=tail，pageSize 由 UI 给定），用户直接看到最新回复，不全量载入、不从最旧页开场

#### Scenario: 上翻加载更早
- **WHEN** 用户上翻到顶且仍有更早消息
- **THEN** 用 prevCursor 加载更早一页并保持滚动位置不跳

#### Scenario: 轮次不被分页切开
- **WHEN** 一页的最早消息是某轮次的中间 assistant 消息（该轮次长于页大小）
- **THEN** 继续加载更早页直到该轮次的 user 消息被纳入，该轮次的中间消息与最终聚合消息同批可见

#### Scenario: 会话以 assistant 开头
- **WHEN** 补全轮次时一直加载到会话最早消息仍无 user 消息
- **THEN** 加载到无更早为止，不无限循环、不报错

### Requirement: WebSocket 自动重连与心跳
RpcClient SHALL 在连接断开时自动重连（指数退避），并以心跳（周期 core.ping）探测连接存活；重连参数 SHALL 可配或有出处，不裸写魔数。重连成功 SHALL 恢复当前会话订阅与状态，重连中 SHALL 显示明确态。

#### Scenario: 断开自动重连
- **WHEN** WS 连接断开
- **THEN** 客户端按退避自动重连，而非停在"已断开"需手动刷新

#### Scenario: 心跳探活
- **WHEN** 连接闲置但心跳超时未回应
- **THEN** 判定连接死亡并触发重连

#### Scenario: 重连恢复状态
- **WHEN** 重连成功
- **THEN** 重拉当前会话当前页消息恢复状态，后续事件经核心广播到达当前订阅者（核心无 ensure RPC，不依赖再发消息）；重连中显示明确态

### Requirement: 设计系统约束与渲染审计
web 聊天屏 SHALL 先定设计 tokens（方向/调色板/字阶/间距/组件约束）再写组件；组件 MUST NOT 写裸 hex 或任意间距值（取自 tokens）。渲染结果 SHALL 经 design_audit 审计，违规须修复或显式说明 deliberate 例外。

#### Scenario: tokens 集中
- **WHEN** 审查组件样式
- **THEN** 颜色/字号/间距均取自集中 tokens，无裸 hex/任意间距

#### Scenario: 渲染审计
- **WHEN** 对渲染页跑 design_audit
- **THEN** 文本尺寸/颜色数受控、对比度达 WCAG AA、间距落 grid、控件可点；违规被修复或显式说明

### Requirement: 会话列表常驻左侧与主区切换

在 640 CSS px 及以上，本需求中规定的左栏常驻、管理面板位置及相应场景继续适用。手机布局 SHALL 复用同一个列表和选择状态，按 mobile-web-chat 进入列表页或聊天页；任一时刻只有当前页面可操作。会话加载、排序、错误隔离和业务入口遵守以下共用规则。

web 客户端 SHALL 在**应用壳层**渲染常驻左侧的会话列表，主区位于其右；全页 SHALL 恰好存在一个会话列表节点（`data-testid="session-list"`），其祖先链含 `data-testid="session-sidebar"`；列表 SHALL NOT 由单聊聊天屏或群聊主区各自渲染。会话列表 SHALL 同时包含单聊与群聊，并按 `kind` 区分：群聊行 SHALL 带可见标记与 `data-kind="group"`，单聊行 `data-kind="single"`；排序 SHALL 采用 `session.list` 返回的顺序，前端 MUST NOT 重排。

主区内容 SHALL 由当前选中会话的 `kind` 决定：`group` → 群聊主区，`single` → 单聊主区，无选中 → **空聊天屏**（标题「（未选择会话）」、输入禁用、消息为空、快照/计量/提示条 MUST NOT 残留上一条会话）。打开群聊、切回单聊、打开或关闭管理面板 MUST NOT 卸载、隐藏或清空会话列表，也 MUST NOT 重置其滚动位置或选中态。管理面板（Provider / 模板）SHALL 只覆盖主区，列表保持可见可点；从列表选中、新建会话或新建群聊时管理面板 SHALL 关闭。

列表操作（选中、新建、删除）导致当前会话变化后，主区 SHALL 按**新会话**的 `kind` 激活：删除群行 SHALL 走 `group.delete`（停链、销毁成员实例、级联删数据），删除单聊行 SHALL 走 `session.delete`；删除后下一条是群聊时 MUST NOT 按单聊加载（反向也必须按 `kind`）。激活新会话 SHALL 清空上一条会话的聊天视图、快照、计量、技能失败、提示、群流式成员与群链状态，MUST NOT 把旧内容显示在新会话标题下。

群聊数据未就绪（摘要或首屏消息未齐）时主区 SHALL 显示加载占位；首屏首次 `message.query` 失败时占位 SHALL 保留并显示可归因错误，MUST NOT 用空时间线/`timeline-empty` 冒充加载完成。**重载失败**（已有首屏内容后由 7 处 `onReload` 或消息事件触发）SHALL 保留已加载的时间线/成员/游标/快照，只显示错误并清链/流式状态，MUST NOT 把整页打回 `group-loading`。快速切换群聊时，旧群的晚到响应 SHALL 被丢弃：每个群加载请求 SHALL 有代次/`sessionId` 守卫，过期响应 MUST NOT 提交到新群。群加载入口 SHALL 先核对 `currentSessionIdRef` 再自增代次，旧群 `onReload` 的续体 MUST NOT 让新群在途加载失效（否则新群永久占位）；`refreshAfterReconnect` 用旧 `sessionId` 发起的加载同样 MUST NOT 顶掉新群。

单聊加载失败 SHALL 有可归因错误出口：`message.query` 失败时显示 `error-banner` 的「加载会话失败：…」，MUST NOT 产生 unhandled rejection 或静默清空主区；失败 catch SHALL 核对 `currentSessionIdRef`，不把旧会话错误挂到新会话。`session.create` / `session.delete` / `group.delete` 成功后若后续加载失败，错误文案 MUST NOT 变成「新建/删除失败」——操作错误与加载错误 SHALL 分开；`reloadSessions` 的 `session.list` 失败 SHALL 单独显示「列表刷新失败：…」，MUST NOT 混成删除/新建失败。

主区 SHALL 是页面唯一的 `main` 地标：单聊、群聊、群加载占位、成员视图四个状态下 `document.querySelectorAll('main').length === 1` 且该 `main` 可见，MUST NOT 把唯一 `main` 藏在 `display:none` 的面板里。

群行重命名后主区标题 SHALL 同步（`session.title` 事件同样同步）；**会话侧栏（含页脚）MUST NOT 渲染模板选择器或群聊模板说明条**：单聊的模板切换入口在输入区（见「单聊输入区模板选择器与切换失败提示」），群聊没有会话级模板入口（成员模板由成员名单/成员卡片编辑），MUST NOT 让用户以为可以对群聊切模板。删除当前会话时管理面板 SHALL 关闭，MUST NOT 让管理页继续盖着已删除会话的主区。

640 CSS px 及以上的窄屏下左列 SHALL 保持可见且完整，主区 MUST NOT 与左列重叠或产生横向滚动。

#### Scenario: 打开群聊时会话列表不消失且唯一

- **WHEN** 用户在左侧列表点开一个群聊会话
- **THEN** 全页仍只有一个 `session-list` 节点（祖先为 `session-sidebar`），列表宽度不变，其它会话行仍可点击；主区显示群聊，而不是整屏被替换

#### Scenario: 群聊与单聊来回切换列表不动

- **WHEN** 用户先打开群聊、再点一个单聊、再点回群聊
- **THEN** 主区在群聊与单聊之间切换，会话列表节点始终唯一、选中态跟随当前会话、列表的滚动位置不被重置

#### Scenario: 单聊群聊混排且可区分

- **WHEN** `session.list` 同时返回单聊与群聊
- **THEN** 两类会话出现在同一张列表里（不分成两个列表），群聊行有可见的「群」标记且 `data-kind="group"`，单聊行 `data-kind="single"`

#### Scenario: 管理面板只覆盖主区

- **WHEN** 用户打开 Provider 页或模板页
- **THEN** 管理页只盖住主区，左侧会话列表仍可见、可点（`elementFromPoint` 命中列表而不是覆盖层）；点一个会话后管理页关闭，主区切到该会话

#### Scenario: 删除群行走 group.delete

- **WHEN** 用户在会话列表删除一个群聊并确认
- **THEN** 客户端发出 `group.delete`（payload 带该 `groupId`），而不是 `session.delete`；删除后列表移除该群，当前选中按新会话的 `kind` 激活

#### Scenario: 删除当前会话后按类型激活下一条

- **WHEN** 当前选中一个单聊，删除它后列表里下一条是群聊
- **THEN** 主区按群聊激活（加载该群的成员与消息），不把群聊当单聊加载，也不停留在一个永不完成的群聊占位；反向（删群后下一条是单聊）同样按单聊加载

#### Scenario: 群聊重命名后主区标题同步

- **WHEN** 用户在当前群聊的会话行里内联改名并确认
- **THEN** 列表行与群聊主区标题都显示新标题；`session.title` 事件到达时同样同步，不出现「行已改名、主区还是旧标题」

#### Scenario: 会话侧栏不承载模板选择器

- **WHEN** 用户打开任意会话（单聊或群聊）
- **THEN** 会话侧栏及其页脚里没有 `template-select`、`composer-template-select` 或 `group-template-note` 节点；单聊的模板切换入口在输入区，群聊打开时页面上任何位置都没有会话级模板选择器，且程序化强制选择也不会发出 `session.switchTemplate`

#### Scenario: 群聊数据未就绪或失败时显示占位

- **WHEN** 用户切换到一个新群聊，`group.list` 或首屏 `message.query` 尚未返回，或 `message.query` 失败
- **THEN** 主区显示群聊加载占位，不显示上一个群聊的成员或消息；失败时占位保留并显示可归因错误，MUST NOT 显示空时间线/`timeline-empty` 冒充加载完成

#### Scenario: 快速切群时过期响应不挂到新群

- **WHEN** 用户从群 A 切到群 B，A 的 `group.list` / `message.query` / `group.view` 晚于 B 返回
- **THEN** 主区仍是 B 的标题、成员与消息，A 的摘要、消息、快照与错误都不提交到 B 的界面

#### Scenario: 旧群续体不顶掉新群加载

- **WHEN** 用户点开群 A（`group.list` 延迟），随后点开群 B，再切回群 A；期间旧群 A 的 `onReload` 续体还在执行
- **THEN** 每个目标群最终都能加载出自己的内容，不出现「新群永久停在占位、无重试」；旧群续体不得把新群的加载代次顶掉

#### Scenario: 单聊加载失败显示错误条且不误报操作失败

- **WHEN** 用户点开一个单聊，`message.query` 失败；或新建/删除会话的 RPC 成功但随后加载失败；或 `reloadSessions` 的 `session.list` 失败
- **THEN** 主区显示 `error-banner` 的「加载会话失败：…」或「列表刷新失败：…」，页面无 unhandled rejection；后两种情况 MUST NOT 显示「新建会话失败 / 删除会话失败」，且加载失败 catch 带当前会话守卫，不把旧会话错误挂到新会话

#### Scenario: 群聊重载失败保留已加载内容

- **WHEN** 群聊 A 已成功显示时间线与成员，随后一次 `onReload` 的 `group.list` 或 `message.query` 失败
- **THEN** 时间线、成员、游标与快照仍保留，页面显示错误条，MUST NOT 退回 `group-loading`；链状态与流式成员清空，取消按钮不被旧链误启用；只有首屏首次加载失败才显示占位

#### Scenario: 主区地标唯一且可见

- **WHEN** 页面分别处于单聊、群聊标签、群加载占位、成员视图四个状态
- **THEN** `document.querySelectorAll('main').length === 1`，且该 `main` 的 `offsetParent` 非空（未被 `display:none` 隐藏）

#### Scenario: 删除当前会话时管理面板关闭

- **WHEN** 用户打开 Provider 页或模板页，然后从左侧会话列表删除当前会话
- **THEN** 管理面板关闭（`panel-overlay` 消失），主区按新会话加载或显示空聊天屏，不继续盖着已删除会话的主区

#### Scenario: 空选中是空聊天屏

- **WHEN** 没有任何选中会话（例如删除了最后一条）
- **THEN** 主区显示空聊天屏：标题「（未选择会话）」、输入禁用、消息为空，快照/计量/错误条不残留上一条会话

#### Scenario: 切换会话清空旧快照与计量

- **WHEN** 用户从一个有上下文快照与 token 计量的单聊切到一个新会话
- **THEN** 新会话下不显示上一条会话的 `context-snapshot`、占用环、真实上下文或计量数字；旧数据只在重新加载新会话后由新数据替换

#### Scenario: 窄屏主区不压住列表

- **WHEN** 浏览器宽度为 720px 且用户打开一个群聊
- **THEN** 左侧会话列表仍完整可见，主区从其右侧开始、不重叠，页面没有横向滚动

#### Scenario: 手机浏览两个会话

- **WHEN** 用户在 390 CSS px 视口从列表点开一个群，返回后选择单聊
- **THEN** 两次进入聊天都只显示选中的会话，返回列表保留之前的位置；拉宽到 720px 时恢复可同时操作的列表与主区

### Requirement: 单聊消息气泡与头像

web 聊天屏的单聊主区 SHALL 用与群聊同一套聊天式左右气泡与头像组件渲染消息，MUST NOT 再用「全宽/靠边卡片 + You/Assistant 大写标签」的形态：

- 用户消息 SHALL 靠右、绿气泡，用户头像位于该行**最右端**；
- 助手消息（含流式消息）SHALL 靠左，agent 头像在最左、气泡在右；单聊 SHALL NOT 再画发言者名字（只有一个 agent，名字是噪音）；
- 「正在生成…」指示行 MUST NOT 配头像（它不是一条消息，而是一个状态指示）；
- 气泡 SHALL 是消息行**内部**的元素（行容器保留既有标识、整行含头像），靠哪边、多宽 SHALL 由内层气泡体现并可按内层气泡度量；
- 气泡宽度上限、圆角与内外间距 SHALL 取自既有设计令牌/既有类名，MUST NOT 新写裸色值与任意间距。

头像来源 SHALL 按此顺序：①该会话所属模板的 `avatar_path`（上传覆盖，能取到图片字节时才用）；②否则用该**会话 id** 生成的身份图案（纯前端 SVG、5×5 横向对称网格 + 一档派生色、确定性：同一会话永远同一图案，会话改名 MUST NOT 改变图案）。用户头像 SHALL 取 `profile.avatar_path`，没有则用用户标识生成的身份图案。**头像图片 SHALL 经 `attachment.read` 换成 data URL 后渲染**，MUST NOT 把附件目录的绝对路径、`file://` 地址或由路径拼出的 URL 直接塞进 `<img src>`（静态服务拒绝 web 根外文件，浏览器拿不到）。头像图片取不到字节（文件被删或移走）时 SHALL 回落身份图案并在 DOM 上标出来源（`data-avatar-source`），MUST NOT 弹错误横幅、MUST NOT 让消息渲染失败。

气泡内的既有内容 SHALL 保持：附件缩略图、以及「图片未发送」「图片已丢失」两类可见提示行 MUST NOT 因改气泡而消失或改文案；live 事件与历史加载对同一条消息 SHALL 渲染成同一种形态（气泡 + 头像 + 正文），MUST NOT 出现一边是气泡、另一边还是旧卡片的分叉。

#### Scenario: 用户消息靠右带头像

- **WHEN** 单聊里用户发一条文本消息
- **THEN** 该消息是绿气泡、整体贴在消息区右侧，用户头像在这一行的最右端；MUST NOT 出现「You」这类大写角色标签

#### Scenario: 助手消息靠左带头像

- **WHEN** 助手回复一条文本消息
- **THEN** 该消息贴在消息区左侧，agent 头像在最左、气泡在右；MUST NOT 出现「Assistant」这类大写角色标签，MUST NOT 在气泡上方画发言者名字

#### Scenario: 流式消息与落定消息同一侧

- **WHEN** 助手正在流式输出，随后该轮落定
- **THEN** 流式气泡与落定的助手气泡都在左侧、都带同一个 agent 头像，不出现「流式时在一侧、落定后换到另一侧」

#### Scenario: agent 头像优先用模板上传图

- **WHEN** 当前会话的模板设置了 `avatar_path` 且图片可读
- **THEN** 助手气泡与流式气泡都显示这张图，且 `<img>` 的 `src` 是以 `data:` 开头的 data URL（不是盘符路径）；清除该模板头像后显示由会话 id 生成的身份图案

#### Scenario: 上传头像真的显示出来

- **WHEN** 会话模板设置了头像，且核心的 `attachment.read` 返回该图片的 base64
- **THEN** 头像 `<img>` 实际可解码、可见（尺寸等于头像令牌值），`data-avatar-source="upload"`；MUST NOT 出现空图片框或破图

#### Scenario: 会话改名不换头像

- **WHEN** 用户给一个会话改名（会话 id 不变）
- **THEN** 助手侧的身份图案与改名前一模一样

#### Scenario: 头像图片丢失回落身份图案

- **WHEN** 模板的 `avatar_path` 指向的文件已被删除
- **THEN** 助手气泡显示身份图案，`data-avatar-source="identicon"` 可在 DOM 上读到，消息正文与附件照常渲染且没有错误横幅

#### Scenario: 附件与提示行不变

- **WHEN** 用户消息带图片附件，且模板未声明 image 模态（或附件文件缺失）
- **THEN** 气泡里仍有附件缩略图与「图片未发送」/「图片已丢失」提示行，文案与改气泡前逐字一致

#### Scenario: live 与 history 渲染同一形态

- **WHEN** 同一条用户消息分别经 live 事件与历史分页加载渲染
- **THEN** 两次都是右侧绿气泡 + 右端头像，不出现「live 是气泡、history 是旧卡片」的分叉

#### Scenario: 气泡尺寸与颜色取自令牌

- **WHEN** 审查单聊气泡与头像的样式
- **THEN** 头像尺寸、状态色、气泡底色与圆角都取自集中令牌或既有类名，组件里没有裸十六进制色值与任意间距数字

### Requirement: 单聊头部不承载管理入口

web 单聊聊天屏（`ChatScreen`）的头部 SHALL 只承载身份与状态信息（标题、token 计量、连接状态），MUST NOT 渲染 Provider / 模板等管理入口按钮。管理入口 SHALL 由应用壳层左栏底部的全局设置菜单提供（见 `web-management-ui` 的「全局设置菜单（左栏底部唯一管理入口）」），单聊与群聊共用同一个入口。

#### Scenario: 单聊头部不出现管理按钮

- **WHEN** 用户打开任意单聊
- **THEN** 头部不出现 `Providers` / 「模板」按钮（`data-testid="open-providers"` 与 `open-templates` 在页面上不存在），标题、token 计量与连接状态照常渲染；单聊主区（含头部）没有其它打开 Provider / 模板管理页的控件，管理页仍可从左栏底部「设置」菜单打开

### Requirement: 单聊头部工作路径与切换

web 单聊主区头部 SHALL 在**当前会话标题附近**显示该会话的工作路径，并提供切换入口。显示内容 SHALL 是 `session.list` 返回的 `workspace`：非空时逐字显示该设置值；为 `null` 时显示缺省说明（「缺省（应用主目录）」，逐字文案见文档 `界面文案（web）` 行）。长路径 SHALL 单行截断且 MUST NOT 撑破头部；截断时必须能用鼠标悬停看到全文（`title`）。

点击切换 SHALL 打开**文件夹选择对话框**（应用内的浏览框，数据源是核心的 `workspace.listDirs`）：框内 SHALL 有**可编辑的路径地址栏**（单行输入，值等于当前显示的文件夹，`title` 为全文）、当前目录的**子文件夹列表**、「上级」、可点回上层的面包屑、「跳转」、「选择此目录」与「取消」。地址栏 SHALL 与显示的文件夹双向对应：点文件夹 / 「上级」/ 面包屑 / 跳转成功后 SHALL 同步成新目录；用户在地址栏改路径后按 Enter 或点「跳转」SHALL 用该路径调 `workspace.listDirs` 校验。路径合法 SHALL 导航到该目录（列表 / 面包屑 / 地址栏一起更新）；点文件夹 SHALL 进入该子目录并重新列举；「上级」与面包屑 SHALL 回退并重新列举；路径非法 SHALL 在框内就地显示含路径与原因的错误、MUST NOT 导航、MUST NOT 发任何写 RPC，并让地址栏回到当前文件夹（地址栏与显示的文件夹始终对应）。浏览（点选）SHALL 仍是主交互，地址栏是辅助入口（MUST NOT 只剩文本输入）。对话框高度 SHALL **固定**为视口约 70%（`dvh` 视口占比），MUST NOT 随子文件夹数量变化（换文件夹时框高 MUST NOT 跳变）；子文件夹很多时 SHALL 在框内列表里滚动而不是把框撑高，整体保持紧凑居中。面包屑顶层 SHALL 是「此电脑」（Windows）：盘符根（如 `C:\`）的「上级」SHALL 回到「此电脑」并列出各盘（`C:` / `D:`…），点盘 SHALL 进入该盘根目录；「此电脑」不是真实目录，停在该层时「选择此目录」MUST 禁用并给出可读原因。POSIX 根不造「此电脑」层。对话框 MUST NOT 打开系统文件夹对话框、MUST NOT 整页跳转。打开时的起点 SHALL 是当前会话的 `workspace`；未设置时 SHALL 省略 `path`（起点由核心取应用主目录）。

确认 SHALL 调用 `session.setWorkspace`，payload 必须带 `sessionId` 与框内当前目录路径；成功后用返回的 `{session}` 更新会话列表里那一行（工作路径立即反映新值）并关闭对话框，MUST NOT 改变当前选中会话、消息列表、滚动位置、上下文快照与计量。「取消」MUST NOT 发出任何写 RPC。失败（路径不存在 / 非目录 / 核心 busy 等）SHALL 在对话框内**就地**显示可归因错误文本、保持对话框打开、保持已保存路径的显示不变；MUST NOT 只显示「保存失败」而不带原因。

没有选中会话（空聊天屏）时 MUST NOT 渲染该控件；群聊主区 MUST NOT 渲染该控件（群的工作路径在群视图右栏，见 `agent-group-chat` 的「web 组视图的群工作路径栏」）。组件 MUST NOT 自己连 WebSocket 或发 RPC：数据与动作由应用壳层注入；未注入切换回调时 MUST NOT 渲染该控件（既有注入式测试挂架与别的宿主不受影响）。

#### Scenario: 显示缺省工作路径

- **WHEN** 用户打开一个 `workspace = null` 的单聊
- **THEN** 标题旁显示「缺省（应用主目录）」与「切换」入口，不显示空串、不显示错误占位

#### Scenario: 显示自定义路径且长路径可看全文

- **WHEN** 用户打开一个设置了很长工作路径的单聊并点「切换」
- **THEN** 标题旁单行显示该路径且被截断（头部没有横向溢出 / 没有换行成多行），该元素的 `title` 是完整路径；对话框内的地址栏逐字显示同一完整路径（可编辑），且它是框内唯一的文本输入框；点进一个子目录后地址栏同步成该子目录的绝对路径

#### Scenario: 点选目录后保存走 session.setWorkspace

- **WHEN** 用户点「切换」，在文件夹选择框里点进一个子目录并点「选择此目录」
- **THEN** 客户端发出 `session.setWorkspace {sessionId, workspace: <该子目录的绝对路径>}`（payload 逐字可断言），成功后标题旁立刻显示新路径、对话框关闭，当前会话、消息、滚动与快照都不变；不发 `group.setWorkspace`、不整页刷新

#### Scenario: 对话框以会话工作路径为起点并可回退

- **WHEN** 用户打开一个已设置工作路径的单聊并点「切换」，然后进入子目录、再点「上级」
- **THEN** 首次列举请求带该会话的 `workspace`；进入子目录后框内当前路径变成子目录绝对路径并重新列举；「上级」回到上一层并重新列举；「取消」关闭对话框且不发出任何写 RPC

#### Scenario: 盘符根可回「此电脑」并切换其它盘

- **WHEN** Windows 上用户从 `C:\work` 打开文件夹选择框，点「上级」两次到 `C:\`，再点「上级」，然后点 `D:`
- **THEN** `C:\` 的「上级」仍可用；到「此电脑」后框内当前路径显示「此电脑」、列出 `C:` / `D:` 等盘符、面包屑顶层是「此电脑」；点 `D:` 进入 `D:\` 并重新列举；面包屑「此电脑」可点回盘符列表；「此电脑」层的「选择此目录」禁用并显示「不是目录」的原因，点它不发任何写 RPC

#### Scenario: 地址栏可编辑并与显示的文件夹同步

- **WHEN** 用户打开文件夹选择框，点进一个子目录，然后把地址栏改成另一个已存在的目录并按 Enter
- **THEN** 点进子目录后地址栏的值同步成该子目录的绝对路径；按 Enter 后客户端用地址栏路径调 `workspace.listDirs`，成功后列表 / 面包屑 / 地址栏都变成该目录，且不发 `session.setWorkspace`；点「跳转」与按 Enter 等价

#### Scenario: 地址栏输入非法路径就地报错且不跳

- **WHEN** 用户在地址栏输入一个不存在 / 不是目录的路径并按 Enter
- **THEN** 对话框内在列表位置显示含该路径与原因的错误，列表 / 面包屑 / 地址栏仍停在原目录（地址栏回到当前文件夹的值），对话框保持打开，不发任何写 RPC；页面无未捕获异常

#### Scenario: 对话框高度固定，换文件夹不跳变

- **WHEN** 用户打开一个含 40 个子文件夹的目录，点进一个没有子文件夹的叶子目录，再点「上级」回来
- **THEN** 三次测得的对话框高度相同（±1px），且等于视口约 70%（明显小于视口、垂直居中、底边不出视口）；子文件夹多时列表在框内滚动（列表 `scrollHeight > clientHeight`），空叶子时列表无滚动量；框内地址栏 / 面包屑 / 上级 / 两个按钮仍可见可用

#### Scenario: 未设置工作区时从应用主目录开始

- **WHEN** 用户打开一个 `workspace = null` 的单聊并点「切换」
- **THEN** 列举请求**省略** `path`，框内当前路径是核心返回的应用主目录，子文件夹列表来自 `workspace.listDirs`

#### Scenario: 失败就地可归因且不改已保存值

- **WHEN** 用户在文件夹选择框里选中一个核心拒绝的目录并点「选择此目录」，核心返回可归因错误
- **THEN** 对话框内显示该错误文本（含路径 / 原因），对话框保持打开，标题旁仍显示原来的已保存路径；页面上没有未捕获异常

#### Scenario: 切会话后显示各自路径

- **WHEN** 用户从一个设置了工作路径的单聊切到另一个未设置的会话
- **THEN** 头部工作路径立刻变成「缺省（应用主目录）」，MUST NOT 残留上一个会话的路径

#### Scenario: 空选中与群聊不渲染该控件

- **WHEN** 当前没有选中会话，或当前主区是群聊
- **THEN** 单聊头部的「工作路径」控件不存在（`data-testid` 节点数为 0）；群聊的工作路径只出现在群视图右栏的栏里

#### Scenario: 窄屏不溢出

- **WHEN** 浏览器宽度为产品既有的窄屏断点（720px），用户打开一个设置了长路径的单聊
- **THEN** 标题、路径与切换入口仍在头部内，页面没有横向滚动，控件不覆盖连接状态与连接徽标

### Requirement: 单聊输入区模板选择器与切换失败提示

本节单聊指只含一名有效内部成员的群。输入区 SHALL 以当前成员名作为切换入口，标明当前模板，提供可访问名称和键盘操作。打开后从 `template.list` 选择，当前模板缺失时仍展示并标注「（不在列表）」。切换使用应用壳注入的 `session.switchTemplate` 回调，组件不直接连接 WebSocket。核心写入前重验人数及原成员身份。

未选群、多人、无回调或无候选时 MUST NOT 显示空选择器。断线时禁用切换。

模板切换失败时 SHALL 在**输入区**显示「阶段 + 候选名」提示（`data-testid="switch-failure"`，文案含失败阶段与候选模板名，格式沿用 `formatSwitchFailure`），MUST NOT 只出现在会话侧栏、MUST NOT 只显示一句「切换失败」。提示 SHALL 与成员名入口在同一输入区区块内（可一起被定位），并在切换成功或开始下一次切换后消失。MUST NOT 因切换失败清空输入框草稿或已选图片。

#### Scenario: 从唯一成员入口改选

- **WHEN** 用户从单成员群输入区点击成员名选择另一模板
- **THEN** 客户端发出 `session.switchTemplate {sessionId, templateName}`（payload 可逐字断言）；由核心更新唯一成员的模板，入口显示新模板名；输入框里已输入的文字与已选图片保留，不因切换被清空

#### Scenario: 桌面和手机均可操作

- **WHEN** 使用键盘打开成员切换或在手机触摸成员名和 @ 入口
- **THEN** 键盘可选择并取消，触控范围至少 44 × 44 CSS px，与输入及发送区域独立

#### Scenario: 空选中不渲染模板下拉

- **WHEN** 没有任何选中会话（空聊天屏）
- **THEN** 输入区内不存在模板下拉（`composer-template-select` 节点数为 0），不出现空下拉或只有标签没有选项的控件

#### Scenario: 当前模板不在候选里仍可见

- **WHEN** 一个会话的模板名不在 `template.list` 返回的候选里
- **THEN** 选择面板仍显示该模板名并带「（不在列表）」标注，不静默显示第一个候选；用户可改选任一候选

#### Scenario: 切换失败提示在输入区

- **WHEN** 用户从输入区改选模板且核心返回可归因失败
- **THEN** 输入区内出现 `switch-failure` 提示，文字含失败阶段与候选模板名；会话侧栏里没有该提示；输入框草稿保留；旧模板名仍是面板的选中值

#### Scenario: 断线时切换禁用

- **WHEN** WebSocket 断开（连接状态不是 open）
- **THEN** 输入区的切换入口禁用，点击/键盘都不能发起 `session.switchTemplate`

#### Scenario: 加入第二人后旧控件提交
- **WHEN** 邀请成功后收到过期的单人模板切换请求
- **THEN** 拒绝写入，保留原成员和草稿，展示多人群的回复对象和成员配置入口

### Requirement: web 品牌图标（favicon）

web 页面 SHALL 带自己的品牌图标：`web/index.html` 的 `<head>` 里 SHALL 有一个 `rel="icon"` 的 link 指向随构建产物一起提供的静态 SVG（`/favicon.svg`，由 Vite `public/` 复制进 `dist/`）；该 SVG SHALL 由产品 identicon 算法对固定种子 `Alias Agent` 生成（与 `desktop-shell` 的「品牌程序图标」同一份源、同一套令牌），MUST NOT 用外部美术资源或另画一个与身份图案无关的图形。图标 SHALL 在浏览器标签页与 WebView2 标题栏可辨（16px 缩放下 5×5 网格仍可辨），MUST NOT 404（静态服务对 `.svg` 返回 `image/svg+xml`）。

#### Scenario: 页面带 favicon link 且文件可取到

- **WHEN** 加载 web 页面并请求 `/favicon.svg`
- **THEN** 响应 200、`Content-Type` 是 `image/svg+xml`，`index.html` 里存在 `rel="icon"` 的 link 指向它

#### Scenario: favicon 与产品 identicon 同源

- **WHEN** 检查随构建产出的 `favicon.svg`
- **THEN** 它的网格与颜色等于 `identicon('Alias Agent')` 的图案（哈希 `0x4411BCF6`、colorIndex 0、网格 `.###./.###./##.##/.###./##.##`），并与 `assets/brand/` 的 SVG 源逐字节相同

### Requirement: 群聊事件重载保留已加载消息窗口

群聊里由消息事件（`user.message` / `assistant.message` / `turn.completed` / `group.chain.completed`）触发的组数据重载，其**成功路径** SHALL 以合并方式更新消息窗口：保留用户已上翻加载的更早消息，按消息 id 更新已存在消息、追加新消息（与单聊 `restoreMessages` 同形语义）；MUST NOT 用最新一页整体替换已加载窗口（那会把用户已加载的历史收回「加载更早的消息」后面）。`groupEarlierCursor` SHALL 只在比当前已加载边界更早时前移，MUST NOT 因重拉最新页而后退。重载**失败**路径行为不变（保留已加载内容、只显示错误并清链/流式状态，group-chat-layout R.4 既有）。切换群聊的首屏加载不受本条影响（仍是替换为最新页）。

#### Scenario: 聊天进行中已加载历史不被收回

- **WHEN** 用户在群聊里上翻加载了更早的消息，随后群里来了新消息（任一消息事件触发重载且成功）
- **THEN** 已加载的更早消息仍在原处，新消息按 id 追加/更新，「加载更早的消息」入口位置不因重载而后退

#### Scenario: 重载游标只向前（更早）移动

- **WHEN** 已加载窗口的最早消息早于最新一页的最早消息，事件重载成功
- **THEN** `groupEarlierCursor` 保持指向已加载的最早边界，不后退到最新一页的边界

#### Scenario: 切群首屏仍是替换语义

- **WHEN** 用户切换到另一个群聊
- **THEN** 首屏加载最新一页并替换窗口（合并语义只适用于同群的事件重载，不适用于切群首屏）

### Requirement: 浏览器工具卡的按需页面浮窗
web 聊天屏 SHALL 给 `browser_*` 工具卡（`browser_navigate`/`browser_click`/`browser_type`/`browser_snapshot`）提供一个「看页面」入口，点击后在**应用内浮动面板**里显示该工具所属会话浏览器当前页的截图。可见性是**可选**的：默认不显示任何浏览器画面，用户主动点入口才看。

- 入口 SHALL 只出现在 `browser_*` 工具卡上；非浏览器工具卡 MUST NOT 出现该入口。入口 SHALL NOT 破坏工具卡折叠态严格单行 24px 的既有契约（折叠态高度仍由 `e2e/layout.mjs` 量得 24px）。
- 工具卡模型 SHALL 携带其所属会话 id 与成员身份：单聊带 `sessionId`；群成员卡带 `sessionId`（=组 id）+ `groupId` + `memberId`（成员事件 payload 已有 groupId/memberId）。入口据此对 `browser.screenshot {sessionId, groupId?, memberId?}` 发请求，由核心构造成员句柄路由（MUST NOT 把组 id 当成员 context 名）。
- 浮窗 SHALL 是应用内组件（复用现有 panel/overlay 形态），MUST NOT 创建 OS 级窗口。浮窗打开后 SHALL 按配置间隔（`browser.screenshot.interval_ms`）轮询 `browser.screenshot` 并以 `<img>` 显示返回的 base64 图像。
- 关闭浮窗 SHALL 停止轮询；浏览器进程 SHALL 继续在后台运行（关浮窗 ≠ 关浏览器）。浮窗 MUST NOT 提供接管/输入转发（只看不操作）。
- 截图请求失败 SHALL 在浮窗里显示可归因的错误态（含原因），MUST NOT 静默空白或假装有画面。

#### Scenario: 浏览器工具卡有入口、非浏览器卡没有
- **WHEN** 渲染一条含 `browser_navigate` 工具卡的消息和一条含 `read_file` 工具卡的消息
- **THEN** `browser_navigate` 卡有「看页面」入口，`read_file` 卡没有；浏览器卡折叠态高度仍是 24px

#### Scenario: 点入口开应用内浮窗并轮询截图
- **WHEN** 用户点某 `browser_*` 卡的「看页面」入口
- **THEN** 应用内浮动面板打开（无 OS 窗口），按配置间隔轮询 `browser.screenshot {sessionId: 该卡所属会话, groupId?, memberId?}` 并显示返回图像

#### Scenario: 关浮窗停拉但浏览器继续
- **WHEN** 用户关闭浮窗
- **THEN** 轮询停止，浏览器进程不被终止（后续浏览器工具调用仍在同一会话上继续）

#### Scenario: 群成员卡按成员句柄路由
- **WHEN** 用户在群聊里点某成员 `browser_*` 卡的「看页面」入口
- **THEN** 浮窗轮询带该成员的 `groupId`+`memberId`，核心构造成员句柄 `groupId::memberId`，显示的是该成员浏览器的页，而非别的成员、也不是组 context 的空白页

#### Scenario: 截图失败显示错误态
- **WHEN** 浮窗轮询时 `browser.screenshot` 返回错误（如会话已死）
- **THEN** 浮窗显示可归因的错误态（含原因），不静默空白

### Requirement: 单聊停止与输入恢复
单聊 SHALL 在运行中提供可用的停止入口，显示停止请求状态并等待真实终态。失败应能重试。发送被拒时 SHALL 保留文本和附件；切会话或用户新增草稿时，迟到的完成回调须按原会话与提交快照处理。缺工具的模板应说明原因及换模板或编辑入口。

#### Scenario: 早期停止后继续发送
- **WHEN** 新 Codex 会话首张工具卡出现前点击停止
- **THEN** 已停止后在原会话发新消息成功，旧轮不能重置新轮状态

#### Scenario: 首发模板无效
- **WHEN** 模板包含当前未注册的工具导致发起失败
- **THEN** 保留草稿与附件，指明模板和缺失工具，改正后只发送一次

### Requirement: 外部浏览器卡预览归属
Web SHALL 为内置及通过 AliasAgent 应用桥调用的四种 browser 工具提供同等的「看页面」入口，按单聊或成员的实际工具上下文取图。

#### Scenario: 对照两种运行时
- **WHEN** 内置及 Codex 成员操作同一测试表单并填写不同标记
- **THEN** 各自卡片能打开写有自己标记的截图，其他 MCP 服务器的同名工具不能借用该上下文

### Requirement: 单聊助手发言支持紧凑引用

单聊助手正文 SHALL 在普通网关和 Codex 的消息、已形成完整链接的流式片段及历史回放中遵循 `chat-reference-preview`。同一发言中的工具活动和公开图片 SHALL 保留原有位置。

#### Scenario: 重开包含代码链接的旧单聊

- **WHEN** 用户重新打开一条已保存的助手回复，正文中有带标题的文件链接，前后有工具调用和图片
- **THEN** 历史正文里的标题能打开右侧预览；工具顺序、插图位置和原始消息内容保持一致

### Requirement: 双端聊天可并行阅读与编辑

聊天工作区 SHALL 以当前会话名、消息列表和编写/发送作为主区。保存的提示词和低频配置按需查看。单聊标题区显示会话名和工作路径，模板切换入口只出现在输入区。群聊的连续工具调用默认折叠为一条带成员归属的摘要，展开后能返回原阅读位置。PC 可展开多行编辑并恢复常规高度，安卓随软键盘调整且留有可独立滚动的历史区域。两端在切换编辑器高度、视图或提示面板时 SHALL 保留草稿、所选附件、回复对象与消息滚动锚点。连接信息使用紧凑状态入口。

#### Scenario: PC 多行编辑与阅读

- **WHEN** 用户滚到旧消息，展开编辑器输入八行，切换群成员视图后返回并收起编辑器
- **THEN** 能在编辑区滚到第一行和末行，发送操作始终可见；旧消息留在原阅读位置，草稿和回复对象可读回；新回复到来可用跳底入口跟进。

#### Scenario: 单聊与群聊输入框随文字增高

- **WHEN** 用户输入、粘贴或恢复草稿，换行或因窗口宽度发生自动折行
- **THEN** 默认输入框 SHALL 随实际显示行数增高，通常可完整显示四行，第五行起在框内滚动；删短或成功发送清空后自动收回。手机键盘占用过多空间时允许提前滚动，保留可读历史和发送按钮。手动展开可继续编辑更长的草稿。

#### Scenario: Android 键盘与长草稿

- **WHEN** 用户在 Android 竖屏打开软键盘，输入八行含中文候选的草稿，打开再关闭提示词详情
- **THEN** 同一画面可见上一条回复的正文、当前编辑行和发送按钮；可分别滚动历史和草稿以读到首尾、触达发送及返回，主页面无横向滚动或控件遮挡；候选确认保持编辑，收键盘后草稿仍在。

### Requirement: 失败操作在原消息旁可恢复

工作区 SHALL 以会话、原提交标识和已有回执定位操作，区分待确认、确认未受理、已受理和执行失败；在原消息或尚未落库的待发项旁给出原因及合法下一步。重新核对只读回执。只有客户端确认原发送 RPC 尚未发出，或同一提交已获核心明确的受理前拒绝时，才允许以原标识和载荷手动重试。已发送后遇到断线、超时或 `send.status = unknown` 时 SHALL 保持待确认，重连与用户查询只读状态；已受理的执行失败只能采用核心明确公布的恢复能力。后续草稿独立保存。

#### Scenario: 服务端受理后回执丢失

- **WHEN** 用户连续点击发送，首个请求已受理但回执未达，用户又写入新草稿并重新进入会话
- **THEN** 以原标识核对并合并回执和历史；界面只有一个原用户气泡和一轮执行，新草稿保留且未发出。

#### Scenario: 状态查询先于原发送抵达

- **WHEN** 手机已发出提交，重连查询先到核心并返回 unknown，原提交仍在途；用户写入新草稿，再次查询或重新打开会话
- **THEN** 手机保留原待确认项与独立的新草稿，只提供查询。原请求随后受理时按同一 clientSendId 和 userSeq 合并。两端各看到原消息一次，核心只执行一次，新草稿仍未发送。

#### Scenario: 确认未接收后重试

- **WHEN** 单聊核心为原提交明确返回受理前的 busy，稍后恢复空闲，用户点击原条目的重试
- **THEN** 使用原标识、原内容与已有附件引用，成功后更新原条目；连续点击不会产生第二次运行。

#### Scenario: 工具已执行后收到终态错误

- **WHEN** 已受理的请求在工具执行后失败，或核心不能确认该工具是否已执行
- **THEN** 原条目显示可读原因与已知阶段；终态无受支持恢复时提供查看详情。普通重连、刷新、点击查询均不会重放发送或工具。

### Requirement: 输入随内容与图片能力变化

输入区 SHALL 自动增高，长文按需展开。只在当前群和目标允许时提供图片添加，发送前按最新配置复核。预检和发送跟踪必须明确各自负责释放的请求，失败不得卡住下一条消息。

#### Scenario: 编辑长消息
- **WHEN** 输入超过紧凑区域并展开或收起
- **THEN** 保留正文、附件、点名与阅读位置，短文不常驻展开操作

#### Scenario: 能力结果过期
- **WHEN** 切换群、目标或模板后收到旧能力响应
- **THEN** 忽略旧结果。已有附件与新能力不符时保留草稿，提示移除或调整目标，不静默改发纯文字

#### Scenario: 图片预检失败后立即发文字
- **WHEN** 单成员群预检返回不支持或请求抛错，尚未交给发送跟踪器
- **THEN** 释放本次提交锁，展示原因，保留文字和图片。移除图片后无需切群或刷新即可发送一次文字。旧回调不得解除新请求的锁

#### Scenario: 已交给发送跟踪器
- **WHEN** 发送后断线或回执未知
- **THEN** 仍按原消息标识核对，避免重复提交，不把结果未知显示成未发送

### Requirement: 群聊按可见对话加载历史

群聊 SHALL 在初次进入和重新打开时按当前阅读模式加载近期可见对话，并在向上浏览时自动加载更早的可见内容。默认视图 MUST NOT 因成员私有记录、工具调用或折叠过程占满原始分页而只剩零散答复。系统 MUST 保持原有可见性、历史顺序和按需查看过程的能力，不得一次拉取全部历史。

#### Scenario: 一次委托产生大量内部过程

- **WHEN** 群内最新一条答复与其公开提问之间有超过一页的工具记录和折叠发言，用户切回该群
- **THEN** 最近的公开提问及关联答复已加载，无需点击加载按钮。若正文不足一屏且还有可见历史，继续补齐相邻对话。发起者为外部参与者时同样适用

#### Scenario: 交错请求和未完成的工作

- **WHEN** 后发的提问先收到答复，另有仍在执行的工作，或一条答复本身超过一屏
- **THEN** 各条发言按真实顺序和发送关联展示，不能凭相邻位置配对。工作中的发起消息不等待答复才出现，长答复对应的可见提问可直接上滚找到

#### Scenario: 浏览旧消息时自动衔接

- **WHEN** 用户向上靠近当前边界，同时出现新消息、展开过程或切换阅读模式
- **THEN** 自动加载更早内容并保持原来阅读的位置，不重复、不倒退、不强制跳到最新消息。私有记录仍只按原权限读取

#### Scenario: 拉取失败或没有更多内容

- **WHEN** 加载失败、游标无法推进或历史已到开头
- **THEN** 停止自动请求并保留已加载内容。可恢复的错误在原处提供重试，正常到顶时无需额外操作

### Requirement: 群聊视频生成状态随原请求展示

群聊 SHALL 在原请求旁提供视频生成状态，输入区 MUST NOT 常驻视频作业列表、折叠标题、刷新按钮或通用计费说明。工作状态、成员发言和视频交付保持原有记录与可见范围。

#### Scenario: 打开有多条历史视频的群
- **WHEN** 打开群、切换群或重新连接，不论有无视频作业
- **THEN** 输入区不显示「生成的视频」栏或历史提示词，聊天空间不会被作业列表占用，已有草稿和阅读位置按原规则保留

#### Scenario: 过程折叠时查看进度或处理异常
- **WHEN** 当前可见问题关联的作业正在生成、等待停止或有失败需要处理
- **THEN** 无需展开过程即可在原问题旁看到真实阶段或原因和有权执行的下一步。切换阅读模式或展开过程不产生第二套同作业操作，窄屏不遮挡回复和输入框

#### Scenario: 成品已公开
- **WHEN** 获准成员已在原群公开分享该作业的成品
- **THEN** 默认在原公开消息直接播放，不额外展示同一成品的播放器或常驻成功提示。明确再发的消息和历史原件保留

#### Scenario: 按需查找生成记录
- **WHEN** 有权用户展开「查看过程」或从群设置打开视频生成记录
- **THEN** 前者能找到本次作业，后者可查找旧作业，包括原消息尚未加载或缺少可靠关联的记录。详情可按权限查看完整提示、事件、错误及附件，关闭后不占用输入区

### Requirement: 视频生成定位与可见详情一致

系统 SHALL 保持 `workspace.show` 和 `workspace.inspect` 对 `videoGeneration` 的参数兼容与原有权限，定位与状态读回 MUST NOT 触发生成、恢复、取消或公开分享。

#### Scenario: 指定群和作业
- **WHEN** CLI 请求定位有权查看的原作业
- **THEN** 显示原问题对应的作业详情，原消息当前不可定位时打开本群对应历史详情。只读检查返回实际可见的群、作业、状态与已有附件标识。目标不在当前界面时返回未匹配，不自动加载或误用相邻作业

#### Scenario: 未指定作业或群
- **WHEN** 使用现有定位参数，仅给群标识或省略群与作业标识
- **THEN** 仅给群标识时可打开该群按需历史，省略群与作业标识时保持全局生成设置入口和设置读回语义

### Requirement: Keystroke-isolated memoized timeline rendering, virtualization, and bounded client state
`ChatMarkdown` SHALL memoize its rendered output and `remarkPlugins` reference across unrelated parent updates. `GroupView` SHALL isolate composer draft text subscriptions from the message timeline so typing in the composer does not re-render rendered timeline rows, and SHALL virtualize long group timelines while preserving `data-timeline-key` scroll anchor restoration. `App.tsx` SHALL retry transient desktop `initialize()` failures, guard `loadProfile` and `loadGroupOptions` with request generation counters, and cap `attachmentDataUrls` via bounded LRU eviction. `SendTracker` SHALL prune excess old terminal send records from memory and `localStorage` without evicting active sends. `usePrivateHistory` SHALL NOT cancel an active older-page pagination request when an unrelated `revision` update arrives.

#### Scenario: Typing in group composer does not re-render rendered message timeline
- **WHEN** a user types characters into the `GroupView` composer draft input
- **THEN** the composer updates immediately while memoized timeline rows and `ChatMarkdown` instances do not re-render on each keystroke.

#### Scenario: Unrelated group revision does not abort in-flight private history pagination
- **WHEN** a user triggers `more()` to load older private history pages and an unrelated new group message updates `revision` before the page response returns
- **THEN** the in-flight older-page request completes and appends its older rows, and the tail refresh runs afterward instead of cancelling pagination.

#### Scenario: Terminal sends and attachment data URL caches remain bounded
- **WHEN** more than the retention cap of terminal sends complete or more than the cache cap of attachment data URLs are loaded
- **THEN** `SendTracker` prunes the oldest terminal records (keeping all in-flight sends intact) and `App.tsx` evicts the oldest `attachmentDataUrls` entries so re-visiting evicted attachments reloads cleanly.

### Requirement: Group chat renders GFM Markdown tables and preserves single line breaks
`ChatMarkdown` SHALL parse and render GitHub Flavored Markdown tables inside a horizontally scrollable wrapper without enabling GFM autolink-literals (so Chinese punctuation adjacent to bare URLs and file references continues to be parsed cleanly by `detectBareReferences`). Group chat public messages rendered via `PublicImageMessage` and `ChatMarkdown` SHALL preserve single line breaks without collapsing rows into inline pipe-delimited text or breaking clickable file/URL reference previews inside cells.

#### Scenario: Markdown table with file references and Chinese-punctuation URLs renders cleanly in group chat
- **WHEN** a group public message contains a GFM pipe table (`| 文件 | 结论 |` with a header separator row and file paths inside cells), bare URLs followed by Chinese punctuation (`。`, `）`), and multi-line text separated by single newlines
- **THEN** the rendered DOM contains a `<table>` with `<thead>` and `<tbody>` rows, preserves clickable file-reference chips inside table cells, excludes trailing Chinese punctuation from bare URLs, and preserves single line breaks via `<br>` without altering raw stored message text

### Requirement: External runtime turns expose live setup phases before first output
When an external runtime turn (Codex or Antigravity) is starting its process, opening/resuming its external session, or awaiting the initial model response, the core SHALL emit non-persisted live `external.phase` events carrying a human-readable phase label via `Turn::event`, and the web frontend SHALL route and display that label in both single-chat streaming indicators and per-member group streaming status until the first output chunk (including `displayPart` payloads), thinking event, tool activity, finalized message, `turn.failed`, or `agent.streaming=false` arrives, at which point the phase label SHALL clear automatically without cross-member leakage and without being persisted into chat history.

#### Scenario: Live phase updates appear before first output and clear even on displayPart chunks
- **WHEN** the web chat view receives `agent.streaming=true`, `external.phase` with label `"正在启动外部执行器…"`, followed by `external.phase` with `"正在建立外部会话…"` and then `assistant.chunk` (with or without `displayPart`)
- **THEN** the streaming indicator displays `"正在启动外部执行器…"` then `"正在建立外部会话…"`, clears the phase once output arrives, and falls back to `"正在生成…"` when no `external.phase` is active

#### Scenario: Group chat scopes external phase labels per member without cross-talk
- **WHEN** a group session receives `external.phase` for member A while member B is also active or idle, and later receives output or completion for member A
- **THEN** the phase label is associated only with member A and cleared for member A upon output, failure, or stream end without affecting member B

#### Scenario: External phase events are never persisted into chat messages
- **WHEN** an external turn emits `external.phase` events and completes or fails
- **THEN** no `external.phase` text is stored in the `messages` table or shown in reloaded conversation history

### Requirement: 聊天与交互界面对用户可见错误剥离内部协议码并保留原始诊断

聊天界面的错误横幅、发送进度、群聊协作提示及上下文保留/来源弹窗在向用户呈现失败原因时，SHALL 经统一的错误格式化层剥离 JSON-RPC 数字码前缀（如 `[-32602]`）并将已知内部错误码与协议术语（如 `context_source_unavailable`、`execution_permission_required`、`group_route`、`Codex ... rejected` 等）转换为清晰可理解的中文说明，同时 MUST 保留原始错误信息在日志、历史原件或折叠技术诊断中可供按需排查。

#### Scenario: 内部 RPC 错误码在聊天界面展示为可读中文说明

- **WHEN** 核心返回带 `[-32602]` 前缀或内部错误码（如 `context_source_unavailable`、`owner_required`、`execution_permission_required`）的失败响应，或群聊呈现路由同步提示
- **THEN** 用户默认可见的横幅、进度条、弹窗与协作标题 SHALL 显示清晰中文说明（不含 `[-32602]`、`group_route` 或原始英文内部错误码），而原始错误详情仍可在技术诊断或原件记录中追溯

### Requirement: 群聊过程行实时展示活跃成员纠正次数与耗时并提供本机跳过出口

Web 群聊界面 SHALL 订阅 `group.step.progress` 并为存在活跃 `runningSteps` 的发送合成 `hasProcess = true`（确保无工具调用或纯文本交卷纠正循环时 `GroupProcessRow` 正常挂载，无 `clientSendId` 或跨页活跃步亦有可见状态入口），在 `GroupProcessRow` 中以非嵌套兄弟按钮布局实时展示活跃成员步的纠正次数与耗时（仅活跃步期间启 1 秒防回拨计时器，空闲/卸载立即清理），本机视图（`!remote && step.canSkip`）提供防重入「跳过该成员」按钮，配对移动端隐藏该按钮；展开详情按并发成员分别展示请求次数、纠正次数、耗时、脱敏原因与各自本机跳过入口；默认聊天视图放行 `reasonCode = "user_skipped"` 且 `GroupCorrectionNotice` 与过程行优先将其渲染为简洁的「已由用户跳过」（绝不误判为错误纠正暂停，不暴露内部协议码，严守 `tokens.test.ts` 标准间距与零裸色守卫）。

#### Scenario: 界面无工具调用时亦实时显示纠正/耗时并允许本机单点跳过

- **WHEN** 群成员运行中收到 `group.step.progress`（`correctionsUsed = 2`、耗时 ≥ 10s，尚无工具卡片），本机用户点击「跳过该成员」
- **THEN** 过程行正常挂载并实时展示「自动纠正第 2 次」与已耗时，点击后仅发送一次 `group.step.skip` 且按钮防重入禁用，完成后默认聊天视图与过程行均清晰显示「已由用户跳过」而不展示故障框或模态框；配对移动端不渲染跳过按钮。

### Requirement: 桌面新建群表单支持统筹群快捷模式与预设套用

桌面端新建群组件 `ConfiguredCreation`（仅 `!remote` 渲染）SHALL 提供默认关闭的「开启统筹群模式」勾选开关；开启后 SHALL 复用 `FolderPickerDialog` 选择工作区目录，提交 `group.create` 时 MUST 携带真实字段 `workspaceIsolationEnabled: true` 与所选 `workspace`，并允许为成员选择 `template.list` 返回的统筹群角色预设（`coordinator-owner`、`coordinator-planner`、`coordinator-reviewer`），按 `preset.tools ∩ template.tools` 仅收紧不越权地组装 `overrides.{toolsSubset, systemPromptAppend, writablePaths}`。未开启时普通建群流程与交互次数保持不变。

#### Scenario: 桌面端勾选统筹群模式、选定工作区并套用预设建群

- **WHEN** 桌面用户在新建群表单勾选「开启统筹群模式」、选择有效工作区目录、为成员选择 `coordinator-owner` 与 `coordinator-planner` 并提交
- **THEN** `group.create` 请求携带 `workspaceIsolationEnabled: true`、`workspace` 及含 `toolsSubset`/`systemPromptAppend`/`writablePaths` 的 `overrides`；未勾选时表单与提交载荷与既有行为完全一致；配对移动端不渲染统筹群建群控件

### Requirement: 供应商故障在聊天界面、过程行与诊断出口明确标注受影响供应商、模型与可读中文原因，配对移动端剥离原始诊断

Rust 核心在包装模型网关错误时 SHALL 附带当时生效的公开供应商名称与模型名称（不含凭据），并将封闭故障分类码（`provider_auth_failed`、`provider_billing_exhausted`、`provider_permission_denied`、`provider_rate_limited`、`provider_upstream_error`、`gateway_timeout`、`gateway_transport_error`、`context_length_exceeded`）与该步实际使用的公开 `provider`/`model` 持久化到失败步骤记录：
1. `group.task.get(publicOnly=true)` SHALL 在白名单中放行上述封闭 `reasonCode` 与步骤级公开 `provider`/`model` 字段（不从当前模板倒推历史归属），继续剥离原始 `step.error` 与 `receipt`；
2. 面向配对移动端（`device.is_some()`）的 `group.chain`、`send.status`、`agent.send`、`group.send`（含幂等重放回执）、`group.step.retry`、`group.step.end` 响应以及 `turn.failed` 广播 MUST 经同一脱敏投影剥离原始 `error`（含嵌套回执与链快照步骤中的 `error`）诊断正文，仅保留封闭 `reasonCode`、`retryable` 与公开 `provider`/`model` 归属（桌面端与无损历史原件保持不变）；
3. `fold/checkpoint` 终态释放集合 SHALL 包含 `402`；`dev-group status` 在内存 `chain.error` 为空时 SHALL 从持久化任务证据（优先最新重试步骤尝试，否则发送回执）回退展示失败分类与错误；
4. Web `userError.ts`、`GroupView`、`GroupCorrectionNotice` 与 `GroupProcessRow` SHALL 在共享群聊横幅与过程行中对已识别的封闭故障分类展示受影响供应商/模型与清晰中文原因及下一步建议，未知错误保持既有通用兜底文案（不暴露原始诊断）；`<details>` 原始诊断 MUST 仅在桌面非远程（`!remote`）成员视图可见。

#### Scenario: 混编群中某供应商返回 HTTP 402 时桌面、移动端过程行与 CLI 均清晰指出供应商与余额不足原因且移动端零原文泄露

- **WHEN** 混编群中成员 A（供应商 P1/模型 M1）与成员 B（供应商 P2/模型 M2）调用网关收到 `HTTP 402` 导致步骤与链失败
- **THEN** 桌面群聊横幅与 `publicOnly` 过程行分别展示各自受影响的供应商/模型名称及「余额或额度不足（HTTP 402）」中文说明；配对移动端经 `group.task.get`/`group.chain`/`send.status`/`turn.failed` 同样展示清晰中文供应商故障说明，但收不到任何原始 `step.error` 或 `<details>` 原始诊断；未知内部错误（如 `group_host_ended`）在共享群聊仍保持通用兜底文案；`dev-group status` 在核心重启后仍可展示该持久化错误与分类码

