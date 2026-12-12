# 无头核心与 web 客户端（完整聊天屏）

> 对应 change：`web-ui-core-shim`（基石）+ `web-chat-screen`（把验证页扩成完整聊天屏：
> 卡片折叠、贴底跟随、跳底按钮、会话虚拟滚动、消息分页、WS 自动重连与心跳）。
> 核心仍是"无头 Dart 进程 + C++ sidecar"，浏览器只是它的前端。

## 这是什么

- **无头 Dart 核心**：复用现有 `lib/services` 业务层与 `dart:ffi` 加载的 C++ `sidecar.dll`，
  不依赖 Flutter 渲染，独立进程运行。
- 同一个回环 HTTP 服务上：
  - `/`：serve `web/` 的构建产物（**完整聊天屏**）；
  - `/ws`：WebSocket + JSON-RPC 2.0 通道（发消息、流式事件、工具事件、会话/消息查询）；
  - 监听端口是**固定且可配**的：优先级 `--port` > 配置 `core.port` > 环境默认值（日常 `16705`，开发 `16706`）；
    `--port 0` 是**核心自己的**调试/测试形态（交回 OS 分配）。Windows 桌面壳会把这套值
    显式传给核心，所以壳导航的地址与核心实际监听的端口必然一致。
- 源码核心默认进入开发环境。传 `--profile daily` 可打开原有的日常配置和会话。每个环境的配置、SQLite、锁和原生日志都归自己的数据根。

## 前置条件

1. **首次启动不再需要先运行 Flutter 应用**：配置文件不存在时核心以**空配置**启动，
   web 页会显示首启向导（填 provider 三要素 → 探测 → 建 general），见
   [web 管理屏](web-management.md) 的「首启向导」。配置文件存在但 JSON 坏掉（malformed）
   时核心仍**可归因失败**（打印「配置文件无法解析」并退出），不会静默当成空配置覆盖它。
2. **源码运行时从仓库根启动**。开发和测试用 `scripts/sync_sidecar_dll.ps1` 发布开发 DLL。完整 Windows 版本从程序目录的清单取核心、Web 和 DLL。
3. web 构建产物存在：

   ```powershell
   cd web
   npm install
   npm run build
   ```

   （产物在 `web/dist/`，默认由核心 serve；也可用 `--web-root` 指到别处。）

## 启动

```powershell
cd <仓库根>
dart run bin/alias_agent_core.dart
```

启动输出回显两类地址：

```
AliasAgent 无头核心已启动
  URL:       http://127.0.0.1:<port>
  WebSocket: ws://127.0.0.1:<port>/ws
```

其中 `http://127.0.0.1:<port>` 的 `<port>` 是**这次实际监听的端口**：默认取配置
`core.port`，没有就取环境默认值（日常 `16705`，开发 `16706`）；`--port <n>` 覆盖它们。端口被占用时核心**可归因失败**
（点名端口 + 给出「改 `core.port` 或用 `--port`」的出路），**不会静默改用别的端口**。

端口的三锚点（优先级从高到低）：

1. `--port <n>` —— 显式参数（`--port 0` = 交回 OS 分配，仅调试/测试用）；
2. `core.port` —— 配置文件里的固定端口（1–65535；缺席 / 非法 ⇒ 回落默认并留一行日志）；
3. 环境默认值（日常 `16705`，开发 `16706`）（具名常量 `kDefaultCorePort`；Windows 桌面壳用自己的 `DefaultCorePort`，
   两处同值且有守卫绑死）。

可选参数：

```text
--port <n>         监听端口（1–65535；0 = 交回 OS 分配，仅调试/测试用）
--profile <name>   选择 daily、dev 或 test（源码默认 dev，发布目录默认 daily）
--data-root <dir>  指定 test 临时目录的绝对父路径，每次运行新建独立子目录
--config <path>    指定配置文件（默认当前环境数据目录中的 config.json）
--lock <path>      指定额外锁文件（核心始终持有当前数据目录中的 core.lock）
--web-root <path>  指定 Web 静态文件目录（源码使用 web/dist，发布壳使用清单中的目录）
-h, --help         显示帮助
```

> 低端口（小于 1024）**只是容易与系统服务相撞、不推荐**：Windows 没有 Unix 式特权端口，
> 绑定低端口不需要提权（本机实测非提权绑定 80 / 1023 均成功）。

## 打开聊天屏

1. 用浏览器打开启动输出里的 `http://127.0.0.1:<port>`。页面标签页图标 = 产品图标
   `favicon.svg`（与桌面壳、Flutter 程序同一图案）。
2. 页面左上角显示「已连接」后，左侧**会话列表常驻**：单聊与群聊混排（群聊行有「群」标记），
   列表来自与 Flutter 共用的数据库；点哪一条就把**主区**切到哪一条会话，列表本身不动。
3. 在底部输入一句话，按 `Enter`（或点「发送」）。页面会显示：
   - 你发的消息；
   - 流式回复（Markdown 渲染）；
   - 连续调用默认收起为一行「执行过程」，留在当时的正文之间。摘要显示当前动作和调用数，有失败时显示失败数。点开可查看各项的工具名、状态、参数和结果。
   - 思考卡片（默认折叠成单行，展开看全文）；
   - 上下文窗口、token 计量；整轮失败 / 技能未生效会有明确提示条。
   输入框里 `Enter` 发送、`Shift+Enter` 换行；输入法还在组词时按 `Enter` 只确认候选，不发送。生成中仍可继续打字，右侧按钮变成「停止」（行为见下面「停止与继续」）。
4. 当前版本**可以在 web 里新建会话**：左侧会话栏标题右侧的 +（还支持改名 / 删除；
   切换模板在单聊输入区的「模板」下拉，见 [web 管理屏](web-management.md)）。数据库里没有任何会话时页面会提示新建一个。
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
（`web/src/tokens.ts`，由 `test/unit/web_chat_docs_test.dart` 与本表绑定，改代码不改文档会红）。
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

同一数据根同一时刻只跑一个核心。无头核心启动时会在当前数据根的 `core.lock`（日常版为 `~/.aliasagent/core.lock`）上取**排他锁文件**。已有一个核心在运行时，
第二个进程会直接失败退出并打印：

```text
已有核心在运行：单实例锁已被占用，本次启动已退出。请先关闭那个无头核心进程，再重新启动。
```

失败发生在打开数据库、创建 sidecar context 之前，不会触碰 DB / spill 目录。

为什么必须是机器守卫而不是只写约定：双开的后果包含数据破坏——dispose_context 会删除
另一进程正在使用的 spill 目录，SQLite 又没有跨进程锁，不止「双写」。Flutter 侧本 change
未加同样的锁，所以**请勿同时运行两个无头核心**；Flutter 应用与一个无头核心同时运行属于
本 change 的灰度共存形态。

## 回退

不启动无头核心即可回到纯 Flutter：不用迁移数据、不用改配置、sidecar 与数据库都是同一份。
浏览器页面只是核心进程的前端，关掉核心进程它就失效——**纯浏览器用法**下没有任何后台常驻
组件；如果你用的是 Windows 桌面壳（`shell/dist/AliasAgent.Desktop.exe`），关窗口只是隐藏到
托盘，壳与核心都还在后台运行，要真退必须用托盘菜单的「退出」（见
[Windows 桌面壳](desktop-shell.md)）。
web 客户端本身是独立子项目，回退到最少形态就是恢复 `web/src/App.tsx` 的上一版（git）。

## 开发期（Vite）与生产的关系

- **生产**：核心 serve `web/dist`，页面与 WebSocket 同源（`/ws`），不需要额外进程。
- **开发**：要热更新时起 Vite：

  ```powershell
  cd web
  $env:VITE_CORE_ORIGIN = "http://127.0.0.1:<port>"   # 用核心启动时回显的实际 URL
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
| `prompt.preview` | `promptComposition?`、系统提示词、可选本次说明与工具 | `{rendered, segments, missingCapabilities}` |
| `prompt.snapshot` | `sessionId` | `{snapshot: {rendered, segments, …} 或 null}` |
| `core.shutdown` | 无 | `{ok: true}`。**先回包、再停机**：服务端先把这条响应刷出、关掉这条连接，然后断开客户端、关服务器、销毁 Agent、关数据库、释放单实例锁。任何本机进程（含本机网页）都能调用它关停核心——这是本机回环无鉴权服务的已知边界，见「已知限制」。停机期间若销毁 Agent / 关库出错，告警进停机报告并写日志，进程以非 0 码（3）退出 |
| `debug.stall` | `{seconds}` | `{ok: true, stalledSeconds}`。**故障注入**：让核心主 isolate 用 `sleep()` 同步阻塞指定秒数（复现「进程活着但事件循环不工作」的现场，用于假死探测与证据阶梯的演练/验收）。seconds 必须是正整数。**只由配置键 `core.debug_hooks=true` 打开**（默认 false，生产不要打开）；未打开时返回可归因 `-32602`（消息点名要开的键），核心行为不受影响。阻塞期间本方法**不会**回包（这正是要复现的现象），响应在阻塞结束后才发出 |
| `session.list` | 无 | `{sessions: [{id,title,agentType,parentSessionId,createdAt,updatedAt,kind,overrides,reactionsEnabled,maxRounds,workspace}]}`（只含顶层会话，按最近更新倒序）；「kind」 为 「single」 / 「group」，客户端据此分流到聊天屏或组视图；`reactionsEnabled` 组与单会话都写（客户端只对组使用）；`workspace` 是该会话的工作路径设置值（字符串或 null，null = 未设置、用缺省主目录） |
| `session.imageCapability` | `sessionId` | `{templateName, imagesSupported}`，读取单聊有效的图片输入能力。未创建实例时按当前模板和实例覆盖解析。 |
| `session.create` | `{title?, agentType?, workspace?}` | `{session}`；`agentType` 必须是已存在的模板；`workspace` 可选：给了就**先校验再落库**（绝对路径 / 存在 / 是目录），非法 ⇒ `-32602` 且**不建会话行**；只有空白 = 省略（写 NULL、用缺省） |
| `session.setWorkspace` | `{sessionId, workspace}` | `{session}`；单聊专用。校验 → 有在册实例则同步切该实例上下文 → 落库（核对恰好一行）→ 重读返回。非法路径 / 组会话（指明改用 `group.setWorkspace`）/ 会话不存在 ⇒ `-32602`；实例流式中 / 替换模板中 / 删除中 ⇒ 可归因 busy（不排队、不改值）。失败时数据库与运行上下文都不变 |
| `workspace.listDirs` | `{path?}` | `{path, parent, directories:[{name,path}], exists, isDirectory}`；**文件夹选择框的数据源**。`path` 省略 / 只有空白 ⇒ 起点是**应用主目录**；只列**子目录**（不含文件），按名字排序；`parent` 是上级绝对路径（POSIX 根 / UNC 共享根时为空，界面据此禁用「上级」）；`path` 为 `"@drives"` ⇒ Windows「此电脑」虚拟根：`directories` 是本机盘符（`name` 如 `C:`、`path` 如 `C:\`），`parent` 为 null、`isDirectory` 为 false（不是真实目录、不可被选成工作路径）；Windows 盘符根（`C:\`）的 `parent` 是 `"@drives"`（「上级」可回「此电脑」切换其它盘），POSIX 调 `"@drives"` ⇒ 可归因 `-32602`；不合法路径（不存在 / 是文件 / 相对路径 / 类型不对）⇒ `-32602`（消息含该路径与原因），**不静默返回空列表**；文件夹选择框的地址栏跳转也走它校验（合法才导航） |
| `session.delete` | `{sessionId}` | `{sessionId, deleted}`；删除进行中的切换被拒（阶段 deleting） |
| `session.rename` | `{sessionId, title}` | `{session}`；不存在的会话 → 可归因 `-32602` |
| `workspace.show` | `{target:"mobileAccess"}` 或 `{target:"session"/"group", id}` | `{requested:true}`。仅向连接同一核心的本机客户端发送同名通知。移动端无法调用此方法，也不接收此通知。会话或群不存在、类型错误时返回 `-32602`。返回值仅表示已发出请求。 |
| `session.switchTemplate` | `{sessionId, templateName}` | `{sessionId, agentType, templateName}`；失败消息含阶段与候选名 |
| `message.query` | `{sessionId, pageSize, anchor?, cursor?, before?}` | `{sessionId,pageSize,messages,nextCursor,prevCursor}`。`pageSize` **请求方必填且为正整数**，缺参/非法返回 `-32602`；核心不提供默认页大小，也不发明上限。`anchor`：`tail`（缺省，取**最新一页**）或 `head`（从最旧开始）；`cursor` = 上一页的 `nextCursor`（前向，seq 升序）；`before` = 上一页的 `prevCursor`（反向，取更早一页）；`cursor` 与 `before` 不能同时出现。`prevCursor` 是本页首条 seq（没有更早页时为 null）。 |
| `agent.send` | `{sessionId, text, attachments?, clientSendId?, expectImagesSupported?}` | `{sessionId,status,finalText,error,metering}`；有附件时可传预检确认的布尔值。若实例能力已变化，核心在受理前拒绝。 |
| `send.status` | `{sessionId, clientSendId}` | 查询持久化发送回执，群聊使用群会话 ID。 |
| `group.task.get` | `{groupId, clientSendId, cursor?, pageSize?}` | 只读查询一次派工。首页含状态、停止原因、证据完整性和公开证据。按 nextCursor 继续翻页，pageSize 为 1..100。重试后返回最新任务结论和历次步骤，send.status 保留原回执。 |
| `tool.detail` | `{sessionId, memberId?, toolCallId, messageId?, detailRef}` | 按消息或活动标识与版本读取完整工具内容，群私有活动须提供对应成员。 |
| `context.detail` | `{sessionId, memberId?, capturedAt}` | 按查看范围读取该时间的实际上下文，已被替换的快照返回明确错误。 |
| `agent.cancel` | `{sessionId, memberId?}` | `{sessionId,cancelled,reason?,memberId?,groupId?,reactionChainStopped?}`。单会话按实例表；**组会话按组路由**：链运行中停整条反应链并回 `reactionChainStopped: true`（带当前成员）；带 `memberId` 且该成员**在链里排队未轮到** ⇒ 停链但 `cancelled:false`（不谎报）；带 `memberId` 且该成员既不在链里也没在运行 ⇒ 「当前没有在运行」，链继续；组内没有成员在运行时说明「该组当前没有成员在运行」（不是"查不到实例"）。 |
| `config.get` | 无 | `{missing, configPath, providers, agentTypes, tools, profile, browser}`；**api_key 不回显**（只给 hasApiKey）；`profile` = `{avatarPath, userId, identitySeed}`（`identitySeed` 是读取期派生值，不写回配置）；`browser` = `{screenshot: {quality, maxWidth, intervalMs}}`（生效的截图配置，浮窗据此定轮询间隔；写路径仍是 `config.json` 本体） |
| `config.save` | `{providers}` | `{config}`；整份 provider 表（没提交的现存 provider = 删除），支持 `rename_from` 改名级联与向导写目录 |
| `profile.save` | `{avatarPath}` | `{profile}`；`avatarPath` **必填字符串**：`''` = 清除用户头像、非空 = 设为附件目录内真实存在的文件；省略 / null / 其它类型 ⇒ `-32602`；整份配置写回，不参与运行中 Agent 装配 |
| `imageGeneration.setDefault` | `{target: {provider_id, model, source} 或 null}`；source 取 catalog/manual | `{target}`，保存下一次生图调用的全局默认 |
| `generatedImage.read` | `{sessionId, attachmentId, memberId?, publicSeq?}` | 按会话、成员视图或公开消息读取生成图片，成员视图与公开消息参数互斥 |
| `reference.preview` | `{sessionId, seq, target, memberId?}` | 按已保存消息中的引用读取工作区文件或该消息关联的受控附件。返回 `{path, kind, content, line, truncated}`。读取上限为 2 MiB，截断的 HTML 以源码展示。 |
| `provider.probe` | `{providerName}` | 探测报告（新增/更新/移除/丢弃 + `discovered_at`），成功写回目录 |
| `provider.probeFetch` | `{providerName?, baseUrl, apiKey}` | 探测结果，**只探测不写盘**（首启向导用） |
| `template.list` | `{includeLocalCodex?}` | `{templates, tools, toolGroups, providers, defaultTools, thinkingEfforts, allowedModalities, effectiveNote, executionTargets, fields, localCodex?}` |
| `template.save` | `{originalName?, name, provider, model, thinkingEffort, systemPrompt, tools, maxContextTokens, inputModalities, compactionThresholdPercent?, compactionWaitThresholdPercent?, avatarPath?, imageGenerationModel?}` | `{template, created}`；校验失败可归因（含字段名）；`avatarPath` 三态：省略 / null = 不改、`''` = 清除、非空 = 附件目录内的真实文件（类型错 / 越界 / 不存在 / 目录 ⇒ `-32602`） |
| `template.patch` | `{name, changes}`，只提交要改的 `template.save` 字段 | `{template, created: false}` |
| `template.derive` | `{source, name, changes}`，复制源模板后应用修改 | `{template, created: true}` |
| `template.delete` | `{templateName}` | `{templateName, deleted}`；general 不可删、被会话引用拒删（名单在错误里） |
| `attachment.upload` | `{filename, base64}` | `{path, bytes, format, mediaType, width, height}`；单张上限与文件头魔数校验见管理屏文档 |
| `attachment.read` | `{path}` | `{path, bytes, base64, mediaType}`；只读附件目录内文件 |
| `group.create` | `{title?, workspace?, reactionsEnabled?, maxRounds?}` | `{group}`；建组并建立组上下文（「workspace」 缺省 = 产品既有缺省工作区）；给了 `workspace` 时**先校验再落库**（重启后保留），只有空白 = 省略；`reactionsEnabled` 省略 = 新建组**开启**自发反应（取布尔 true），显式 false 落 0；`maxRounds` 省略 / 显式 null = 产品默认 8，范围 1..50，越界 / 非整数 ⇒ `-32602` |
| `group.setWorkspace` | `{groupId, workspace}` | `{group}`；切换组的共享工作路径：校验（绝对 / 存在 / 是目录）→ 组上下文生效 → 落库（核对恰好一行）→ **传播到所有在册成员实例** → 重读返回。非法路径 / 单聊 id（指明改用 `session.setWorkspace`）/ 组不存在 ⇒ `-32602`；反应链或任一成员运行中 ⇒ 可归因 busy（不排队、不改值）；成员实例即时更新失败 ⇒ 可归因错误并点名成员（组与库已切换，成员轮开始会对齐） |
| `group.update` | `{groupId, reactionsEnabled?, maxRounds?}` | `{group}`；改组的运行设置（**至少给一个字段**）。`reactionsEnabled` 必须布尔；`maxRounds` 必须是 1..50 的整数或**显式 null**（恢复默认；字段缺席 = 不改）。缺字段 / 类型不对 / 越界 ⇒ `-32602`（指明字段）；组不存在 ⇒ 带 `groupId` 的可归因错误；反应链运行中 ⇒ 可归因 busy（不排队、值不变） |
| `group.step.retry` | `{groupId, stepId, attemptId}` | 继续原成员的暂停步骤，返回最新群反应链快照。重复操作使用同一尝试标识。 |
| `group.step.end` | `{groupId, stepId, attemptId}` | 结束本次纠正并返回最新快照；其他成员的结果保留。 |
| `group.chain` | `{groupId}` | `{groupId, sessionId, status, triggerSeq, rounds, stopReason, error, steps}`；当前 / 最近一条链的只读状态。`status ∈ {idle, running, completed, cancelled, failed}`（`idle` = 本进程内还没有链，核心重启后回到它）；`stopReason ∈ {all_passed, round_cap, cancelled, failed, no_members}`（运行中为 null）；`error` 为失败真因：`failed` 时非空且含可归因文本，`completed` / `cancelled` / 运行中为 null；`rounds` 只计反应轮；`steps` 是 0..N 条观察数据（**不是第二份消息存储**） |
| `group.list` | 无 | `{groups:[{...session, reactionsEnabled, maxRounds, workspace, busy, runningMemberId, members:[{id,name,template,removedAt,overrides,effective}]}]}`；含已移除成员；`maxRounds` 是整数或 null；`workspace` 是组的工作路径设置值（字符串或 null）；`busy` 是布尔、`runningMemberId` 是当前运行成员或 null（成员间隙为 null），供断线重连后恢复「链在跑」 |
| `group.delete` | `{groupId}` | `{groupId, deleted:true}`；先停反应链、再取消并销毁成员实例，成员/消息/摘要随外键级联删除 |
| `group.member.add` | `{groupId, name, templateName, overrides?}` | `{groupId, member}`；重名/空名/未知模板/非法覆盖层都可归因拒绝 |
| `group.member.remove` | `{groupId, memberId}` | `{groupId, memberId, removed:true}`；先停反应链，再软删（行与历史保留，同名重建是新 id） |
| `group.member.update` | `{groupId, memberId, name?, templateName?, overrides?, clearOverrides?}` | `{groupId, member}`；先停反应链，原地改（id 不变）并重建实例 |
| `group.send` | `{groupId, speaker?, text?, clientSendId?}` | **异步且永不 busy**：`{groupId, sessionId, status, triggerSeq}`。`speaker` **可选**（出现时必须是非空字符串，类型/空串不对 ⇒ `-32602`）：省略 = 开启态纯触发反应链 / 关闭态按用户文本里的 `@mention` 定向。完成同步前置校验与用户消息写入后**立刻**回 `status: started`（`triggerSeq` = 用户消息 seq；`speaker`-only 时为 null）；执行器运行中再发也**照常接受**（入队/被吸收），不会回 `busy`，也不会改写到别人。结果**不带** `steps` / `rounds` / `finalText` / `memberId` —— 链进度查 `group.chain`，终态看 `group.chain.completed` |
| `group.view` | `{groupId, memberId}` | `{groupId, memberId, snapshot\|null}`；只给该成员**本次运行内**最近一次真实发出的快照（**反应轮也算真实发出**；重启后为空） |
| `mcp.status` | 无 | `{servers: [{name, transport, state, era, protocolVersion, toolCount, lastError, lastConnectedAt}]}`。外部 MCP 服务器状态（change `add-mcp-client`）：`transport` 是 `stdio` 或 `streamable-http`；`state ∈ {disabled, connecting, connected, failed}`（闭集）；`era ∈ {modern, legacy}`（未连接为 null）；`toolCount` 为该服务器当前暴露给模型的工具数（未连接为 0）；`lastError` 为最近一次失败原因或 null；`lastConnectedAt` 为最近成功连接的 ISO-8601 时间或 null。**服务端列表按名字排序**；未配置 `mcp` 块时返回 `{servers: []}`（成功响应，不是错误码）；**只读**：调用不会触发连接或重连 |
| `browser.screenshot` | `{sessionId, groupId?, memberId?, quality?, maxWidth?}` | `{ok:true, image, mime, width, height, byteLength, url, title}`：该会话浏览器**当前页**的 JPEG（`image` = base64，`mime` = `image/jpeg`，`byteLength` = 解码后字节数）。**按浏览器 context 句柄路由**：`groupId`+`memberId` 齐全 ⇒ 核心构造 `groupId::memberId`（群成员句柄），否则 `handle = sessionId`（单聊）；**MUST NOT 把组 id 当成员 context 名**（群成员的 `sessionId` 就是组 id）。`quality`（1–100，省略/越界用配置缺省）与 `maxWidth`（正整数宽上限，只缩不放）省略时取 `browser.screenshot.*` 配置。**不隐式开浏览器会话**：无存活会话（未知/死亡/代次陈旧/从未开过，例如组 context 本身）⇒ 可归因 `-32603`（消息含 handle 与 `no_session` 原因），不返回空图、不偷偷开一张空白页。请求-响应形状，浮窗按 `browser.screenshot.interval_ms` 轮询它（没有新增推送通道） |

手机浏览器用 `/ws?chat=compact` 接收紧凑事件，给 `message.query` 和 `group.view` 传入 `compact: true` 获取同样的历史摘要。工具详情、原图、快照正文与文件预览在查看时读取。[手机本地验收](mobile-web.md)

`group.chain` 的 `steps` 每条：`source ∈ {speaker, mention, reaction}`、
`status ∈ {replied, passed, forced_pass, forced_empty, empty, failed, cancelled}`，另有
`memberId`/`triggerSeq`/`publicSeq`/`finalText`/`error` —— 它是观察/测试用的结果描述，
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
- `group.chain.completed` 在一条链进入终态时发一次，payload 为
  `{status, stopReason, rounds, triggerSeq}`（外层带 `groupId` / `sessionId`）；`steps` **不塞
  进事件**，需要时查 `group.chain`。其余反应链事件仍复用既有类型；
- `forced_pass` / `forced_empty` **不用 `turn.failed`** 表达（它们不是整轮失败），只在
  `group.chain` 的 `steps` 里可观察。

## 测试

```powershell
# 核心侧：通道 / 组合根 / 分页（含尾锚与反向游标）/ 静态服务（假 sidecar + 临时数据库）
flutter test test/integration/web_core_rpc_test.dart

# 文档守卫（参数表与 web/src/tokens.ts 绑定、RPC 表、feedback 状态）
flutter test test/unit/web_chat_docs_test.dart

# web 客户端：纯逻辑 vitest + 布局/滚动 puppeteer 真实渲染
cd web
npm run test:all

# 真实模型 + 无头 Edge 的端到端（无窗口；截图在 test/live_visual/web_core_shim_live.png）
flutter test --tags live --run-skipped test/live/web_core_shim_live_test.dart

# 工作路径（change `custom-workspace`）：纯逻辑 / 上下文注入 / 持久化 / RPC / 组切换
flutter test test/unit/workspace_paths_test.dart
flutter test test/integration/workspace_prompt_test.dart
flutter test test/integration/workspace_persistence_test.dart
flutter test test/integration/group_workspace_test.dart
flutter test test/integration/web_core_rpc_test.dart

# 文件夹选择框（返工任务）：列目录纯逻辑 + 浏览 / 上级 / 多盘「此电脑」/ 选择 / 失败态 / 层级 / 固定高度不跳变 / 可编辑地址栏同步与跳转（假核心 + 无头浏览器）
cd web && npm test && node e2e/group.mjs
```

`integration_test/web_core_shim_live_test.dart` 是规范的 live 入口；但 `flutter test` 会把
`integration_test/` 下的文件一律当设备测试（要求 `-d` 并会起应用窗口），所以本机无窗口
跑法用 `test/live/` 下的镜像入口跑同一个 suite（测试本体只有一份）。

`npm run test:all` = `vitest run`（纯逻辑：渲染归一/去重、流式语义、分页请求形状、
重连状态机、tokens 一致性）→ `vite build --config vite.harness.config.ts`（测试 harness）
→ `node e2e/layout.mjs`（puppeteer + 本机 headless Edge：折叠单行 24px、贴底跟随、
上翻不打扰、跳底三态、会话/消息虚拟化、上翻加载位置不跳）。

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
- **发送路径仍全量载入历史**：`Agent.restore` 现有行为不变；分页只落在
  `message.query` 读路径（SQL 层 `limit`），「核心进程内存只留活跃投影」是后续规模优化
  的目标，不是本 change 的承诺。
- **粘贴网址缺陷（F-001）不在本入口**：那是 Flutter 输入框的问题，web 客户端不受影响，
  Flutter 侧另立项。
- **存量缺陷随入口继承**（本 change 不修）：50 轮工具上限触发时静默、摘要标记 `xN` 从不
  替换真实条数、L2 容量丢弃无日志；已确认缺陷见 `Docs/known-bugs.md`。本入口至少不更盲：
  技能失败明细随快照逐条推送，整轮 failed 会推 `turn.failed`。
- **sidecar 依赖 CWD**：裸名字加载，必须在仓库根启动（或把 DLL 放到加载路径）。
- **工作路径是「默认根 + 软围栏」，不是沙箱**：文件工具按它判越界（越界会被拒绝），但
  `run_command` 仍以**你自己的权限**执行，可以访问该目录之外的位置，运行后**不可撤销**、
  没有沙箱。工作区只决定相对路径的根与命令的缺省工作目录，不构成权限边界。
  路径指向的目录在**重启后**被删时，核心以可归因错误拒绝该会话 / 成员轮（不静默回落主目录）；
  同进程运行中目录被删则按工具自身的「文件不存在 / 工作目录不存在」如实报错。
- **Flutter 侧未取同一把锁**：双开由「只启动一个核心」的约定约束，见上文。
- **MCP 没有管理界面**：外部 MCP 服务器的状态看日志（`[MCP] ...`）、聊天里的工具卡片
  （`mcp__` 前缀的真实调用与结果），或调 `mcp.status`。配置只能手改 `config.json` 的
  `mcp` 块并重启；本版不做管理页（见 [MCP 服务器](mcp.md)）。
