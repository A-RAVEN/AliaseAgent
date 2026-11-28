# MCP（Model Context Protocol）本地事实源

- **抓取时间**：2026-11-28（Asia/Hong_Kong）
- **来源**：官方规范仓库 `modelcontextprotocol/modelcontextprotocol` 的 `main` 分支原文（逐个 raw 文件抓取，见 §8 来源表）。规范自身声明 **TypeScript schema 是 source of truth**（`docs/specification/2026-07-28/basic/index.mdx` §Schema）。
- **抓取通道说明**：`https://modelcontextprotocol.io/...` 与 `https://spec.modelcontextprotocol.io/...` 在本机**连接超时**（`curl` 21s 连接失败，非证书/代理问题），因此改抓官方仓库的 raw 文件。两份内容同源（站点由该仓库构建），但**版本标识以本文件 §8 的 URL 与提交时间点为准**。
- **维护**：与官方不一致时以官方为准并更新本文件 + 抓取时间。引用本文件的结论必须能指回下面章节。
- **范围**：本文件只覆盖本次接入需要的部分（JSON-RPC 消息、版本/时代协商、stdio、Streamable HTTP、tools、MRTR、安全提示）。resources / prompts / sampling / elicitation / auth 框架 / extensions / caching 的细节**未抓取**，见 §7。

---

## §1 协议版本与「时代」

原文：`docs/specification/2026-07-28/basic/index.mdx`、`basic/versioning.mdx`、`changelog.mdx`。

- 现行修订版本为 **`2026-07-28`**（仓库 `docs/specification/` 下有 `2024-11-05`、`2025-03-26`、`2025-06-18`、`2025-11-25`、`2026-07-28`、`draft`）。
- 规范把实现分成两个**时代（era）**：
  - **Modern**：版本号 `2026-07-28` 及以后，**没有 `initialize` 握手**，每个请求自己带版本、身份、能力（`_meta` 里的 `io.modelcontextprotocol/*`）。
  - **Legacy**：`2025-11-25` 及以前，用 `initialize` 握手建立会话。
  - **Dual-era**：同时支持两者的实现。
- 兼容矩阵（`versioning.mdx#compatibility-matrix`，原文表格要点）：
  - Modern 客户端 + Modern/Dual-era 服务端 ⇒ 可用；版本不匹配时服务端回 `UnsupportedProtocolVersionError`，客户端按 `data.supported` 重试。
  - Modern 客户端 + Legacy 服务端 ⇒ **失败**（服务端可能回实现自定义错误、沉默、或按旧语义误处理）。stdio 上客户端**应先发 `server/discover`** 以拿到确定性失败。
  - Dual-era 客户端 + Legacy 服务端 ⇒ 可用：stdio 探针得到非 modern 错误/超时则回退 `initialize`；HTTP 上首个 modern 请求得到 4xx 且**响应体不是可识别的 modern JSON-RPC 错误**则回退 `initialize`。
  - Legacy 客户端 + Modern 服务端 ⇒ **失败**（旧客户端没有向前回退机制）。
- 2026-07-28 的主要变化（`changelog.mdx` 摘要）：删除协议级会话与 `Mcp-Session-Id`；删除 `initialize`/`notifications/initialized`；新增 `server/discover`；用 `subscriptions/listen` 取代 HTTP GET 端点与 `resources/subscribe`；删除 `ping`、`logging/setLevel`、`notifications/roots/list_changed`；引入 MRTR（多轮往返）；所有 result 增加 `resultType`；删除 SSE 可恢复性（`Last-Event-ID`）与消息重放。
- 规范明确：**客户端 MUST 把缺失 `resultType` 的 result 当作 `"complete"`**（向前兼容旧服务端）。

## §2 基础协议（JSON-RPC 2.0）

原文：`basic/index.mdx` §Messages / §`_meta` / §JSON Schema Usage / §Error Codes。

### §2.1 消息形态

- 全部消息 **MUST** 遵循 JSON-RPC 2.0；UTF-8 编码（`basic/transports/index`）。
- 请求：`{jsonrpc:"2.0", id: string|number, method, params?}`。id **MUST NOT 为 null**，且不得与在途请求 id 重复。
- 结果响应：`{jsonrpc:"2.0", id, result: {resultType: string, ...}}`。`resultType` 取 `"complete"` / `"input_required"`（扩展可增加；不认识的值 MUST 视为非法；**缺失 MUST 当 `"complete"`**）。
- 错误响应：`{jsonrpc:"2.0", id?, error:{code:int, message, data?}}`。
- 通知：`{jsonrpc:"2.0", method, params?}`，**MUST NOT 带 id**，接收方 MUST NOT 回应。
- 方向约束：**服务端不发起 JSON-RPC 请求，客户端不发送 JSON-RPC 响应**；服务端需要客户端输入时用 MRTR（§5.3）。

### §2.2 错误码

- 通用 JSON-RPC 码：`-32700`（parse）/`-32600`（invalid request）/`-32601`（method not found）/`-32602`（invalid params）/`-32603`（internal）。
- MCP 分区：`-32000..-32019` 为历史遗留（新实现不应再用；接收方除 `-32002` 外 MUST NOT 假设含义）；`-32020..-32099` 保留给规范。
- 规范定义：`-32020` `HeaderMismatch`、`-32021` `MissingRequiredClientCapability`、`-32022` `UnsupportedProtocolVersion`。
- 旧版本遗留：`-32002`（资源不存在，2025-11-25 及以前；客户端 SHOULD 仍接受）、`-32042`（2025-11-25 的 URL elicitation）。

### §2.3 `_meta`（modern 时代的请求元数据）

- 每个 **client → server 请求**的 `_meta` 里，`io.modelcontextprotocol/protocolVersion`（string）与 `io.modelcontextprotocol/clientCapabilities`（对象）**必填**；`io.modelcontextprotocol/clientInfo`（Implementation）可选但 **SHOULD** 每请求带上。
- 缺必填字段 = 请求畸形：服务端 MUST 回 `-32602`，HTTP 上状态码 MUST 为 `400`。
- 服务端 SHOULD 在每个 result 的 `_meta` 里带 `io.modelcontextprotocol/serverInfo`；该字段**自报、未经验证**，只能用于显示/日志/调试，MUST NOT 据此改变行为或做安全决策。
- `_meta` 键名规则：可选前缀（点分标签 + `/`，如 `io.modelcontextprotocol/`）+ 名字；`io.modelcontextprotocol/`、`dev.mcp/` 等前缀保留给 MCP。
- `_meta` 还承载 `progressToken`、`io.modelcontextprotocol/logLevel`、`io.modelcontextprotocol/subscriptionId`、`traceparent`/`tracestate`/`baggage`（OpenTelemetry）。

### §2.4 JSON Schema 规则

- 无 `$schema` 时默认 **JSON Schema 2020-12**；实现 MUST 至少支持 2020-12。
- 实现 MUST NOT 自动解引用解析到网络 URI 的 `$ref`；校验时 SHOULD 设边界（深度/子模式数/时间预算）以防御恶意 schema 造成的 DoS。

## §3 传输

原文：`basic/transports/index.mdx`、`basic/transports/stdio.mdx`、`basic/transports/streamable-http.mdx`。

传输只是**绑定**：定义分帧、元数据怎么带、取消与终止怎么表达；语义（消息模式）在所有传输上相同。

### §3.1 stdio

- 客户端把 MCP 服务端作为**子进程**启动；服务端从 `stdin` 读、往 `stdout` 写。
- 分帧：**每行一条完整 JSON-RPC 消息，消息内 MUST NOT 含换行**（换行分隔，不是 length-prefix）。
- 服务端 MAY 往 `stderr` 写 UTF-8 日志；客户端 MAY 捕获/转发/忽略，**SHOULD NOT** 把 stderr 当错误信号；服务端 MUST NOT 往 `stdout` 写非 MCP 消息；客户端 MUST NOT 往 `stdin` 写非 MCP 消息。
- 客户端 MUST NOT 发送 JSON-RPC _response_；服务端 MUST NOT 往 stdout 发 JSON-RPC _request_（服务端→客户端交互用 MRTR 的 `InputRequiredResult`）。
- **取消**：客户端发 `notifications/cancelled`（引用请求 id）；服务端 SHOULD 尽快停手且 MUST NOT 再为该请求发消息。
- **关闭（shutdown）**：客户端 SHOULD ① 关闭子进程 stdin，② 等它退出，③ 超过合理时间则强制终止（POSIX 先 `SIGTERM` 后 `SIGKILL`；Windows 用 `TerminateProcess` 或 Job Objects）。服务端 SHOULD 在 stdin 关闭/EOF 时尽快退出。
- **意外终止**：客户端 SHOULD 重启它；因为协议无状态，在途请求直接丢失，客户端可以对**新进程**重试；`subscriptions/listen` 流需重建。
- **时代探测（backward compatibility）**：客户端 **SHOULD** 先发 `server/discover`（`_meta` 带首选 modern 版本），三种结果：① 回 `DiscoverResult` ⇒ modern；② 回可识别的 modern JSON-RPC 错误（如 `-32022`）⇒ modern 但不支持该版本，按其 `supported` 选版本继续，**不得回退 initialize**；③ 回**其它**错误或**合理时间内无响应** ⇒ legacy，回退 `initialize`。回退判据 **MUST NOT 绑定某个具体错误码**（legacy 服务端对未知方法的回答是实现自定义的，常见 `-32601`/`-32602`，也可能不回）。
- 时代结论是**服务端属性**，客户端 SHOULD 在进程（stdio）生命周期内缓存，可跨重启持久化；缓存失效后再探。

### §3.2 Streamable HTTP（modern，`2026-07-28`）

- 服务端暴露**单一 MCP endpoint**（例：`https://example.com/mcp`），接受 POST。
- 客户端每条 JSON-RPC 消息 = 一个独立 POST：
  - MUST 用 POST；MUST 带 `Accept: application/json, text/event-stream`；body 必须是**单个** request 或 notification；MUST NOT 发 response。
  - 通知被接受 MUST 回 `202 Accepted`（无 body）；不能接受则回 HTTP 错误（可带无 id 的 JSON-RPC error）。
  - 请求 MUST 得到 `application/json`（单个 JSON 对象）或 `text/event-stream`（该请求作用域的 SSE 流），**客户端 MUST 两种都支持**。
- 请求元数据头（modern）：
  - `MCP-Protocol-Version: <version>` —— 每个 POST **MUST** 带；必须与 body `_meta` 里的版本一致，否则服务端 MUST 回 `400` + `HeaderMismatch`（`-32020`）。
  - `Mcp-Method: <method>` —— 所有请求 MUST 带。
  - `Mcp-Name: <params.name 或 params.uri>` —— `tools/call`、`resources/read`、`prompts/get` MUST 带。
  - 值不能安全放进 ASCII 头时用 `=?base64?<base64-utf8>?=` 哨兵编码（`Mcp-Name` 与 `Mcp-Param-*` 适用；恰好长得像哨兵的明文值也 MUST 编码）。
  - `x-mcp-header`：服务端可在工具 `inputSchema` 的属性上标注，客户端 MUST 把该参数值镜像成 `Mcp-Param-{name}` 头；HTTP 传输的客户端 MUST 拒绝违反约束的此类工具定义（排除该工具并 SHOULD 记日志）。stdio 客户端 MAY 完全忽略。
- 版本不支持时：`400` + `UnsupportedProtocolVersionError`（`-32022`，`data.supported` 列出支持版本）。方法不存在时：`404` + JSON-RPC `-32601`（用来与旧 HTTP+SSE 服务端的 `404` 区分）。
- SSE 响应流：可以携带**与该请求相关**的 notification（如 `notifications/progress`），最终 result **SHOULD** 终止流；服务端 MUST NOT 在该流上发独立 JSON-RPC request（改由 MRTR 表达）。SSE 注释行（`:` 开头）是保活，客户端必须忽略且不得当畸形输入。`Last-Event-ID` 可恢复性**不支持**。
- modern 无协议级会话：**没有** `Mcp-Session-Id`；**没有** HTTP GET 端点（服务端对 GET/DELETE 应回 `405`）。
- 取消：**关闭该请求的 SSE 响应流**即取消（modern 的 HTTP 传输不期望 `notifications/cancelled`）。
- legacy Streamable HTTP（`2025-03-26`..`2025-11-25`，原文 §"Earlier Streamable HTTP Revisions"）与 modern 的差异：服务端可在 `initialize` 响应里回 `Mcp-Session-Id`（后续请求 MUST 带上，`404` 表示会话失效、MUST 重新 initialize）；客户端可用 GET 开独立 SSE 流接收服务端主动消息；流可用 `Last-Event-ID` 恢复；服务端可在 SSE 流上发 JSON-RPC request。
- **HTTP+SSE（`2024-11-05`）已弃用**：新实现 SHOULD NOT 采用；可在收到 `400/404/405` 且响应体不是可识别 modern 错误时用 GET 探 `endpoint` 事件回退——本产品**不做**（见 design 决策）。

### §3.3 旧版（`2025-06-18`）JSON-RPC + HTTP 细节（回退路径用）

原文：`docs/specification/2025-06-18/basic/lifecycle.mdx`、`2025-06-18/basic/transports.mdx`。

- `initialize` 请求参数：`protocolVersion`（客户端支持版本，SHOULD 是它支持的最新版）、`capabilities`、`clientInfo`。
- 响应：`protocolVersion`（协商结果）、`capabilities`、`serverInfo`、可选 `instructions`。
- 版本协商：服务端支持请求版本则 MUST 回同一版本；否则 MUST 回它支持的另一个版本（SHOULD 其最新）；客户端不支持响应里的版本时 SHOULD 断开。
- 初始化成功后客户端 **MUST** 发 `notifications/initialized`（notification，无 params 要求）。
- 客户端在 initialize 响应前 SHOULD NOT 发除 ping 外的请求。
- 超时：实现 SHOULD 为每个请求设超时；超时后 SHOULD 发取消通知并停止等待；SHOULD 允许按请求配置。
- stdio 关闭：先关子进程 stdin → 等退出 / `SIGTERM` → `SIGKILL`。
- Streamable HTTP（旧版）：POST + `Accept` 双类型；响应可为单 JSON 或 SSE；`initialize` 响应可带 `Mcp-Session-Id`（后续请求 MUST 带；收到 `404` MUST 重新 initialize）；客户端 MAY 用 GET 开独立 SSE 流（服务端可回 `405` 表示不提供）；客户端 SHOULD 在不再需要会话时 `DELETE`（服务端可回 `405`）；后续请求 MUST 带 `MCP-Protocol-Version: <协商版本>`；缺少该头时服务端 SHOULD 假定 `2025-03-26`。

## §4 版本协商与时代探测（服务端 `server/discover`）

原文：`2026-07-28/server/discover.mdx`、`basic/versioning.mdx`、`basic/transports/stdio.mdx#backward-compatibility`。

- `server/discover` 请求：除标准 `_meta` 外无 body 参数。
- 结果（`DiscoverResult`）：`resultType`、`supportedVersions: string[]`、`capabilities`、`_meta['io.modelcontextprotocol/serverInfo']`（SHOULD）、可选 `instructions`、`ttlMs`、`cacheScope`。
- 服务端 MUST 实现 `server/discover`（modern）；客户端调用是可选的（可直接发任意 RPC 并处理 `-32022`）。
- 在 stdio 上它是**时代探针**（HTTP 上没有状态码可用）：见 §3.1 的三分支规则。
- 在 HTTP 上：发一个 modern 请求；`400` 时**先看 body**——是可识别 modern 错误就按 modern 处理（按 `data.supported` 换版本或修正请求），body 为空/不可识别才回退 `initialize`。

## §5 工具（tools）

原文：`2026-07-28/server/tools.mdx`（legacy 同构，见 `2025-06-18/server/tools.mdx`；差异是旧版 result 无 `resultType`，客户端按 §2.1 视为 `complete`）。

### §5.1 能力与列表

- 支持工具的现代服务端 MUST 声明 `capabilities.tools`（可带 `listChanged`）。
- `tools/list` 请求：`params.cursor?`（分页，`server/utilities/pagination.mdx`：游标不透明、页大小由服务端定、客户端 MUST NOT 假定固定页大小；响应带 `nextCursor` 表示还有下一页）。
- 结果：`{resultType, tools: Tool[], nextCursor?, ttlMs?, cacheScope?}`。
- 服务端 SHOULD 以确定性顺序返回（利于客户端缓存与 prompt cache）。
- 工具列表 MUST NOT 因连接而不同（modern 无状态）；可因请求携带的 authorization 不同而不同。

### §5.2 Tool 结构

- `name`（必填，唯一于该服务端）、`title?`、`description?`、`icons?`、`inputSchema`（必填，必须是合法 JSON Schema 对象，**不能是 null**；无参数工具用 `{type:"object", additionalProperties:false}` 或 `{type:"object"}`）、`outputSchema?`、`annotations?`。
- 工具名约束（**SHOULD**）：1..128 字符；区分大小写；只允许 ASCII 字母、数字、`_`、`-`、`.`；不含空格/逗号/特殊字符；同一服务端内唯一。
- **聚合多个服务端的客户端 SHOULD 用服务端标识做前缀消歧**；服务端 `serverInfo.name` **不保证唯一**，SHOULD NOT 拿它做消歧。
- `annotations`：**MUST 视为不可信**，除非来自可信服务端。

### §5.3 调用与结果

- `tools/call` 请求参数：`{name, arguments}`（key 用工具原始名）。
- 结果：`{resultType, content: ContentBlock[], isError?: bool, structuredContent?}`。
- 内容块类型：`text`（`text`）、`image`（`data` base64 + `mimeType`）、`audio`（`data` + `mimeType`）、`resource_link`（`uri`、`name?`、`description?`、`mimeType?`）、`resource`（`resource:{uri, mimeType?, text? 或 blob?}`；嵌入资源）。
- `structuredContent`：任意 JSON 值；有 `outputSchema` 的服务端 MUST 让结构化结果符合它；客户端 SHOULD 校验。有结构化内容的工具 SHOULD 同时把序列化 JSON 放进一个 `text` 块（向前兼容）。
- 协议错误 vs 工具执行错误：
  - **协议错误**（未知工具、请求畸形、服务端错误）⇒ 标准 JSON-RPC error；客户端 MAY 交给模型（恢复概率低）。
  - **工具执行错误**（API 失败、参数校验失败、业务错误）⇒ `result.isError: true` + 内容块；客户端 SHOULD 交给模型以便自我纠正。
- 客户端 SHOULD：对敏感操作请求用户确认、调用前把工具输入展示给用户、把结果交给 LLM 前先校验、实现工具调用超时、记录工具使用审计日志。
- MRTR：服务端 MAY 用 `InputRequiredResult`（`resultType:"input_required"`，`inputRequests` + `requestState`）要求补充输入；客户端重试时在**同方法**请求里带 `inputResponses` 与 `requestState`，且重试的 JSON-RPC `id` **MUST** 与首次不同（`server/tools.mdx` §Input Required Tool Results、`basic/patterns/mrtr.mdx`）。

## §6 安全与产品口径的关系（本项目推导，非规范条文）

- 规范对客户端的要求多为 **SHOULD**（人工确认、展示输入、校验结果、超时、审计日志）。
- 本产品是**零审批的全权限设计**（`CLAUDE.md`；台账 `Docs/rejected-approaches.md` 第 24、25 条）：不加确认弹窗、不加沙箱。因此：
  - 人工确认（SHOULD）**明确不实现**，改为在工具说明里如实告知模型「外部 MCP 工具、不受沙箱约束、不可撤销」；
  - 展示输入/结果、超时、审计日志（SHOULD）**实现**（工具卡片 + 超时 + 日志），见 design。
- 这条不是规范冲突：规范措辞是 SHOULD，不是 MUST。**引用时不要把本节的取舍说成规范要求。**

## §7 未抓取 / 未验证（不得作为结论引用）

- **未抓取**：`server/resources.mdx`、`server/prompts.mdx`、`basic/authorization/**`、`basic/patterns/{cancellation,progress,subscriptions}.mdx`、`server/utilities/{caching,completion,logging}.mdx`、`client/**`、`extensions/**`、`2025-11-25` 与 `2025-03-26` 的逐条差异（本文件只写 §3.2 末尾的差异摘要，来源是 `2026-07-28/basic/transports/streamable-http.mdx#earlier-streamable-http-revisions`）。
- **未验证**：`schema.json` / `schema.ts` 里每个类型的完整字段（本文件只按上述页面里出现的字段记录）；`ttlMs`/`cacheScope` 的完整语义；`x-mcp-header` 在真实服务端的普及度；第三方 Dart SDK（如 `dart_mcp` 0.5.2，发布 2026-06-29，早于 2026-07-28 修订发布）对 modern 时代的支持情况 —— **未核实**，不作为设计依据。
- **未实测**：本机没有任何真实 MCP 服务端跑过；协议行为结论均来自上述页面原文。

## §8 来源表（逐文件）

| 用途 | URL |
|---|---|
| 基础协议 / `_meta` / 错误码 / JSON Schema | `https://raw.githubusercontent.com/modelcontextprotocol/modelcontextprotocol/main/docs/specification/2026-07-28/basic/index.mdx` |
| 版本与兼容（modern/legacy/dual-era、兼容矩阵） | `https://raw.githubusercontent.com/modelcontextprotocol/modelcontextprotocol/main/docs/specification/2026-07-28/basic/versioning.mdx` |
| 传输总览（绑定职责、自定义传输、取消） | `https://raw.githubusercontent.com/modelcontextprotocol/modelcontextprotocol/main/docs/specification/2026-07-28/basic/transports/index.mdx` |
| stdio 传输（分帧、关闭、意外终止、时代探测） | `https://raw.githubusercontent.com/modelcontextprotocol/modelcontextprotocol/main/docs/specification/2026-07-28/basic/transports/stdio.mdx` |
| Streamable HTTP（modern 头/SSE/无会话；旧版差异；HTTP+SSE 弃用） | `https://raw.githubusercontent.com/modelcontextprotocol/modelcontextprotocol/main/docs/specification/2026-07-28/basic/transports/streamable-http.mdx` |
| 工具（list/call/内容块/错误分类/命名/MRTR） | `https://raw.githubusercontent.com/modelcontextprotocol/modelcontextprotocol/main/docs/specification/2026-07-28/server/tools.mdx` |
| 发现（`server/discover` 请求与结果） | `https://raw.githubusercontent.com/modelcontextprotocol/modelcontextprotocol/main/docs/specification/2026-07-28/server/discover.mdx` |
| 分页（不透明游标、`nextCursor`、页大小由服务端定） | `https://raw.githubusercontent.com/modelcontextprotocol/modelcontextprotocol/main/docs/specification/2026-07-28/server/utilities/pagination.mdx` |
| 2026-07-28 变更清单 | `https://raw.githubusercontent.com/modelcontextprotocol/modelcontextprotocol/main/docs/specification/2026-07-28/changelog.mdx` |
| 旧版生命周期（`initialize` / 版本协商 / 超时） | `https://raw.githubusercontent.com/modelcontextprotocol/modelcontextprotocol/main/docs/specification/2025-06-18/basic/lifecycle.mdx` |
| 旧版传输（stdio + Streamable HTTP 会话/GET/DELETE/版本头） | `https://raw.githubusercontent.com/modelcontextprotocol/modelcontextprotocol/main/docs/specification/2025-06-18/basic/transports.mdx` |
| 旧版工具（与 modern 的差异核对） | `https://raw.githubusercontent.com/modelcontextprotocol/modelcontextprotocol/main/docs/specification/2025-06-18/server/tools.mdx` |
| 人类可读站点（本机不可达，仅备查） | `https://modelcontextprotocol.io/specification/2026-07-28` |
