## 1. 前置核对（不改产品代码）

- [x] 1.1 逐条核对本 change 要动的挂点并写进执行记录（用符号名，不写行号）：`Agent.toolDefinitions`（`resolve` + `load_skill` 追加）、`Agent._dispatchToolCall` 的 `switch` 与 `default`、`ToolCatalog.resolve` / `nameSet`、`initSearchAndTools` 的同步播种与条件注册、`buildHeadlessCore`、`HeadlessCore.applyConfig` / `stop` / `kCoreRpcMethodNames` / `_registerMethods`、`lib/main.dart` 的 `_initSearchAndTools` / `_applyProviderConfig` / `dispose`。判据：`Docs/MCPDoc.md` 的每个设计依据都能对上其中一处挂点；发现漏挂点先补齐清单再开工。
- [x] 1.2 确认非目标边界并留证：`sidecar/` 一行不改、不加沙箱/审批/确认弹窗、不加 MCP 管理界面、不改 web 配置页、不改 `TODO.md` / `Docs/RoadMap.md` / `CLAUDE.md`。做法：整轮收尾时 `git status --short` 里这三类文件必须为空；`grep -r "sandbox" lib/services/mcp/` 只允许出现在工具说明的告知文字里（如实说明没有沙箱）。失败判据：出现任一越界改动，或把「没有沙箱」写成缺陷/待办。

## 2. 配置模型（纯逻辑，先红后绿）

- [x] 2.1 红：新建 `test/unit/mcp_config_test.dart` 先写断言（此时 `lib/models/mcp_config.dart` 不存在，编译红即预期）：① stdio 项解析出 `command`/`args`/`env`/`cwd` 与传输类型；② HTTP 项解析出 `url`/`headers`；③ 同时给 `command` 与 `url`、两者都不给、服务器名含空格/中文/33 字符、`args` 不是字符串数组、`env` 不是映射 ⇒ 每项都给出「服务器名 + 键 + 原因」的可读失败，且**其它合法项仍然解析成功**；④ 三个超时缺省值等于 `60000` / `120000` / `5000`，写成 `0`、负数、字符串、超出范围 ⇒ 回落缺省并产生一行日志；⑤ `enabled` 缺省 true、`false` 可读；⑥ `McpConfig.isEmpty` 对 null/空 `servers` 为真；⑦ `AppConfig.fromJson` / `toJson` / `copyWith` 保真（含 `env`/`headers`/`enabled`，无内容时不写空块）。失败判据：只断言「能解析」而不断言非法项归因、不断言默认值/回落、或断言读的是测试自己算出的值而不是产品解析结果。
- [x] 2.2 绿：新建 `lib/models/mcp_config.dart`（`McpConfig`、`McpServerConfig`、`McpTransportKind`、缺省/范围常量、解析与校验、可读失败信息），并在 `lib/models/app_config.dart` 加 `mcp` 字段与 `fromJson`/`toJson`/`copyWith` 接线（缺席 = `null`，不写空块）。跑 `flutter test test/unit/mcp_config_test.dart` 全绿。**该文件只放配置键**（协议字段 `jsonrpc`/`method`/`params` 等一律放 `lib/services/mcp/`），否则文档守卫会把协议字段也当成配置键要求写进 `configuration.md`。失败判据：把非法项吞成 `null`（不点名）、把超时回落写进两个不同常量、或 `copyWith` 静默丢块。

## 3. 工具名与 schema 翻译（纯逻辑，先红后绿）

- [x] 3.1 红：新建 `test/unit/mcp_tool_mapping_test.dart` 先写表驱动断言：① 原始名 `echo` ⇒ `mcp__fixture__echo`；② `admin.tools.list`（含点号）⇒ 归一化 + `__h` + 12 位十六进制后缀，且**原始名仍保存在映射里**；③ 120 字符原始名 / 含中文与空格的原始名 ⇒ 公开名总长 ≤128 且稳定（同一输入两次相同）；④ 同一服务器内两个不同原始名归一化后撞名、或响应里出现重复原始名 ⇒ 整代被判冲突并点名两项；⑤ 描述首行是 `MCP tool "<raw>" from server "<server>"`、含告知段（external / no sandbox / no approval / cannot be undone）与服务端描述原文（缺失则无该段）；⑥ `input_schema` 与 `inputSchema` 逐字段相等（嵌套对象/数组/枚举/required 不被改写）；⑦ `inputSchema` 不是对象 ⇒ 该工具被跳过并留点名日志；⑧ 带 `x-mcp-header` 的 HTTP 工具定义 ⇒ 该工具被拒绝并记日志（`x-mcp-header` 未实现镜像，按规范 SHOULD 拒绝）。失败判据：断言里出现写死的工具名清单（会随夹具变化）、只测 happy path、或把「长度 ≤128」写成只测一个短名字。
- [x] 3.2 绿：新建 `lib/services/mcp/mcp_tools.dart`（`publicToolName`、`translateTool`、`composeToolDescription`、`McpToolSet.fromTools` 含重复/冲突检测与稳定排序）。跑 `flutter test test/unit/mcp_tool_mapping_test.dart` 全绿。失败判据：从公开名反解原始名（`tools/call` 必须用原始名）、把归一化做成不可逆且无后缀、或把冲突项静默取一。

## 4. 结果块与错误映射（纯逻辑，先红后绿）

- [x] 4.1 红：新建 `test/unit/mcp_result_mapping_test.dart` 先写断言：① 多个 `text` 块按顺序拼接；② `image` / `audio` 块 ⇒ 含类型、`mimeType`、base64 字节数与「本版不转发」字样的占位行，且结果非空；③ `resource_link` ⇒ 含 `name` 与 `uri`；④ `resource` 带 `text` ⇒ 原文 + 嵌入资源标识，只有 `blob` ⇒ 可见占位行；⑤ 未知 `type` ⇒ 占位行；⑥ `isError:true` ⇒ `{ok:false, error:<文本>}`；⑦ `structuredContent` 在 `content` 为空时变成 JSON 文本；⑧ JSON-RPC 错误 ⇒ 文本含 `code` 与 `message`；⑨ 超时 ⇒ 文本含实际毫秒数与工具名；⑩ `resultType: input_required` ⇒ 明确失败（含「unsupported」类说明），不产出 `inputResponses`。失败判据：任何一类内容块被静默丢弃（结果里既没有内容也没有占位说明），或把 `isError` 当成功。
- [x] 4.2 绿：新建 `lib/services/mcp/mcp_result.dart`（`mapCallResult`、`mapProtocolError`、`callTimeoutMessage`、`unsupportedInputRequiredMessage`），返回与既有工具结果同形的 `{ok, content|error}`。跑 `flutter test test/unit/mcp_result_mapping_test.dart` 全绿。失败判据：为了过测把占位行写成空串、或在 MCP 层就抛异常（`Agent` 会把它包成无原因错误）。

## 5. 会话核心与协议抽象（先红后绿）

- [x] 5.1 红：新建 `test/unit/mcp_connection_test.dart`（用测试自己实现的假 `McpTransport`，不碰真进程/网络）：① 请求 id 从 1 递增且不复用；② 按 id 匹配响应（乱序回来也能对上）；③ 两个并发在途请求各自拿到自己的结果；④ 超时抛可归因错误（含毫秒数）；⑤ 服务器返回 JSON-RPC `error` ⇒ 抛带 `code`/`message` 的错误；⑥ 收到 notification（无 id）不解析成响应、不崩；⑦ `close()` 让在途请求以可归因错误结束（不永远挂起）；⑧ 时代协商：`server/discover` 回 `supportedVersions` ⇒ modern（选到 `2026-07-28`）、回 `-32022` ⇒ modern 并按 `data.supported` 选、回其它错误 ⇒ legacy、**超时无响应 ⇒ 也回退 legacy**；⑨ legacy 路径发出 `initialize` 后发不带 id 的 `notifications/initialized`；⑩ 协商版本不在支持集 ⇒ 失败并同时点名服务端与本端版本；⑪ 探针超时且 `initialize` 也超时 ⇒ 失败且错误里两段原因都在。失败判据：只测「能发能收」、超时用真 `Future.delayed` 长等、或把「无响应」判成失败而不回退 legacy（与规范相反）。
- [x] 5.2 绿：新建 `lib/services/mcp/mcp_transport.dart`（`McpTransport` 抽象：`start`/`send`/`messages`/`close`）与 `lib/services/mcp/mcp_connection.dart`（请求 id、`_meta` 注入、时代判定 `negotiate`、版本集合常量、超时、关闭）。跑 `flutter test test/unit/mcp_connection_test.dart` 全绿。失败判据：把 `_meta` 只加在 `tools/call` 上（modern 每个请求都要带）、或把超时写死成字面量而不读配置。

## 6. stdio 传输（假 MCP server 子进程夹具，integration）

- [x] 6.1 红：新建 `test/integration/fixtures/fake_mcp_server.dart`（不是测试文件，是给测试起子进程用的脚本）：参数 `--era modern|legacy`、`--mode`（`echo` / `paged` / `dup-cursor` / `image` / `tool-error` / `input-required` / `never` / `spawn-child`）、`--pid-file`、`--child-pid-file`、`--tools <n>`。行为：按 era 回 `server/discover`（modern 带 `supportedVersions`，legacy 回 `-32601` 并等 `initialize`）、回 `tools/list`（可分页/重复游标）、回 `tools/call`（按 mode 回 text/image/isError/input_required）、`never` 模式对任何请求不回包、`spawn-child` 模式自己再起一个长睡子进程并把孙 pid 写文件、启动即把自己的 pid 写文件；stderr 写一行可辨认的日志。判据：用手工命令起它能跑通（`dart test/integration/fixtures/fake_mcp_server.dart --era modern --mode echo ...` 后发一行 JSON 能收到响应）。
- [x] 6.2 红：新建 `test/integration/mcp_stdio_client_test.dart`（真子进程、临时目录、不联网）：① 连接后判 modern、`tools/list` 得 2 个工具、`tools/call` 回显；② legacy 模式的连接走 `initialize` 后可用；③ `paged` 模式拼出全部工具；④ `dup-cursor` ⇒ 发现失败点名重复游标；⑤ `tool-error` ⇒ 结果是失败且文本含服务端文本；⑥ `input-required` ⇒ 失败文本说明不支持 MRTR；⑦ `never` ⇒ 探针超时后回退 legacy、`initialize` 也超时 ⇒ 连接失败，错误里两段原因都在（测试注入小超时）；⑧ stderr 那一行进日志（用日志捕获，不靠人看）；⑨ 关闭后 pid 与孙 pid 都不再存活（Windows 用 `Process.run('powershell', ...)` 查 `Get-Process -Id`；非 Windows 用 `kill`；按平台 skip）；⑩ 关闭耗时不超过 `shutdown_timeout_ms` 加余量。**断言前**打印实际收到的消息与进程 pid/退出码（可观察性要求）。失败判据：用 mock 顶替真进程、不断言孙进程、或只看「不抛异常」。
- [x] 6.3 绿：新建 `lib/services/mcp/stdio_transport.dart`：`Process.start`（`runInShell` 在 Windows 为 true、工作目录 `cwd`、环境 = 父环境剔除名字匹配 `KEY|TOKEN|SECRET|PASSWORD` 的变量后合并配置 `env`）、`LineSplitter` 读 stdout、逐行 JSON 解析（坏行记日志丢弃）、`jsonEncode + "\n"` 写 stdin、stderr 逐行转日志、`close()` 按「关 stdin → 等 `shutdown_timeout_ms` → Windows `taskkill /PID <pid> /T /F` / 其它 `kill()`」、`exitCode` 到达后标记断开。跑 6.2 全绿。失败判据：只 `kill()` 不杀进程树（孙进程存活会被 6.2 ⑨ 抓住）、把 stderr 当失败、或把环境清洗做成「整个父环境照搬」。

## 7. Streamable HTTP 传输（本地假服务端，integration）

- [x] 7.1 红：新建 `test/integration/mcp_http_client_test.dart`（真 `HttpServer` 绑 `127.0.0.1:0`）：① modern 响应为 `application/json` ⇒ 能取到结果，且原样断言请求头含 `Accept: application/json, text/event-stream`、`MCP-Protocol-Version`、`Mcp-Method`、`Mcp-Name`；② 响应为 `text/event-stream`（先发一条 notification，再发匹配 id 的 result）⇒ 能取到结果；③ `-32022` + `data.supported` ⇒ 换版本重发；④ `400` 且 body 不是可识别 modern 错误 ⇒ 回退 `initialize` 并带 `Mcp-Session-Id` 到后续请求；⑤ 会话 `404` ⇒ 该次调用失败并标记需重连；⑥ 服务端拖延 ⇒ 超时失败（注入小超时）；⑦ `tools/list` 带 `cursor` 后请求体里有该游标；⑧ `Mcp-Name` 含非 ASCII 时按 `=?base64?...?=` 编码。**断言前**打印收到的请求头与响应体。失败判据：只测 JSON 一种响应、只测 happy path、或不断言必需头。
- [x] 7.2 绿：新建 `lib/services/mcp/http_transport.dart`：`HttpClient`（连接超时用 `connect_timeout_ms`）、POST + 头组装（用户 `headers` 先写、必需头后写并记冲突日志）、按 `content-type` 分派 JSON / SSE、SSE 最小解析（`data:` 累积、空行成条、`:` 注释忽略）、legacy session id 透传、`close()`。跑 7.1 全绿。失败判据：把 SSE 解析写成整包 `split('\n')` 一次性读（流式响应会挂）、或让用户 `headers` 覆盖必需头。

## 8. 发现流程与工具集注册（integration）

- [x] 8.1 红：新建 `test/integration/mcp_discovery_test.dart`（用 6.x 的假 stdio 服务端即可）：① 服务器暴露 3 个工具 ⇒ 注册表得到 3 个 `mcp__fixture__*` 定义、按 `(server, raw)` 排序；② `tools: []` ⇒ 合法，工具数 0、服务器状态 connected；③ 刷新时工具集变化 ⇒ 整代替换（旧名字消失、新名字出现）；④ 刷新失败（`dup-cursor`）⇒ 保留上一代；⑤ 冲突（归一化撞名）⇒ 整代拒绝并点名两项；⑥ 两个服务器各有同名工具 `search` ⇒ 分别注册为两个不同公开名、互不覆盖。失败判据：只断言数量、不断言「旧代消失」与「冲突保留上一代」。
- [x] 8.2 绿：新建 `lib/services/mcp/mcp_manager.dart` 的发现与注册部分（`McpServerRuntime`：连接 + 发现 + 当前工具集 + 状态），注册表以 `publicName → (server, raw)` 暴露只读定义。跑 8.1 全绿。失败判据：把注册表做成「增量添加」（旧工具残留）、或冲突时静默保留一个。

## 9. 管理器生命周期（integration）

- [x] 9.1 红：新建 `test/integration/mcp_lifecycle_test.dart`：① `applyConfig` 首连：一个服务器连上、一个 command 不存在 ⇒ 前者 connected、后者 failed 且 `lastError` 含 command 原文；② 二次 `applyConfig` 只改 A 的 `args` ⇒ A 重连（新 pid）、B 的 pid 不变；③ 删除 A ⇒ A 进程消失、其工具从注册表消失；④ `enabled:false` ⇒ 不启动进程、状态 `disabled`；⑤ `callTool` 在进程被杀后触发一次重连并成功（重连后 `tools/call` 走原始名）；⑥ 重连失败 ⇒ 返回可归因失败（不挂起、不无限重试）；⑦ `closeAll()` ⇒ 所有进程消失、状态全部非 connected；⑧ 关闭期间在途调用以可归因失败结束；⑨ 没有配置 ⇒ 不产生任何进程。失败判据：不断言 pid 变化/消失、或把重连做成后台循环（会有多余次数，测试应断言「只重连一次」）。
- [x] 9.2 绿：完成 `mcp_manager.dart` 的连接管理：按配置 diff（逐字段比较）、并发首连、`ensureConnected` 单次重连 + 刷新发现、`callTool` 路由（含未连接/未知工具的可归因失败）、`statuses`、`closeAll`、`reset`（测试隔离）。跑 9.1 全绿。失败判据：一项变化重连全部服务器、或对可能非幂等的工具自动重发。

## 10. Agent 装配与路由（integration，端到端）

- [x] 10.1 红：新建 `test/integration/mcp_agent_routing_test.dart`（`FakeSidecar` + 真 `Agent` + 真 `McpManager` 指向假 stdio 服务端；`setUp` 清 `ToolCatalog`/manager 单例）：① 模板清单只有 `read_file` ⇒ 请求工具名含 `read_file`、`load_skill`、全部 `mcp__*`，且 `ToolCatalog.nameSet` 不含 `mcp__*`；② 模板里手写 `load_skill` ⇒ 数组里只出现一次；③ 模型 `tool_use` 命中 `mcp__fixture__echo` ⇒ 假服务端收到 `params.name == 'echo'`，工具结果文本等于回显，`tool.result` 事件状态 done，`toolCallsJson` 写回同形；④ 不存在/已移除的名字 ⇒ 结果失败且文本含名字与服务器，不是 `Unknown tool`；⑤ 未配置 MCP ⇒ 工具名集合与改动前逐字一致（对照一份固定期望清单）。失败判据：只测 manager 不测 `Agent`、或断言内部字段而不看实际发出的工具 JSON 与工具结果。
- [x] 10.2 绿：`lib/services/agent.dart`：`toolDefinitions` 追加 `McpManager.instance.toolDefinitions`（在 `load_skill` 之后、排序稳定），`_dispatchToolCall` 在 `switch` 前加 `mcp__` 前缀分支并返回 manager 的结果 JSON；`lib/services/tool_catalog.dart` 只在注释里说明 MCP 工具为何不入目录。跑 10.1 全绿。失败判据：把 MCP 工具塞进 `ToolCatalog`（模板校验会被污染）、或把 `mcp__` 分支放到 `default` 之后。
- [x] 10.3 同批验证生效范围：在 10.1 里补一条——子 agent（`SubagentRunner` 创建的 `Agent`）与群成员 `Agent` 的 `toolDefinitions` 同样含 `mcp__*`（它们共用同一 manager），且群成员的工具过滤仍只按成员覆盖层收紧、不被 MCP 工具绕过。失败判据：只有单聊能看到 MCP 工具，或成员覆盖层的工具子集校验被 MCP 工具打穿。

## 11. 组合根接线（两个入口都生效）

- [x] 11.1 红：新建 `test/integration/mcp_bootstrap_test.dart`（`buildHeadlessCore` + FakeSidecar + 临时配置 + 假 stdio 服务端）：① 门禁不被阻塞——工具就绪 Completer 在 MCP 服务器仍未连上时已完成；② 第一轮请求的工具名不含 `mcp__*`，发现完成后再装配一轮 ⇒ 含；③ `core.stop()` 后假服务端的 pid 不再存活；④ `applyConfig`（相当于 `config.save` 落盘后同步）改一个服务器 ⇒ 该服务器重连、其它不动；⑤ 无 `mcp` 块 ⇒ 不产生进程。同时在既有 `test/integration/startup_tool_readiness_test.dart` 补一条「MCP 慢不挡发送」（与 spec 场景同名）。失败判据：用 `await applyConfig` 把启动拖到超时、或只测 manager 不测组合根。
- [x] 11.2 绿：`lib/core/headless_core.dart`（`buildHeadlessCore` 在工具装配后 `unawaited(McpManager.instance.applyConfig(...))`、`applyConfig` 里同步 `mcp`、`stop()` 里 `closeAll`）与 `lib/main.dart`（`_initSearchAndTools` 之后启动、`_applyProviderConfig` 里同步、`dispose` 里 `closeAll`）。跑 11.1 全绿。失败判据：把 MCP 启动放进 `initSearchAndTools` 的 `await` 链、或退出路径不回收（孙进程孤儿）。

## 12. `mcp.status` RPC

- [x] 12.1 红：新建 `test/integration/mcp_status_rpc_test.dart`（复用既有无头核心 WS 测试骨架）：① 未配置 ⇒ `{servers: []}`；② 三种状态（connected/failed/disabled）⇒ 字段齐全、`toolCount`/`era`/`protocolVersion`/`lastError` 符合 §「要求：MCP 服务器状态 RPC」；③ 两次调用之间没有新进程/重连日志（只读）；④ `kCoreRpcMethodNames` 含 `mcp.status` 且 `_registerMethods` 不抛 `StateError`。失败判据：只断言字段存在而不断言状态语义、或让 `mcp.status` 触发连接。
- [x] 12.2 绿：`lib/core/headless_core.dart` 加 `mcp.status` 到 `kCoreRpcMethodNames` 与 `_registerMethods`，实现只读序列化（按名字排序）。跑 12.1 全绿。失败判据：把 `mcp.status` 实现成「顺便重连」、或在未配置时返回错误码。

## 13. 文档（同 change，含能失败的守卫）

- [x] 13.1 新建 `Docs/user-guide/mcp.md`：六段齐全（是什么 / 在哪里配置 / 怎么配（stdio 与 Streamable HTTP 两个完整 JSON 示例）/ 怎么确认生效（`mcp__` 前缀、工具卡片、`mcp.status`）/ 失败时看到什么 / 已知限制）。必须写明 MCP 工具自动追加、**不能写进模板工具清单**（写了会报未知工具）。已知限制必须含：外部程序执行、工作区边界无效、无沙箱无审批不可撤销、不支持 HTTP+SSE 与 MRTR 与 resources/prompts、不注入 `instructions`、改配置要重启、结果不截断、旧版本保存会丢 `mcp` 块（升级/降级前备份）。判据：文档里不出现任何具体 MCP 工具名当产品自带工具、不描述不存在的管理页面。
- [x] 13.2 改 `Docs/user-guide/configuration.md`：加 `mcp` 块键表（`servers`/`command`/`args`/`env`/`cwd`/`url`/`headers`/`enabled`/`connect_timeout_ms`/`tool_call_timeout_ms`/`shutdown_timeout_ms`，每项默认值与范围）+ 一段 JSON 示例 + 「旧版本保存会丢块，先备份」提示；改 `README.md` 的功能文档索引加 `mcp.md` 一行。**JSON 示例必须把上面每个键都写出来**（守卫只读 ```` ```json ```` 块里的 `"键":` 行，散在表格或正文里的键不算）。
- [x] 13.3 改 `Docs/user-guide/web-core-shim.md`：RPC 表加 `mcp.status` 独立一行（写清返回字段与未配置时为空表），并在已知限制里补一句「MCP 没有管理界面，状态看日志 / 工具卡片 / `mcp.status`」。
- [x] 13.4 红→绿（守卫）：把 `lib/models/mcp_config.dart` 加进 `test/unit/user_docs_test.dart` 的配置解析路径清单；跑 `flutter test test/unit/user_docs_test.dart test/unit/web_core_docs_test.dart`。先见红（文档缺键/缺 RPC 行），补齐 13.1–13.3 后转绿。失败判据：为了过守卫而放宽 `_jsonKeysInFencedBlocks` / 跳过反向检查 / 从清单里删其它文件；正确做法只加新文件与必要的 `_otherCodeNames` 条目（每条都要能在它声称的文件里找到）。

## 14. live（真模型 + 真 MCP 服务端）

- [x] 14.1 红：新建 `integration_test/mcp_live_test.dart`（`@Tags(['live'])` + `library;`）：用一个真实 MCP 服务端（优先 `npx -y @modelcontextprotocol/server-filesystem <临时目录>`，其次 `@modelcontextprotocol/server-everything`）配置成 stdio 服务器，真实模型被要求「用 MCP 工具列出该目录的文件」；断言：实际工具卡片里存在 `mcp__*` 调用且状态 `done`、结果含预置文件名；**断言前** `dumpToolCards` 打印工具名/入参/结果，`try/finally` 里 `captureLiveShot`。前置缺失（无 `npx`、包拉不下来、无完整模型配置）⇒ `markTestSkipped` 并打印现场（不是 fail）。失败判据：用假服务端冒充 live、断言只看最后一句话而没有工具调用现场、或没有截图。
- [x] 14.2 跑 `flutter test --tags live --run-skipped integration_test/mcp_live_test.dart -d windows`，跑完 `read_image` 读 `test/live_visual/mcp_live_*.png` 做视觉验收（工具卡布局正常、结果气泡完整）；失败或跳过都必须如实记录原因。

## 15. 全量验证与收尾

- [x] 15.1 `flutter analyze`：改动文件不得新增问题。
- [x] 15.2 先 `powershell -NoProfile -File scripts\sync_sidecar_dll.ps1`，再 `flutter test`（全量 VM 测试，含 `test/unit`、`test/integration`、`test/widget`）。失败必须逐条归因（不许归为「既有问题」）。
- [x] 15.3 `openspec validate add-mcp-client --type change --strict` 必须 valid；`openspec status --change add-mcp-client --json` 的四个工件全为 `done`。
- [x] 15.4 收尾核对：`git status --short` 证明 `sidecar/`、`TODO.md`、`Docs/RoadMap.md`、`CLAUDE.md`、`web/` 无改动；`git diff --stat` 与实际改动文件清单与本 change 的 proposal/design 一致；把「哪些数字来自配置默认值、哪些来自产品既有常量（`kDefaultCommandTimeoutMs` / `kDefaultCommandMaxTimeoutMs`）、哪些是规范原文」写进执行记录。
- [x] 15.5 重跑文档守卫与 RPC 守卫两条：`flutter test test/unit/user_docs_test.dart test/unit/web_core_docs_test.dart`，贴出实际输出（不是只说通过）。
