# web-management-ui Specification

## Purpose

规定 AliasAgent 的 web 管理界面能力：在无头核心 + web 客户端之上提供会话管理（新建/删除/重命名/切换模板）、图片输入（上传/读取/渲染与可见降级提示）、上下文占用环与真实上下文视图、provider 管理与模型探测、agent 模板编辑（含模板头像上传/预览/清除）与带引用守卫的删除、用户头像入口与 `profile.save`、空配置首启向导，以及配套管理 RPC 面的注册一致性与配置进程内同步。管理屏属用户可见界面，其视觉验收要求亦在本能力内规定。
## Requirements
### Requirement: 会话管理 RPC 与侧栏交互
核心 SHALL 提供 `session.create/delete/rename/switchTemplate`，复用 SessionRepository 与 AgentSessionController（组合根须构造其实例并注入回调）。delete SHALL 复刻 旧界面框架 删除序列（cancel→disposeAndRemove→sessionRepo.delete，含「底层未证明排空不许假装删成功」的失败放弃分支）+ beginDelete/endDelete 守卫；rename/delete SHALL 自查存在性，不存在返回可归因错误（不静默 no-op）。web 侧栏 SHALL 支持新建/删除（确认）/重命名（内联）；侧栏（含页脚）MUST NOT 提供模板选择器或群聊模板说明条——模板切换入口归单成员群输入区（见 `web-chat-screen` 的「单聊输入区模板选择器与切换失败提示」），切换失败 SHALL 在**输入区**显示阶段与候选名。

#### Scenario: 新建会话
- **WHEN** 用户从列表打开建群草稿并确认
- **THEN** 通过 group.create 创建并选中完整群，可立即发消息，兼容调用 session.create 仍可使用

#### Scenario: 删除会话需确认且守卫生效
- **WHEN** 用户点删除并确认
- **THEN** 先弹确认；删除走 beginDelete 守卫（删除进行中拒绝切换、等待在途切换），清理上下文，侧栏移除；底层未证明排空时不假装删成功

#### Scenario: 删除进行中切换被拒
- **WHEN** session.delete 进行中调用 session.switchTemplate
- **THEN** 返回 deleting 阶段可归因拒绝，删除不得先于在途切换返回

#### Scenario: 重命名/删除不存在会话可归因
- **WHEN** 对不存在的 sessionId 调 rename/delete
- **THEN** 返回可归因错误，不静默 no-op

#### Scenario: 切换模板失败可归因
- **WHEN** 用户从单聊输入区切换到预检失败的模板
- **THEN** 输入区显示失败阶段与候选名，旧实例与数据库不变，不静默退回 general

#### Scenario: 侧栏页脚职责分明
- **WHEN** 用户打开任意会话（单聊或群聊）并查看会话侧栏页脚
- **THEN** 页脚保留设置与用户头像，连接入口独立于设置菜单，按终端显示「连接手机」或「当前电脑」；桌面本机模式额外提供独立的「复制 Agent 提示词」与「反馈问题」轻量入口（远程移动端隐藏）。没有切换模板的常驻控件或群聊模板说明条

### Requirement: 图片输入、上传、读取与渲染
核心 SHALL 提供 `attachment.upload{filename,base64}`（写 attachmentsDir 返回路径，组合根暴露目录注入）与 `attachment.read{path}`（返回 base64，供浏览器取历史图片，因静态服务拒 web 根外文件）。上传大小上限 SHALL 复用既有常量 kMaxImageBytes（32MiB，出处 DeepSeekAPIDoc §6.4.3），类型校验 SHALL 复用 probeImageBytes（文件头魔数，非 MIME）；超限/非图片 SHALL 可归因拒绝。`agent.send` SHALL 接受 attachments。web Composer SHALL 支持粘贴/选择/预览/移除；MessageList SHALL 渲染附件缩略图，并在模型未声明 image 模态时显示「图片未发送」可见提示行、文件丢失时显示「图片已丢失」提示行（复用 image-input 规范），MUST NOT 静默降级。

#### Scenario: 粘贴图片上传并发送（模态含 image）
- **WHEN** 模板 input_modalities 含 image，用户粘贴图片并发送
- **THEN** attachment.upload 落盘返回路径，agent.send 带附件，模型收到图片

#### Scenario: 模型未声明 image 时可见提示
- **WHEN** 模板 input_modalities 不含 image，用户贴图发送
- **THEN** 消息下方显示「图片未发送」可见提示行，不静默丢图

#### Scenario: 超限图片可归因拒绝
- **WHEN** 上传超过 kMaxImageBytes 的图片
- **THEN** 返回可归因错误（指明上限与出处），不静默截断

#### Scenario: 历史图片可读取渲染
- **WHEN** 加载含附件的历史消息
- **THEN** 经 attachment.read 取字节渲染缩略图；文件丢失显示「图片已丢失」提示

### Requirement: 上下文占用环详情与真实上下文视图
web SHALL 渲染占用环（二级摘要/一级摘要/原文三瓣，复用 ringSegments），**整圈钳制**：三段之和超过窗口时超出部分不画、真实 token 数原样保留（MUST NOT 画过整圈自覆盖）。SHALL 提供真实上下文视图（toRawJson 的 system/messages/tools，可滚可复制）。MUST NOT 静默丢 breakdown。

#### Scenario: 占用环三瓣按 token 比例且整圈钳制
- **WHEN** 快照 breakdown 三段之和 ≤ 窗口
- **THEN** 三瓣弧度按 token 占比；当三段之和 > 窗口时累加到整圈为止、超出部分不画、tokens 数字保留原值

#### Scenario: 真实上下文视图
- **WHEN** 用户打开真实上下文视图
- **THEN** 显示 system/messages/tools 原始 JSON，可滚可复制，与 toRawJson 一致

### Requirement: provider 管理与模型探测
核心 SHALL 提供 `config.get`（**脱敏 api_key，MUST NOT 回显明文**）/`config.save`（复用校验器，校验失败可归因拒绝）/`provider.probe`（=discover，provider 页用，要求 provider 已存在、成功写回 catalog+discovered_at）/`provider.probeFetch`（=ModelCatalogProbe.fetch，向导用，接受三要素、**只探测不写盘**）。web provider 页 SHALL 复用 provider-model-discovery 规范四项守卫：删除仅在被模板引用时拒绝并显示引用名单、改名同一保存级联改写引用模板、密钥不明文（留空沿用原密钥）、保存成功后自动探测一次。探测 SHALL 脏模型名可见、错误落盘路径回显。

#### Scenario: 探测模型目录（provider 页）
- **WHEN** 用户对已存在 provider 点探测
- **THEN** provider.probe 返回 catalog+discovered_at 并写回；非标准端点/脏模型名可见、错误落盘路径回显

#### Scenario: 密钥不明文且留空沿用
- **WHEN** 用户编辑 provider 改 base_url 但未重填密钥并保存
- **THEN** 沿用原密钥（不静默换成空串），界面不回显密钥明文

#### Scenario: 删除被引用 provider 拒绝
- **WHEN** 删除被模板引用的 provider
- **THEN** 拒绝并显示引用它的模板名单

#### Scenario: 改名级联
- **WHEN** 改名 provider 并保存
- **THEN** 同一保存级联改写引用该 provider 的模板

### Requirement: agent 模板编辑

核心 SHALL 提供 `template.list/save/delete`。template.save SHALL 走 AgentTemplateController.validate/save（保持配置完整，未开放字段原样保留）；字段含 provider/model/tools/systemPrompt/thinkingEffort（五档）/maxContextTokens/**input_modalities（模态勾选，选目录模型时回填）**/压缩阈值（kDefault*）/**头像（`avatarPath`：上传、预览、清除）**。**生效时机分两类**：thinking_effort 对运行中 Agent 下一消息生效；model/tools/window/systemPrompt 只作用于之后创建或恢复的 Agent。**头像不属于这两类**：它不进模型请求，保存后界面重拉即可让该模板的头像在成员卡片、气泡与模板页上更新，SHALL NOT 要求重建 Agent 实例。web 模板页 SHALL 显式提示这一生效时机（复刻 kAgentTemplateEffectiveNote）。模板名创建后 MUST NOT 可改。

模板页的头像控件 SHALL：显示当前头像（上传图或身份图案）、提供选择图片的入口、提供清除入口。头像预览 SHALL 经 `attachment.read` 换成 data URL 后渲染，MUST NOT 把附件目录的绝对路径直接塞进 `<img src>`。上传 SHALL 复用 `attachment.upload`（同一套大小上限与文件头魔数判定），保存 SHALL 把得到的路径作为 `avatarPath` 交给 `template.save`；清除 SHALL 提交**空串**（`avatarPath: ''`）使配置里不再有该键。用户没有碰过头像时，保存 SHALL **省略** `avatarPath`（= 不改），MUST NOT 因为页面没带上这个字段而清空既有头像。模板页 MUST NOT 另建上传接口、MUST NOT 在浏览器里做第二套图片校验去替代核心的校验；上传或保存失败时 SHALL 显示可归因错误（点名原因），MUST NOT 静默丢弃用户的选择。

#### Scenario: 编辑模板生效时机分两类

- **WHEN** 用户修改模板的 thinkingEffort 与 model 并保存
- **THEN** thinkingEffort 对运行中对话下一消息生效；model 只对之后创建/恢复的会话生效，运行中实例 model 不变；界面显示生效时机提示

#### Scenario: 编辑 input_modalities 解锁图片

- **WHEN** 用户在模板编辑勾选 image 模态并保存
- **THEN** 该模板新会话接受图片输入（acceptsImages 为真）

#### Scenario: 保存保持配置完整

- **WHEN** 保存模板
- **THEN** 未开放编辑的受支持字段（命令超时/不可压缩要求/压缩参数等）原样保留，不静默丢失

#### Scenario: 模板页上传头像

- **WHEN** 用户在模板页为模板「甲」选择一张图片并保存
- **THEN** 先发 `attachment.upload` 拿到路径，再发 `template.save` 且 payload 的 `avatarPath` 是同一个路径；模板页预览更新为该图，重拉 `template.list` 后该模板仍带头像

#### Scenario: 清除模板头像

- **WHEN** 用户点清除某个模板的头像并保存
- **THEN** `template.save` 的 payload 里头像为空串（`avatarPath: ''`，清除语义），写回后该模板的 `avatar_path` 键消失，模板页预览回到身份图案

#### Scenario: 没碰头像的保存不清空既有头像

- **WHEN** 用户只改一个有头像模板的模型并保存，编辑过程中没碰头像控件
- **THEN** `template.save` 的 payload 省略 `avatarPath`，写回后该模板的 `avatar_path` 与原来逐字一致

#### Scenario: 新增模板不继承头像

- **WHEN** 用户在模板页新增一个模板并保存，没选头像
- **THEN** `template.save` 的 payload 省略 `avatarPath`，新模板没有 `avatar_path`，预览是身份图案（MUST NOT 沿用 general 的头像）

#### Scenario: 上传失败可归因且不丢选择

- **WHEN** 用户选择的文件超过单张上限、或文件头魔数不是支持的图片格式
- **THEN** 模板页显示可归因错误（点名上限或格式判定依据），既有头像不变，用户可重新选择

### Requirement: 模板删除（开放，带引用守卫）
核心 SHALL 提供 template.delete（新增 AgentTypeRegistry.remove，additive）。**被会话引用的模板 SHALL 拒删**并显示引用会话名单（防 agent_type 悬空）；**general 模板 MUST NOT 可删**（可归因拒绝）；删除 SHALL 走 config.save + 组合根同步。此能力开放修改 agent-template-management「第一版 SHALL NOT 删除模板」（见该能力 MODIFIED delta）。

#### Scenario: 删除被会话引用模板拒绝
- **WHEN** 删除被既有会话 agent_type 引用的模板
- **THEN** 拒绝并显示引用会话名单，不产生悬空引用

#### Scenario: general 不可删
- **WHEN** 尝试删除 general
- **THEN** 可归因拒绝，general 保留

#### Scenario: 确认删除
- **WHEN** 用户打开模板操作
- **THEN** general 隐藏删除，其他模板须按名称二次确认，取消不写入，提交时重查引用，拒绝时保留编辑内容和引用名单

### Requirement: 首启向导（空配置可启动）
核心 SHALL 允许配置文件不存在时以空配置启动并 serve 向导（修改启动门，见 web-core-shim MODIFIED）。检测到可执行的本地 Codex 时，首启向导和新增模板 SHALL 提供「本地 Codex」。用户选择后可直接建立模板，无需配置网关或指定模型。选择网关时，web 向导 SHALL：填 provider 三要素 → provider.probeFetch（只探测不写盘）→ 选 catalog 首项模型（MUST NOT 硬编码）→ 建 general（按所选目录项回填已知图片能力，未知时才请核对，允许手工纠正）→ Start 时 config.save + 组合根同步 → 随后可正常聊天。补问 SHALL NOT 改写既有模型字段。

#### Scenario: 本地 Codex 首启
- **WHEN** 本机安装了 Codex，配置文件缺失，用户点「使用本地 Codex」
- **THEN** 保存使用 Codex 默认模型的 general 模板，允许继续创建命名模板和会话，配置中无需添加 Provider 条目

#### Scenario: 空配置首启通过网关建 general
- **WHEN** 配置文件不存在时启动核心并打开 web 完成向导
- **THEN** 核心以空配置启动 serve 向导；完成后建 general（默认目录首项，用户另选时以最终选项为准）写回配置并同步运行中核心，随后可正常聊天

#### Scenario: 不硬编码模型
- **WHEN** 假 probeFetch 先后返回首项不同的两份 catalog
- **THEN** 向导选用模型随 catalog 首项变化，不写死任何模型名

#### Scenario: 探测中途失败不留半份配置
- **WHEN** 向导探测失败或用户中途放弃（未点 Start）
- **THEN** 不写盘（probeFetch 只探测），不留半份配置

### Requirement: 管理 RPC 面同步与可归因
新增管理 RPC SHALL 同步进 kCoreRpcMethodNames（_registerMethods 清单一致守卫）与文档 RPC 表。管理 RPC 失败 SHALL 返回可归因 JSON-RPC 错误，MUST NOT 静默失败或崩溃。config.save/provider.probe/template.save 成功后 SHALL 触发组合根配置进程内同步（重建 resolver + 重注册模板），使运行中核心此后创建的实例读新配置。

#### Scenario: 配置同步后新 provider 可解析
- **WHEN** web 新增 provider 并保存后建新会话
- **THEN** 组合根同步后 resolveCandidate 读到新 provider，不抛 MissingAgentProviderException

#### Scenario: 方法清单一致
- **WHEN** 核心启动注册管理 RPC
- **THEN** kCoreRpcMethodNames 与实现一致（漏注册抛 StateError），文档 RPC 表含全部管理方法

### Requirement: 管理屏视觉验收
管理屏及设置菜单的验收 SHALL 通过 AliasAgent CLI 发起已有命令支持的操作，再从连接同一数据根的实际 GUI 读回并保留截图。截图 SHALL 核对预期的控件、内容和界面状态。缺少 CLI 入口或同根界面证据的检查点 SHALL 如实登记覆盖缺口，协议与组件回归单独记录。

#### Scenario: 管理屏真实打开截图核对
- **WHEN** 验收会话侧栏/provider 页/模板页/向导/占用环/全局设置菜单
- **THEN** 已有命令支持的业务操作经 CLI 发起，截图显示同根 GUI 的相应状态。检查仍包括菜单展开方向、预期控件、错误页和空窗；没有对应 CLI 入口的界面动作登记为覆盖缺口。

### Requirement: 用户头像（侧栏入口与 `profile.save`）

web 客户端 SHALL 在**会话侧栏底部**提供用户头像块：直接操作头像可换图，未上传时显示身份图案且隐藏「恢复默认」，仅自定义头像提供恢复。身份种子不作为用户资料展示。用户头像的图片 SHALL 经 `attachment.read` 换成 data URL 后渲染（MUST NOT 把绝对路径塞进 `<img src>`）。换头像 SHALL 复用 `attachment.upload` 上传，再把路径交给核心的 `profile.save`；恢复默认 SHALL 调 `profile.save` 并传**空串**。成功后 SHALL 立即更新界面上的用户头像（用户消息气泡、群聊用户消息），MUST NOT 要求用户刷新整页才生效。

`config.get` SHALL 返回 `profile`（用户头像路径、用户标识与实际生效种子 `identitySeed`），使页面刷新后仍能画出同一个头像；`profile` 缺失时按身份图案渲染。**读取失败**（`config.get` 抛错）时头像块 SHALL 显示可归因的可见提示（含「重试」），MUST NOT 静默把失败当成"没有头像"。

核心 SHALL 提供 `profile.save{avatarPath}`：`avatarPath` SHALL **必填字符串**——`''` 表示清除该键、非空表示设为该路径、省略 / `null` / 其它类型 SHALL 返回 `-32602`（它是一次写操作，不允许"什么都没写"却返回成功）。非空路径必须是注入附件目录内**确实存在的文件**（目录边界与"是文件"的判定复用 `attachment.read` 的同一写法），否则返回可归因的 `-32602` 错误（点名路径与目录）；成功 SHALL 把整份配置写回磁盘（providers / agent_types / search / spill / tool 原样保留）并返回更新后的 `profile`。`profile.save` SHALL 同步进 `kCoreRpcMethodNames` 与用户文档的 RPC 表（沿用「管理 RPC 面同步与可归因」的条款），MUST NOT 只实现不登记。

#### Scenario: 换头像后整页用户头像同步

- **WHEN** 用户从侧栏用户头像块选择一张图片
- **THEN** 客户端发出 `attachment.upload` 与 `profile.save`（payload 带刚拿到的路径），成功后所有用户消息气泡与侧栏头像都换成本地图片，不需要刷新页面

#### Scenario: 恢复默认头像

- **WHEN** 用户点「恢复默认」
- **THEN** `profile.save` 的 payload 头像为空串，写回的配置里不再有 `profile.avatar_path`，界面上用户头像回到身份图案

#### Scenario: 刷新后头像仍在

- **WHEN** 用户设置头像后刷新浏览器
- **THEN** `config.get` 返回同一个 `profile.avatarPath`，侧栏与气泡显示同一张图，不出现「刷新后变回默认图案」

#### Scenario: 头像资料读取失败可见

- **WHEN** 页面打开时 `config.get` 失败
- **THEN** 侧栏用户头像块显示「头像资料读取失败：…」与重试入口，头像按身份图案渲染，聊天屏与群视图照常加载（MUST NOT 因为这次失败挡住消息）

#### Scenario: 头像保存缺字段或类型错被拒

- **WHEN** `profile.save` 的 `avatarPath` 被省略、传 `null`、或传数字
- **THEN** 返回 `-32602` 并点名 `avatarPath`，配置与界面头像都不变（不允许"静默当成功"）

#### Scenario: 头像保存失败可归因

- **WHEN** `profile.save` 收到附件目录之外或已不存在的路径
- **THEN** 返回可归因错误（点名路径与附件目录），配置不变，界面显示该错误而不是静默失败

#### Scenario: 只提交 provider 的保存不抹用户头像

- **WHEN** 用户已有头像，随后在 Provider 页保存一次
- **THEN** 写回后 `profile.avatar_path` 逐字不变，刷新后头像仍是那张图

#### Scenario: 方法清单与文档同步

- **WHEN** 核心启动注册管理方法
- **THEN** `kCoreRpcMethodNames` 含 `profile.save` 且 `_registerMethods` 有实现（漏实现抛错），用户文档的 RPC 表里也有这一行

#### Scenario: 没有 profile 时用身份图案

- **WHEN** 配置文件里没有 `profile` 键
- **THEN** 侧栏用户头像块与用户气泡都显示由常量用户标识生成的身份图案，界面不报错、不显示空图片框

### Requirement: 全局设置菜单（左栏底部唯一管理入口）

web 客户端 SHALL 在**宽屏常驻左栏或窄屏列表的底部**（用户头像块之上、同一 footer 区）提供全局设置按钮（图标 + 「设置」文字），单聊、群聊与无选中会话三种状态下 SHALL 都可见且可用；管理入口 MUST NOT 依赖主区类型。点击按钮 SHALL 在其**上方**浮出一张圆角菜单（浮层，不挤动会话列表），每项 SHALL 由**图标 + 文字**组成。

菜单 SHALL **恰好两项**：「Provider 配置」打开既有 `ProvidersPage` 覆盖层；「模板配置」打开既有 `TemplatesPage` 覆盖层。MUST NOT 出现第三项，MUST NOT 加入用户资料 / 关于 / 反馈 / 登录等任何其它入口（用户 2026-11-25 明令「我说了要哪些就是哪些」）。两项 SHALL 复用现有管理页与 `App` 的 `panel` 状态（`setPanel('providers' | 'templates')`），MUST NOT 新写管理屏或第二条管理路由；窄屏逐层返回列表，宽屏管理页 SHALL 只覆盖主区，左栏保持可见可点（沿用「会话列表常驻左侧与主区切换」）。点菜单项后菜单 SHALL 关闭并打开对应管理页；菜单打开时点菜单外或按 `Escape` SHALL 关闭菜单并把焦点还给按钮；菜单已打开时再次点按钮 SHALL 关闭菜单。

按钮 SHALL 是真实 `button`，带 `aria-haspopup="menu"` 与反映开合态的 `aria-expanded`；菜单 SHALL 带 `role="menu"`，两项 SHALL 是 `role="menuitem"` 的可聚焦控件。全局管理入口 SHALL 唯一。群草稿内的新增模板只打开同一个编辑器并返回原位置，不另开管理列表。

#### Scenario: 群聊下打开模板配置

- **WHEN** 当前会话是群聊，用户点左栏底部的「设置」再点「模板配置」
- **THEN** 宽屏 `TemplatesPage` 覆盖层打开且只盖住主区，左栏仍可见、仍可点；菜单已关闭；群视图不因打开管理页而卸载或重置

#### Scenario: 单聊下打开 Provider 配置

- **WHEN** 当前会话是单聊，用户点左栏底部的「设置」再点「Provider 配置」
- **THEN** `ProvidersPage` 覆盖层打开；关闭后回到打开前的会话，标题与消息不变

#### Scenario: 菜单恰好两项且没有别的入口

- **WHEN** 用户点开全局设置菜单
- **THEN** 菜单项恰好 2 项，文字逐字为「Provider 配置」「模板配置」，每项带图标；菜单里没有用户资料 / 关于 / 反馈 / 登录或任何第三项

#### Scenario: 没有选中会话时入口仍在

- **WHEN** 用户删掉最后一条会话、主区是空聊天屏
- **THEN** 左栏底部「设置」按钮仍可见可用，点开仍是两项；打开 / 关闭管理页不报错

#### Scenario: 菜单开合与键盘

- **WHEN** 菜单打开时按 `Escape`，或点菜单外区域；或用户连续点两次设置按钮
- **THEN** 菜单关闭（`Escape` 后焦点回到设置按钮；第二次点按钮也是关闭），页面不留下不可关闭的浮层

#### Scenario: 单聊与群聊切换入口不消失

- **WHEN** 用户在单聊与群聊之间来回点选
- **THEN** 设置按钮始终在左栏底部（用户头像块上方）、位置与可用性不变，两个菜单项仍都能打开对应管理页

### Requirement: Codex 型 Provider 的管理与探测

web Providers 页 SHALL 支持添加/编辑 **Codex 和 Antigravity 型 provider**：表单提供类型选择（`HTTP` / `Codex` / `Antigravity`）；选任一外部类型时隐藏网关地址与密钥控件（不写 `base_url` / `api_key`），显示可选的 `command`、`startup_timeout_ms`、`shutdown_timeout_ms`（后两者留空 = 用缺省）；保存走既有 `config.save`，payload 带相应的 `kind: "codex"` 或 `kind: "antigravity"`。HTTP provider 的现有表单、字段、探测与保存行为 MUST 逐字不变。本条覆盖既有 Provider 管理页对「每个 Provider 显示网关地址/密钥」的适用范围：两种外部 provider 不显示这两个字段，改显示 `command` / 超时。

#### Scenario: 按提供方探测目录
- **WHEN** 用户发起 Codex 探测或遇到探测错误
- **THEN** Codex provider 的「探测」SHALL 走 `provider-model-discovery` 的 Codex 模型发现（`model/list` RPC，失败回退 `~/.codex/models_cache.json`）：成功时把模型目录写回该 provider 并显示模型条数/档位；失败时行内显示可归因原因（不静默清空旧目录），且不阻塞模板保存/聊天发送。探测器/缓存都失败时，模板编辑器按「模板编辑器的 provider 驱动模型与档位」的降级分支处理。

#### Scenario: 新建 Codex provider

- **WHEN** 用户在 Providers 页新建一个类型为 Codex 的 provider，填名称与可选 command 后保存
- **THEN** 配置的 `providers.<名>` 带 `kind: "codex"`、不含 `api_key`/`base_url`；重开编辑页仍显示 Codex 类型与 command

#### Scenario: Codex provider 探测成功

- **WHEN** 用户对一个可用的 Codex provider 点「探测」，`model/list` 返回模型
- **THEN** 该 provider 的 `models` / `discovered_at` 写回，行内显示模型条数与档位；HTTP provider 的探测路径不变

#### Scenario: Codex provider 探测失败

- **WHEN** `model/list` 失败且 `~/.codex/models_cache.json` 也不可用
- **THEN** 行内显示可归因失败原因，旧目录原样保留；MUST NOT 静默清空目录、MUST NOT 让 Providers 页崩溃

#### Scenario: HTTP provider 表单不变

- **WHEN** 用户编辑一个没有 `kind` 的既有 provider
- **THEN** 表单仍显示网关地址/密钥，探测仍走既有 `GET /v1/models`，行为与本能力引入前一致

#### Scenario: 编辑 Antigravity 条目
- **WHEN** 用户在桌面登记 Antigravity 并探测，随后在配对 Android 上重开
- **THEN** 显示同一主机的执行类型、命令、超时与模型探测结果，远端沿用本机命令来源限制，不能指定任意可执行文件。保存其他条目不丢失 Antigravity 字段

### Requirement: 模板编辑器的 provider 驱动模型与档位

web 模板页 SHALL 保留既有 provider 下拉（列出全部 provider，含 Codex 型）；选中 Codex provider 时：模型使用单个可搜索选择器，数据来自该 provider 的 `models`（为空时先触发一次 `provider.probe`，显示 loading/失败态）；思考强度改为下拉，选项来自所选模型的 `supportedReasoningEfforts`，缺省预选 `defaultReasoningEffort`；**工具子集勾选保留**（与内置同语义，决定 MCP 桥上暴露哪些应用工具——2026-12-05 用户裁定）；隐藏 `input_modalities`、上下文窗口、压缩阈值与等待阈值控件（这些对 Codex provider 不适用）；保留系统提示词（人格）与头像控件。选中 HTTP provider 时，SHALL 合并搜索和目录选择，支持确认手填 ID，保留原有字段、校验与保存协议。

`template.save` MUST NOT 再带模板级 `kind` 字段；模板的 `provider` 仍必填（Codex provider 也必须由模板显式引用）。探测与缓存都失败时，编辑器 SHALL 退回模型**自由文本**并显示可见提示（MUST NOT 静默给空下拉或偷偷写一个模型）；保存成功后重开编辑器仍能显示所选 provider/模型/档位。MUST NOT 再存在「种类」下拉。

#### Scenario: 选中 Codex provider 显示模型/档位下拉

- **WHEN** 用户在模板编辑器选中一个已有 `models` 的 Codex provider
- **THEN** 模型下拉列出该 provider 的模型；选中一个模型后 effort 下拉列出其档位并预选 `defaultReasoningEffort`；工具子集勾选照常显示，模态/窗口/压缩控件隐藏

#### Scenario: 目录为空时先探测

- **WHEN** 用户选中一个 `models` 为空的 Codex provider
- **THEN** 编辑器先触发一次 `provider.probe`（有 loading 态）；成功则填充模型下拉，失败则模型自由文本 + 可见提示

#### Scenario: 探测与缓存都失败的自由文本降级

- **WHEN** Codex provider 的模型发现两路都失败，且没有旧目录
- **THEN** 模型输入变成自由文本并显示「无法获取 Codex 模型目录」的可读提示；保存仍可用（当用户填了模型），MUST NOT 静默保存一个空模型

#### Scenario: 模板保存不带 kind

- **WHEN** 用户保存任意模板
- **THEN** `template.save` 的 payload 不含模板级 `kind`；仍带 `provider`；Codex provider 下不因缺 `api_key`/`base_url` 被拒

#### Scenario: HTTP 模型只确认一次

- **WHEN** 用户在模板编辑器选中一个 HTTP provider
- **THEN** 搜索期间不改当前模型。确认目录项或精确命中同一 ID 后上下文窗口与图片能力的回填一致，遇手工覆盖冲突提示复核，不显示第二个目录选择框

#### Scenario: 探测晚于切换
- **WHEN** 切换服务或新一轮探测完成后旧请求返回
- **THEN** 忽略旧结果，保留当前模型、手工值和错误状态。目录缺失时提供适用的手填与重试路径

### Requirement: Antigravity 双端首启、模板和运行反馈
桌面和配对 Android SHALL 使用同一主机的执行目标。首启和新增模板在主机发现本地 Antigravity 时提供独立入口。模型、思考强度、指令、头像和工具均按目标呈现，外部目标隐藏内置窗口及压缩设置。群成员、工具活动、停止、错误和原生上下文说明显示实际目标。

#### Scenario: 两个本地选项与一个网关并存
- **WHEN** 从空配置使用本地 Antigravity 创建默认模板，再添加已登记目标和网关并来回切换
- **THEN** 本地选项不要求网关或模型，已登记目标可从账号目录选择或手填，编辑与重开保持原值。未使用的目标不触发登录，Codex 默认选择和网关字段不被覆盖

#### Scenario: 跨端核对同一执行
- **WHEN** 用户在手机和桌面查看同一单聊、混合群及成员历史
- **THEN** 两端均能区分真实提供方、显示同一轮工具结果与最终状态，支持停止和继续。外部成员无伪造占用环，公开视图无私有参数，失败后不残留生成中状态

### Requirement: 按屏宽创建与操作会话

宽窄屏列表 SHALL 只提供一个「＋」建群入口，打开选人草稿。首屏展示唯一群主、可选同伴、模型与权限摘要，普通创建不要求录入文本。必须在提交前可见公告和目录的共享范围、命令与写入权限。只有用户展开特别要求才显示公告、各成员私有说明、提示追加、场景和工具子集。提交前按接收者隔离预览。

#### Scenario: 用现有模板开聊
- **WHEN** 打开草稿
- **THEN** 优先选本环境上次成功使用的有效群主模板，其次 general，再次首个可用模板。无可用项则提供新增入口，选择过期要提示改选。取消不建群

#### Scenario: 添加和调整同伴
- **WHEN** 用户选人、换群主或明确重复添加同一模板
- **THEN** 同一实例只占一个位置，不自动加入原群主，按最小可用序号避开在册与草稿重名。可以单独改名，保留各自说明。确认展示人数或唯一回复者

#### Scenario: 操作父子群
- **WHEN** 用户在虚拟列表展开、进入或管理一个群
- **THEN** 保留树层级和定高滚动，省略每行重复的群标。展开箭头、打开群和更多操作独立，触屏直接可达，鼠标悬停或键盘聚焦可操作。菜单绑定群 ID，回收行时关闭，删除前显示真实目标和影响

### Requirement: 从创建草稿新增模板并返回

客户端 SHALL 从设置列表进入独立的新建、编辑或派生表单，建群和邀请中可按槽位复用新增表单，保留父草稿。离开或替换脏表单前必须允许继续编辑或明确放弃。

#### Scenario: 新建后返回
- **WHEN** 保存成功或取消子编辑器
- **THEN** 成功仅刷新目录并选中新模板，取消恢复原选择，两者均恢复焦点及其他字段。不兼容的组合需就地修正，刷新失败只重读。取消建群不删除已保存模板

#### Scenario: 编辑未保存
- **WHEN** 修改模板后切换、返回或请求派生
- **THEN** 继续编辑保留所有修改，明确放弃后才离开，派生不修改来源

### Requirement: 模板分组编辑和手机保存

编辑器 SHALL 优先展示名称、执行目标与模型、角色职责、适用的记忆风格和权限摘要。头像、场景、应用工具、生图覆盖及运行参数按需编辑。保留既有生效时机、头像省略语义和未编辑配置。不可用、冲突或缺失的必填项必须展开定位。

#### Scenario: 权限与模型参数可核对
- **WHEN** 打开、修改或保存模板
- **THEN** 可见实际命令和文件权限，必带工具只读，失效工具可修正，显式空集不还原默认。模型未提供必需的窗口时才要求补填。按执行目标区分自动、可选档位和运行时默认，不支持关闭时隐藏该选项

#### Scenario: 调整记忆风格
- **WHEN** 选择风格、只调整当前模板或编辑共享预设
- **THEN** 局部调整复制到当前草稿，共享修改前列出影响对象并确认，跨服务提示始终可见。保留预设增删、引用守卫及不适用目标的原有边界

#### Scenario: 小屏保存
- **WHEN** 软键盘可见或校验失败
- **THEN** 保存和取消位于键盘与安全区上方，最后一项可滚入视区，错误字段获得焦点，草稿不丢失

### Requirement: 服务配置与角色卡按需录入

管理页 SHALL 优先复用已发现的配置和选项目录。路径和超时按需修改，密钥按需更换，保留手工修复路径和原有权限。

#### Scenario: 管理服务
- **WHEN** 新增或查看服务
- **THEN** 按服务类型要求必要的地址或凭证，本地服务优先自动发现。点行编辑，探测和删除收进菜单，失败行可直接重试并定位缺项。原密钥不回显，未修改不清空

#### Scenario: 创建角色卡
- **WHEN** 用户录入名称和正文
- **THEN** 可采纳或改写首句摘要，标签和能力按目录选择，保留可手填的自定义标签，失效引用明确提示，重新打开不丢已有高级字段

### Requirement: 通用设置面承载全局命令 grace

系统 SHALL 提供一个**独立通用设置面**承载全局命令 grace 旋钮（`command.grace_ms`，用户可编辑、带缺省与范围提示）。该面 SHALL NOT 是「全局设置菜单（左栏底部唯一管理入口）」那条要求的两项菜单——**那条「恰好两项」用户明令保持不变**，grace 旋钮 MUST NOT 作为第三项塞进该菜单。通用设置面 SHALL 复用现有管理页/`App.panel` 机制，MUST NOT 新写第二条管理路由。桌面模板管理页提供独立全局设置区，另 SHALL 支持 config.json 编辑全局 grace 并在用户文档写明。

#### Scenario: grace 旋钮不在两项菜单里
- **WHEN** 用户打开左栏底部「设置」菜单
- **THEN** 菜单仍恰好两项（Provider 配置 / 模板配置），grace 旋钮 SHALL NOT 出现在该菜单

#### Scenario: 通用设置面可改 grace
- **WHEN** 用户在通用设置面修改全局 grace 并保存
- **THEN** `command.grace_ms` SHALL 更新，后续 `run_command` SHALL 用新 grace（无需重启）

#### Scenario: config 编辑兜底
- **WHEN** v1 尚无 UI 旋钮，用户直接编辑 config.json 的 `command.grace_ms`
- **THEN** 核心 SHALL 读入新值生效，用户文档 SHALL 写明该键与缺省/范围

### Requirement: 账号和设备管理防误操作

模板编辑 SHALL 提供账号状态和管理入口。退出、设备撤销与已有账号重新授权操作 SHALL 离开普通编辑流程，仅在管理位置由用户有意发起。涉及失去访问权限的操作先明确确认目标和后果。

#### Scenario: 查看或取消

- **WHEN** 进入模板、查看状态、打开退出或撤销确认后返回、取消或目标改变
- **THEN** 不触发登录、授权、退出或撤销，保留账号、配对与编辑草稿

#### Scenario: 明确提交

- **WHEN** 用户在管理页明确确认仍匹配的目标
- **THEN** 同一意图最多发送一次，错误不冒充成功，结果不明确时先查状态

### Requirement: 子群默认值和群设置面向实际行为

系统 SHALL 根据创建者、在册成员和草稿避免默认重名，以普通语言说明主动答复、同时处理、轮数和工具权限的实际影响。

#### Scenario: 创建者与模板同名

- **WHEN** 创建者和首位成员的默认名称相同，或者用户随后切换创建者或模板
- **THEN** 自动名采用最小可用编号，手填名不覆盖。手填冲突就地提供可用名字，保留服务端并发校验和来源边界

#### Scenario: 修改群设置

- **WHEN** 用户调整成员工具或群回复方式
- **THEN** 明确变更范围与权限上限，空集与继承可区分，命令和写入权限可核对。保存不扩大权限，不改变原有调度语义

### Requirement: 目录选中、记忆和服务配置直接可理解

界面 SHALL 把明确的目录选择作为应用该项的意图。优先说明配置效果与影响，保留高级设置和可验证的手动修复路径。

#### Scenario: 候选项和模型切换

- **WHEN** 用户点击或用键盘选择现有目录项，或者只输入搜索词
- **THEN** 明确选择后直接应用并按现有校验允许保存，普通搜索不改配置，未知手填 ID 仍需确认。首启和模板复用已知能力，手工覆盖冲突时才复核，过期目录返回不改新选择

#### Scenario: 整理记忆与浏览服务

- **WHEN** 用户选记忆风格或浏览服务列表
- **THEN** 默认说明整理者、接收方、资料范围、生效时机和服务实际状态，跨服务风险保存前可见。版本、层级、原始提示、命令和超时收进详情。未探测不显示可用

### Requirement: Complete group RPC method registry and optional bounded RPC request timeout
`web/src/protocol.ts::GROUP_RPC_METHODS` SHALL stay synchronized with all `group.*` RPC methods registered by the core, and `RpcClient.request` SHALL support an optional `timeoutMs` parameter that rejects timed-out pending calls and cleans up timers on settlement or socket close without imposing arbitrary timeouts on unbounded streaming or upload calls.

#### Scenario: GROUP_RPC_METHODS includes all core group RPC endpoints and RpcClient honors optional timeoutMs
- **WHEN** callers inspect `GROUP_RPC_METHODS` or invoke `RpcClient.request(method, params, { timeoutMs: 50 })` against an unresponsive socket
- **THEN** all core `group.*` methods are present in `GROUP_RPC_METHODS` and the timed-out request rejects cleanly after `timeoutMs` while removing its pending entry.

### Requirement: Retired one-time legacy maintenance entry removed from sidebar
After the one-time pre-upgrade legacy dev-chat cleanup is retired, the Web sidebar SHALL NOT render the retired `LegacyReview` ("查看升级前的会话范围") entry, and the core RPC surface SHALL NOT expose `context.legacy.preview` or `context.legacy.review` maintenance methods while preserving all normal lossless conversation history views.

#### Scenario: Dev sidebar omits retired legacy review entry while preserving lossless history
- **WHEN** the desktop dev build renders the main sidebar after Stage E retirement
- **THEN** no `LegacyReview` button is shown in the sidebar footer, while member lossless history views remain fully accessible.

### Requirement: Template editor guides users to Providers when runtime providers are absent
The templates management view SHALL display a concise inline hint directing users to Provider settings when loading has succeeded without error (`list.current`) and no providers are configured (`providers.length === 0`), and SHALL NOT flash that hint while loading or after a load error. The template editor form SHALL display a concise inline hint inside the execution target grid cell when no external runtime provider (`codex` or `antigravity`, including locally detected runtimes) is present in the available providers list, hiding that hint once any configured or locally detected external runtime provider is available.

#### Scenario: No providers configured shows inline guidance only after clean load
- **WHEN** the templates management view finishes loading cleanly with an empty providers list
- **THEN** the add-template button remains disabled and a concise inline hint directs the user to configure a provider in Provider settings; the hint is not shown while loading or when loading fails

#### Scenario: Template editor without external providers shows concise external runtime guidance
- **WHEN** the user opens the template editor and only gateway providers are available (neither configured nor locally detected Codex or Antigravity)
- **THEN** a concise inline hint inside the execution target grid cell directs the user to Provider settings for external runtimes, and the hint is hidden when a configured or locally detected Codex or Antigravity provider is present

### Requirement: 群成员添加完成后同步最新名单再关闭弹窗

在 Web 管理界面通过「添加成员」弹窗向群聊添加成员时，前端 SHALL 等待成员列表刷新完成（`await onReload()`）后再关闭弹窗，并在弹窗打开期间当用户尚未手动修改名称时随最新 `existingNames` 自动刷新默认建议名，避免连续添加同模板成员因陈旧名单触发重名冲突。

#### Scenario: 连续两次添加同模板成员不因陈旧名单撞名

- **WHEN** 用户在同一群内通过「添加成员」弹窗保存第 1 名成员后立即再次打开弹窗准备添加第 2 名同模板成员
- **THEN** 第 1 次保存 SHALL 在最新成员列表同步后再关窗，第 2 次打开弹窗的默认建议名 SHALL 自动避开第 1 名成员名称且可直接保存成功

### Requirement: 左侧会话与群聊列表展示实时工作态、未读与需关注标识

左侧会话侧栏（`SessionList`）SHALL 在保持既有虚拟滚动行高（桌面 36px / 触控 48px）与设计令牌规范的前提下，按优先级展示每个会话与群的实时状态标识（`working` > `attention` > `unread` > `idle`）：

1. **工作中状态（`working`）**：当会话/群有 Agent 正在执行（`busy=true` 或 `runningCount>0`）时，行内 SHALL 显示**清晰可辨的旋转指示器 + 紧凑可见文字胶囊**（如「运行中」，`runningCount > 1` 时显示「N 运行中」），不得仅以不起眼的 `8×8px` 呼吸点表示；在 `@media (prefers-reduced-motion: reduce)` 下暂停旋转动画但保留可见胶囊；悬停提示仍可见完整当前运行状态，无需点进群即可一眼确认后台进展。
2. **需关注状态（`attention`）与重亮语义**：当群出现失败或待处理异常（`needsAttention=true`）且其 `attentionKey` 未被用户查看确认时，以醒目告警态标识区别于普通未读；用户打开该群查看后记住已确认的 `attentionKey`（跨重拉保持消退），后续若发生新的失败产生新 `attentionKey`（即使未产出新公开消息）SHALL 立即重新点亮。
3. **未读新消息提示（`unread`）与升级基线保护**：按数据根作用域持久化各会话已读公开序号水位与已确认关注键；首次升级初始化基线时 SHALL 将当前既有历史会话的 `latestPublicSeq` 与历史 `attentionKey` 默认基线化（防止历史群集体出现假未读或旧失败刷屏），此后新建的会话/群或已有会话在未选中/窗口不可见期间产出新公开消息（`latestPublicSeq > readSeq`）时显示未读标识并提亮标题，用户切入该会话且页面可见后自动消退。
4. **折叠子群状态上卷聚合**：当父群折叠隐藏了子群时，父群行 SHALL 按 `working > attention > unread > idle` 合并展示隐藏子群的最高优先级状态，防止子群进展被折叠掩盖。
5. **非选中群零重拉实时更新**：前端收到非当前选中会话的 `session.activity` 时 SHALL 直接更新侧栏状态表，MUST NOT 触发该非选中群的完整消息重拉。

#### Scenario: 后台群开始工作、产出新回复并被用户查看的全链路状态变化

- **WHEN** 用户停留在 A 群，B 群开始执行回复并随后完成产出新的公开消息，用户最后点击切换到 B 群
- **THEN** B 群在左侧列表先实时显示 `working` 态的旋转指示器与可见文字胶囊（不撑高 36px 行高），完成后切换为 `unread` 标识与提亮标题（期间不触发 B 群整群消息重拉）；用户点进 B 群后 `unread` 立即消退

#### Scenario: 首次升级不刷屏历史假未读且新失败与折叠子群均正确呈现

- **WHEN** 已有多个历史群（含历史失败群）首次加载侧栏，随后某群发生一次未产生新公开消息的新失败，且另一折叠父群下的子群进入 `working`
- **THEN** 既有历史群初次加载全部处于 `idle`（无假未读或旧失败刷屏）；新失败群凭新 `attentionKey` 立即显示 `attention`；折叠状态的父群行立即聚合显示子群的 `working` 旋转指示器与可见胶囊

### Requirement: 左侧会话列表提供按需展开的已归档群回看与恢复入口

`SessionList` SHALL 在保持主列表默认仅展示未归档活跃会话、严守 36px 行高与间距设计 token、且不改动底部两项「设置」菜单的前提下，仅当核心返回 `archivedCount > 0` 时在虚拟滚动容器（`scrollRef`）外部下方展示紧凑的「已归档（N）」折叠区：

1. **零空闲噪声**：当 `archivedCount == 0`（或缺失）时，主侧栏不渲染任何归档占位或按钮。
2. **按需回看、自动展开与无损只读**：用户展开「已归档（N）」时加载已归档群列表；无论通过点击还是 `workspace.show { target: "group", id }` 选中某已归档群，`App` SHALL 从含归档查询加载该群（不误报不可见，重连刷新不误切走）且 `SessionList` 自动展开底部「已归档（N）」区并高亮该项；主区只读展示完整无损历史，群视图顶部显示归档提示横幅（注明归档来源与历史完整保留）与「恢复到列表」按钮，同时禁用归档态下的消息发送及成员/设置/工作区写操作。
3. **外部创建者归属可见**：由应用外调用者创建的群在群视图 SHALL 清晰标注「由 `<调用者名>`（应用外）创建」，且归档或恢复操作后均同步刷新列表状态。

#### Scenario: 无归档群时侧栏不变；有归档群时可展开或经 `workspace.show` 打开回看并一键恢复
- **WHEN** `archivedCount` 为 `0` 时渲染 `SessionList`，随后某外部调用者软归档其自建群使 `archivedCount` 变为 `1`，调用 `workspace.show { target: "group", id }` 选中该已归档群并随后点击「恢复到列表」
- **THEN** `archivedCount == 0` 时侧栏不显示「已归档」区块；归档后底部出现「已归档（1）」，通过 `workspace.show` 选中后自动展开「已归档（1）」区并呈现完整历史、归档横幅及禁用的发送入口；点击「恢复到列表」调用 `group.restore` 后该群回到主列表且可正常继续对话

#### Scenario: 外部调用者自建群展示创建者归属且设置菜单保持两项
- **WHEN** 用户打开由外部调用者创建的群并检查全局设置菜单
- **THEN** 群视图可见「由 `<调用者名>`（应用外）创建」标识，且左栏底部「设置」菜单仍严格保持「Provider 配置」「模板配置」两项

### Requirement: 提示词素材库卡片化展示与气泡框式片段组装界面

Web 管理与群设置界面 SHALL 严守 `web/src/tokens.test.ts`（零裸色、零任意 Tailwind 值、间距仅取标准档位且只读标签胶囊不使用 `<button>` 避免窄屏 44px 按钮挤压）：场景素材库以响应式卡片网格呈现角色卡与提示词片段（区分角色卡与片段徽章、版本号、用途摘要与标签胶囊）；模板、群级共享片段与成员提示词组合区将已选角色卡与各片段渲染为独立圆角气泡框（角色卡强调边框、片段带序号气泡、支持点击展开正文及紧凑调序/移除）；分层预览、已保存快照与成员视图的「已加载规则来源」区按 L0→L4 以气泡框流呈现每一层（自动加载的文件规则使用虚线边框并标出路径与状态，数据库片段使用实线卡片气泡）；建群向导中的群共享片段与「自动加载工作区规则」开关默认置于折叠区保持首屏克制，群设置中的对应写控件在已归档群下保持只读禁用并纳入脏状态追踪。

#### Scenario: 在组合区以气泡框拼装角色卡与片段并按层预览

- **WHEN** 用户在模板或群设置中选用 1 张角色卡与 2 条提示词片段并查看分层预览
- **THEN** 组合区将角色卡与 2 条片段分别渲染为独立气泡框并支持点击展开、上移/下移与移除；预览区与成员规则来源区按 L0→L4 依次渲染虚线文件规则气泡与实线数据库片段气泡，已归档群下群共享片段与工作区规则开关均禁用。

### Requirement: 模板编辑器与成员编辑面支持同伴协作备注与人工确认草稿

Web 模板编辑器（`TemplatesPage`）SHALL 在主表单区域（紧邻系统提示词下方，不隐藏在折叠高级设置内）提供可选的「同伴协作备注（仅同群其他成员可见）」多行输入框（新建与派生模板均默认留空，明确提示本成员自身不可见、仅同群其他成员在多人群中可见），并提供「基于协作记录生成草稿」按钮调用只读 `template.peerNotes.draft`。点击该按钮后，界面 SHALL 将返回的非空草稿填入输入框并标为未保存改动供用户审阅与编辑（若无历史样本则显示核心返回的中性提示），MUST NOT 跳过用户确认自动保存模板。

群成员编辑面板（`web/src/group/GroupView.tsx` 已有成员设置区，以及 `web/src/group/GroupEditors.tsx` 添加成员弹窗可选覆盖）SHALL 提供可选的「群内同伴协作备注覆盖」输入项（对应 `overrides.peerNotes`，留空表示沿用模板设置，填写则在当前群内覆盖）。

#### Scenario: 在模板编辑器主表单点击生成草稿并人工审定保存

- **WHEN** 用户在模板编辑器打开已有协作历史的模板并点击主表单区的「基于协作记录生成草稿」
- **THEN** 界面调用 `template.peerNotes.draft`，将返回的草稿填入同伴协作备注输入框并标为未保存改动（不自动触发 `template.save`）；用户修改后点击保存才将最终内容写回模板

#### Scenario: 新建与派生模板同伴备注默认为空且可清空已有备注

- **WHEN** 用户打开新建模板表单、从含 `peer_notes` 的已有模板点击「派生」、或清空已有模板的同伴协作备注并保存
- **THEN** 新建表单与派生表单的同伴协作备注输入框均默认为空；清空已有模板并保存时向 `template.save` 发送空串以移除配置中的 `peer_notes`

### Requirement: 桌面端提供一键复制外部 Agent 提示词与统一反馈面板
桌面 Web 界面 SHALL 在左侧栏页脚（仅本机桌面端，远程移动端隐藏，且不改变 `GlobalSettingsMenu` 既有的「Provider 配置 / 模板配置」两项菜单）提供 **「复制 Agent 提示词」** 与 **「反馈问题」** 两个清晰入口：
- 点击「复制 Agent 提示词」SHALL 通过 `external.guide` 获取当前环境的最新提示词并写入系统剪贴板，展示明确复制成功或失败提示；
- 点击「反馈问题」SHALL 打开轻量 `FeedbackPanel` 覆盖层，支持选择分类、填写标题与描述、开关并预览脱敏环境诊断正文、按需配置或清除本机 GitHub Fine-grained PAT（仅展示已配置/未配置状态，绝不回显明文），并根据是否已配置 Token 提供直接提交 GitHub Issue（成功后展示可点击 Issue 链接）或打开预填 GitHub Issue 网页表单 / 复制 Markdown 的操作。

#### Scenario: 一键复制外部 Agent 使用提示词
- **WHEN** 用户在桌面端侧栏页脚点击「复制 Agent 提示词」
- **THEN** 前端请求 `external.guide`，将返回的最新提示词写入剪贴板并在按钮上显示短暂「已复制」反馈；不打开额外弹窗，不中断当前聊天会话

#### Scenario: 通过反馈面板提交 GitHub Issue 或降级为网页预填
- **WHEN** 用户打开「反馈问题」面板填写标题和描述并勾选「附带脱敏环境信息」
- **THEN** 预览区可见完整脱敏 Markdown（仅含版本/系统/环境元数据，不含聊天正文与 Token）；已配置 Token 时点击提交调用 `feedback.submit` 并展示返回的 GitHub Issue 编号与链接；未配置 Token 时可直接点击打开预填好的 GitHub Issue 网页链接或复制 Markdown

#### Scenario: 远程移动端与全局设置菜单边界保持不变
- **WHEN** 页面处于 `remoteMobile` 模式或打开「设置」菜单
- **THEN** 远程移动端不显示本机「复制 Agent 提示词」与「反馈问题」入口；桌面端 `GlobalSettingsMenu` 仍保持恰好两项（「Provider 配置」「模板配置」）

### Requirement: 桌面端「反馈问题」面板提供免 PAT 的 GitHub 一键连接入口

桌面本机「反馈问题」面板（`FeedbackPanel`）SHALL 在保留原有手动 Fine-grained PAT 兜底入口（默认折叠）的同时，提供「连接 GitHub」免 PAT 授权交互：
1. 已连接时展示连接状态、来源标签（`浏览器授权` / `本机 gh` / `手动 PAT`）与「断开连接」按钮；
2. 未连接时：① 当 `feedback.token.status` 返回 `ghCliAvailable: true` 时展示「一键复用本机 gh 登录」按钮；② 提供「浏览器短码授权」按钮，发起 `feedback.github.device.start` 后展示可一键复制的 `userCode`、`verificationUri` 链接、实时轮询状态与「取消」按钮，在授权完成后自动切换为已连接态并停止轮询，面板关闭时自动取消未完成流程；
3. 远程移动端（`remote`）继续不展示该面板与任何凭据入口。

#### Scenario: 桌面端在反馈面板通过短码授权或复用本机 `gh` 连接 GitHub 并断开

- **WHEN** 用户在桌面端打开「反馈问题」面板，分别执行「一键复用本机 gh 登录」、「浏览器短码授权（展示短码 → 轮询完成 / 点击取消）」与「断开连接」
- **THEN** 界面清晰展示当前授权状态、短码复制与外链入口，授权完成后自动刷新为已连接态并可直接提交 Issue，关闭面板时清理在途轮询，全程不显示任何令牌明文。

