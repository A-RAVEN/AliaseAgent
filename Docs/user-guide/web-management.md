# web 管理屏（会话 / 图片 / 占用环 / Provider / 模板 / 首启向导）

> 对应 change：`web-management-ui`。前置文档：[无头核心与 web 客户端](web-core-shim.md)
> （启动、打开页面、RPC 通道与错误码）。本文介绍桌面和 Web 客户端共用的管理界面。

## 这是什么

web 端不再只能聊天：左侧会话栏能新建 / 改名 / 删除；单成员群可点输入区的成员名切换模板；
输入框能贴图片；
上下文快照有占用环与真实上下文视图。左栏底部的「设置」可打开 Provider、模板等配置页。首次使用且配置文件还不存在时，页面会显示首启向导。

管理与聊天共用同一个核心进程、同一份配置与数据库；核心写盘后**运行中立即生效**（此后
创建或恢复的会话读新配置），不需要重启核心。

## 怎么打开

1. 按 [无头核心与 web 客户端](web-core-shim.md) 启动应用，直接使用桌面窗口或在本机打开对应地址。
2. 顶部连接状态显示「已连接」后：
   - 左侧栏：**会话列表**常驻，下面是会话管理（下表）；
   - 左侧栏底部的「设置」：向上浮出管理菜单，**恰好两项**——「Provider 配置」（Provider
     管理页）与「模板配置」（Agent 模板页）；
   - 底部输入框：发消息 + 贴图片；
   - 消息区下方的上下文一行：占用环 + 「真实上下文」按钮。
3. **管理入口在左栏底部**：菜单在用户头像块上方，单聊、群聊与空选中会话都能打开
   （入口不依赖主区类型）。管理页**只覆盖主区**，左侧会话列表仍可见可点；打开群聊不会让
   列表消失。菜单里只有这两项，没有用户资料 / 关于 / 反馈 / 登录等其它入口。
   **点会话**会关闭管理页并把主区切到该会话（新建会话 / 新建组同样关闭管理页）。
   **删除当前会话会关闭管理页**：从左侧列表删掉当前会话后管理页自动关闭，主区按新会话
   加载或显示空聊天屏；删除**失败不关**（保留管理页并把「删除会话失败」显示出来，
   不掩盖错误）。
4. 如果配置文件还不存在（首启），核心会以空配置启动，页面直接是**首启向导**（见下文）。

## 会话管理（左侧栏）

| 操作 | 怎么用 | 会看到什么 |
|---|---|---|
| 新建 | 点列表的「＋」，选择群主和可选同伴 | 确认后进入新群。需要公告、专属说明或工具限制时展开「本次特别要求」 |
| 重命名 | 行内或触屏更多菜单的「重命名」→ 内联输入框 → Enter 确认 / Esc 取消 | 空标题被忽略（不会把标题改成空串）；会话不存在时顶部红条显示「不存在」；群聊改名会同步群主区标题 |
| 删除 | 行内或触屏更多菜单的「删除」→ 弹出确认浮层 → 再点「删除」 | 先确认再删；**群聊行**确认后走 `group.delete`（停链、销毁成员实例、成员 / 消息 / 摘要级联删除），**单聊行**走 `session.delete`。删除当前会话后主区按**下一条会话的类型**激活；删到最后一条时是**空聊天屏**。删除进行中切换模板会被拒绝并显示阶段（见下） |
| 切换模板 | 单成员群点输入框旁的成员名，多人群在成员设置中切换 | 切换失败保留原配置、草稿及附件。 |
| 换头像 / 恢复默认 | 侧栏最底部的**用户头像块**：点头像选图，设置图片后可点「恢复默认」 | 换头像先上传再保存到用户资料，成功后侧栏与所有用户消息气泡立刻换图（不需要刷新页面）；恢复默认把头像清空、回到身份图案。**头像资料读取失败**（打开页面时 `config.get` 出错）会在这里显示「头像资料读取失败：…」并提供「重试」，聊天屏照常加载，不会把失败当成"没有头像"静默吞掉 |

**工作路径切换不在管理页**：单聊在聊天屏头部**标题旁**点「切换」——弹出**文件夹选择框**
（浏览目录、点选后确认，走 `session.setWorkspace`）；群在群视图**右栏最上方**的「群工作路径」
栏点「切换」——同一个文件夹选择框（走 `group.setWorkspace`，会传播到所有成员）。目录列表由
核心的 `workspace.listDirs` 提供（浏览器拿不到本机绝对路径，所以是应用内的浏览框，不是系统
对话框；可以点选浏览，也可以在框顶的路径地址栏直接输入已知路径，地址栏会跟着当前文件夹走，
输入的路径由核心校验）。框高固定，换文件夹不会跳。
管理页只负责会话行 / Provider / 模板，不提供工作路径入口（详见 [web 核心](web-core-shim.md)
与 [群聊](group-chat.md)）。

## 贴图片给模型看

- **怎么贴**：输入框里 Ctrl+V 粘贴剪贴板图片，或点输入框左侧的「图片」按钮选文件。
  选好的图片显示为缩略图，每张右上角有 × 可以移除。可以文字 + 图片一起发，也可以只发图片。
- 每张图片最大 **33554432 字节（32 MiB）**。超限会上传失败并显示原因。
- **类型判定**：只看**文件头魔数**（PNG / JPEG / GIF / WebP），扩展名与浏览器报的
  MIME 都不作数 —— 和发送期同一套判据。
- **模型没声明看图能力**：模板的 `input_modalities` 里没有 image 时，消息下方会显示
  「图片未发送」提示行（文字照发）。要让它能看图，在模板页勾上 image 模态（下一步的
  模板页）。
- **文件丢了**：历史消息还引用着附件路径、但文件已经不在了时，那条消息下方显示
  「图片已丢失」提示行，不静默空白。
- **为什么不直接给图片 URL**：附件在 `~/.aliasagent/attachments/`，静态服务只服务 web
  构建产物目录，所以浏览器里的图片是经核心的 `attachment.read` 取回的 base64。

## 占用环与真实上下文

- **占用环**：三瓣 = 二级摘要 / 一级摘要 / 原文（顺序固定），每瓣弧度按 token 占窗口
  比例画。**整圈钳制**：三段之和超过窗口时，累加到整圈为止、超出部分不画；三瓣的
  token 数字仍原样显示（数字不是按弧度换算的）。系统提示词 + 工具定义**不在环上**，
  单独一行显示。三段均按成员实际可见内容估算。校准调整、发送前预算、输出预留与网关输入单列，详见[读数说明](context-compaction.md#环怎么看)。
- **真实上下文**：点「真实上下文」展开，显示这一步实际发给模型的原始 JSON
  （system / messages / tools），可滚动、可点「复制」。
- 快照里没有占用拆分数据时，会显式写一行说明而不是画一个空环。

## Provider 管理页（左栏底部「设置」→「Provider 配置」）

- **添加 / 编辑**：点「添加 Provider」或某行的「编辑」。先选**类型**：
  - **HTTP**（缺省）：填名字、网关地址、API Key。网关地址必须是 `http://` 或
    `https://` 开头的绝对地址。
  - **Codex**（外部 harness）：不显示网关地址与密钥；可填**命令**（留空 = 自动发现
    Codex CLI）、**启动超时**与**关闭超时**（毫秒，留空 = 60000 / 5000）。列表行会显示
    「Codex」类型、命令与两个超时。
- **密钥不回显**：列表只显示「已配置（不回显）」，编辑时密钥框是空的；**留空 = 沿用
  原密钥**（改地址不重填密钥不会把密钥弄丢）。密钥明文不会出现在任何接口响应或页面上。
- **改名级联**：编辑时改名字并保存，会**在同一次保存里**改写引用它的模板的 provider
  字段，不会留下悬空引用。
- **删除**：被任何模板引用的 Provider **拒绝删除**，并在该行显示引用它的模板名单。
- **探测**：每行「探测」拉取模型目录并写回（显示新增 / 更新 / 移除 / 丢弃四类计数与
  探测时刻）。**保存成功后会自动探测一次**，不用手动再点。Codex provider 走
  `model/list`（失败回退 `<当前数据根>/codex/models_cache.json`）；探测失败会显示原因，两个来源
  都失败时模板页退回模型自由文本。

## Agent 模板页（左栏底部「设置」→「模板配置」）

- **列表**：每个模板显示头像、provider、模型、推理强度、输入模态；提供「编辑」「删除」。
- **可编辑字段**：provider、模型（可从 provider 目录选，也可手输）、推理强度（执行层
  自动或该模型支持的档位）、系统提示词、工具勾选、上下文窗口覆盖（留空 = 用目录窗口）、
  `input_modalities` 模态勾选（勾 image 才能收图）、压缩阈值与等待阈值（1..100，留空 =
  沿用既有值）、**头像**（见下一条）。**控件由所选 provider 的类型决定，模板本身没有
  类型字段**：选中 Codex provider 时，模型与推理强度改为目录驱动的下拉（目录不可用则
  退回自由文本 + 可见提示），选中的 AliasAgent 工具由 MCP 桥提供给 Codex 进程。
  Codex 的原生能力由其运行时配置决定；输入模态、上下文窗口与压缩阈值由 Codex 自带；
  选中 HTTP provider 时就是上面这些字段。
- **工具库**：按职能展开或收起分组，查看用途与每组已选数。点击组复选框可以补齐或取消整组，也可以逐项调整。按工具名或用途搜索时，组复选框只调整匹配项。先前保存的工具如果当前不可用，页面会显示原名和状态，可主动移除。
- **新模板的建议**：新建且未操作过工具的草稿随执行方式更新建议。本地与已登记的 Codex 使用相同建议，初始略去重叠的常规文件查找、文本读写与命令执行工具，仍可手动勾回。网关使用基础建议，运行时自动装配 `load_skill`。一旦手动选择，切换执行方式或刷新目录会保留勾选。已有模板和独立副本回显已保存的清单，包含空清单。
- **模板头像**：编辑器里有头像预览、「选择图片」与「清除头像」。选图先经核心的附件接口
  上传、拿到路径；保存模板时把该路径作为头像提交，重新打开编辑器看到的就是这张图。点
  「清除头像」并保存会把配置里的头像键去掉，预览回到身份图案。**没碰头像的保存不带这个
  字段**（不会因为页面没带上而清空既有头像）；**新增模板不继承**任何既有模板（包括
  `general`）的头像。上传失败会显示可归因错误（点名原因），既有头像不变。
- **从目录选模型会回填**：模型下拉选目录条目后，上下文窗口与模态按目录值预填；之后你
  的修改为准（目录后续刷新不会改已保存的模板）。
- **模板名创建后不可改**：编辑既有模板时名字输入框只读。
- **生效时机**（页面顶部与这句同一口径）：

  > 只有推理强度从下一条消息起对运行中对话生效，其余字段对新会话生效。

  也就是说：改 `thinking_effort` 后，当前会话的下一条消息就用新档位；改模型 / 工具 /
  窗口 / 系统提示词只对**之后创建或恢复**的会话生效，运行中的实例不变。
- **删除**：`general` 模板不可删（新会话默认用它）；被既有会话引用的模板**拒绝删除**
  并显示引用会话名单（防悬空引用）；没被引用的模板删除后从配置与运行中注册表一起移除。
- **未开放编辑的字段原样保留**：保存不会丢掉命令超时、不可压缩要求等界面上没有的字段。

## 首启向导（配置文件不存在时）

1. 配置文件不存在 → 核心以**空配置**启动并 serve 本页（不是拒启动），页面直接是向导。
2. 填 provider 三要素：名字（默认 magpie，可改）、网关地址、API Key。
3. 点「下一步」→ 走**只探测不写盘**的探测：失败会显示原因（含错误落盘路径），且**不会
   留下半份配置**；目录为空时也会明确拒绝继续。
4. 探测成功 → 选模型：默认选中**目录首项**（产品里没有任何写死的模型名），可改。
5. 可选勾上「这个模型能看图」→ 写 `input_modalities` 含 image。
6. 点 Start：写 provider（连同探测到的目录）+ 建 `general` 模板（工具用核心给的默认
   清单）→ 组合根同步 → 页面回到聊天屏，可以直接发消息。

中途放弃（没点 Start）不会写任何文件。

## 管理 RPC 表

所有方法走 `ws://127.0.0.1:<端口>/ws`，JSON-RPC 2.0；错误码只用规范值：
`-32700` Parse error、`-32600` Invalid Request、`-32601` Method not found、
`-32602` Invalid params、`-32603` Internal error。
失败一律返回**可归因**的 `-32602` / `-32603` 错误，不静默失败。

| 方法 | 参数 | 返回 |
|---|---|---|
| `core.ping` | 无 | `{ok, service, protocolVersion, pid}` |
| `scene.list` | 无 | `{scenes: [{id, name}]}` |
| `scene.create` | `name` | `{scene: {id, name}}` |
| `prompt.search` | `sceneId` | `{items: [{id, revision, name, summary, tags, kind, sceneId}]}` |
| `prompt.read` | `sceneId`、`id`、`revision` | `{item: {id, revision, body, …}}` |
| `prompt.save` | `sceneId`、`name`、`kind`、`summary`、`body` | `{item: {id, revision, …}}` |
| `prompt.archive` | `sceneId`、`id`、`revision` | `{ok: true}` |
| `prompt.publish` | `sceneId`、`id`、`revision` | `{item: {id, sceneId, revision, …}}` |
| `prompt.preview` | `promptComposition?`、系统提示词、可选本次说明与工具 | `{rendered, segments, missingCapabilities}` |
| `prompt.snapshot` | `sessionId` | `{snapshot: {rendered, segments, …} 或 null}` |
| `core.shutdown` | 无 | `{ok: true}` 表示已接受停机请求。壳管理的核心请从托盘退出，直接调用会触发「核心已退出」提示 |
| `session.imageCapability` | `sessionId` | `{templateName, imagesSupported}`，读取单聊有效的图片输入能力。未创建实例时按当前模板和实例覆盖解析。 |
| `session.list` | 无 | `{sessions: [...]}`（顶层会话，按最近更新倒序） |
| `session.create` | `{title?, agentType?}` | `{session}`；`agentType` 必须是已存在的模板 |
| `session.rename` | `{sessionId, title}` | `{session}`；会话不存在 → `-32602` 可归因错误（不静默 no-op） |
| `session.delete` | `{sessionId}` | `{sessionId, deleted:true}`；走 beginDelete/endDelete 守卫，删除进行中的切换被拒 |
| `session.switchTemplate` | `{sessionId, templateName}` | `{sessionId, agentType, templateName}`；失败消息含阶段与候选名 |
| `message.query` | `{sessionId,pageSize,anchor?,cursor?,before?,compact?,presentationFor?,publicOnly?,privateMemberId?,omitActivity?,bytePaging?,version?,offset?}` | 公开消息与成员私有记录独立翻页。详见[历史分段读取](web-core-shim.md#历史分段读取)。 |
| `tool.detail` | `{sessionId,memberId?,toolCallId,messageId?,detailRef,bytePaging?,version?,offset?}` | 读取原成员视图下匹配版本的工具详情，可分段续读。 |
| `reference.preview` | `{sessionId, target, seq, memberId?, page?, cursor?}` | 从当前消息引用读取 PC 文件预览，保留目标行和权限，按返回的 previous 或 next 续读。详见[分页参数](web-core-shim.md) |
| `workspace.show` | `{"target":"reference","id":"群 ID","action":"open","seq":123,"reference":"report.txt:36001"}` | 在本机当前已打开的群或会话中预览公开消息的原引用。翻页或关闭只传 target、id，另加 action 为 previous、next 或 close |
| `workspace.inspect` | `{"target":"reference","id":"群 ID"}` | 查看 matched、open、loading、failed、messageSeq、startLine、endLine、startByte、endByte、hasPrevious、hasNext。仅核对状态，不返回正文 |
| `context.detail` | `{sessionId, memberId?, capturedAt}` | 按快照时间读取原始上下文 |
| `send.status` | `{sessionId, clientSendId}` | 手机重连后核对 PC 是否已经接受该次发送，详见[手机聊天指南](mobile-web.md) |
| `agent.send` | `{sessionId, text, attachments?}` | `{sessionId, status, finalText, error, metering}`；`attachments` 是 `attachment.upload` 返回的路径数组 |
| `agent.cancel` | `{sessionId, memberId?}` | `{sessionId, cancelled, reason?, memberId?, reactionChainStopped?}`；组会话按组路由（链运行中停整条链并回 `reactionChainStopped`，成员在链里排队时 `cancelled:false`） |
| `config.get` | 无 | `{missing, configPath, providers, agentTypes, tools, profile, browser}`；**api_key 永不回显**（只给 hasApiKey）；`profile` = `{avatarPath, userId, identitySeed}`（`identitySeed` 是读取期派生值，不写回配置）；`browser` = `{screenshot: {quality, maxWidth, intervalMs}}`（生效的截图配置，见 [配置](configuration.md)） |
| `config.save` | `{providers}` | `{config}`；providers 是**整份表**（没提交的现存 provider = 删除），值可带 `api_key`（留空 = 沿用）、`rename_from`（改名级联）、`models` + `discovered_at`（向导写目录） |
| `profile.save` | `{avatarPath}` | `{profile}`；`avatarPath` **必填字符串**：`''` = 清除、非空 = 设成附件目录内一个真实存在的文件；省略 / null / 其它类型 ⇒ `-32602`。整份配置写回（providers / agent_types 原样保留），不参与运行中 Agent 的装配 |
| `generatedImage.read` | `{sessionId, attachmentId, memberId?, publicSeq?}` | 按会话、成员视图或公开消息读取生成图片，成员视图与公开消息参数互斥 |
| `imageGeneration.setDefault` | `{target}`，对象含 provider_id、model、source，null 清除 | `{target}`，保存全局生图默认 |
| `videoGeneration.setDefault` | `{target}`，对象含 provider_id、model、source（catalog/manual/default），null 清除 | `{target}`，保存全局视频生成默认；default 为网关默认路由（model 为空），不接受生图目录、视频输入或 `video_analysis_default` 当生成依据；保存不触发生成 |
| `videoGeneration.list` | `{groupId?,memberId?}` | 本机按群和成员读取视频作业 |
| `videoGeneration.get`、`videoGeneration.cancel`、`videoGeneration.resume` | `{jobId,groupId?,memberId?}` | 本机查看详情、请求取消或查询一次原结果。当前 Magpie 无取消能力，恢复不会提交新生成 |
| `provider.probe` | `{providerName}` | 探测报告（新增/更新/移除/丢弃/`discovered_at`），成功写回目录 |
| `provider.probeFetch` | `{providerName?, baseUrl, apiKey}` | 探测结果（**只探测不写盘**，向导用） |
| `group.create` | `{owner: {name, templateName}, members?, clientRequestId?, title?, workspace?, reactionsEnabled?, maxRounds?}` | 同伴非空时须传请求标识，一次创建群和全体成员。默认 100 轮，可设为 1 至 100。 |
| `group.update` | `{groupId, ownerMemberId?, reactionsEnabled?, parallelEnabled?, maxRounds?, commonNotes?}` | 只允许转让给本群在册成员，禁止清空群主。 |
| `group.step.retry` | `{groupId, stepId, attemptId}` | 从原成员的暂停步骤继续，返回最新群反应链快照。重复提交同一尝试只执行一次。 |
| `group.step.end` | `{groupId, stepId, attemptId}` | 结束本次纠正并返回最新群反应链快照，保留其他成员的结果。 |
| `group.task.get` | `{groupId, clientSendId, cursor?, pageSize?}` | 只读查询一次派工。首页含状态、停止原因、证据完整性和公开证据。按 nextCursor 继续翻页，pageSize 为 1..100。重试后返回最新任务结论和历次步骤，send.status 保留原回执。 |
| `group.chain` | `{groupId}` | `{groupId, sessionId, status, triggerSeq, rounds, stopReason, steps}`；当前 / 最近一条链（核心重启后 `idle`） |
| `group.list` | 无 | `{groups:[{...session, reactionsEnabled, maxRounds, busy, runningMemberId, members:[...]}]}`；成员带 `removedAt` / 「overrides」 / 「effective」 |
| `group.delete` | `{groupId}` | `{groupId, deleted:true}`；先停链，级联删除成员/消息/摘要 |
| `group.member.add` | `{groupId, name, templateName, overrides?}` | `{groupId, member}` |
| `group.member.remove` | `{groupId, memberId}` | 软删成员（行保留，先停链） |
| `group.member.update` | `{groupId, memberId, name?, templateName?, overrides?, clearOverrides?}` | 原地改并重建实例（先停链） |
| `group.send` | `{groupId, speaker?, text?}` | `{groupId, sessionId, status, triggerSeq}`；**异步且永不 busy**：写完用户消息后立刻回 `started`（链在后台跑，进度查 `group.chain`）；链/执行器运行中再发也接受（入队/被吸收），不回 `busy`；`speaker` 可选（省略 = 纯触发反应链 / 关闭态按 `@mention` 定向） |
| `group.view` | `{groupId, memberId}` | `{snapshot\|null}`；本次运行内最近一次真实发出的快照（反应轮也算） |
| `template.list` | `{includeLocalCodex?}` | `{templates, tools, toolGroups, providers, defaultTools, thinkingEfforts, allowedModalities, effectiveNote, executionTargets, fields, localCodex?}` |
| `template.save` | `{originalName?, name, provider, model, thinkingEffort, systemPrompt, tools, maxContextTokens, inputModalities, compactionThresholdPercent?, compactionWaitThresholdPercent?, avatarPath?, imageGenerationModel?, videoGenerationModel?}` | `{template, created}`；校验失败消息含字段名；`avatarPath` 三态：省略 / null = 不改、`''` = 清除、非空 = 设成附件目录内的真实文件（类型错 / 越界 / 不存在 / 是目录 ⇒ `-32602`） |
| `template.patch` | `{name, changes}`，只提交要改的 `template.save` 字段 | `{template, created: false}` |
| `template.derive` | `{source, name, changes}`，复制源模板后应用修改 | `{template, created: true}` |
| `template.delete` | `{templateName}` | `{templateName, deleted:true}`；general 不可删、被会话引用拒删（名单在错误消息里） |
| `attachment.upload` | `{filename, base64}` | `{path, bytes, format, mediaType, width, height}`；上限与类型校验见上 |
| `attachment.read` | `{path}` | `{path, bytes, base64, mediaType}`；只允许读附件目录内文件；文件不存在 → 「图片已丢失」可归因错误 |
| `mcp.status` | 无 | `{servers: [{name, transport, state, era, protocolVersion, toolCount, lastError, lastConnectedAt}]}`；外部 MCP 服务器的**只读**状态（change `add-mcp-client`），未配置时 `{servers: []}`。本版**没有 MCP 管理界面**，这一行只为完整性；字段语义与失败症状见 [MCP 服务器](mcp.md) 与 [无头核心](web-core-shim.md#rpc-方法) |
| `browser.screenshot` | `{sessionId, groupId?, memberId?, quality?, maxWidth?}` | `{ok, image, mime, width, height, byteLength, url, title}`；浏览器**按需截图**（change `browser-headless-panel`）：按 context 句柄路由（群成员 = `groupId::memberId`，单聊 = `sessionId`），**不隐式开浏览器会话**（无存活会话 ⇒ `-32603` + `no_session`）；本版**没有独立管理界面**，这一行只为完整性；参数、配置与失败语义见 [无头核心](web-core-shim.md#rpc-方法) 与 [浏览器工具](tools-browser.md) |
| `debug.stall` | `{seconds}` | `{ok, stalledSeconds}`。仅隔离测试时启用 `core.debug_hooks=true`，用于按正整数秒数模拟 Rust 业务进程无响应。详见 [配置](configuration.md) |

## 提示词卡片网格与气泡框组装（阶段 O1）

- **场景素材库卡片网格**：`workspace.show { "target": "promptLibrary" }` 直接打开素材库并默认选中首个可用场景。搜索结果按响应式卡片网格展示（窄屏一列、宽屏两列），每张卡带类型胶囊（「角色卡」用强调色、「片段」用中性色）、名称、`vN` 版本胶囊、用途摘要与标签胶囊，并保留「查看」。只读标签胶囊均为文本节点（不是按钮），窄屏下不占 44px 触控区。
- **气泡框拼装**：模板组合、群共享片段与分层预览把每个条目渲染为独立气泡：角色卡用强调色实线气泡；数据库片段用实线序号气泡（`#1`、`#2`…），点标题展开正文，右侧提供紧凑的「上移 / 下移 / 移除」；自动加载的文件规则层用虚线气泡并标出文件名与「已加载 / 已截断 / 已跳过」徽章。
- **分层预览**：模板与实例预览按 L0→L4 串行展示气泡，并保留可折叠的「完整组装正文」。已保存快照（`prompt.snapshot`）只包含 L3，仍按 L3 段展示。
- **建群向导**：「群共享片段与工作区规则」默认在折叠区（首屏克制），展开后才加载场景列表；改动计入未保存状态并随 `group.create` 提交（`sharedFragments` / `loadWorkspaceInstructions`）。
- **群设置**：`workspace.show { "target": "groupSettings", "id": "<群 ID>" }` 打开后直接可见「群共享片段」气泡区与「自动加载工作区规则（AGENTS.md / CLAUDE.md）」开关，点「保存片段与规则」走 `group.update`；已归档群下这些写控件全部禁用。
- **成员视图**：`workspace.show { "target": "group", "id": "<群 ID>", "memberId": "<成员 ID>" }` 打开成员页签后默认展示「已加载规则来源（L0–L4）」只读气泡（虚线文件层 + 实线群共享/成员层），内容来自 `group.view` 的 `promptLayers` 摘要（无正文、`path` 仅为文件名）。
- **样式约束**：所有新界面只用设计 tokens（禁裸色值、禁 Tailwind 任意值、间距只取 4/8/12/16/24/32/48/64px 档位），由 `web/src/tokens.test.ts` 守卫。

## 测试

> **禁止另行采集对话数据。** 通过现有 CLI 直接核对原群相关成员的真实上下文和已有记录。禁止另设监听、轮询抓取、导出正文、复制数据库或另存快照。截图只核对界面，不能只凭前端消息判定对话过程。

```powershell
# 在仓库根运行 Rust 配置存储和 Web 组件测试
cargo test --locked --manifest-path rust/core-host/Cargo.toml --bin aliasagent-core native::store::tests
npm --prefix web test
```

## 已知限制

- **本机回环、无鉴权**：管理 RPC 与聊天共用同一条回环 WebSocket，本机信任边界内可接受；
  不要把核心暴露到网络。
- **没有 login / 多用户**：单用户单进程，同一时刻只跑一个核心（单实例锁）。
- **图片只走 base64 RPC**：单张上限见上；一次请求的图片总预算仍是发送期的既有规则
  （超预算的图片会被换成可见的省略说明，不会静默丢）。
- **模板生效时机分两类**：运行中实例的模型 / 工具 / 窗口 / 系统提示词不会因为保存模板
  而改变；要立刻生效请对会话切换模板（会重建实例）。
- **删除模板 / Provider 不会回头清理历史**：被删除的模板名可能还留在旧会话的
  `agent_type` 里——所以删除前有引用守卫；Provider 删除同理。
- **首启向导只建一个 general**：没有多套模板的批量导入；需要更多模板在模板页添加。

## 在电脑或配对手机上选择 Antigravity

首启检测到主机上的 agy 后可选「使用本地 Antigravity」。在设置的 Providers 页也可新增 Antigravity，保存后查看探测结果。模板配置中选择本地或已登记的执行方式，检查工具后保存。窄屏从同名页面进入编辑，再返回列表。手机使用电脑上的命令和登录状态，安装手机 App 不会安装 CLI。
