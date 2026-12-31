# 无头核心与 web 客户端（完整聊天屏）

> 对应 change：`web-ui-core-shim`（基石）+ `web-chat-screen`（把验证页扩成完整聊天屏：
> 卡片折叠、贴底跟随、跳底按钮、会话虚拟滚动、消息分页、WS 自动重连与心跳）。
> Windows 桌面壳和浏览器共用 Rust 核心提供的网页和本机服务。

## 这是什么

- **Rust 核心**由宿主和业务进程组成。宿主监听回环地址，业务进程管理配置、SQLite 和 C++ 工具库 `sidecar.dll`。
- 同一个回环 HTTP 服务上：
  - `/`：serve `web/` 的构建产物（**完整聊天屏**）；
  - `/ws`：WebSocket + JSON-RPC 2.0 通道（发消息、流式事件、工具事件、会话/消息查询）；
  - 监听端口是**固定且可配**的：优先级 `--port` > 配置 `core.port` > 环境默认值（日常 `16705`，开发 `16706`）；
    `--port 0` 是**核心自己的**调试/测试形态（交回 OS 分配）。Windows 桌面壳会把这套值
    显式传给核心，所以壳导航的地址与核心实际监听的端口必然一致。
- 桌面开发版默认进入 `dev`，发布版默认进入 `daily`。各环境使用各自数据根下的配置、SQLite、锁和日志。

## 前置条件

1. **首次启动**时，若配置文件不存在，核心以空配置启动。
   web 页会显示首启向导（填 provider 三要素 → 探测 → 建 general），见
   [web 管理屏](web-management.md) 的「首启向导」。配置文件存在但 JSON 坏掉（malformed）
   时核心仍**可归因失败**（打印「配置文件无法解析」并退出），不会静默当成空配置覆盖它。
2. Windows 发布版使用版本目录中的 `web/dist/` 和 `native/`。开发版在仓库根构建，`build/dev-native/current.txt` 指向工具库所在目录。构建依赖见 [Windows 桌面壳](desktop-shell.md)。

## 启动

发布版打开 `AliasAgent.Desktop.exe`。开发版在仓库根运行 `.\run.bat`。若已打开相应版本，直接使用该实例即可。只需构建开发版时运行 `pwsh -File scripts/start_development.ps1 -BuildOnly`。

若只需独立核心，在没有开发版实例时从仓库根执行 `pwsh -File scripts/start_development.ps1 -Headless`。该命令在前台运行开发核心，另开终端即可使用 CLI。需要自定义监听端口时，在启动脚本后追加 `-Port <端口>`。

用对应的管理 CLI 检查运行中的核心。以下命令任选与当前环境对应的一条。

```powershell
# 仓库根，开发版
.\scripts\aliasagent.cmd --profile dev call core.ping --empty
# 发布目录，日常版
.\aliasagent.exe --profile daily call core.ping --empty
```

开发版默认地址为 `http://127.0.0.1:16706/`，日常版为 `http://127.0.0.1:16705/`。WebSocket 路径是 `/ws`。如果启动脚本传了 `-Port <端口>` 或桌面壳传了 `--port <端口>`，使用该值并在 CLI 的 `call` 前传入 `--port <端口>`。未指定时先读 `core.port`，再取对应环境的默认值。端口被占用会报告冲突。更多参数见 [桌面启动选项](desktop-shell.md#怎么启动)。

## 打开聊天屏

1. 直接使用桌面窗口，或在本机浏览器打开上述地址。网页标签图标 `favicon.svg` 与桌面壳共用同一图案。
2. 页面左上角显示「已连接」后，左侧**会话列表常驻**：单聊与群聊混排（群聊行有「群」标记），
   列表来自当前环境的数据库；点哪一条就把**主区**切到哪一条会话，列表本身不动。
3. 在底部输入一句话，按 `Enter`（或点「发送」）。页面会显示：
   - 你发的消息；
   - 流式回复（Markdown 渲染）；
   - 连续调用默认收起为一行「执行过程」，留在当时的正文之间。摘要显示当前动作和调用数，有失败时显示失败数。点开可查看各项的工具名、状态、参数和结果。
   - 思考卡片（默认折叠成单行，展开看全文）；
   - 上下文窗口、token 计量；整轮失败 / 技能未生效会有明确提示条。
   输入框里 `Enter` 发送、`Shift+Enter` 换行；输入法还在组词时按 `Enter` 只确认候选，不发送。生成中仍可继续打字，右侧按钮变成「停止」（行为见下面「停止与继续」）。
4. 当前版本**可以在 web 里新建会话**：左侧会话栏标题右侧的 +（还支持改名 / 删除；
   单成员群在输入区点成员名切换模板，见 [web 管理屏](web-management.md)）。数据库里没有任何会话时页面会提示新建一个。
5. **空选中是空聊天屏**：没有任何会话（例如删除了最后一条）时，主区标题是
   「（未选择会话）」、输入禁用、消息为空，不残留上一条会话的快照 / 计量 / 提示条。
6. **管理入口在左栏底部**（「设置」→「Provider 配置 / 模板配置」）：菜单在用户头像块上方，
   单聊与群聊都能打开（空选中会话也可以），不再依赖主区类型。管理页只覆盖主区，左侧会话
   列表仍可见、可点。菜单里恰好两项，没有用户资料 / 关于 / 反馈 / 登录等其它入口。

## 完整聊天屏怎么用

- **群聊是普通会话**：点开群聊只切换右侧**主区**，左侧会话列表不消失；群聊主区是
  `[群聊 | 成员视图]` 双标签（见 [群聊](group-chat.md)）。
- **群聊事件重载保留已加载窗口**：群聊里收到新消息触发的自动重载（成功）是**合并**——
  保留你已上翻加载的更早消息、按 id 更新已存在消息并追加新消息；「加载更早的消息」
  入口不会后退到最新一页。重载失败仍保留已加载内容（见 [群聊](group-chat.md)）。
- **连续调用的执行过程**。例如助手先写检查计划，接着读两个文件，再解释结果。界面会依次显示计划、一行「2 次调用」和解释。点击摘要可看两次调用各自的状态与结果。普通网关和 Codex 使用相同的顺序；刷新或重开后仍能按这个顺序阅读。仅保存了最终答复和工具清单的旧记录，会在答复后显示一组工具。
- **空气泡已修**：工具轮里「正文为空、只有工具调用」的助手消息不再渲染成空气泡，
  其工具调用并入相邻的执行过程，最终文字回复单独成气泡。
- **停止与继续**：运行中输入框右侧是「停止」。点击后显示「停止中…」并等真实终态；
  到达后显示「已停止本轮，可继续发送。」。停止失败显示 `停止失败：…`，按钮变为
  「重试停止」。生成中仍可继续打字，但发送要等停止完成或本轮结束。
- **发送失败不丢草稿**：核心确认接收前不清空输入与附件；失败显示原因与「重试」。
  模板缺工具时显示 `模板「…」缺少当前不可用的工具：…`，并给「换模板 / 编辑模板」。
- **工具详情可核对**：旧记录没保存开始参数时显示 `参数信息不可用：此记录没有保存工具
  开始时的参数（不是确认无参数）。`；真无参显示 `（无输入参数）`。命令卡显示退出码或
  超时；MCP 文本默认解包，可「查看原始响应」；图片结果可点缩略图放大。
- **单聊是聊天式左右气泡**：用户消息靠右（绿气泡，用户头像在这一行最右端）；助手消息
  （含流式消息）靠左（助手头像在左、气泡在右）。气泡里不再有「You」「Assistant」这类大写
  角色标签，也不在气泡上方画名字。「正在生成…」是状态指示、不配头像。头像优先用当前会话
  模板上传的图（经核心附件接口换成 data URL 渲染，不暴露磁盘路径），否则用**会话 id** 生成
  的身份图案（会话改名不换脸）；图片文件丢了就回落身份图案，不弹错、不阻断消息。
  附件缩略图与「图片未发送 / 图片已丢失」提示行照旧。
- **侧栏用户头像**：会话列表最底部是用户头像块（「换头像」「恢复默认」），设置菜单在
  头像块上方（「设置」→「Provider 配置 / 模板配置」），见
  [管理屏](web-management.md)；`config.get` 读取失败时在那里显示可重试的提示，不挡聊天屏。
- **贴底跟随**：列表在底部时，新消息/流式增量/工具卡到达会自动滚到底；
  自己上翻阅读历史时不打扰（不会把你拽回底部）。
- **跳底按钮**：非贴底时，输入框上方右侧出现圆形 `chevron-down` 按钮；点它滚到底并恢复
  贴底跟随；回到底部后按钮自动隐藏。首版不做未读标记（deliberate 简化）。
- **会话列表虚拟滚动**：几百~几千个会话只渲染可视区，滚动不卡。
- **消息分页按轮次整体加载**：打开会话**直接停在最新一页**（锚定最新，不是从最旧开始）；
  一页的最早消息若落在某轮次中段（assistant），会继续加载更早页，直到把该轮次的 user
  消息纳入再显示 —— 长轮次（超过 30 条）作为整体加载，页大小是**下限**而不是硬切点。
  这样每一轮都是完整的，工具卡留在本轮对应的连续调用组里。上翻
  加载更早轮次**不会**让已加载轮次的工具卡跳动或清空；**单消息轮**（一轮只有一条
  assistant、没有中间消息）的工具卡照常渲染。上翻到顶会自动加载更早一页并**保持原阅读
  位置**（不会跳）。页大小由界面给定（`30` 条/页）。
- **自动重连 + 心跳**：WebSocket 断开后按指数退避自动重连（顶部显示「重连中…」）；
  空闲时周期性 ping 核心，超时未回判死并重连。重连成功后重拉当前页消息，断线期间
  核心的后续事件仍会广播到新连接（核心没有"重新订阅"接口）。
- **流式语义**：每条助手消息（含工具轮中间消息）落定自己那一轮的文本；「正在生成」
  指示以 `agent.streaming` 事件为准，工具执行期间不会闪断。
- **单聊加载失败有错误横幅**：点开一个单聊时如果 `message.query` 失败（断线、会话被删等），
  主区顶部显示 `error-banner` 的「加载会话失败：…」，不会静默变成空白主区，也不会产生
  未捕获的页面异常；失败横幅带当前会话守卫，晚到的旧会话失败不会挂到刚切过去的新会话上。
- **操作错误与加载错误分开**：「新建会话 / 删除会话 / 删群」成功后如果紧接着的加载失败，
  显示的是「加载会话失败：…」，**不误报**成「新建/删除失败」；会话列表刷新失败（`session.list`）
  单独显示「列表刷新失败：…」。也就是说，**操作成功**但加载失败时，错误文案不会张冠李戴。
- **链失败显示真因**：群聊反应链进入 `failed` 时，主区顶部显示独立的「反应链失败：<真因>」
  （`group-chain-error`，不复用加载 / 视图错误横幅）；真因来自 `group.chain` 的 `error`。
  它是一过性提示，下一次发送即清除，`completed` / `cancelled` 不显示旧错。

## 工作路径（单聊 / 群）

工作路径（工作区）是**相对路径的解析根 + 文件工具的边界**：模型用相对路径时以它为根，
文件工具越出该目录会被拒绝。缺省是**应用主目录**；单聊与群都可以改成别的已存在目录。
它是「默认根 + 软围栏」，**不是沙箱**（见「已知限制」）。

- **单聊**：在聊天屏头部**当前会话标题旁**显示「工作路径」+ 路径 +「切换」按钮
  （`data-testid="workspace-path"` / `workspace-edit`）。点「切换」弹出**文件夹选择框**：
  框里是当前目录的子文件夹列表，点文件夹进入下一层、点面包屑 / 「上级」回退，
  点「选择此目录」把当前目录保存为工作路径（走核心的 `session.setWorkspace`），
  「取消」不发任何写请求。长路径在头部单行截断，鼠标悬停看全文。
  框顶还有一条**路径地址栏**（和 Windows 资源管理器一样）：它始终显示当前文件夹，
  点文件夹 / 「上级」/ 面包屑后会跟着变；也可以直接改，按 Enter 或点「跳转」把路径交给
  核心校验 —— 合法就跳过去，输错（不存在 / 不是目录 / 相对路径）会在框内报错、不跳，
  地址栏回到当前文件夹。**点选仍是主用法**，地址栏只是给「已经知道路径」时用的快捷入口。
  框高**固定**约视口七成、始终居中（不随子文件夹数量变化，换文件夹不会跳高跳低）；
  子文件夹很多时列表在**框内滚动**，不会撑满屏幕。
  面包屑顶层是「此电脑」（Windows）：盘符根（如 `C:\`）的「上级」回到「此电脑」，
  那里列出本机各盘（`C:` / `D:`…），点盘进入；停在「此电脑」时「选择此目录」禁用
  （它不是真实目录），先进入一个磁盘再选。
- **群**：在群视图**右侧栏最上方**（成员名单之上；窄屏在「成员」抽屉顶部）显示「群工作路径」，
  点「切换」弹同一个文件夹选择框，保存走 `group.setWorkspace`（会把新路径传播到所有在册
  成员）。详见 [群聊](group-chat.md) 的「群工作路径」。
- **没设过**时显示「缺省（应用主目录）」，文件夹选择框**从应用主目录开始**（请求里省略
  `path`，起点由核心给）。设置会落库（`sessions.workspace`），**重启后仍生效**；
  旧会话 / 旧组的该列为空，行为与以前一致（用缺省）。
- **失败会看到什么**：在框里选中一个核心打不开 / 拒绝的目录时，错误**就地**显示在框内
  （含路径与原因），框保持打开、已保存路径的显示不变；`-32602` 带可归因文本。
  单聊实例正在生成、替换模板或删除中，或群的反应链 / 成员在运行时，切换返回可归因 busy
  （**不排队、不改值**）；群视图的「切换」按钮在链运行时直接禁用。
- **为什么是「应用内」的文件夹选择框，不是系统对话框**：浏览器拿不到本机绝对路径
  （`<input type=file webkitdirectory>` 只给相对文件名，`showDirectoryPicker()` 只给目录
  句柄），所以目录列表由核心的 `workspace.listDirs` 提供、页面负责浏览与地址栏。框里显示的是
  核心回的绝对路径；地址栏输入的文本也原样交给核心校验（前端不猜路径），所以打错字只会得到
  框内可归因的错误，不会静默跳到别处。

## 完整聊天屏参数

以下参数在构建期（Vite 环境变量）覆盖，默认值即代码里的常量
（`web/src/tokens.ts`）。
取值一律是**正数**（毫秒 / 像素）；配错（非正数）时回退默认值并在浏览器控制台告警。

| 环境变量 | 默认值 | 单位 | 说明 |
|---|---|---|---|
| `VITE_BOTTOM_THRESHOLD_PX` | 24 | px | 贴底判定阈值；默认 = 正文行高 16×1.5，也是间距 scale 的 24 步长 |
| `VITE_RECONNECT_BASE_MS` | 1000 | ms | 重连退避基数（产品先例：kimi_search 的 429 重试 1s 起步） |
| `VITE_RECONNECT_CAP_MS` | 30000 | ms | 重连退避上限；小于基数时抬到基数并告警 |
| `VITE_HEARTBEAT_PERIOD_MS` | 15000 | ms | 心跳发送周期（每周期发一次 `core.ping`） |
| `VITE_HEARTBEAT_TIMEOUT_MS` | 5000 | ms | 心跳等待回应上限，超时判死并触发重连 |

用法示例（PowerShell，构建前设置）：

```powershell
cd web
$env:VITE_HEARTBEAT_PERIOD_MS = "10000"
npm run build
```

## 同一时刻只跑一个核心（按数据根）

同一数据根同一时刻只运行一个核心。数据根内的 `core.lock` 保护会话、工具记录和临时文件。遇到锁冲突时先核对当前实例和端口，避免手动删除正在使用的锁文件。

## 退出和恢复

关闭浏览器标签不会停止核心，关闭 Windows 桌面窗口也只会隐藏到托盘。桌面壳管理的核心请从托盘选择「退出」。仅对通过 `-Headless` 启动的独立开发核心，从仓库根运行 `.\scripts\aliasagent.cmd --profile dev call core.shutdown --empty` 后等待启动终端退出。开发或测试时可由启动方通过 `--exit-stdin` 通知壳退出。托盘若显示「已连接独立核心」，退出桌面壳不会代为停止该独立核心。详见 [Windows 桌面壳](desktop-shell.md) 和 [排查手册](troubleshooting.md)。
web 客户端本身是独立子项目，回退到最少形态就是恢复 `web/src/App.tsx` 的上一版（git）。

## 开发期（Vite）与生产的关系

- **生产**：核心 serve `web/dist`，页面与 WebSocket 同源（`/ws`），不需要额外进程。
- **开发**：要热更新时起 Vite：

  ```powershell
  cd web
  $env:VITE_CORE_ORIGIN = "http://127.0.0.1:<port>"   # 用核心实际监听的 URL
  npm run dev
  ```

  Vite 把 `/ws` 代理到 `VITE_CORE_ORIGIN`；没有设置该环境变量时**不启用代理**，
  也就没有默认的开发期转发目标（生产形态是核心 serve `web/dist`、页面与 WS 同源）。

## RPC 方法

所有方法走 `ws://127.0.0.1:<port>/ws`，请求/响应为 JSON-RPC 2.0。
错误码只用规范值：`-32700`（Parse error）、`-32600`（Invalid Request）、
`-32601`（Method not found）、`-32602`（Invalid params）、`-32603`（Internal error）；
非法输入返回错误响应而不是崩溃。

| 方法 | 参数 | 返回 |
|---|---|---|
| `core.ping` | 无 | `{ok, service, protocolVersion, pid, profile, dataRoot, launchId?}` |
| `scene.list` | 无 | `{scenes: [{id, name}]}` |
| `scene.create` | `name` | `{scene: {id, name}}` |
| `prompt.search` | `sceneId` | `{items: [{id, revision, name, summary, tags, kind, sceneId}]}` |
| `prompt.read` | `sceneId`、`id`、`revision` | `{item: {id, revision, body, …}}` |
| `prompt.save` | `sceneId`、`name`、`kind`、`summary`、`body` | `{item: {id, revision, …}}` |
| `prompt.archive` | `sceneId`、`id`、`revision` | `{ok: true}` |
| `prompt.publish` | `sceneId`、`id`、`revision` | `{item: {id, sceneId, revision, …}}` |
| `prompt.preview` | `promptComposition?`、系统提示词、可选本次说明与工具、仅本机的草稿 `workspace` | `{rendered, segments, layers, promptLayersHash, missingCapabilities}`（五层分解；配对移动端禁传 `workspace` 且不返回主机绝对路径） |
| `prompt.layers.inspect` | `groupId` 或 `sessionId`，群成员需 `memberId`（单成员群可省） | `{layers: [{layer, source, status, reason?, path?, sha256, tokens, chars, text?, sceneId?, id?, revision?, name?}], promptLayersHash, sessionId, memberId?}`；只读检查已存会话的 L0→L4 来源，不接受草稿 `workspace`（–32602），配对移动端会把 `path` 与截断提示内的路径降为文件名 |
| `prompt.snapshot` | `sessionId` | `{snapshot: {rendered, segments, …} 或 null}`（只含 L3 不可变快照，不含 L0/L1/L2/L4） |
| `core.shutdown` | 无 | `{ok: true}` 表示已接受停机请求。壳管理的核心请从托盘退出，直接调用会触发「核心已退出」提示。处理退出问题时还需核实进程、端口和锁已释放 |
| `debug.stall` | `{seconds}` | 仅在 `core.debug_hooks=true` 时可用，按正整数秒数模拟业务进程无响应，结束后返回 `{ok: true, stalledSeconds}`。仅用于隔离测试 |
| `session.list` | `{includeArchived?: bool, archivedOnly?: bool}`（可选，同为 `true` 或非布尔返 `-32602`；配对移动端禁用） | `{sessions: [{id,title,agentType,parentSessionId,createdAt,updatedAt,kind,overrides,reactionsEnabled,maxRounds,workspace,archivedAt?,archivedByKind?,archivedById?,createdByCallerId?,createdByCallerName?}], archivedCount}`（只含顶层会话，按最近更新倒序；默认不含已归档项）；「kind」 为 「single」 / 「group」，客户端据此分流到聊天屏或组视图；`reactionsEnabled` 组与单会话都写（客户端只对组使用）；`workspace` 是该会话的工作路径设置值（字符串或 null，null = 未设置、用缺省主目录） |
| `session.imageCapability` | `sessionId` | `{templateName, imagesSupported}`，读取单聊有效的图片输入能力。未创建实例时按当前模板和实例覆盖解析。 |
| `session.create` | `{title?, agentType?, workspace?}` | `{session}`；`agentType` 必须是已存在的模板；`workspace` 可选：给了就**先校验再落库**（绝对路径 / 存在 / 是目录），非法 ⇒ `-32602` 且**不建会话行**；只有空白 = 省略（写 NULL、用缺省） |
| `session.setWorkspace` | `{sessionId, workspace}` | `{session}`；单聊专用。校验 → 有在册实例则同步切该实例上下文 → 落库（核对恰好一行）→ 重读返回。非法路径 / 组会话（指明改用 `group.setWorkspace`）/ 会话不存在 ⇒ `-32602`；实例流式中 / 替换模板中 / 删除中 ⇒ 可归因 busy（不排队、不改值）。失败时数据库与运行上下文都不变 |
| `workspace.listDirs` | `{path?}` | `{path, parent, directories:[{name,path}], exists, isDirectory}`；**文件夹选择框的数据源**。`path` 省略 / 只有空白 ⇒ 起点是**应用主目录**；只列**子目录**（不含文件），按名字排序；`parent` 是上级绝对路径（POSIX 根 / UNC 共享根时为空，界面据此禁用「上级」）；`path` 为 `"@drives"` ⇒ Windows「此电脑」虚拟根：`directories` 是本机盘符（`name` 如 `C:`、`path` 如 `C:\`），`parent` 为 null、`isDirectory` 为 false（不是真实目录、不可被选成工作路径）；Windows 盘符根（`C:\`）的 `parent` 是 `"@drives"`（「上级」可回「此电脑」切换其它盘），POSIX 调 `"@drives"` ⇒ 可归因 `-32602`；不合法路径（不存在 / 是文件 / 相对路径 / 类型不对）⇒ `-32602`（消息含该路径与原因），**不静默返回空列表**；文件夹选择框的地址栏跳转也走它校验（合法才导航） |
| `session.delete` | `{sessionId}` | `{sessionId, deleted}`；删除进行中的切换被拒（阶段 deleting） |
| `session.rename` | `{sessionId, title}` | `{session}`；不存在的会话 → 可归因 `-32602` |
| `workspace.show` | [视频播放器](video.md)、传统目标 mobileAccess、session、group、compactionTemplate，或[编辑器目标及可选 focus](agent-management-cli.md)（含 `templateEditor` `action:"create"`，可配 `provider` 预选执行方式） | `{requested:true}` 仅表示已发出请求。编辑器只投递到同一核心唯一就绪的工作区。会话、群、模板、字段、`provider` 无效或 `action:"create"` 附带 `id`/`modelId` 时拒绝。生产移动端不能调用或接收。 |
| `workspace.inspect` | `{target:"templateEditor"/"groupInvite"/"groupComposer",id}`、`{target:"templateEditor",action:"create"}` 或 `{target:"groupCreate"}` | groupComposer 可在 workspace.show 和 workspace.inspect 中同时指定群 id 和 clientSendId，前者展开对应过程，后者返回 matched 和 expanded。`templateEditor` `action:"create"` 只核对新建模板表单（不含派生的新建表单），不接受 `focus` 或 `provider`。无可定位记录时返回明确错误，不回退到最近发送。只读查询目标是否在前台。未匹配仅返回 `{matched:false}`。匹配时返回焦点、视口与草稿状态，不回传正文。无就绪窗口、多窗口、断线或超时返回错误。仅测试配置的配对构建可作为手机接收端。 |
| `session.switchTemplate` | `{sessionId, templateName}` | `{sessionId, agentType, templateName}`；失败消息含阶段与候选名 |
| `message.query` | `{sessionId,pageSize,anchor?,cursor?,before?,compact?,presentationFor?,publicOnly?,privateMemberId?,omitActivity?,bytePaging?,version?,offset?}` | `pageSize` 必填正整数。默认从尾部读，`anchor:"head"` 从头读。继续向前查询用 `cursor:nextCursor`，向更早查询用 `before:prevCursor`，二者互斥。响应按 seq 升序，游标按相同可见范围计算。完整参数与[历史分段读取](#历史分段读取)同步。 |
| `agent.send` | `{sessionId, text, attachments?, clientSendId?, expectImagesSupported?}` | `{sessionId,status,finalText,error,metering}`；有附件时可传预检确认的布尔值。若实例能力已变化，核心在受理前拒绝。 |
| `send.status` | `{sessionId, clientSendId}` | 查询持久化发送回执，群聊使用群会话 ID。 |
| `group.task.get` | `{groupId, clientSendId, cursor?, pageSize?}` | 只读查询一次派工。publicMessages 是实际发言，workEvents 分开记录工作动作、当时状态和当前状态。publicOnly=true 只取过程展示字段和发言位置，按 evidenceOrder 合并各类记录。按 nextCursor 继续翻页，pageSize 为 1..100。重试后返回最新任务结论和历次步骤，send.status 保留原回执。顶层 `runningSteps` 返回该发送当前活跃的成员步（按 `clientSendId` 过滤，字段同 `group.chain.runningSteps`；配对移动端连接一律 `canSkip: false`）；顶层 `backgroundJobs` 返回该发送当前在途的后台作业（严格按当前 `clientSendId` 过滤，字段同 `group.chain.backgroundJobs`；配对移动端连接一律 `canKill: false`）。 |
| `tool.detail` | `{sessionId,memberId?,toolCallId,messageId?,detailRef,bytePaging?,version?,offset?}` | 按原会话、成员、工具调用和版本读取详情。建议随附 `messageId`。分段续读重新核验归属。 |
| `context.detail` | `{sessionId, memberId?, capturedAt}` | 按查看范围读取该时间的实际上下文，已被替换的快照返回明确错误。 |
| `agent.cancel` | `{sessionId, memberId?}` | `{sessionId,cancelled,reason?,memberId?,groupId?,reactionChainStopped?}`。单会话按实例表；**组会话按组路由**：链运行中停整条反应链并回 `reactionChainStopped: true`（带当前成员）；带 `memberId` 且该成员**在链里排队未轮到** ⇒ 停链但 `cancelled:false`（不谎报）；带 `memberId` 且该成员既不在链里也没在运行 ⇒ 「当前没有在运行」，链继续；组内没有成员在运行时说明「该组当前没有成员在运行」（不是"查不到实例"）。 |
| `config.get` | 无 | `{missing, configPath, providers, agentTypes, tools, profile, browser}`；**api_key 不回显**（只给 hasApiKey）；`profile` = `{avatarPath, userId, identitySeed}`（`identitySeed` 是读取期派生值，不写回配置）；`browser` = `{screenshot: {quality, maxWidth, intervalMs}}`（生效的截图配置，浮窗据此定轮询间隔；写路径仍是 `config.json` 本体） |
| `command.setGrace` | `{graceMs}` | 本机更新全局同步等待时间，1–600000 毫秒。`config.get` 读回 `command.grace_ms` |
| `config.save` | `{providers}` | `{config}`；整份 provider 表（没提交的现存 provider = 删除），支持 `rename_from` 改名级联与向导写目录 |
| `profile.save` | `{avatarPath}` | `{profile}`；`avatarPath` **必填字符串**：`''` = 清除用户头像、非空 = 设为附件目录内真实存在的文件；省略 / null / 其它类型 ⇒ `-32602`；整份配置写回，不参与运行中 Agent 装配 |
| `imageGeneration.setDefault` | `{target: {provider_id, model, source} 或 null}`；source 取 catalog/manual | `{target}`，保存下一次生图调用的全局默认 |
| `videoGeneration.setDefault` | `{target: {provider_id, model, source} 或 null}`；source 取 catalog/manual/default（default 为网关默认路由，model 为空） | `{target}`，保存全局默认视频生成目标；只绑定稳定 Provider ID 与完整模型 ID；禁用原因在读回 `video_generation` 中说明；保存不触发生成 |
| `videoGeneration.list` | `{groupId?,memberId?}` | 本机按群和成员读取视频作业 |
| `videoGeneration.get`、`videoGeneration.cancel`、`videoGeneration.resume` | `{jobId,groupId?,memberId?}` | 本机查看详情、请求取消或查询一次原结果。当前 Magpie 无取消能力，恢复不会提交新生成 |
| `generatedImage.read` | `{sessionId, attachmentId, memberId?, publicSeq?}` | 按会话、成员视图或公开消息读取生成图片，成员视图与公开消息参数互斥 |
| `reference.preview` | `{sessionId, seq, target, memberId?, page?, cursor?}` | 按当前视图可见的已保存消息引用读取本地文件或该消息关联的受控附件。相对路径以工作区为准。返回 `{path, kind, content, line, truncated, version, startLine, endLine, startByte, endByte, previous?, next?}`。大于 2 MiB 的文件按目标行定位，每页至多 64 KiB、256 行，保留 UTF-8 字符和完整换行。字节区间从零起，含起点、不含终点，第一段正文去掉 UTF-8 BOM。续读保留原参数，增加 `page` 为 `previous` 或 `next`，`cursor` 取上页同名字段。每次核验版本及原权限。分段 HTML 保持惰性。 |
| `provider.probe` | `{providerName}` | 探测报告（新增/更新/移除/丢弃 + `discovered_at`），成功写回目录 |
| `provider.probeFetch` | `{providerName?, baseUrl, apiKey}` | 探测结果，**只探测不写盘**（首启向导用） |
| `template.list` | `{includeLocalCodex?}` | `{templates, tools, toolGroups, providers, defaultTools, thinkingEfforts, allowedModalities, effectiveNote, executionTargets, fields, localCodex?}` |
| `template.save` | `{originalName?, name, provider, model, thinkingEffort, systemPrompt, tools, maxContextTokens, inputModalities, compactionThresholdPercent?, compactionWaitThresholdPercent?, avatarPath?, imageGenerationModel?, videoGenerationModel?}` | `{template, created}`；校验失败可归因（含字段名）；`avatarPath` 三态：省略 / null = 不改、`''` = 清除、非空 = 附件目录内的真实文件（类型错 / 越界 / 不存在 / 目录 ⇒ `-32602`） |
| `template.patch` | `{name, changes}`，只提交要改的 `template.save` 字段 | `{template, created: false}` |
| `template.derive` | `{source, name, changes}`，复制源模板后应用修改 | `{template, created: true}` |
| `template.delete` | `{templateName}` | `{templateName, deleted}`；general 不可删、被会话引用拒删（名单在错误里） |
| `video.upload.begin/part/finish/abort` | 依次传文件信息、分块和上传 ID | [视频附件与 CLI 读取](video.md)。`video.upload` 是本机 CLI 封装 |
| `video.inspect/read/remove` | `{videoId,offset?,length?}` | 元数据、受控范围读取、移除本人草稿 |
| `video.overview/frames` | `{videoId,start_ms?,end_ms?,…}` | 拼图或独立帧及时间映射。精读须给起止时间 |
| `group.draft.importVideo` | `{groupId,draftVersion,text}` | Windows 本机 CLI 调用当前输入区解析原句，核对唯一绝对路径后上传并附到原草稿。不发送消息，版本变化时不覆盖新稿 |
| `group.draft.attachVideo` | `{groupId,draftVersion,videoId,action?,start?,end?,text?}` | 本机绑定已有视频或移除、恢复路径。范围为 UTF-16 半开区间 |
| `video.capability` | `{groupId,memberId}` | 读取方式和限制 |
| `videoAnalysis.setDefault` | `{target:{provider_id,model}}` 或 `{target:null}` | 本机显式授权或关闭视觉委托 |
| `attachment.upload` | `{filename, base64}` | `{path, bytes, format, mediaType, width, height}`；单张上限与文件头魔数校验见管理屏文档 |
| `attachment.read` | `{path}` | `{path, bytes, base64, mediaType}`；只读附件目录内文件 |
| `group.create` | `{owner, members?, clientRequestId?, title?, workspace?, workspaceIsolation?, workspaceIsolationEnabled?, commonNotes?, reactionsEnabled?, parallelEnabled?, maxRounds?}` | `{group, initialMemberIds?, replayed?}`。提供同伴时须带 `clientRequestId`，全员一次提交。同一授权下的相同请求重放返回当前群和最初成员 ID，标记 `replayed: true`。工作目录缺省或空白时使用默认目录，指定时先校验。可选 `workspaceIsolation: {mode: "git_worktree", baseRef?, branch?}`（仅本机可用，配对移动端拒绝；须同时提供有效 Git 仓 `workspace`）在源仓同级 `<repo>-worktrees/<slug>` 自动创建独立分支 Worktree 作为本群工作区，并在 `group.workspaceIsolation` 返回摘要。可选 `workspaceIsolationEnabled`（布尔，默认 `false`，仅本机可配且须绑定有效 Git 仓）显式开启统筹群模式，允许成员通过 `group_create_child(workspaceMode="git_worktree")` 拉起隔离开发子群。自发反应和并行反应默认开启。`maxRounds` 省略或显式 null 使用默认 100，整数范围 1..100，越界或非整数返回 `-32602`。 |
| `group.child.create` | `{parentGroupId, sourceMemberId, clientRequestId, members, title?, ownerKind?, workspace?, workspaceIsolation?, maxRounds?}` | `{group, requestId}`（仅本机，配对移动端拒绝）。基于父群指定成员创建关联子群；传 `workspaceIsolation: {mode: "git_worktree", baseRef?, branch?}` 时继承父群 `sourceRoot`（若父群本身为隔离工作区则回溯其源仓，绝不嵌套子目录）在源仓同级 `<repo>-worktrees/<slug>` 创建独立分支 Worktree。 |
| `group.setWorkspace` | `{groupId, workspace}` | `{group}`；切换组的共享工作路径：校验（绝对 / 存在 / 是目录）→ 组上下文生效 → 落库（核对恰好一行）→ **传播到所有在册成员实例** → 重读返回。非法路径 / 单聊 id（指明改用 `session.setWorkspace`）/ 组不存在 ⇒ `-32602`；反应链或任一成员运行中 ⇒ 可归因 busy（不排队、不改值）；活跃隔离工作区群禁止直接换绑（须先回收）；已回收隔离群重新绑定后同事务解除只读限制 |
| `group.workspace.status` | `{groupId}` | 只读查询群级隔离工作区的元数据（`mode`/`state`/`branch`/`baseRef`/`sourceRoot`/`workspacePath`/`reclaimedAt`）与实时 Git 状态（`exists`/`currentBranch`/`ahead`/`behind`/`branchDiffStat`/`dirty`/`dirtyCount`/`dirtyFiles`/`diffStat`），绝不静默执行 `git merge`；目录被外部删除时正常返回 `exists: false`；配对移动端自动剥离主机绝对路径 |
| `group.workspace.merge` | `{groupId, commitMessage?}` | **仅本机**（配对移动端 `-32601`）。校验活跃 `git_worktree`、子群空闲干净且实际分支未漂移、源主仓干净，执行 `git merge --no-ff <branch>` 将隔离分支受控合回源主仓；已并入幂等返回 `alreadyMerged: true`；发生冲突自动执行 `git merge --abort` 恢复主仓干净并返回 `{merged: false, conflicted: true, conflictFiles}` |
| `group.workspace.reclaim` | `{groupId, force?, deleteBranch?, archiveGroup?}` | **仅本机**（配对移动端 `-32601`）。校验群空闲与工作树干净（仅 `force: true` 允许丢弃未提交改动；`archiveGroup: true` 先预检 `archive_ready` 再删目录），执行 `git worktree remove`（或目录已删时 `worktree prune`）并立即落盘 `state = "reclaimed"`（同事务可选归档），可选安全删分支失败时保留分支返回 `branchDeleteWarning`；推送 `group.settings.changed`（联动归档同时推送 `session.list.changed`）；**永久保留全部聊天、工具、摘要与工单原件** |
| `group.update` | `{groupId, reactionsEnabled?, parallelEnabled?, workspaceIsolationEnabled?, maxRounds?, commonNotes?, sharedFragments?, loadWorkspaceInstructions?}` | `{group}`；改组的运行设置（**至少给一个字段**）。`reactionsEnabled` / `parallelEnabled` / `workspaceIsolationEnabled` 必须布尔（`workspaceIsolationEnabled: true` 仅本机可配且须绑定有效 Git 仓，配对移动端拒绝修改）；`maxRounds` 必须是 1..100 的整数或**显式 null**（恢复默认；字段缺席 = 不改）。缺字段 / 类型不对 / 越界 ⇒ `-32602`（指明字段）；组不存在 ⇒ 带 `groupId` 的可归因错误；反应链运行中 ⇒ 可归因 busy（不排队、值不变） |
| `group.step.retry` | `{groupId, stepId, attemptId}` | 继续原成员的暂停步骤，返回最新群反应链快照。重复操作使用同一尝试标识。 |
| `group.step.end` | `{groupId, stepId, attemptId}` | 结束本次纠正并返回最新快照；其他成员的结果保留。 |
| `group.step.skip` | `{groupId, stepId?, memberId?, attemptId?}` | **仅本机**（`device.is_none()`，配对移动端连接拒绝）的高优控制：跳过单个运行中的成员步并立刻返回 `{ok: true, skipped: true, stepId, attemptId, memberId}`，不持锁等待步退出。`stepId` 与 `memberId` 至少传其一（同时传必须指向同一步），可选 `attemptId` 做防过期校验；互相矛盾或指向不同步 ⇒ `-32602`。跳过仅针对目标步。撤销失败且隔离登记成功时，其他并发成员继续。若隔离登记也失败，核心精确终止对应执行的工作并检查旧授权是否已失效。终止成功时仅所属请求报告两项错误，健康成员和其他请求继续。无法持久化安全终止时拒绝旧执行并停止整链。授权清理成功后，该步已认领、尚无 `work_reports` 且没有在途或结果未知审计（`work_audit` 的 `started`/`unknown`）的独占正式工作退回 `state = 'open'` 并使后台作业监听被清理；已发布的公开过程发言与最终回复保留，跳过不改写也不删除公开原件；步骤记 `status = "cancelled"`、`reasonCode = "user_skipped"`（`publicOnly` 白名单放行）。已因自动纠正暂停的步返回引导改用 `group.step.end` 的 `-32602`；跨链重放须精确匹配原 `groupId`、`stepId`、`attemptId` 及跳过记录，返回 `{ok: true, alreadySkipped: true, ...}`；已完成步不被篡改（返回清晰错误）；已归档群被拒绝。绝不设自动硬重试上限 |
| `group.job.kill` | `{groupId, jobId, memberId?}` | **仅本机**（`device.is_none()`，配对移动端连接拒绝 `-32601`，接入回复控制预算）的单作业终止：只受理在途未终态 `kind = "command"` 的后台命令，绝不取消整链或并发成员。首次受理返回 `{ok: true, killing: true, jobId, memberId}`（语义为「已受理终止并通知底层进程树终止」，底层等待上限 5000ms，不虚称进程已同步退出）；作业仍在途且已处于 `OperatorKill`（尚未进入终态收尾）时重复调用幂等返回 `{ok: true, alreadyKilling: true, jobId, memberId}`；按单调状态机 `Running < OperatorKill < Cancel` 绝不让 `OperatorKill` 覆盖 `Cancel`。已取消 / 已进入终态收尾 / 未知 `jobId` / `memberId` 不匹配 / `kind = "video"` 的作业 ⇒ `-32602`；已归档群按 `store::require_active` 拒绝。被终止命令仍记 `status = "killed"` 的取消审计（`ledger::record_tool` 记 `cancelled`、`admission.finish(false)`，绝不伪记为执行成功），仅当实际以 `killed` 结束且持锁复核为 `OperatorKill`（非自然 `done`/`failed`、非整链 `Cancel`、非成员自杀、非授权失效）时在 `job-settled-<jobId>` 私有通知与 `command.settled` 持久化 `reason = "operator_killed"`，并在归属请求存活且授权有效时把成员入队 `job_ready`（仍遵守既有并发 / 忙碌 / `maxRounds` 调度约束） |
| `group.chain` | `{groupId}` | `{groupId, sessionId, status, triggerSeq, rounds, stopReason, error, runningSteps, backgroundJobs, steps}`；当前 / 最近一条链的只读状态。`status ∈ {idle, running, completed, cancelled, failed}`（`idle` = 本进程内还没有链，核心重启后回到它）；`stopReason ∈ {all_passed, round_cap, cancelled, failed, no_members, work_failed, member_failed, user_skipped}`（运行中为 null；`user_skipped` = 活跃步均由用户跳过，不误报 `all_passed`）；`error` 为失败真因：`failed` 时非空且含可归因文本，`completed` / `cancelled` / 运行中为 null；`rounds` 只计反应轮；`runningSteps` 是活跃成员步的实时进度数组（`stepId`/`attemptId`/`memberId`/`memberName`/`startedAt`/`elapsedMs`/`correctionsUsed`/`gatewayAttempts`/脱敏 `lastCorrectionReason`/`canSkip`，以及无正文的 `progressSeq`/`phase`/`phaseLabel`/`activeTool`/`toolCallsCompleted`/`lastActivityAt`；配对移动端一律 `canSkip: false`）；`steps` 是 0..N 条观察数据（**不是第二份消息存储**）；`backgroundJobs` 是在途后台作业的无正文元数据数组（`groupId`/`clientSendId`/`jobId`/`kind`/`memberId`/`memberName`/`startedAt`/`elapsedMs`/`lastOutputAt`/`silentMs`/`stdoutBytes`/`stderrBytes`/`progressSeq`/`canKill`，`startedAt` 自命令启动时刻起算，严禁命令文本、参数、路径或输出正文；配对移动端一律 `canKill: false`） |
| `group.work.list` | `{"groupId": "G"}` | 群工作清单。未归档时按原工作、成员和执行标识重试撤销，故障持续时返回错误，旧授权仍不可用。登记失败后安全终止的工作标为 `failed`，清理后也不会自动重开。公开回复已落库但确认和撤销均失败时，回执保留两项错误，已发布的原件仍保留。整链因无法安全终止而停止时，核心在结算前逐一撤销或停用受影响的授权。解除故障后无需重启，查询清单即可重试。已取消的自动工作保留原取消原因。隔离成功时正常结束保留正式认领，跳过时有汇报或未决审计的工作也不退回。待清理时归档返回 `busy`，已归档查询只读。可附加 `clientSendId` 限定结果。删除前的历史通过 `group.task.get` 查。 |
| `group.work.get` | `{"groupId": "G", "id": "W1"}` | 按工作编号查看负责人、认领版本、历次执行与调用记录。 |
| `group.work.cancel` | `{"groupId": "G", "id": "W1", "requestId": "req1"}` | 应急停止本次执行，保留负责人。重试用原 requestId。 |
| `group.work.resolve` | `{"groupId": "G", "id": "W1", "requestId": "req2"}` | 有待清理记录时返回 `work_cleanup_pending`，先调用 `group.work.list` 清理后重试。核心重启后仅在核对旧操作已停止时解除执行占用，保留任务归属。 |
| `group.work.policy` | `{"groupId": "G"}` | 省略 exemptions 查询，空数组关闭调查豁免，null 恢复继承。 |
| `group.work.trust` | `{"groupId": "G", "binding": "mcp:...", "trusted": false}` | 按 policy 返回的精确绑定设置全应用 MCP 豁免，影响所有继承群。 |
| `group.reading` | `{"groupId": "G", "action": "state\|preview\|enable\|disable\|mode\|get\|generate\|retry", ...}` | 群聊阅读方式与独立摘要管理：`mode` 切 `default`/`all`/`brief`，`enable` 需明确确认发送范围与费用，`get`/`generate`/`retry` 按原发送标识与公开序号读回或重试摘要，不重跑工作。 |
| `group.list` | `{includeArchived?, archivedOnly?}`（可选，同传 `true` 或非布尔 ⇒ `-32602`） | `{groups:[{...session, reactionsEnabled, maxRounds, workspace, busy, runningMemberId, members:[{id,name,template,removedAt,overrides,effective}]}], archivedCount}`；含已移除成员；`maxRounds` 是整数或 null；`workspace` 是组的工作路径设置值（字符串或 null）；`busy` 是布尔、`runningMemberId` 是当前运行成员或 null（成员间隙为 null），供断线重连后恢复「链在跑」。默认只列未归档群，`archivedOnly` 只列已归档群，`includeArchived` 列全部；顶层恒带 `archivedCount`；行内可选 `archivedAt`、`archivedByKind`(`user`\|`caller`)、`archivedById`、`createdByCallerId`、`createdByCallerName`（配对端剥去内部 callerId） |
| `group.delete` | `{groupId}` | `{groupId, deleted:true}`；先停反应链、再取消并销毁成员实例，成员/消息/摘要随外键级联删除 |
| `group.archive` | `{groupId}`（**只接受 groupId**，多余字段不生效） | `{groupId, archived:true, archivedAt, alreadyArchived}`；仅限本机管理入口（配对端 `-32601`）。软归档（方案 A）：从活跃列表隐藏并释放调用者 `activeOwnedGroups` 配额，**不删除任何消息、工作、摘要或历史原件**；已归档时幂等返回 `alreadyArchived:true`；需群空闲（无运行中成员、无暂停步骤、无未结束工作、无活跃委托、无未归档子群），否则拒绝并保持活跃；成功后广播 `session.list.changed` |
| `group.restore` | `{groupId}`（**只接受 groupId**，多余字段不生效） | `{groupId, restored:true, alreadyActive}`；仅限本机管理入口。把已归档群恢复到活跃列表；**不重新授予已撤销调用者的权限**，也不受调用者 `maxActiveGroups` 限制；未归档时幂等返回 `alreadyActive:true` |
| `caller.policy.set` | `{callerId, canCreateGroup?, canArchiveOwnGroup?, maxActiveGroups?, allowedWorkspaces?, allowedTemplates?}` | `{callerId, policy:{canCreateGroup, canArchiveOwnGroup, maxActiveGroups, allowedWorkspaces, allowedTemplates}, activeOwnedGroups}`；仅限本机管理入口（配对端 `-32601`）。**部分更新**：省略字段或**显式 `null` 等同省略**，保留现有策略值；首次配置落默认 `false/false/20/[]/[]`；只有显式 `[]` 才清空白名单；`maxActiveGroups` 必为 `1..=200` 的整数，允许下调到低于当前 `activeOwnedGroups`（仅阻断后续新建，**绝不自动归档已有群**）；`allowedWorkspaces` 存已存在目录的规范路径（剥 `\\?\` 前缀、去重），`allowedTemplates` 必须存在于当前配置；不存在或已撤销的 `callerId` 一律拒绝；`caller.register` 仍零默认权 |
| `group.member.add` | `{groupId, name, templateName, overrides?}` | `{groupId, member}`；重名/空名/未知模板/非法覆盖层都可归因拒绝；`overrides.writablePaths`（`string[] \| null`，仅本机可配）限制 `write_file`/`edit_file` 物理写入白名单（禁止绝对路径与 `..`，支持 `**`/`*` glob） |
| `group.member.remove` | `{groupId, memberId}` | `{groupId, memberId, removed:true}`；先停反应链，再软删（行与历史保留，同名重建是新 id） |
| `group.member.update` | `{groupId, memberId, name?, templateName?, overrides?, clearOverrides?}` | `{groupId, member}`；先停反应链，原地改（id 不变）并重建实例；`overrides.writablePaths` 仅本机可修改/清除，移动端修改其他覆盖字段时须原样保留既有 `writablePaths` |
| `group.send` | `{groupId, speaker?, text?, clientSendId?, attachments?, videoIds?}` | **异步且永不 busy**：`{groupId, sessionId, status, triggerSeq}`。`speaker` **可选**（出现时必须是非空字符串，类型/空串不对 ⇒ `-32602`）：省略 = 开启态纯触发反应链 / 关闭态按用户文本里的 `@mention` 定向。完成同步前置校验与用户消息写入后**立刻**回 `status: started`（`triggerSeq` = 用户消息 seq；`speaker`-only 时为 null）；执行器运行中再发也**照常接受**（入队/被吸收），不会回 `busy`，也不会改写到别人。结果**不带** `steps` / `rounds` / `finalText` / `memberId` —— 链进度查 `group.chain`，终态看 `group.chain.completed` |
| `group.view` | `{groupId, memberId}` | `{groupId, memberId, snapshot\|null}`；只给该成员**本次运行内**最近一次真实发出的快照（**反应轮也算真实发出**；重启后为空） |
| `mcp.register` | `{name, enabled?, command?, args?, cwd?, env?, url?, headers?}` | 本机。替换一条服务配置并等待发现。返回 `{ok, name?, state?, generation?, tools?, saved?, code?, fields?, error?}`，已保存的 `failed` 可经状态查询 |
| `mcp.unregister` | `{name}` | 本机。移除配置与路由，未知名字返回 `ok=false` |
| `mcp.status` | 无 | `{servers: [{name, transport, state, era, protocolVersion, toolCount, lastError, lastConnectedAt}]}`。外部 MCP 服务器状态（change `add-mcp-client`）：`transport` 是 `stdio` 或 `streamable-http`；`state ∈ {disabled, connecting, connected, failed}`（闭集）；`era ∈ {modern, legacy}`（未连接为 null）；`toolCount` 为该服务器当前暴露给模型的工具数（未连接为 0）；`lastError` 为最近一次失败原因或 null；`lastConnectedAt` 为最近成功连接的 ISO-8601 时间或 null。**服务端列表按名字排序**；未配置 `mcp` 块时返回 `{servers: []}`（成功响应，不是错误码）；**只读**：调用不会触发连接或重连 |
| `browser.screenshot` | `{sessionId, groupId?, memberId?, quality?, maxWidth?}` | `{ok:true, image, mime, width, height, byteLength, url, title}`：该会话浏览器**当前页**的 JPEG（`image` = base64，`mime` = `image/jpeg`，`byteLength` = 解码后字节数）。**按浏览器 context 句柄路由**：`groupId`+`memberId` 齐全 ⇒ 核心构造 `groupId::memberId`（群成员句柄），否则 `handle = sessionId`（单聊）；**MUST NOT 把组 id 当成员 context 名**（群成员的 `sessionId` 就是组 id）。`quality`（1–100，省略/越界用配置缺省）与 `maxWidth`（正整数宽上限，只缩不放）省略时取 `browser.screenshot.*` 配置。**不隐式开浏览器会话**：无存活会话（未知/死亡/代次陈旧/从未开过，例如组 context 本身）⇒ 可归因 `-32603`（消息含 handle 与 `no_session` 原因），不返回空图、不偷偷开一张空白页。请求-响应形状，浮窗按 `browser.screenshot.interval_ms` 轮询它（没有新增推送通道） |

手机浏览器用 `/ws?chat=compact` 接收紧凑事件，给 `message.query` 和 `group.view` 传入 `compact: true` 获取同样的历史摘要。工具详情、原图、快照正文与文件预览在查看时读取。[手机本地验收](mobile-web.md)

`group.chain` 的 `steps` 每条：`source ∈ {speaker, mention, reaction}`、
`status ∈ {replied, passed, forced_pass, forced_empty, empty, failed, cancelled}`，另有
`memberId`/`triggerSeq`/`publicSeq`/`finalText`/`error`（终态 `status = "cancelled"` 且
`reasonCode = "user_skipped"` 表示该步已由用户跳过，界面渲染为「已由用户跳过」）—— 它是观察/测试用的结果描述，
**不是第二份消息存储**。状态由**结构化 PASS** 派生：反应轮注入 `group_react
{pass:boolean, message:string}` 终态工具，`pass=true` → `passed`（被点名 → `forced_pass`），
`pass=false` 且 `message` 非空 → `replied`，`pass=false` 且空 `message` → `empty`
（被点名 → `forced_empty`），缺调用 / 参数非法 → `failed`（`missing_group_react` /
`invalid_group_react`，不回退 `[PASS]` 文本匹配）。

> 管理类方法的参数 / 返回细节、以及各管理屏怎么操作，见
> [web 管理屏](web-management.md) 的「管理 RPC 表」。

### 发送回执

客户端每次主动提交生成一个新的 `clientSendId`。连接中断后可用
`send.status` 查询，或使用同一个标识和原载荷重试。标识按会话隔离。复用标识时
更改文本、指定的群成员或单聊附件路径会收到 `-32602`。

回执返回 `sessionId`、`clientSendId` 和 `status`。状态为
`unknown`（尚未接受）、`accepted`（已接受或执行中）、`completed`（执行已结束）、
`failed`（执行失败）或 `interrupted`（核心重启时执行结果不可知）。落库时若产生
用户消息，回执包含 `userSeq`。终态可携带 `result`，其中单聊沿用最终运行结果，
群聊提供执行链的状态、结束原因和错误。取消可通过 `result.status` 识别。
重启后查询或重试中断的标识不会重新执行。

携带标识的发送在既有返回中附带 `receipt`。单聊发送仍可等待最终结果，同时允许
独立查询已接受状态。群发送在入队后返回 `started`，终态随吸收该请求的执行链记录。
群聊纯点名没有用户消息，因此没有 `userSeq`。旧客户端仍可省略标识。

## 事件（服务端 → 客户端 notification）

事件统一是 `agent.event` 通知，参数形状：

```json
{"sessionId": "…", "type": "assistant.chunk", "data": {"text": "…"}}
```

每个事件的 payload 都带 `sessionId` 与 `type`。事件类型与语义复用现有模型，不新造：

- `user.message` / `assistant.message`（`data.isFinal`）
- `assistant.chunk`
- `thinking.delta` / `thinking.block`
- `tool.call` / `tool.result`（`ToolCallActivity.toJson()`：工具名、输入、状态、结果）
- `agent.streaming`、`turn.completed`、`turn.failed`（整轮失败时带可归因 error）。
  **注意**：`turn.completed` 是"本次模型请求结束"（工具轮后面还会再发），
  判"整轮还在生成"要用 `agent.streaming`，不要用 `turn.completed`。
- `context.snapshot`（含窗口、占用拆分 breakdown、**逐条技能失败明细** `skillFailures`）
- `compaction.status`、`session.title`、`agent.metering`

**组成员身份（change `group-reactive-mode`）**：

- **成员运行**产生的事件在 `sessionId` 之外带 `groupId` 与 `memberId`（流式/工具/消息事件都带）；
- **组服务自己写入**的用户消息也发 `user.message`，但只带 `sessionId` + `groupId`，
  **不带 `memberId`**（这条消息没有成员作者，不伪造身份）；标题变化同理由组服务发 `session.title`；
- `group.step.changed` 通知同一群的桌面及已配对客户端重新查询 `group.chain`，读回暂停步骤的最新操作状态。
- `gatewayAttempts` 在内置网关实际派发时增加。等待容量、预检拒绝、参数转换失败、传输创建失败或派发前取消均不计数。外部执行器按成功写入的模型请求计数，恢复连接不计数。
- `group.step.progress` 在成员步启动、阶段切换、非交卷工具开始与结束、发起新网关请求或触发自动纠正时经控制队列广播，payload 为 `{groupId, clientSendId, stepId, attemptId, memberId, memberName, startedAt, elapsedMs, correctionsUsed, gatewayAttempts, lastCorrectionReason, canSkip, progressSeq, phase, phaseLabel, activeTool, toolCallsCompleted, lastActivityAt}`（**无正文**；`lastCorrectionReason` 只取对齐现行错误文案的公有白名单脱敏值，`activeTool` 只取安全工具名字符集，不含参数、路径或正文）。配对移动端连接收到 `canSkip: false`（只可观察，不展示点击必被拒的跳过按钮）；桌面端 Web 订阅它实时展示纠正次数、耗时、当前阶段与工具进度，并提供本机「跳过该成员」入口。
- `group.job.progress` 在后台作业登记、输出字节增长（零延迟响应）、静默期 5 秒节流心跳与终态清除时经控制通道发送预算（`terminal_notification`）广播，payload 为**单作业对象** `{groupId, clientSendId, jobId, kind, memberId, memberName, startedAt, elapsedMs, lastOutputAt, silentMs, stdoutBytes, stderrBytes, progressSeq, canKill}`（终态清除事件另带 `terminal: true`；**无正文**）。配对移动端连接在完整通知与紧凑通知两条路径上均强制 `canKill: false`（只可观察，不展示点击必被拒的「停止命令」按钮）；桌面端 Web 按 `(jobId, progressSeq)` 单调合并（序号更高的快照接管全部字段；同序号只允许撤销 `canKill`，同序或更旧的迟到包不能把已撤销的「停止命令」按钮恢复），折叠与展开过程行都直接展示已耗时与静默时长。
- `group.chain.completed` 在一条链进入终态时发一次，payload 为
  `{status, stopReason, rounds, triggerSeq}`（外层带 `groupId` / `sessionId`）；`steps` **不塞
  进事件**，需要时查 `group.chain`。其余反应链事件仍复用既有类型；
- `forced_pass` / `forced_empty` **不用 `turn.failed`** 表达（它们不是整轮失败），只在
  `group.chain` 的 `steps` 里可观察。

## 测试

> **禁止另行采集对话数据。** 通过现有 CLI 直接核对原群相关成员的真实上下文和已有记录。禁止另设监听、轮询抓取、导出正文、复制数据库或另存快照。截图只核对界面，不能只凭前端消息判定对话过程。

```powershell
# 在仓库根运行 Rust 核心单元测试和 Web 组件测试
cargo test --locked --manifest-path rust/core-host/Cargo.toml --bin aliasagent-core
npm --prefix web test
```

这些检查不代表桌面和移动端已验收。实际操作与界面证据需要在同一环境下分别核对。

## 已知限制

- **未读标记首版不做**：跳底按钮不显示未读数（deliberate 简化，待拍板可加）。
- **头像文件丢失不报错**：模板 / 用户的头像文件被删或移走时，气泡与侧栏直接回落身份图案
  （装饰性资源）；身份图案只由实体 id 决定，会话改名不换脸。
- **断线期间的事件没有重放缓冲**：重连只重拉当前页消息；断线瞬间正在流式的事件不补发
  （核心无事件重放/订阅游标）。已落库的消息会补上。
- **本机回环、无鉴权**：只绑 `127.0.0.1`，本机信任边界内可接受；不要把它暴露到网络。
  **端口从随机变成已知之后，本机恶意网页更容易命中它；而且任何本机进程（包括本机网页）
  都能调 `core.shutdown` 关掉核心。** 这是本版明确披露并接受的边界（要鉴权得另立 change）。
- **固定端口的取舍**：默认端口 `16705` 被别的程序占用时，核心会**可归因失败**（不再
  「总能起来」）；这时改 `core.port` 或用 `--port` 指定另一个端口，也可以用 `--port 0`
  回到随机端口的老形态。
- **配置文件不存在时是空配置启动**：首启向导完成前没有任何模板 / provider，此时发消息
  会失败（可归因）；完成向导后组合根立即同步，不用重启核心。
- **工具库缺失**时，开发版可在仓库根运行 `./scripts/rebuild_sidecar.ps1`，发布版请恢复完整的已校验目录。
- **工作路径是相对路径的基准**。文件工具可直接读写系统账号有权访问的其他本机目录。
  `run_command` 仍以**你自己的权限**执行，可以访问该目录之外的位置，运行后**不可撤销**、
  没有沙箱。工作区只决定相对路径的根与命令的缺省工作目录，不构成权限边界。
  路径指向的目录在**重启后**被删时，核心以可归因错误拒绝该会话 / 成员轮（不静默回落主目录）；
  同进程运行中目录被删则按工具自身的「文件不存在 / 工作目录不存在」如实报错。
- **MCP 没有管理界面**：外部 MCP 服务器的状态看日志（`[MCP] ...`）、聊天里的工具卡片
  （`mcp__` 前缀的真实调用与结果），或调 `mcp.status`。用本机 CLI 注册、注销，或手改配置后重启（见 [MCP 服务器](mcp.md)）。

### 群过程与设置定位

[群过程阅读与 CLI 示例](agent-management-cli.md#群聊里查看协作原文)列出 groupComposer 的 display、clientSendId、expanded、messageSeq 参数。groupSettings、groupChild 和 templateEditor 目录选择仅供本机主动定位。inspect 只核对状态，不返回消息、提示词和密钥。

### 历史分段读取

`core.ping` 返回 `historyChunks: true` 后，桌面、手机和 CLI 可以对 `message.query` 与 `tool.detail` 使用 `bytePaging: true`。普通消息页仍返回 `sessionId`、`messages`、`pageSize`、`prevCursor`、`nextCursor`。核心将消息、工作、活动和跨页修订一起按 JSON 字节数计入帧。缩页后按返回游标继续，不能按本页条数或请求条数推算下一页。旧核心继续使用原参数和可容纳的读取范围。

- `publicOnly: true` 只查公开消息。参与者委托和本地提问都通过回执关联 `clientSendId`，可核对答复的 `presentation.questionSeq`。点查一个已知提问时传 `before: seq+1`、`pageSize: 1` 和 `omitActivity: true`，核对返回序号。普通公开页保留工作和活动摘要。
- `privateMemberId` 限定同一群内一名成员的私有记录，包括已移除成员的历史。使用独立游标，省去群活动与工作，不能与 `publicOnly: true` 同传。
- `compact: true` 提供轻量工具摘要。查看完整内容时，把调用的 `id`、`detailMessageId` 和 `detailRef` 分别作为 `toolCallId`、`messageId` 和 `detailRef` 传给 `tool.detail`，保留会话和成员范围。
- 单条仍超出帧时，响应含 `jsonChunk`、`version`、`offset`、`nextOffset` 和 `totalBytes`。第一段偏移为零，后续沿用原方法和全部参数，另传原 `version` 和 `offset: nextOffset`。核对版本和总长度一致，偏移等于已收 UTF-8 字节数且每次前进。到 `nextOffset: null` 核对总长度，再解析所有 `jsonChunk` 拼成的 JSON。版本变化、归属不符或游标出错应停止，按当前权限从头读取，禁止重跑原工具。

核心按在途字节保留队列，独立预留取消、撤权和终态的通道。持续有写入进展的连接可以继续传输。连接真正停滞或达到在用内存保护时，只关闭受影响的连接。恢复后通过消息游标和原发送标识查询回执，勿重复提交已经受理的工作。

新版 WebSocket 客户端用查询参数 `wire=pieces` 接受分段的长响应。核心按 UTF-8 字符边界切分，每段正文至多 16 KiB，中间段以 `~1` 开头，最后一段以 `~0` 开头。按序拼接去掉前缀的正文再解析，整条仍受 48 MiB 传输保护。心跳等待期间收到有效段会重新计时，长时间收不到一段时按断线恢复。短消息和未协商分段的连接沿用完整 JSON。

## 五层提示词（阶段 O1）

系统提示词由单一事实源按 L0 → L1 → L2 → L3 → L4 拼装：L0 为 `{dataRoot}/AGENTS.md`，L1 为从最近 Git 仓根逐级向下到工作区的 `AGENTS.md`（同级缺失回退 `CLAUDE.md`），L2 为群共享片段（`prompt_group_fragments`，群级有序），L3 为模板/成员快照与公告，L4 为不可覆盖的运行时协议。当 L0+L1 合计超过模型上下文窗口的 10% 时按 UTF-8 边界截断并在元数据标「已截断」。

- `prompt.layers.inspect`：只读检查已存会话的 L0–L4，返回 `layers` 与 `promptLayersHash`（本机回正文与绝对路径；配对移动端只给文件名）。当隔离工作区已回收或目录不存在时，只读诊断优雅降级返回 `L1: skipped (workspace_unavailable)` 并保留 L0/L2/L3/L4 层信息，不再报 `-32602`。
- `prompt.preview`：五层草稿预览（本机可带草稿 `workspace`；配对移动端禁传且响应无主机路径）。
- `group.view` / `group.list` / `group.create` / `group.update`：读回 `promptLayers`（**摘要**：无 `text`、`path` 仅文件名）、`promptLayersHash`、`sharedFragments`、`loadWorkspaceInstructions`。
- `prompt.snapshot` 只冻结 L3；L0/L1/L2/L4 每次装配时现算，不会双份注入。
- 两个 hash 不可互比：`prompt.preview` 的 L4 是 `skipped/runtime_not_applied_in_preview`，而 `prompt.layers.inspect` 的 L4 是真实运行时协议。
- 外部执行器（Codex / Antigravity ACP）跳过 L1 并记 `external_harness_native_discovery`；已复用的既有线程不会被重复插发规则文件。
- `workspace.show` / `workspace.inspect` 新增 `target: "promptLibrary"`（无必填 `id`）。
