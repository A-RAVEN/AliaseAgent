## Context

**产品现状（读代码所得，均用符号名、不用行号）**

- 工具定义只有一个来源：`lib/services/tool_bootstrap.dart` 的 `initSearchAndTools()`（基础工具表 + 浏览器四件套/搜索工具的条件注册 + `load_skill` 定义常量），写进唯一目录 `ToolCatalog`（`lib/services/tool_catalog.dart`）。
- 每次模型请求的工具清单由 `Agent.toolDefinitions`（`lib/services/agent.dart`）组装：`ToolCatalog.instance.resolve(config.tools)`（模板清单，未知名字抛 `UnknownToolsException`）+ **无条件追加** `kLoadSkillToolDefinition`。这条「全局追加、不进模板、不进目录」的先例就是本次 MCP 工具要走的同一条路。
- 工具派发在 `Agent._dispatchToolCall`（`name` 的 `switch`）：每条分支要么调 sidecar（`read_file`…`read_image`、搜索/浏览器/命令/技能），要么纯 Dart（`get_current_time`、`spawn_subagent`），`default` 返回 `Unknown tool`。**没有**任何「外部工具」层。
- 两个组合根都走同一套：Flutter 的 `lib/main.dart`（`_initSearchAndTools`、`AgentFactory`、`_applyProviderConfig`）与无头核心 `lib/core/headless_core.dart`（`buildHeadlessCore`、`HeadlessCore.applyConfig`、`stop`、`kCoreRpcMethodNames`）。**放 Dart 核心 = 两端同时生效。**
- 模型端点侧无解：DeepSeek 的 Anthropic 兼容端点忽略 `mcp_servers`、不支持 `mcp_tool_use`/`mcp_tool_result`（`Docs/DeepSeekAPIDoc.md` 兼容表与内容块表）。工具名硬限 `^[a-zA-Z0-9_-]{1,128}$`（`Docs/AnthropicAPIDoc.md` 的 tools 字段表）。
- 已有同类先例可抄的「外部能力」：技能目录（`SkillCatalogService`，全局生效、启动扫描、逐条失败提示）、搜索 provider（配置驱动、条件注册）、spawn_subagent（子运行、失败可归因）。

**协议事实（本次新抓，落成 `Docs/MCPDoc.md`）**

- 规范最新修订是 `2026-07-28`，它**删掉了 `initialize` 握手**、改成逐请求 `_meta` 携带版本/能力，并新增 `server/discover`；`<= 2025-11-25` 是 legacy（详见 `Docs/MCPDoc.md` §1、§2、§4）。
- 客户端要同时跟两种服务端打交道，规范给出了 **dual-era** 判定规则与兼容矩阵（`MCPDoc.md` §1、§3.1、§3.2）。
- 传输只有两种：stdio（换行分隔 JSON-RPC）与 Streamable HTTP（单端点 POST，JSON 或 SSE 响应）；HTTP+SSE 传输已弃用（`MCPDoc.md` §3）。
- 工具：`tools/list`（游标分页）/ `tools/call`（content 块 + `isError` + `structuredContent`）；聚合客户端 SHOULD 用服务端标识做前缀消歧，`serverInfo.name` 不可靠（`MCPDoc.md` §5）。
- **任务简述里写的「连接 + initialize 握手 + tools/list」是 legacy 时代的形态**；规范最新版已无握手。本设计按规范做双时代，legacy 回退仍走 `initialize`，所以那句话在新旧两种服务端上都成立。

**参照实现（DSH，本机只读包，不是协议事实源）**

- `@deepseek-ai/dsh-mcp-client`：每服务器一条配置（`serverName`/`transport`/`command,args,env,cwd`/`url,headers`/`toolCallTimeoutMs`/`reconnect.*`）；公开名 `mcp__<serverName>__<rawName>`；命名是纯函数、损失性归一化追加 12 位 SHA-256；原始名是唯一线上名；「整代或全无」的换代替换；启动不阻塞 harness（`failOnStartupError` 缺省 false）；断线自动重连（指数退避 + 连续失败次数上限）；服务器 instructions 进系统提示词；图片按能力桥接，音频/嵌入资源给诊断文本。
- 本次**照抄它不依赖数字的部分**（命名形状、原始名唯一、整代替换、超时配置化），**不照抄**它的重连退避/次数常量（本产品禁无出处数字，改为按需重连）、instructions 注入（v1 不做）与自动重试。

## Goals / Non-Goals

**Goals**

1. 用户只在 `config.json` 写 `mcp.servers`，重启后模型就能调用外部 MCP 工具；工具名、描述、`inputSchema` 尽量保真。
2. 连接、发现、调用、结果回喂全程在 AliasAgent 侧完成；模型端点无需任何 MCP 能力。
3. 失败全部可见且可归因（哪个服务器、哪个工具、什么原因、多久超时），进程不残留。
4. 纯逻辑与协议层都能在无真实服务端的情况下测（假 server 夹具），真服务端另走 live。
5. 与既有工具装配、模板、群聊、子 agent、压缩路径**零行为回归**（无 `mcp` 块时逐字不变）。

**Non-Goals**

- 不做 MCP 管理界面（见 D8）、不做 HTTP+SSE 旧传输、不做 resources/prompts/listChanged 订阅、不做 MRTR/elicitation/sampling/roots、不做 OAuth 授权流程、不把服务器 `instructions` 注入系统提示词、不把 base64 图片转成模型图片块、不做自动重连退避与自动重试、不做沙箱/审批/危险操作确认（零审批口径，`Docs/rejected-approaches.md` 24/25）。

## Decisions

### D1 挂载层：Dart 核心（不是 C++ sidecar，不是端点能力）

MCP 客户端（配置解析、传输、时代判定、发现、路由、进程回收）全部放在 Dart 核心的 `lib/models/mcp_config.dart` 与 `lib/services/mcp/**`。

- **为什么不是 C++ sidecar**：工具定义与派发都在 Dart（`tool_bootstrap` / `Agent.toolDefinitions` / `_dispatchToolCall`），sidecar 只提供具体工具的实现。放 C++ 要把 JSON-RPC 会话、子进程、HTTP 都搬过去，并扩大 FFI 导出面（Dart 侧要新增导出与桥方法），换不来任何收益；而且 Flutter 与无头核心已经共用同一套 Dart 装配。
- **为什么不是端点**：`Docs/DeepSeekAPIDoc.md` 明确忽略 `mcp_servers`、不支持 `mcp_*` 内容块 —— 端点路线不存在。
- **为什么不是 web/TS**：界面进程不持有模型请求；核心断开时 web 只是显示层。
- 备选：引入 Dart MCP SDK（`dart_mcp` 0.5.2 等）。**否决**：其发布（2026-06-29）早于 `2026-07-28` 修订，是否支持 modern 时代**未核实**（`MCPDoc.md` §7），而 dual-era 正是本设计的主干；引入依赖后仍要自己写传输与进程管理，收益不成立。

### D2 配置：顶层可选 `mcp` 块

```jsonc
"mcp": {
  "servers": {
    "filesystem": { "command": "npx", "args": ["-y", "@modelcontextprotocol/server-filesystem", "E:\\work"],
                    "env": {"EXPLICIT_KEY": "..."}, "cwd": "E:\\work", "enabled": true },
    "remote":     { "url": "https://example.com/mcp", "headers": {"Authorization": "Bearer ..."} }
  },
  "connect_timeout_ms": 60000,
  "tool_call_timeout_ms": 120000,
  "shutdown_timeout_ms": 5000
}
```

- 解析落在 `lib/models/mcp_config.dart`（`McpConfig` / `McpServerConfig` / `McpTransportKind`），`AppConfig` 持 `McpConfig? mcp`，`fromJson`/`toJson`/`copyWith` 与 `spill`/`tool`/`core`/`profile` 块同形（缺席 = null，`toJson` 只在非空时写回）。
- **传输由字段推断**：有 `url` ⇒ Streamable HTTP；有 `command` ⇒ stdio；两者都有或都没有 ⇒ 该项非法（点名服务器与原因），**其它服务器照常连接**（不因一项坏配置整块失效）。
- **`server` 名即配置键**，校验 `[A-Za-z0-9_-]{1,32}`。32 的来源是算术：公开名硬限 128（`Docs/AnthropicAPIDoc.md` 的 `^[a-zA-Z0-9_-]{1,128}$`），`"mcp__"(5) + server(32) + "__"(2) + raw(64) + "__h"(3) + hash(12) = 118 ≤ 128`（见 D5）。
- **超时全部是配置键**（默认值 + 范围进 `Docs/user-guide/configuration.md`）：
  - `connect_timeout_ms` 默认 **60000**、范围 1000..600000 —— 出处：参照实现 DSH 的 MCP 客户端把启动/发现请求交给 SDK 的「60-second request default」，且它的 `toolCallTimeoutMs` 缺省也是 60000（`@deepseek-ai/dsh-mcp-client` README）。
  - `tool_call_timeout_ms` 默认 **120000**、范围 1000..600000 —— 出处：产品既有常量 `AgentTypeConfig.kDefaultCommandTimeoutMs` = 120000、`kDefaultCommandMaxTimeoutMs` = 600000（`run_command` 的既有取值，复用而不是另编一个数）。
  - `shutdown_timeout_ms` 默认 **5000**、范围 100..60000 —— 规范只写「reasonable time」不给数字（`MCPDoc.md` §3.1），因此按 CLAUDE.md 的第四类来源做成配置项并在文档给默认值与范围。
- 非法 `servers` 块（不是对象）/ 单项不是对象 / `args` 不是字符串数组 等：该项/整块读作空并打一行点名日志，不阻塞启动；`enabled: false` 的服务器保留在 `mcp.status` 里但显示 disabled、不连接。

### D3 分层与依赖方向

```
Agent.toolDefinitions ──读──> McpManager.instance.toolDefinitions    （只读投影）
Agent._dispatchToolCall ──调──> McpManager.instance.callTool(...)    （返回 {ok, content|error}）
McpManager    进程级单例：按配置 diff 连接/关闭；保存每服务器状态；closeAll()
McpConnection 单服务器：传输 + 请求 id + 超时 + 时代 + 版本 + tools 缓存 + 结果解析
McpTransport  StdioMcpTransport | StreamableHttpMcpTransport（只管分帧与收发）
McpToolTranslator / McpResultTranslator  纯函数：Tool→定义、content 块→文本、错误→文本
```

- 纯函数与状态机分离：名字映射、schema 透传、content 块映射、错误分类都能在 `test/unit` 直接测，不需要进程或 socket。
- 单例的理由与 `ToolCatalog` / `SkillCatalogService` 同层（`Agent` 由 `AgentFactory` 创建，注入一个新的依赖会牵动 `AgentFactory`、`GroupService`、`SubagentRunner` 与大量直接 `new Agent(...)` 的测试；既有两个全局工具来源已经确立这条边界）。提供 `reset()` 供测试隔离。
- `McpManager` 与 `SidecarBridge` 无耦合：MCP 调用不经过 FFI。

### D4 工具暴露：追加、不进目录、不进模板

`Agent.toolDefinitions` 的最终清单 = `resolve(config.tools)` + `load_skill`（既有，不在目录里时追加）+ `McpManager.instance.toolDefinitions`（新，按服务器名排序，保证同一集合的请求前缀稳定）。

- **不放进 `ToolCatalog`**：目录是「模板可写清单」的校验源（`resolve` 对未知名字抛错）。MCP 工具是运行时的、会随时消失的集合；写进目录意味着用户模板可以引用它，随后服务器离线 ⇒ 创建/发送直接抛 `UnknownToolsException`，把「可选外部能力」变成「启动失败」。
- **不提供模板勾选**：与技能同口径（「对所有模板全量生效、无逐模板开关」）。工具名依赖服务端，勾选会写进配置并随服务端升级而失效
- **后果要写明**：用户若把 `mcp__*` 名字手写进模板的工具清单，`ToolCatalog.resolve` 会照既有规则抛 `UnknownToolsException`（因为 MCP 工具不在目录里）——这是「MCP 工具不可被模板引用」的既有失败路径，不新增旁路；用户文档必须说明「MCP 工具不能写进模板清单，它们总是自动追加」。
- **排序**：按 `(server, raw)` 排序后拼接，避免服务端返回顺序抖动导致工具数组抖动（影响 prompt cache）。

### D5 公开名与描述

- 公开名 `mcp__<server>__<raw>`：
  - raw 全部落在 `[A-Za-z0-9_-]` 且总长 ≤128 ⇒ 直接拼；
  - 否则 raw 段把非 `[A-Za-z0-9_-]` 字符替换为 `_`、截到 64 字符，再追加 `__h<12 位 sha256(server + "\u0000" + raw) 的十六进制前缀>`（损失性归一化必须可分辨，参 DSH 的 12-hex 做法）。
  - **原始名只用于线上**：`tools/call` 永远发 raw；映射表保存 `publicName → (server, raw)`，绝不从公开名反解。
- 描述结构（顺序固定）：
  1. `MCP tool "<raw>" from server "<server>"`（原始名可见，弥补归一化）；
  2. 外部工具告知段：`This tool is provided by an external MCP server program, not by AliasAgent. It runs outside the workspace boundary with this app's permissions; there is no sandbox and no approval prompt, and its effects cannot be undone. Its name, description and parameter schema are supplied by that server and are not verified.`；
  3. 服务端 `description`（原文，缺失则不写）。
- `input_schema` = 服务端 `inputSchema` **原样透传**（只改键名 `inputSchema`→`input_schema`）；不是对象 ⇒ 该工具跳过并记点名日志（不编造 schema）。
- 冲突与重复：同一服务器内两个 raw 映射到同一公开名、或 `tools` 数组里出现重复 raw ⇒ **整代拒绝**（保留上一代工具，日志点名冲突的两项）；不静默保留其一。

### D6 双时代：modern 优先 + legacy 回退（含 HTTP 状态码分派）

1. 连接后先发 `server/discover`（带 modern 三件套 `_meta`）。
2. 判定（`MCPDoc.md` §3.1、§3.2、§4）：
   - result 带 `supportedVersions` ⇒ **modern**；从中选我们支持的版本（优先 `2026-07-28`）；
   - error `-32022` ⇒ **modern**，按 `error.data.supported` 选版本；
   - 其它 JSON-RPC 错误，或 HTTP `4xx` 且 body 不是可识别 modern 错误 ⇒ **legacy**；
   - 在 `connect_timeout_ms` 内没有响应 ⇒ **也按 legacy 回退**（规范原文：legacy 服务端对未知方法可能回实现自定义错误、**也可能不回**）；随后 `initialize` 若再失败/超时，连接失败，错误里两段原因都要写出（「探针超时 N ms」+「initialize 失败：<原因>」）。
3. modern：后续请求都带 `_meta`；HTTP 另带 `MCP-Protocol-Version`、`Mcp-Method`、`Mcp-Name`。
4. legacy：发 `initialize`（`protocolVersion` 首选 `2025-06-18`，`capabilities: {}`，`clientInfo`），校验响应版本 ∈ {`2025-06-18`, `2025-11-25`}，再发 `notifications/initialized`；HTTP 记下 `Mcp-Session-Id` 并在此后每个请求带上（`404` ⇒ 会话失效，本次调用失败并标记需重连，不静默重试）。
5. 时代结论缓存在连接对象上（规范：时代是服务端属性，`MCPDoc.md` §3.1）。

- 备选：探针另起一次进程（DSH 做法）。**否决**：同进程探针不会「污染」后续 `initialize`（legacy 分支就在同一进程上继续发），只有探针期间进程崩溃才判失败；另起进程会让 `npx` 冷启动成本翻倍。

### D7 传输实现细节

**stdio**（`StdioMcpTransport`）

- `Process.start(command, args, workingDirectory: cwd, environment: scrubbed, includeParentEnvironment: false, runInShell: Platform.isWindows)`（Windows 上 `npx`/`uvx` 这类 `.cmd` 需要 shell 解析）。
- 环境清洗：从父环境剔除名字匹配 `KEY|TOKEN|SECRET|PASSWORD`（不分大小写）的变量，配置 `env` 合并其上（显式覆盖保留）。理由：第三方工具进程不该默认拿到本机密钥；与 DSH 的 `scrubbedParentEnv` 同口径。
- 读：`stdout.transform(utf8.decoder).transform(const LineSplitter())`，逐行 `jsonDecode`；解析失败 ⇒ 记日志并丢弃该行（服务端协议错误），不中断连接。
- 写：`jsonEncode(msg) + "\n"`；`stdin` 关闭后不得再写（写失败即视为连接断开）。
- `stderr`：逐行写 `[MCP:<server>] stderr: <line>`（规范说 stderr 不是错误信号，所以只记录不判定）。
- 关闭：`stdin.close()` → 等进程退出（`shutdown_timeout_ms`）→ Windows `taskkill /PID <pid> /T /F`（杀进程树，防 `npx`→`node` 孙进程残留）/ 其它 `kill()`；`process.exitCode` 到达后释放订阅。
- 进程意外退出：把连接标记为 `failed`（原因含 exitCode），**不**自动重启；下一次 `tools/call` 前按 D8 重连。

**Streamable HTTP**（`StreamableHttpMcpTransport`）

- `HttpClient`（`connectionTimeout` 用 `connect_timeout_ms`）；每个请求一个 POST；`Accept: application/json, text/event-stream`；`Content-Type: application/json`。
- 头顺序：先写配置 `headers`，再写必需头（`MCP-Protocol-Version`/`Mcp-Method`/`Mcp-Name`，legacy 另加 `Mcp-Session-Id`）；用户头与必需头同名时以必需头为准并记一行日志（不静默）。
- 响应分派：`text/event-stream` ⇒ SSE 解析到收到匹配 id 的 response 或流结束；`application/json` ⇒ 单个消息；其它/非 2xx ⇒ 按 §3.2 归类（legacy 回退判据用 `4xx` + body 不可识别 modern 错误）。
- SSE 解析：按行；`data:` 累积，空行触发一条消息；`:` 注释忽略；只取 `data` 字段（本产品不需要 event 名）。
- `Mcp-Name` 值编码：ASCII 可见且非哨兵 ⇒ 原样；否则 `=?base64?<base64>?=`（规范 §3.2 Value Encoding）。`x-mcp-header`：**不支持**（HTTP 工具定义里出现 `x-mcp-header` 时按规范 SHOULD 拒绝该工具并记日志——v1 明确不做镜像头，宁可少一个工具也不发不合规请求）。
- 不做：GET 独立流、DELETE 会话终止、`Last-Event-ID` 恢复（legacy 都是 MAY/可选；不订阅就不需要处理服务端主动请求）。

### D8 生命周期、状态与「不做管理界面」

- **启动**：`McpManager.instance.applyConfig(config.mcp)` 由两个组合根在工具装配之后**非阻塞**调用（`unawaited`）；每个服务器并发连接（各自超时）。
- **不进门禁**：`startup-tool-readiness` 的就绪信号仍只等本地工具与条件注册的动态工具；第一轮可以看不到 MCP 工具，发现完成后**下一轮**装配才有（`Agent.toolDefinitions` 每次装配现读 `McpManager`）。
- **配置变更**：核心 `applyConfig(next)` 与 Flutter `_applyProviderConfig(next)` 之后调用 `McpManager.applyConfig(next.mcp)`；diff 规则：字段全同 ⇒ 保留；改/增 ⇒ 关旧连新；删 ⇒ 关闭。外部手改 `config.json` 需要重启（文档写明；不做 `mcp.reload` RPC，避免没有界面的死接口）。
- **断线重连**：`callTool` 前 `ensureConnected()`：未连接 ⇒ 重连一次（受 `connect_timeout_ms`）+ 刷新 `tools/list`；失败 ⇒ 本次调用返回可归因失败。**不**后台重试、**不**重发上一次调用（工具可能非幂等）。
- **回收**：`HeadlessCore.stop()`、Flutter `dispose()`、`McpManager.closeAll()` 都走 D7 的关闭序列；Windows 杀进程树。
- **可见性（v1）**：没有管理界面 —— `web-management-ui` 的「全局设置菜单（左栏底部唯一管理入口）」刚于 2026-11-28 归档、明文钉死**恰好两项**（Provider / 模板），本 change 不擅自改成三项。MCP 的可见面是：`[MCP]` 日志（谁连上/谁失败、为什么）、聊天里的工具卡片（`mcp__` 前缀的真实调用与结果）、核心 RPC `mcp.status`（机器可读，给测试与后续管理页）。管理页留后续 change，届时再改那条两项口径 —— 那是用户界面决策，不塞进本 change。
- **状态机**：`disabled | connecting | connected | failed`；`failed` 保留 `lastError` 与上次成功时间；`connected` 记 `era`/`protocolVersion`/`toolCount`。

### D9 结果映射（`McpResultTranslator`）

| 内容块 | 给模型的文本 |
|---|---|
| `text` | 原文 |
| `image` | `[image omitted: <mimeType>, <base64 字节数> bytes — this build does not forward MCP images to the model]` |
| `audio` | `[audio omitted: <mimeType>, <n> bytes]` |
| `resource_link` | `[resource link: <name> <uri> (<mimeType>)]` |
| `resource`（有 `text`） | `text` 原文（前置一行 `[embedded resource <uri>]`） |
| `resource`（`blob`） | `[embedded resource omitted: <mimeType>, <n> base64 bytes]` |
| 未知 `type` | `[unsupported content type "<type>" ignored]` |

- 多块按顺序用空行拼接；`isError: true` ⇒ `ok:false`，`error` 用拼好的文本（工具执行错误交给模型自我纠正，`MCPDoc.md` §5.3）。
- `structuredContent`：`content` 为空时 `jsonEncode` 成文本；非空时忽略（规范要求服务端同时写进 text 块）。
- 协议错误 ⇒ `ok:false` + `MCP <server>: <code> <message>`；超时 ⇒ `MCP <server>: tools/call "<raw>" timed out after <N> ms`（N 来自配置）；`input_required` ⇒ `MCP <server>: tool "<raw>" requires client input (MRTR), unsupported`。
- 不做截断：不发明阈值；结果过大的风险写进 Risks 与用户文档（后续可接 spill）。

### D10 可观测与 `mcp.status`

- 日志（`debugPrint` 与既有 `[AliasAgent]` 前缀并存）：`[MCP] <server> connecting stdio: <command>` / `connected (era=modern version=2026-07-28 tools=7)` / `failed: <reason>` / `reconnected` / `closed` / `stderr: ...`。
- `mcp.status` RPC（无参）：`{servers: [{name, transport, state, era, protocolVersion, toolCount, lastError, lastConnectedAt?}]}`，按名字排序；未配置 ⇒ `{servers: []}`（不是错误）。方法名进 `kCoreRpcMethodNames`，实现进 `_registerMethods`（少一个即 `StateError`），并进 `Docs/user-guide/web-core-shim.md` 的 RPC 表（守卫按表行核对）。

### D11 安全与「零审批」口径的书面化

- 工具说明里的告知段（D5 第 2 条）就是「如实告诉模型」的落点：外部工具、越出工作区、无沙箱、无审批、不可撤销、描述来自外部不可信。
- 规范的「SHOULD 人工确认」**不实现**：本产品是零审批全权限设计（`CLAUDE.md`；`Docs/rejected-approaches.md` 第 24、25 条），加到 MCP 上等于把已被否决的方案翻出来。写进 user-guide 的「已知限制」作为**产品取舍**，不得写成缺陷或待办。
- 服务端 `instructions` 不注入系统提示词（v1）：它是一个外部可控的提示词注入面，而本 change 的目标是「工具能用」；DSH 注入是它的选择，不构成我们的要求。

### D12 与既有上下文/压缩/群聊的关系

- MCP 工具定义进每次请求（含工具轮），token 成本由用户配置控制，不设工具数上限（不发明上限）。
- 工具结果进普通消息历史，走既有的重放省略/后台压缩路径，不特判、不加新阈值。
- 群聊成员、子 agent 共用同一进程的 `McpManager`（工具对所有模板全量生效），成员的 `toolDefinitions` 因此自动包含 MCP 工具；成员上下文隔离不变（MCP 调用本身不产生跨成员共享）。

### D13 明确不做（本 change 边界）

HTTP+SSE（`2024-11-05`）传输、resources/prompts、`listChanged` 订阅、MRTR/elicitation/sampling/roots、OAuth、`x-mcp-header` 镜像、服务器 instructions 注入、MCP 管理界面、MCP 工具进模板清单/`ToolCatalog`、base64 图片转模型图片块、自动重连退避与自动重试、结果截断/spill。

## Risks / Trade-offs

- **两个时代并存 ⇒ 实现与测试翻倍** → 时代判定收敛成 4 条可测路径（2 传输 × 2 时代）+ 1 条「无响应即失败」；夹具共用一份假服务端脚本，用参数切时代。
- **`npx` 冷启动慢 / 无网络 ⇒ 首次连接超时** → `connect_timeout_ms` 可配；失败只影响该服务器（工具不出现 + 一行日志 + `mcp.status` 可见），不阻塞发送、不影响其它服务器。
- **SSE 分帧与响应形态差异** → 只实现最小子集（`data:` + 空行分帧、注释忽略），`test/integration` 用本地 `HttpServer` 假服务端分别回 JSON 与 SSE 两种形态。
- **公开名冲突/超长/Unicode ⇒ 映射错乱** → 纯函数 + 表驱动单测（128 字符名、带点/中文/空格名、同前缀冲突、重复 raw）；冲突整代拒绝并保留上一代。
- **Windows 孙进程残留** → 关闭序列 + `taskkill /T /F`；integration 夹具让子进程再起一个孙进程，断言关闭后两者都不在。
- **结果过大撑爆一轮请求** → v1 不截断（不发明阈值）；图片/音频只给占位；用户文档写明；后续 change 可接 spill。
- **`user_docs_test` / `web_core_docs_test` 守卫** → 新配置键必须同 change 落 `configuration.md`，新 RPC 必须落 RPC 表；把 `lib/models/mcp_config.dart` 加进守卫的「配置解析路径」清单，否则文档里的 `mcp` 键会被判「代码里找不到」。
- **DSH 的自动重连行为更「顺滑」** → 本产品 v1 按需重连，代价是一次失败调用；换来的是不发明退避/次数常量、不自动重试可能有副作用的工具。写进用户文档的已知限制。
- **不做管理界面** → 用户改配置要手动编辑 `config.json` 并重启；这是 v1 的显式取舍（D8 给了理由：刚归档的两项菜单口径）。

## Migration Plan

- **无数据库迁移**；`mcp` 是新增可选块，缺席 = 与今天逐字一致。
- **部署**：用户写入 `mcp` 块 → 重启（核心/应用）→ 第一轮之后的请求即可看到 `mcp__*` 工具。
- **回滚**：删掉 `mcp` 块或把某服务器 `enabled` 置 false → 重启即回到原行为；无需改代码路径。旧版本应用读新配置会在保存时丢掉 `mcp` 块（与 `profile`/`core` 块的降级边界同类），`configuration.md` 要写「升级/降级前备份配置」。

## Open Questions

- 无阻塞项。后续 change 候选：MCP 管理页（需先改 `web-management-ui` 的两项口径）、图片/附件桥接、服务器 instructions 注入、HTTP+SSE 旧传输、MRTR 支持、结果落 spill。
