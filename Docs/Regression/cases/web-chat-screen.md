# web-chat-screen

[全测说明](../README.md) · [规格目录](../specs.md)。禁止额外采集对话数据。以下为用例合同，旧版或在途合同不授权执行与当前规则冲突的操作。

### S-e163aea593ea9ae0.695f6fae2f2195f3 工具轮不产生空气泡

**消息与工具轮渲染一致且不产生空气泡** · 主规格

- **WHEN** 工具开始和结果之间只有空白文本、计量或心跳
- **THEN** 页面只有同一个工具摘要，不插入空助手气泡

### S-61c8afb5e36cf210.7977c3bab57b62b2 多工具消息每工具可见

**消息与工具轮渲染一致且不产生空气泡** · 主规格

- **WHEN** 连续 19 次调用中有 5 次失败
- **THEN** 默认呈现一行含 19 次调用、5 次失败的摘要；展开后可以按开始顺序检查每次的详情及失败原因

### S-cec5f24c58b1d9c0.8910b459d6ee5ec6 真回复可见且不重复

**消息与工具轮渲染一致且不产生空气泡** · 主规格

- **WHEN** A 之后发生工具 T1、T2，随后出现 B，再调用 T3，最终消息重复携带整轮工具清单
- **THEN** 页面顺序始终为 A、含 T1 与 T2 的组、B、含 T3 的组；各工具和各段正文只显示一次

### S-997ef0760779f000.b6bb4c0f34221443 live 与 history 一致

**消息与工具轮渲染一致且不产生空气泡** · 主规格

- **WHEN** 同一段 A → 工具 → B 经历实时增量、最终消息落定和重开历史
- **THEN** 三处的相对顺序一致，结束时和刷新后的摘要计数与终态一致

### S-a8668d2f7234676d.029c7a02d1cff1b0 普通网关与 Codex 单聊共用界面结构

**消息与工具轮渲染一致且不产生空气泡** · 主规格

- **WHEN** 普通网关经多次模型请求、Codex 经多个 item，分别产生正文 A、工具 T1 和 T2、正文 B，其中 T2 失败，且 T1 和 T2 之间没有新的可见正文或思考
- **THEN** 两种单聊 SHALL 都显示 A → 一个默认收起的工具组（2 次调用、1 次失败）→ B。网关的中间消息、请求边界与 Codex 的完成通知均不拆组。展开后两者按相同交互显示各自实际收到的工具名、状态、参数和结果；流式结束和刷新后保持相同结构。

### S-dffa14ad444c5d35.d4d365577e718681 工具卡归属不随上翻漂移

**消息与工具轮渲染一致且不产生空气泡** · 主规格

- **WHEN** 用户已展开某组的详情，较早页补入本组或上一轮的活动，或旧工具的结果迟到
- **THEN** 新信息合入原来的轮和组，已展开项与阅读锚点保持稳定

### S-55ac4ac97754c92e.ec3990f08c2bf697 单消息轮工具不丢

**消息与工具轮渲染一致且不产生空气泡** · 主规格

- **WHEN** 旧记录仅有最终助手消息及聚合工具清单，没有可用的段落顺序
- **THEN** 正文后提供一个可展开的工具摘要，每项只出现一次；重新打开得到相同顺序

### S-bf07af5d71d25d80.de9dfe7ad2e2f4e9 默认折叠单行

**工具与思考卡片默认折叠且折叠态单行** · 主规格

- **WHEN** 工具卡或思考卡首次渲染
- **THEN** 处于折叠态且高度为单行（工具名/状态/摘要单行截断）

### S-b24d2273ac6db75b.f0c7570a5668b8d9 展开看全文

**工具与思考卡片默认折叠且折叠态单行** · 主规格

- **WHEN** 用户点击折叠卡
- **THEN** 展开显示完整输入/结果/思考内容，内容可滚，无丢失

### S-d431a9b8cfad4ce6.41902b769800296b 中间轮落定不串轮

**流式语义正确** · 主规格

- **WHEN** 工具轮的中间助手消息落定 A，随后开始输出 B，最后到达完整的 B
- **THEN** A 留在原位，B 的增量和完成文本形成同一段，工具保留在两段之间

### S-f30c5dd43ee5656c.6337bec39d4e3d05 工具执行期间仍在生成

**流式语义正确** · 主规格

- **WHEN** 一次模型请求已发出 `turn.completed`，整轮仍在调用工具
- **THEN** 页面继续显示执行状态；完成、失败或取消时已有内容不因状态切换整组换位

### S-bd15df8a755bd47c.7cbcd3c117f28237 贴底时跟随

**贴底自动跟随** · 主规格

- **WHEN** 列表已在底部且新消息到达
- **THEN** 自动滚到底，用户无需手动拖

### S-d7163dfb8c3dee83.47898baa29dccb7f 上翻时不打扰

**贴底自动跟随** · 主规格

- **WHEN** 用户上翻离开底部后有新消息到达
- **THEN** 不自动滚动，保持用户阅读位置

### S-784bd9896daf5c61.ff4388ac5ead4f30 非贴底显示并可跳底

**悬浮跳底按钮** · 主规格

- **WHEN** 用户上翻离开底部
- **THEN** 显示跳底按钮，点击后滚到底并恢复贴底跟随

### S-08b77a8280688879.0ec8f6d1549ad719 贴底隐藏

**悬浮跳底按钮** · 主规格

- **WHEN** 列表处于底部
- **THEN** 跳底按钮隐藏

### S-83a39003d20e0500.4d7d311f5b407071 大量会话不卡

**会话列表虚拟滚动** · 主规格

- **WHEN** 会话列表含数百条以上会话
- **THEN** 只渲染可视区项，滚动流畅，DOM 节点数受控

### S-9210657a4953305e.1d334354fd70d261 首屏最新一页

**消息分页加载（首屏尾锚 + 上翻更早）** · 主规格

- **WHEN** 打开一个会话
- **THEN** 首屏加载最新一页消息（anchor=tail，pageSize 由 UI 给定），用户直接看到最新回复，不全量载入、不从最旧页开场

### S-76f9aa6f7412648d.cf70ba62f00b3e1d 上翻加载更早

**消息分页加载（首屏尾锚 + 上翻更早）** · 主规格

- **WHEN** 用户上翻到顶且仍有更早消息
- **THEN** 用 prevCursor 加载更早一页并保持滚动位置不跳

### S-c372e81fd5dc8347.8e4e8261946bb956 轮次不被分页切开

**消息分页加载（首屏尾锚 + 上翻更早）** · 主规格

- **WHEN** 一页的最早消息是某轮次的中间 assistant 消息（该轮次长于页大小）
- **THEN** 继续加载更早页直到该轮次的 user 消息被纳入，该轮次的中间消息与最终聚合消息同批可见

### S-86ea81b5bc9965cf.2b67be17b7c9fcc2 会话以 assistant 开头

**消息分页加载（首屏尾锚 + 上翻更早）** · 主规格

- **WHEN** 补全轮次时一直加载到会话最早消息仍无 user 消息
- **THEN** 加载到无更早为止，不无限循环、不报错

### S-b564705e46119320.7ba6c1feb3ad5f07 断开自动重连

**WebSocket 自动重连与心跳** · 主规格

- **WHEN** WS 连接断开
- **THEN** 客户端按退避自动重连，而非停在"已断开"需手动刷新

### S-6183340adacc7a36.99c32e79d6f9ea78 心跳探活

**WebSocket 自动重连与心跳** · 主规格

- **WHEN** 连接闲置但心跳超时未回应
- **THEN** 判定连接死亡并触发重连

### S-c0ce7a4458c53894.3b34a33b7d39e6c3 重连恢复状态

**WebSocket 自动重连与心跳** · 主规格

- **WHEN** 重连成功
- **THEN** 重拉当前会话当前页消息恢复状态，后续事件经核心广播到达当前订阅者（核心无 ensure RPC，不依赖再发消息）；重连中显示明确态

### S-1fda5c3972d3f10f.34873d31e51cd598 tokens 集中

**设计系统约束与渲染审计** · 主规格

- **WHEN** 审查组件样式
- **THEN** 颜色/字号/间距均取自集中 tokens，无裸 hex/任意间距

### S-8e9479d12f90c4a8.9b9e79f0d88b7324 渲染审计

**设计系统约束与渲染审计** · 主规格

- **WHEN** 对渲染页跑 design_audit
- **THEN** 文本尺寸/颜色数受控、对比度达 WCAG AA、间距落 grid、控件可点；违规被修复或显式说明

### S-079b3cd992133f28.f6eb1a34671f1c1a 打开群聊时会话列表不消失且唯一

**会话列表常驻左侧与主区切换** · 主规格

- **WHEN** 用户在左侧列表点开一个群聊会话
- **THEN** 全页仍只有一个 `session-list` 节点（祖先为 `session-sidebar`），列表宽度不变，其它会话行仍可点击；主区显示群聊，而不是整屏被替换

### S-8cf4baf52f926644.e381ec9eea8701ea 群聊与单聊来回切换列表不动

**会话列表常驻左侧与主区切换** · 主规格

- **WHEN** 用户先打开群聊、再点一个单聊、再点回群聊
- **THEN** 主区在群聊与单聊之间切换，会话列表节点始终唯一、选中态跟随当前会话、列表的滚动位置不被重置

### S-dc4bf6c9807f7e42.dfbeaa627954fd93 单聊群聊混排且可区分

**会话列表常驻左侧与主区切换** · 主规格

- **WHEN** `session.list` 同时返回单聊与群聊
- **THEN** 两类会话出现在同一张列表里（不分成两个列表），群聊行有可见的「群」标记且 `data-kind="group"`，单聊行 `data-kind="single"`

### S-3114ed6e94ac8427.38790b05802ec8d9 管理面板只覆盖主区

**会话列表常驻左侧与主区切换** · 主规格

- **WHEN** 用户打开 Provider 页或模板页
- **THEN** 管理页只盖住主区，左侧会话列表仍可见、可点（`elementFromPoint` 命中列表而不是覆盖层）；点一个会话后管理页关闭，主区切到该会话

### S-aa89c070c4b07bc9.38edfabbb08d18e7 删除群行走 group.delete

**会话列表常驻左侧与主区切换** · 主规格

- **WHEN** 用户在会话列表删除一个群聊并确认
- **THEN** 客户端发出 `group.delete`（payload 带该 `groupId`），而不是 `session.delete`；删除后列表移除该群，当前选中按新会话的 `kind` 激活

### S-4d43feaf5e1522be.471716051da3e56c 删除当前会话后按类型激活下一条

**会话列表常驻左侧与主区切换** · 主规格

- **WHEN** 当前选中一个单聊，删除它后列表里下一条是群聊
- **THEN** 主区按群聊激活（加载该群的成员与消息），不把群聊当单聊加载，也不停留在一个永不完成的群聊占位；反向（删群后下一条是单聊）同样按单聊加载

### S-c30dc52b233201a9.e1925d4469a33064 群聊重命名后主区标题同步

**会话列表常驻左侧与主区切换** · 主规格

- **WHEN** 用户在当前群聊的会话行里内联改名并确认
- **THEN** 列表行与群聊主区标题都显示新标题；`session.title` 事件到达时同样同步，不出现「行已改名、主区还是旧标题」

### S-87cce2b10df821da.ad42960fb5d1fbdf 会话侧栏不承载模板选择器

**会话列表常驻左侧与主区切换** · 主规格

- **WHEN** 用户打开任意会话（单聊或群聊）
- **THEN** 会话侧栏及其页脚里没有 `template-select`、`composer-template-select` 或 `group-template-note` 节点；单聊的模板切换入口在输入区，群聊打开时页面上任何位置都没有会话级模板选择器，且程序化强制选择也不会发出 `session.switchTemplate`

### S-f6eb9463ac401022.d82531b50bd6ab8d 群聊数据未就绪或失败时显示占位

**会话列表常驻左侧与主区切换** · 主规格

- **WHEN** 用户切换到一个新群聊，`group.list` 或首屏 `message.query` 尚未返回，或 `message.query` 失败
- **THEN** 主区显示群聊加载占位，不显示上一个群聊的成员或消息；失败时占位保留并显示可归因错误，MUST NOT 显示空时间线/`timeline-empty` 冒充加载完成

### S-4eb9cb5eb8b938d5.bacc1ebb1c2ca91f 快速切群时过期响应不挂到新群

**会话列表常驻左侧与主区切换** · 主规格

- **WHEN** 用户从群 A 切到群 B，A 的 `group.list` / `message.query` / `group.view` 晚于 B 返回
- **THEN** 主区仍是 B 的标题、成员与消息，A 的摘要、消息、快照与错误都不提交到 B 的界面

### S-a4a822dff6e7319e.394dc0fc14ce1f73 旧群续体不顶掉新群加载

**会话列表常驻左侧与主区切换** · 主规格

- **WHEN** 用户点开群 A（`group.list` 延迟），随后点开群 B，再切回群 A；期间旧群 A 的 `onReload` 续体还在执行
- **THEN** 每个目标群最终都能加载出自己的内容，不出现「新群永久停在占位、无重试」；旧群续体不得把新群的加载代次顶掉

### S-2d33a2fac3b7d5a9.889d151da8eecea6 单聊加载失败显示错误条且不误报操作失败

**会话列表常驻左侧与主区切换** · 主规格

- **WHEN** 用户点开一个单聊，`message.query` 失败；或新建/删除会话的 RPC 成功但随后加载失败；或 `reloadSessions` 的 `session.list` 失败
- **THEN** 主区显示 `error-banner` 的「加载会话失败：…」或「列表刷新失败：…」，页面无 unhandled rejection；后两种情况 MUST NOT 显示「新建会话失败 / 删除会话失败」，且加载失败 catch 带当前会话守卫，不把旧会话错误挂到新会话

### S-8eb9c06ff9bd9381.8855b9e17f4ac632 群聊重载失败保留已加载内容

**会话列表常驻左侧与主区切换** · 主规格

- **WHEN** 群聊 A 已成功显示时间线与成员，随后一次 `onReload` 的 `group.list` 或 `message.query` 失败
- **THEN** 时间线、成员、游标与快照仍保留，页面显示错误条，MUST NOT 退回 `group-loading`；链状态与流式成员清空，取消按钮不被旧链误启用；只有首屏首次加载失败才显示占位

### S-ed08781f10d18ae4.1a07a301dbbd4eea 主区地标唯一且可见

**会话列表常驻左侧与主区切换** · 主规格

- **WHEN** 页面分别处于单聊、群聊标签、群加载占位、成员视图四个状态
- **THEN** `document.querySelectorAll('main').length === 1`，且该 `main` 的 `offsetParent` 非空（未被 `display:none` 隐藏）

### S-2495729dc1724c4f.ed6a99f1090d1127 删除当前会话时管理面板关闭

**会话列表常驻左侧与主区切换** · 主规格

- **WHEN** 用户打开 Provider 页或模板页，然后从左侧会话列表删除当前会话
- **THEN** 管理面板关闭（`panel-overlay` 消失），主区按新会话加载或显示空聊天屏，不继续盖着已删除会话的主区

### S-ec1e86d89535fbf4.bf68fad9d9f73430 空选中是空聊天屏

**会话列表常驻左侧与主区切换** · 主规格

- **WHEN** 没有任何选中会话（例如删除了最后一条）
- **THEN** 主区显示空聊天屏：标题「（未选择会话）」、输入禁用、消息为空，快照/计量/错误条不残留上一条会话

### S-baadd91e3b488aad.262ab80508e72f07 切换会话清空旧快照与计量

**会话列表常驻左侧与主区切换** · 主规格

- **WHEN** 用户从一个有上下文快照与 token 计量的单聊切到一个新会话
- **THEN** 新会话下不显示上一条会话的 `context-snapshot`、占用环、真实上下文或计量数字；旧数据只在重新加载新会话后由新数据替换

### S-8aed7a1194280d4e.2652f2dc5a5a1514 窄屏主区不压住列表

**会话列表常驻左侧与主区切换** · 主规格

- **WHEN** 浏览器宽度为 720px 且用户打开一个群聊
- **THEN** 左侧会话列表仍完整可见，主区从其右侧开始、不重叠，页面没有横向滚动

### S-4a51cd768dfd35e7.0aed154ef4765ce9 手机浏览两个会话

**会话列表常驻左侧与主区切换** · 主规格

- **WHEN** 用户在 390 CSS px 视口从列表点开一个群，返回后选择单聊
- **THEN** 两次进入聊天都只显示选中的会话，返回列表保留之前的位置；拉宽到 720px 时恢复可同时操作的列表与主区

### S-3d04e584239710b8.13e9debb7698dd2e 用户消息靠右带头像

**单聊消息气泡与头像** · 主规格

- **WHEN** 单聊里用户发一条文本消息
- **THEN** 该消息是绿气泡、整体贴在消息区右侧，用户头像在这一行的最右端；MUST NOT 出现「You」这类大写角色标签

### S-fafded5b49c0eab7.c3acd8ece67d28f2 助手消息靠左带头像

**单聊消息气泡与头像** · 主规格

- **WHEN** 助手回复一条文本消息
- **THEN** 该消息贴在消息区左侧，agent 头像在最左、气泡在右；MUST NOT 出现「Assistant」这类大写角色标签，MUST NOT 在气泡上方画发言者名字

### S-fe5531969a0f1f20.48f4e0eca737cffd 流式消息与落定消息同一侧

**单聊消息气泡与头像** · 主规格

- **WHEN** 助手正在流式输出，随后该轮落定
- **THEN** 流式气泡与落定的助手气泡都在左侧、都带同一个 agent 头像，不出现「流式时在一侧、落定后换到另一侧」

### S-ae68c1cfc11b79bc.1ec971b2f40e733b agent 头像优先用模板上传图

**单聊消息气泡与头像** · 主规格

- **WHEN** 当前会话的模板设置了 `avatar_path` 且图片可读
- **THEN** 助手气泡与流式气泡都显示这张图，且 `<img>` 的 `src` 是以 `data:` 开头的 data URL（不是盘符路径）；清除该模板头像后显示由会话 id 生成的身份图案

### S-a3d9df9f8603c5dc.71a64c51d58441a8 上传头像真的显示出来

**单聊消息气泡与头像** · 主规格

- **WHEN** 会话模板设置了头像，且核心的 `attachment.read` 返回该图片的 base64
- **THEN** 头像 `<img>` 实际可解码、可见（尺寸等于头像令牌值），`data-avatar-source="upload"`；MUST NOT 出现空图片框或破图

### S-a1b3906962b42a82.4ec239f79c8948eb 会话改名不换头像

**单聊消息气泡与头像** · 主规格

- **WHEN** 用户给一个会话改名（会话 id 不变）
- **THEN** 助手侧的身份图案与改名前一模一样

### S-4a2bf2c5bbf79db0.b1a9a5889587e5e7 头像图片丢失回落身份图案

**单聊消息气泡与头像** · 主规格

- **WHEN** 模板的 `avatar_path` 指向的文件已被删除
- **THEN** 助手气泡显示身份图案，`data-avatar-source="identicon"` 可在 DOM 上读到，消息正文与附件照常渲染且没有错误横幅

### S-918db86d1ec2c9d3.5966160c859fe64e 附件与提示行不变

**单聊消息气泡与头像** · 主规格

- **WHEN** 用户消息带图片附件，且模板未声明 image 模态（或附件文件缺失）
- **THEN** 气泡里仍有附件缩略图与「图片未发送」/「图片已丢失」提示行，文案与改气泡前逐字一致

### S-fc780498a2659ac6.c788759ad861c2f6 live 与 history 渲染同一形态

**单聊消息气泡与头像** · 主规格

- **WHEN** 同一条用户消息分别经 live 事件与历史分页加载渲染
- **THEN** 两次都是右侧绿气泡 + 右端头像，不出现「live 是气泡、history 是旧卡片」的分叉

### S-e22e165ac6c35c9d.30509d848c6f469b 气泡尺寸与颜色取自令牌

**单聊消息气泡与头像** · 主规格

- **WHEN** 审查单聊气泡与头像的样式
- **THEN** 头像尺寸、状态色、气泡底色与圆角都取自集中令牌或既有类名，组件里没有裸十六进制色值与任意间距数字

### S-86e680b966db0098.c5b227dbc48a3867 单聊头部不出现管理按钮

**单聊头部不承载管理入口** · 主规格

- **WHEN** 用户打开任意单聊
- **THEN** 头部不出现 `Providers` / 「模板」按钮（`data-testid="open-providers"` 与 `open-templates` 在页面上不存在），标题、token 计量与连接状态照常渲染；单聊主区（含头部）没有其它打开 Provider / 模板管理页的控件，管理页仍可从左栏底部「设置」菜单打开

### S-e7fbb30b38ca142c.238d0eee5618ff01 显示缺省工作路径

**单聊头部工作路径与切换** · 主规格

- **WHEN** 用户打开一个 `workspace = null` 的单聊
- **THEN** 标题旁显示「缺省（应用主目录）」与「切换」入口，不显示空串、不显示错误占位

### S-ba4b55536db79c72.aac50f3373995dd0 显示自定义路径且长路径可看全文

**单聊头部工作路径与切换** · 主规格

- **WHEN** 用户打开一个设置了很长工作路径的单聊并点「切换」
- **THEN** 标题旁单行显示该路径且被截断（头部没有横向溢出 / 没有换行成多行），该元素的 `title` 是完整路径；对话框内的地址栏逐字显示同一完整路径（可编辑），且它是框内唯一的文本输入框；点进一个子目录后地址栏同步成该子目录的绝对路径

### S-769d64bc0576889b.8860429af4873844 点选目录后保存走 session.setWorkspace

**单聊头部工作路径与切换** · 主规格

- **WHEN** 用户点「切换」，在文件夹选择框里点进一个子目录并点「选择此目录」
- **THEN** 客户端发出 `session.setWorkspace {sessionId, workspace: <该子目录的绝对路径>}`（payload 逐字可断言），成功后标题旁立刻显示新路径、对话框关闭，当前会话、消息、滚动与快照都不变；不发 `group.setWorkspace`、不整页刷新

### S-b6261ce10a54d51e.dd12986d276aeeb1 对话框以会话工作路径为起点并可回退

**单聊头部工作路径与切换** · 主规格

- **WHEN** 用户打开一个已设置工作路径的单聊并点「切换」，然后进入子目录、再点「上级」
- **THEN** 首次列举请求带该会话的 `workspace`；进入子目录后框内当前路径变成子目录绝对路径并重新列举；「上级」回到上一层并重新列举；「取消」关闭对话框且不发出任何写 RPC

### S-86e9054f1554d920.d9f09fb06c35e576 盘符根可回「此电脑」并切换其它盘

**单聊头部工作路径与切换** · 主规格

- **WHEN** Windows 上用户从 `C:\work` 打开文件夹选择框，点「上级」两次到 `C:\`，再点「上级」，然后点 `D:`
- **THEN** `C:\` 的「上级」仍可用；到「此电脑」后框内当前路径显示「此电脑」、列出 `C:` / `D:` 等盘符、面包屑顶层是「此电脑」；点 `D:` 进入 `D:\` 并重新列举；面包屑「此电脑」可点回盘符列表；「此电脑」层的「选择此目录」禁用并显示「不是目录」的原因，点它不发任何写 RPC

### S-b8274955f7893d6d.d0e24b69d90aaf5d 地址栏可编辑并与显示的文件夹同步

**单聊头部工作路径与切换** · 主规格

- **WHEN** 用户打开文件夹选择框，点进一个子目录，然后把地址栏改成另一个已存在的目录并按 Enter
- **THEN** 点进子目录后地址栏的值同步成该子目录的绝对路径；按 Enter 后客户端用地址栏路径调 `workspace.listDirs`，成功后列表 / 面包屑 / 地址栏都变成该目录，且不发 `session.setWorkspace`；点「跳转」与按 Enter 等价

### S-aaaf38023a82842c.c0a540c2c9f5bef6 地址栏输入非法路径就地报错且不跳

**单聊头部工作路径与切换** · 主规格

- **WHEN** 用户在地址栏输入一个不存在 / 不是目录的路径并按 Enter
- **THEN** 对话框内在列表位置显示含该路径与原因的错误，列表 / 面包屑 / 地址栏仍停在原目录（地址栏回到当前文件夹的值），对话框保持打开，不发任何写 RPC；页面无未捕获异常

### S-4ee068fdb7764aa5.fa4f80013e78546c 对话框高度固定，换文件夹不跳变

**单聊头部工作路径与切换** · 主规格

- **WHEN** 用户打开一个含 40 个子文件夹的目录，点进一个没有子文件夹的叶子目录，再点「上级」回来
- **THEN** 三次测得的对话框高度相同（±1px），且等于视口约 70%（明显小于视口、垂直居中、底边不出视口）；子文件夹多时列表在框内滚动（列表 `scrollHeight > clientHeight`），空叶子时列表无滚动量；框内地址栏 / 面包屑 / 上级 / 两个按钮仍可见可用

### S-375c58097dee0eb9.81f277af5d3c83b1 未设置工作区时从应用主目录开始

**单聊头部工作路径与切换** · 主规格

- **WHEN** 用户打开一个 `workspace = null` 的单聊并点「切换」
- **THEN** 列举请求**省略** `path`，框内当前路径是核心返回的应用主目录，子文件夹列表来自 `workspace.listDirs`

### S-e913dc631725d847.925edd8ccf6f32de 失败就地可归因且不改已保存值

**单聊头部工作路径与切换** · 主规格

- **WHEN** 用户在文件夹选择框里选中一个核心拒绝的目录并点「选择此目录」，核心返回可归因错误
- **THEN** 对话框内显示该错误文本（含路径 / 原因），对话框保持打开，标题旁仍显示原来的已保存路径；页面上没有未捕获异常

### S-c6cc92601bdd434f.a28cc67fc7080102 切会话后显示各自路径

**单聊头部工作路径与切换** · 主规格

- **WHEN** 用户从一个设置了工作路径的单聊切到另一个未设置的会话
- **THEN** 头部工作路径立刻变成「缺省（应用主目录）」，MUST NOT 残留上一个会话的路径

### S-5fa85ec8b626a3f1.69ceab35636b21ab 空选中与群聊不渲染该控件

**单聊头部工作路径与切换** · 主规格

- **WHEN** 当前没有选中会话，或当前主区是群聊
- **THEN** 单聊头部的「工作路径」控件不存在（`data-testid` 节点数为 0）；群聊的工作路径只出现在群视图右栏的栏里

### S-5b22323fe4e3505c.9addf165f278bfd4 窄屏不溢出

**单聊头部工作路径与切换** · 主规格

- **WHEN** 浏览器宽度为产品既有的窄屏断点（720px），用户打开一个设置了长路径的单聊
- **THEN** 标题、路径与切换入口仍在头部内，页面没有横向滚动，控件不覆盖连接状态与连接徽标

### S-1d5439dcc90889ba.59c825cb74bcab43 从唯一成员入口改选

**单聊输入区模板选择器与切换失败提示** · 主规格

- **WHEN** 用户从单成员群输入区点击成员名选择另一模板
- **THEN** 客户端发出 `session.switchTemplate {sessionId, templateName}`（payload 可逐字断言）；由核心更新唯一成员的模板，入口显示新模板名；输入框里已输入的文字与已选图片保留，不因切换被清空

### S-a12c210bd1c8e9e5.10b2a39d4794d4e5 桌面和手机均可操作

**单聊输入区模板选择器与切换失败提示** · 主规格

- **WHEN** 使用键盘打开成员切换或在手机触摸成员名和 @ 入口
- **THEN** 键盘可选择并取消，触控范围至少 44 × 44 CSS px，与输入及发送区域独立

### S-c49051a04db219bf.3965a7c5024ee2da 空选中不渲染模板下拉

**单聊输入区模板选择器与切换失败提示** · 主规格

- **WHEN** 没有任何选中会话（空聊天屏）
- **THEN** 输入区内不存在模板下拉（`composer-template-select` 节点数为 0），不出现空下拉或只有标签没有选项的控件

### S-a76e9b7648e53b62.f86bc2321989c849 当前模板不在候选里仍可见

**单聊输入区模板选择器与切换失败提示** · 主规格

- **WHEN** 一个会话的模板名不在 `template.list` 返回的候选里
- **THEN** 选择面板仍显示该模板名并带「（不在列表）」标注，不静默显示第一个候选；用户可改选任一候选

### S-c34d83bfebab0b55.e04655f250f5adc4 切换失败提示在输入区

**单聊输入区模板选择器与切换失败提示** · 主规格

- **WHEN** 用户从输入区改选模板且核心返回可归因失败
- **THEN** 输入区内出现 `switch-failure` 提示，文字含失败阶段与候选模板名；会话侧栏里没有该提示；输入框草稿保留；旧模板名仍是面板的选中值

### S-69b8b718f1427597.1fce57c03693d211 断线时切换禁用

**单聊输入区模板选择器与切换失败提示** · 主规格

- **WHEN** WebSocket 断开（连接状态不是 open）
- **THEN** 输入区的切换入口禁用，点击/键盘都不能发起 `session.switchTemplate`

### S-e7a4372495fc64af.17ca10917eb7f360 加入第二人后旧控件提交

**单聊输入区模板选择器与切换失败提示** · 主规格

- **WHEN** 邀请成功后收到过期的单人模板切换请求
- **THEN** 拒绝写入，保留原成员和草稿，展示多人群的回复对象和成员配置入口

### S-483b9f1d1fb9b534.ed70162ae6961705 页面带 favicon link 且文件可取到

**web 品牌图标（favicon）** · 主规格

- **WHEN** 加载 web 页面并请求 `/favicon.svg`
- **THEN** 响应 200、`Content-Type` 是 `image/svg+xml`，`index.html` 里存在 `rel="icon"` 的 link 指向它

### S-67253a1b59aed9fb.6a1f979634a2f3a0 favicon 与产品 identicon 同源

**web 品牌图标（favicon）** · 主规格

- **WHEN** 检查随构建产出的 `favicon.svg`
- **THEN** 它的网格与颜色等于 `identicon('Alias Agent')` 的图案（哈希 `0x4411BCF6`、colorIndex 0、网格 `.###./.###./##.##/.###./##.##`），并与 `assets/brand/` 的 SVG 源逐字节相同

### S-0d22bf95e553e54a.f436ed8e6612a679 聊天进行中已加载历史不被收回

**群聊事件重载保留已加载消息窗口** · 主规格

- **WHEN** 用户在群聊里上翻加载了更早的消息，随后群里来了新消息（任一消息事件触发重载且成功）
- **THEN** 已加载的更早消息仍在原处，新消息按 id 追加/更新，「加载更早的消息」入口位置不因重载而后退

### S-144ea6e5f5747aef.712215201c600cf6 重载游标只向前（更早）移动

**群聊事件重载保留已加载消息窗口** · 主规格

- **WHEN** 已加载窗口的最早消息早于最新一页的最早消息，事件重载成功
- **THEN** `groupEarlierCursor` 保持指向已加载的最早边界，不后退到最新一页的边界

### S-119bbd7b3f0681ac.f2d325b2b41cb71d 切群首屏仍是替换语义

**群聊事件重载保留已加载消息窗口** · 主规格

- **WHEN** 用户切换到另一个群聊
- **THEN** 首屏加载最新一页并替换窗口（合并语义只适用于同群的事件重载，不适用于切群首屏）

### S-76a7735dd8794fcf.262cd7c1c74797c9 浏览器工具卡有入口、非浏览器卡没有

**浏览器工具卡的按需页面浮窗** · 主规格

- **WHEN** 渲染一条含 `browser_navigate` 工具卡的消息和一条含 `read_file` 工具卡的消息
- **THEN** `browser_navigate` 卡有「看页面」入口，`read_file` 卡没有；浏览器卡折叠态高度仍是 24px

### S-9d8c84e5af5ebdbc.e0382ec04d64fd8a 点入口开应用内浮窗并轮询截图

**浏览器工具卡的按需页面浮窗** · 主规格

- **WHEN** 用户点某 `browser_*` 卡的「看页面」入口
- **THEN** 应用内浮动面板打开（无 OS 窗口），按配置间隔轮询 `browser.screenshot {sessionId: 该卡所属会话, groupId?, memberId?}` 并显示返回图像

### S-f4ffac44ece37a00.23a0c833fe080739 关浮窗停拉但浏览器继续

**浏览器工具卡的按需页面浮窗** · 主规格

- **WHEN** 用户关闭浮窗
- **THEN** 轮询停止，浏览器进程不被终止（后续浏览器工具调用仍在同一会话上继续）

### S-2217430cb70be007.807844ddd0d5dd08 群成员卡按成员句柄路由

**浏览器工具卡的按需页面浮窗** · 主规格

- **WHEN** 用户在群聊里点某成员 `browser_*` 卡的「看页面」入口
- **THEN** 浮窗轮询带该成员的 `groupId`+`memberId`，核心构造成员句柄 `groupId::memberId`，显示的是该成员浏览器的页，而非别的成员、也不是组 context 的空白页

### S-435637fc2fb5ee30.734e1e780ca9e641 截图失败显示错误态

**浏览器工具卡的按需页面浮窗** · 主规格

- **WHEN** 浮窗轮询时 `browser.screenshot` 返回错误（如会话已死）
- **THEN** 浮窗显示可归因的错误态（含原因），不静默空白

### S-bc446055d2e33014.73c37aa3a16d8190 早期停止后继续发送

**单聊停止与输入恢复** · 主规格

- **WHEN** 新 Codex 会话首张工具卡出现前点击停止
- **THEN** 已停止后在原会话发新消息成功，旧轮不能重置新轮状态

### S-99ce0906b632aae3.47cfde62c11071b8 首发模板无效

**单聊停止与输入恢复** · 主规格

- **WHEN** 模板包含当前未注册的工具导致发起失败
- **THEN** 保留草稿与附件，指明模板和缺失工具，改正后只发送一次

### S-9ca2cae152067fb6.dacd0c0123e5f676 对照两种运行时

**外部浏览器卡预览归属** · 主规格

- **WHEN** 内置及 Codex 成员操作同一测试表单并填写不同标记
- **THEN** 各自卡片能打开写有自己标记的截图，其他 MCP 服务器的同名工具不能借用该上下文

### S-d9f7cb636fe29911.c4316af32b2d0e81 重开包含代码链接的旧单聊

**单聊助手发言支持紧凑引用** · 主规格

- **WHEN** 用户重新打开一条已保存的助手回复，正文中有带标题的文件链接，前后有工具调用和图片
- **THEN** 历史正文里的标题能打开右侧预览；工具顺序、插图位置和原始消息内容保持一致

### S-1b39c79bc70c786f.22134e56121266bd PC 多行编辑与阅读

**双端聊天可并行阅读与编辑** · 主规格

- **WHEN** 用户滚到旧消息，展开编辑器输入八行，切换群成员视图后返回并收起编辑器
- **THEN** 能在编辑区滚到第一行和末行，发送操作始终可见；旧消息留在原阅读位置，草稿和回复对象可读回；新回复到来可用跳底入口跟进。

### S-c1d144d66cea879c.6f5e03bc1b2c1d8e 单聊与群聊输入框随文字增高

**双端聊天可并行阅读与编辑** · 主规格

- **WHEN** 用户输入、粘贴或恢复草稿，换行或因窗口宽度发生自动折行
- **THEN** 默认输入框 SHALL 随实际显示行数增高，通常可完整显示四行，第五行起在框内滚动；删短或成功发送清空后自动收回。手机键盘占用过多空间时允许提前滚动，保留可读历史和发送按钮。手动展开可继续编辑更长的草稿。

### S-6b40dee8ac1136f5.3baade9c988a36e5 Android 键盘与长草稿

**双端聊天可并行阅读与编辑** · 主规格

- **WHEN** 用户在 Android 竖屏打开软键盘，输入八行含中文候选的草稿，打开再关闭提示词详情
- **THEN** 同一画面可见上一条回复的正文、当前编辑行和发送按钮；可分别滚动历史和草稿以读到首尾、触达发送及返回，主页面无横向滚动或控件遮挡；候选确认保持编辑，收键盘后草稿仍在。

### S-b35e9c437028c6a3.310777e1e17d27af 服务端受理后回执丢失

**失败操作在原消息旁可恢复** · 主规格

- **WHEN** 用户连续点击发送，首个请求已受理但回执未达，用户又写入新草稿并重新进入会话
- **THEN** 以原标识核对并合并回执和历史；界面只有一个原用户气泡和一轮执行，新草稿保留且未发出。

### S-6695a0d2be1eb430.c6982fd6b8652f4f 状态查询先于原发送抵达

**失败操作在原消息旁可恢复** · 主规格

- **WHEN** 手机已发出提交，重连查询先到核心并返回 unknown，原提交仍在途；用户写入新草稿，再次查询或重新打开会话
- **THEN** 手机保留原待确认项与独立的新草稿，只提供查询。原请求随后受理时按同一 clientSendId 和 userSeq 合并。两端各看到原消息一次，核心只执行一次，新草稿仍未发送。

### S-eceb7bbdbb6d79c9.0d556ce007be0db1 确认未接收后重试

**失败操作在原消息旁可恢复** · 主规格

- **WHEN** 单聊核心为原提交明确返回受理前的 busy，稍后恢复空闲，用户点击原条目的重试
- **THEN** 使用原标识、原内容与已有附件引用，成功后更新原条目；连续点击不会产生第二次运行。

### S-1e545b39fcfe41be.b73c460d73c66b2b 工具已执行后收到终态错误

**失败操作在原消息旁可恢复** · 主规格

- **WHEN** 已受理的请求在工具执行后失败，或核心不能确认该工具是否已执行
- **THEN** 原条目显示可读原因与已知阶段；终态无受支持恢复时提供查看详情。普通重连、刷新、点击查询均不会重放发送或工具。

### S-a668cf70dd134cdd.6701a1f0f5c9e638 编辑长消息

**输入随内容与图片能力变化** · 主规格

- **WHEN** 输入超过紧凑区域并展开或收起
- **THEN** 保留正文、附件、点名与阅读位置，短文不常驻展开操作

### S-8cec5302ad489990.58a1cced5a82b118 能力结果过期

**输入随内容与图片能力变化** · 主规格

- **WHEN** 切换群、目标或模板后收到旧能力响应
- **THEN** 忽略旧结果。已有附件与新能力不符时保留草稿，提示移除或调整目标，不静默改发纯文字

### S-2ab512d836cbbacc.d77553c2548bcfdd 图片预检失败后立即发文字

**输入随内容与图片能力变化** · 主规格

- **WHEN** 单成员群预检返回不支持或请求抛错，尚未交给发送跟踪器
- **THEN** 释放本次提交锁，展示原因，保留文字和图片。移除图片后无需切群或刷新即可发送一次文字。旧回调不得解除新请求的锁

### S-a1f35ec5efbd3108.2d15ebf3485f2629 已交给发送跟踪器

**输入随内容与图片能力变化** · 主规格

- **WHEN** 发送后断线或回执未知
- **THEN** 仍按原消息标识核对，避免重复提交，不把结果未知显示成未发送

### S-0140b58303b8282f.b78b445c796b62cb 一次委托产生大量内部过程

**群聊按可见对话加载历史** · 主规格

- **WHEN** 群内最新一条答复与其公开提问之间有超过一页的工具记录和折叠发言，用户切回该群
- **THEN** 最近的公开提问及关联答复已加载，无需点击加载按钮。若正文不足一屏且还有可见历史，继续补齐相邻对话。发起者为外部参与者时同样适用

### S-15154c2264c4762d.c425a390f7b01057 交错请求和未完成的工作

**群聊按可见对话加载历史** · 主规格

- **WHEN** 后发的提问先收到答复，另有仍在执行的工作，或一条答复本身超过一屏
- **THEN** 各条发言按真实顺序和发送关联展示，不能凭相邻位置配对。工作中的发起消息不等待答复才出现，长答复对应的可见提问可直接上滚找到

### S-aac398a031f60dbe.504757847890ff76 浏览旧消息时自动衔接

**群聊按可见对话加载历史** · 主规格

- **WHEN** 用户向上靠近当前边界，同时出现新消息、展开过程或切换阅读模式
- **THEN** 自动加载更早内容并保持原来阅读的位置，不重复、不倒退、不强制跳到最新消息。私有记录仍只按原权限读取

### S-e2ca57b06c392e37.b7434bda23c56a1c 拉取失败或没有更多内容

**群聊按可见对话加载历史** · 主规格

- **WHEN** 加载失败、游标无法推进或历史已到开头
- **THEN** 停止自动请求并保留已加载内容。可恢复的错误在原处提供重试，正常到顶时无需额外操作

### S-bb0f0e9e8c2ba18d.9481bd1bff038cbf 打开有多条历史视频的群

**群聊视频生成状态随原请求展示** · 主规格

- **WHEN** 打开群、切换群或重新连接，不论有无视频作业
- **THEN** 输入区不显示「生成的视频」栏或历史提示词，聊天空间不会被作业列表占用，已有草稿和阅读位置按原规则保留

### S-21792b9c2feceb03.4fc0b7a772eb3264 过程折叠时查看进度或处理异常

**群聊视频生成状态随原请求展示** · 主规格

- **WHEN** 当前可见问题关联的作业正在生成、等待停止或有失败需要处理
- **THEN** 无需展开过程即可在原问题旁看到真实阶段或原因和有权执行的下一步。切换阅读模式或展开过程不产生第二套同作业操作，窄屏不遮挡回复和输入框

### S-620accf573a2f3ed.3de13ed0248c3bf8 成品已公开

**群聊视频生成状态随原请求展示** · 主规格

- **WHEN** 获准成员已在原群公开分享该作业的成品
- **THEN** 默认在原公开消息直接播放，不额外展示同一成品的播放器或常驻成功提示。明确再发的消息和历史原件保留

### S-2f46cd19582b953a.70b757735cf059be 按需查找生成记录

**群聊视频生成状态随原请求展示** · 主规格

- **WHEN** 有权用户展开「查看过程」或从群设置打开视频生成记录
- **THEN** 前者能找到本次作业，后者可查找旧作业，包括原消息尚未加载或缺少可靠关联的记录。详情可按权限查看完整提示、事件、错误及附件，关闭后不占用输入区

### S-8b5047d34786febc.2b8e2961d5c5361f 指定群和作业

**视频生成定位与可见详情一致** · 主规格

- **WHEN** CLI 请求定位有权查看的原作业
- **THEN** 显示原问题对应的作业详情，原消息当前不可定位时打开本群对应历史详情。只读检查返回实际可见的群、作业、状态与已有附件标识。目标不在当前界面时返回未匹配，不自动加载或误用相邻作业

### S-0d807533e523d918.5b6cf093b29a0362 未指定作业或群

**视频生成定位与可见详情一致** · 主规格

- **WHEN** 使用现有定位参数，仅给群标识或省略群与作业标识
- **THEN** 仅给群标识时可打开该群按需历史，省略群与作业标识时保持全局生成设置入口和设置读回语义

### S-425e9799bfacfa0f.ca5d0ca762ff3fbd Typing in group composer does not re-render rendered message timeline

**Keystroke-isolated memoized timeline rendering, virtualization, and bounded client state** · 主规格

- **WHEN** a user types characters into the `GroupView` composer draft input
- **THEN** the composer updates immediately while memoized timeline rows and `ChatMarkdown` instances do not re-render on each keystroke.

### S-5b457030cf49200f.3f5a5fe24be8b4df Unrelated group revision does not abort in-flight private history pagination

**Keystroke-isolated memoized timeline rendering, virtualization, and bounded client state** · 主规格

- **WHEN** a user triggers `more()` to load older private history pages and an unrelated new group message updates `revision` before the page response returns
- **THEN** the in-flight older-page request completes and appends its older rows, and the tail refresh runs afterward instead of cancelling pagination.

### S-d77903801720aaa5.1108bb3d432f9ea2 Terminal sends and attachment data URL caches remain bounded

**Keystroke-isolated memoized timeline rendering, virtualization, and bounded client state** · 主规格

- **WHEN** more than the retention cap of terminal sends complete or more than the cache cap of attachment data URLs are loaded
- **THEN** `SendTracker` prunes the oldest terminal records (keeping all in-flight sends intact) and `App.tsx` evicts the oldest `attachmentDataUrls` entries so re-visiting evicted attachments reloads cleanly.

### S-cddd698181428726.f04803227b7ee110 Markdown table with file references and Chinese-punctuation URLs renders cleanly in group chat

**Group chat renders GFM Markdown tables and preserves single line breaks** · 主规格

- **WHEN** a group public message contains a GFM pipe table (`| 文件 | 结论 |` with a header separator row and file paths inside cells), bare URLs followed by Chinese punctuation (`。`, `）`), and multi-line text separated by single newlines
- **THEN** the rendered DOM contains a `<table>` with `<thead>` and `<tbody>` rows, preserves clickable file-reference chips inside table cells, excludes trailing Chinese punctuation from bare URLs, and preserves single line breaks via `<br>` without altering raw stored message text

### S-90f6530def72e26a.8d90fe22f04c3b8f Live phase updates appear before first output and clear even on displayPart chunks

**External runtime turns expose live setup phases before first output** · 主规格

- **WHEN** the web chat view receives `agent.streaming=true`, `external.phase` with label `"正在启动外部执行器…"`, followed by `external.phase` with `"正在建立外部会话…"` and then `assistant.chunk` (with or without `displayPart`)
- **THEN** the streaming indicator displays `"正在启动外部执行器…"` then `"正在建立外部会话…"`, clears the phase once output arrives, and falls back to `"正在生成…"` when no `external.phase` is active

### S-671667883083bd7f.744def390b705af4 Group chat scopes external phase labels per member without cross-talk

**External runtime turns expose live setup phases before first output** · 主规格

- **WHEN** a group session receives `external.phase` for member A while member B is also active or idle, and later receives output or completion for member A
- **THEN** the phase label is associated only with member A and cleared for member A upon output, failure, or stream end without affecting member B

### S-a262908dfeded3bb.81b7559ad47221ba External phase events are never persisted into chat messages

**External runtime turns expose live setup phases before first output** · 主规格

- **WHEN** an external turn emits `external.phase` events and completes or fails
- **THEN** no `external.phase` text is stored in the `messages` table or shown in reloaded conversation history

### S-310b2a2bab9bc441.b7638f638e463a84 内部 RPC 错误码在聊天界面展示为可读中文说明

**聊天与交互界面对用户可见错误剥离内部协议码并保留原始诊断** · 主规格

- **WHEN** 核心返回带 `[-32602]` 前缀或内部错误码（如 `context_source_unavailable`、`owner_required`、`execution_permission_required`）的失败响应，或群聊呈现路由同步提示
- **THEN** 用户默认可见的横幅、进度条、弹窗与协作标题 SHALL 显示清晰中文说明（不含 `[-32602]`、`group_route` 或原始英文内部错误码），而原始错误详情仍可在技术诊断或原件记录中追溯

### S-72ce33ae3f16eb7a.ad6489ce860e9e79 界面无工具调用时亦实时显示纠正/耗时并允许本机单点跳过

**群聊过程行实时展示活跃成员纠正次数与耗时并提供本机跳过出口** · 主规格

- **WHEN** 群成员运行中收到 `group.step.progress`（`correctionsUsed = 2`、耗时 ≥ 10s，尚无工具卡片），本机用户点击「跳过该成员」
- **THEN** 过程行正常挂载并实时展示「自动纠正第 2 次」与已耗时，点击后仅发送一次 `group.step.skip` 且按钮防重入禁用，完成后默认聊天视图与过程行均清晰显示「已由用户跳过」而不展示故障框或模态框；配对移动端不渲染跳过按钮。

### S-ee63203d99a33731.6f314f94828a94f4 桌面端勾选统筹群模式、选定工作区并套用预设建群

**桌面新建群表单支持统筹群快捷模式与预设套用** · 主规格

- **WHEN** 桌面用户在新建群表单勾选「开启统筹群模式」、选择有效工作区目录、为成员选择 `coordinator-owner` 与 `coordinator-planner` 并提交
- **THEN** `group.create` 请求携带 `workspaceIsolationEnabled: true`、`workspace` 及含 `toolsSubset`/`systemPromptAppend`/`writablePaths` 的 `overrides`；未勾选时表单与提交载荷与既有行为完全一致；配对移动端不渲染统筹群建群控件

### S-73e6f0a51840269b.5c3d00238567f423 混编群中某供应商返回 HTTP 402 时桌面、移动端过程行与 CLI 均清晰指出供应商与余额不足原因且移动端零原文泄露

**供应商故障在聊天界面、过程行与诊断出口明确标注受影响供应商、模型与可读中文原因，配对移动端剥离原始诊断** · clarify-provider-errors-and-child-failure-context (ADDED)

- **WHEN** 混编群中成员 A（供应商 P1/模型 M1）与成员 B（供应商 P2/模型 M2）调用网关收到 `HTTP 402` 导致步骤与链失败
- **THEN** 桌面群聊横幅与 `publicOnly` 过程行分别展示各自受影响的供应商/模型名称及「余额或额度不足（HTTP 402）」中文说明；配对移动端经 `group.task.get`/`group.chain`/`send.status`/`turn.failed` 同样展示清晰中文供应商故障说明，但收不到任何原始 `step.error` 或 `<details>` 原始诊断；未知内部错误（如 `group_host_ended`）在共享群聊仍保持通用兜底文案；`dev-group status` 在核心重启后仍可展示该持久化错误与分类码
