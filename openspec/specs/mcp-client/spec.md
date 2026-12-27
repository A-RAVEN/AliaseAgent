# mcp-client Specification

## Purpose

让 AliasAgent 作为 **MCP 客户端**接入外部 Model Context Protocol 服务端：按配置连接（stdio 子进程或 Streamable HTTP）、协商协议时代与版本、发现服务端工具并翻译成现有工具定义喂给模型、在模型调用时把请求路由到服务端并把结果回喂。模型只看到普通工具，**不要求模型端点支持 MCP 服务端工具**（DeepSeek 兼容端点忽略 `mcp_servers`、不支持 `mcp_tool_use` / `mcp_tool_result`）。协议事实源是 `Docs/MCPDoc.md`（抓取时间与来源 URL 见该文件头部）。

本能力不包含：MCP 管理界面、HTTP+SSE（`2024-11-05`）旧传输、resources / prompts / 订阅、MRTR（elicitation / sampling / roots）、OAuth 授权、沙箱与审批。
## Requirements
### Requirement: MCP 服务器配置块

`config.json` SHALL 支持可选顶层 `mcp` 块：`servers`（对象，键为服务器名）与三个全局超时 `connect_timeout_ms`（缺省 `60000`，范围 `1000..600000`）、`tool_call_timeout_ms`（缺省不设调用总时限，显式设置为不小于 1000 的整数毫秒数，必须可由配置、传输和计时器无损表示）、`shutdown_timeout_ms`（缺省 `5000`，范围 `100..60000`）。每个服务器项 SHALL 是二选一的传输配置：stdio 用 `command`（必填）与可选 `args`（字符串数组）、`env`（字符串映射）、`cwd`；Streamable HTTP 用 `url`（必填）与可选 `headers`（字符串映射）。每项 SHALL 支持 `enabled`（缺省 `true`）。服务器名 SHALL 匹配 `[A-Za-z0-9_-]{1,32}`（32 由工具名硬限 128 反推：`mcp__` 5 + 服务器名 32 + `__` 2 + 原始名 64 + `__h` 3 + 12 位哈希 = 118 ≤ 128，见 `Docs/AnthropicAPIDoc.md` 的工具名字段约束）。

`mcp` 缺席、为空对象或 `servers` 为空 SHALL 等价于「没有 MCP」：工具清单与请求逐字不变，且不产生任何连接、进程或网络动作。

非法配置 SHALL **可归因且局部化**：同时给 `url` 与 `command`、两者都不给、服务器名不合法、`args` 不是字符串数组、`env` / `headers` 不是字符串映射、`enabled` 不是布尔、超时不是整数或越界——每一项 SHALL 明确到「哪个服务器 / 哪个键 / 什么原因」，写进日志与 `mcp.status`；MUST NOT 静默丢弃、MUST NOT 因一项坏配置让其它服务器不连接、MUST NOT 阻塞启动。超时非法 SHALL 回落到缺省值并留一行日志（与 `core.port` / `tool.parallel_max` 的回落口径一致）。

`AppConfig` 的 `fromJson` / `toJson` / `copyWith` SHALL 保真该块：有内容时原样写回（标准 JSON 缩进），无内容时不写空块；保存操作 MUST NOT 丢掉 `mcp` 块。

#### Scenario: 没有 mcp 块时行为不变

- **WHEN** 配置文件里没有 `mcp` 键（或 `servers` 为空对象）时启动
- **THEN** 请求里的工具清单与改动前逐字一致（不含任何 `mcp__` 前缀的工具），且不出现任何 MCP 日志、子进程或网络连接

#### Scenario: stdio 与 HTTP 两种服务器都能配置

- **WHEN** `servers` 同时含 `{command: <可执行路径>, args: [...]}` 与 `{url: <本机假 HTTP 服务端>}` 两项
- **THEN** 两项都解析成功（前者判为 stdio、后者判为 Streamable HTTP），各自按自己的传输去连接

#### Scenario: 非法项点名且不拖垮其它项

- **WHEN** `servers` 里一项同时给了 `command` 与 `url`、另一项完全合法
- **THEN** 非法项的失败信息含其服务器名与「同给 command 与 url」这类原因；合法项仍连接成功并暴露工具；应用启动不被阻塞

#### Scenario: 服务器名不合法

- **WHEN** `servers` 的键含空格、中文或超过 32 字符
- **THEN** 该服务器被拒绝并点名（原因说明允许的字符集与长度），其它服务器不受影响

#### Scenario: 超时非法回落缺省并留日志

- **WHEN** `connect_timeout_ms` 写成 `0`、负数或字符串
- **THEN** 生效值等于缺省 `60000`，且日志有一行点名键名与实际值（只报一次，不重复刷屏）

#### Scenario: 保存配置不丢 mcp 块

- **WHEN** 读入一份含 `mcp` 块的配置，改一个 provider 的 `api_key` 后整份保存，再读回
- **THEN** `mcp` 块与其中每个服务器项逐字段相同（含 `env` / `headers` / `enabled`）

#### Scenario: 显式长调用时限

- **WHEN** 用户设置 `tool_call_timeout_ms` 为 900000，保存后重新读取配置并查看状态
- **THEN** 显示和执行均使用 900000 毫秒，不回退到 120000。非法值说明具体字段、原因与实际采用的策略，不能静默替换或溢出

### Requirement: 协议时代判定与版本协商

连接建立后 SHALL 先发 `server/discover` 探针（带 modern 时代的 `_meta`：`io.modelcontextprotocol/protocolVersion`、`io.modelcontextprotocol/clientCapabilities`，并带 `clientInfo`），据响应判定时代（依据 `Docs/MCPDoc.md` §3.1 / §3.2 / §4）：

- 返回带 `supportedVersions` 的结果 ⇒ **modern**；从该列表里选本客户端支持的版本（优先 `2026-07-28`）；
- 返回 `UnsupportedProtocolVersionError`（`-32022`）⇒ **modern**；按 `error.data.supported` 选版本；
- 返回其它 JSON-RPC 错误，或 HTTP `4xx` 且响应体不是可识别的 modern 错误 ⇒ **legacy**；
- 在 `connect_timeout_ms` 内没有任何响应 ⇒ **也按 legacy 回退**（规范明文：legacy 服务端对未知方法可能回实现自定义错误、也可能不回）。回退后若 `initialize` 再失败或超时，连接 SHALL 失败，且错误信息 SHALL 同时写出「探针超时 N ms」与 `initialize` 的失败原因（N 来自配置）；MUST NOT 只报其中一段。

**modern** 路径：后续每个请求的 `_meta` 都带 `io.modelcontextprotocol/protocolVersion`（协商出的版本）与 `io.modelcontextprotocol/clientCapabilities`、`clientInfo`；HTTP 另带 `MCP-Protocol-Version`（与 `_meta` 版本一致）、`Mcp-Method`、`Mcp-Name`（`tools/call`）。**legacy** 路径：发 `initialize`（`protocolVersion` 首选 `2025-06-18`，`capabilities` 为空对象），响应的 `protocolVersion` 属于 `{2025-06-18, 2025-11-25}` 才继续，随后发 `notifications/initialized`；HTTP 把响应头 `Mcp-Session-Id` 记下并在后续每个请求带上（`404` ⇒ 标记需重连并按可归因失败返回）。

协商版本不在客户端支持集内 SHALL 失败并点名「服务端支持什么、本端支持什么」；MUST NOT 猜测版本继续发请求。时代结论 SHALL 缓存在该连接上（时代是服务端属性）。

#### Scenario: modern 服务端

- **WHEN** 假服务端对 `server/discover` 回 `{result:{supportedVersions:["2026-07-28"], capabilities:{tools:{}}}}`
- **THEN** 连接判为 modern，版本为 `2026-07-28`；后续 `tools/list` 请求的 `_meta` 含该版本与客户端能力，HTTP 传输下 `MCP-Protocol-Version` 头等于该版本

#### Scenario: legacy 服务端回退 initialize

- **WHEN** 假服务端对 `server/discover` 回 JSON-RPC 错误 `-32601`，而对 `initialize` 回 `{protocolVersion:"2025-06-18", capabilities:{tools:{}}}`
- **THEN** 连接判为 legacy：客户端发出 `initialize` 后发出 `notifications/initialized`（该通知不带 id），后续请求不带 modern `_meta`；HTTP 传输下后续请求带 `Mcp-Session-Id`

#### Scenario: 版本不支持时失败可见

- **WHEN** modern 服务端对首选版本回 `-32022` 且 `data.supported` 只有一个本端不支持的版本
- **THEN** 连接失败，错误信息含服务端支持的版本列表与本端支持的版本，且不发出 `tools/list`

#### Scenario: 探针无响应回退 legacy，两段原因都写出

- **WHEN** 假服务端对 `server/discover` 永不回包，对 `initialize` 也不回包
- **THEN** 探针在 `connect_timeout_ms` 后按 legacy 回退并发出 `initialize`；`initialize` 也超时后连接失败，错误信息同时含「探针超时 N ms」与「initialize 失败/超时」两段原因，且不含「已经连上」的假成功

### Requirement: 工具发现与翻译

连接就绪后 SHALL 用 `tools/list` 发现工具，并跟随 `nextCursor` 继续取页直到没有 `nextCursor`。取页过程中若出现**重复的游标** SHALL 判定该次发现失败（点名服务器与重复游标），MUST NOT 无限取页。`tools` 为空数组 SHALL 视为合法（该服务器暴露 0 个工具，不是错误）。

每个工具 SHALL 翻译成现有工具定义形状 `{name, description, input_schema}`：

- `input_schema` SHALL 是服务端 `inputSchema` 的原样透传（数组 / 数字 / 布尔 / 枚举等 schema 内容不重写、不改写类型）；`inputSchema` 不是对象时该工具 SHALL 被跳过并记一行点名日志（MUST NOT 编造 schema）。
- 公开名 SHALL 是 `mcp__<服务器名>__<原始名>`；原始名只含 `[A-Za-z0-9_-]` 且拼接后总长不超过 128 时直接使用；否则把原始名中不在 `[A-Za-z0-9_-]` 的字符替换为 `_`、截到 64 字符，再追加 `__h` 与 `server + "\u0000" + 原始名` 的 SHA-256 十六进制前 12 位。公开名 SHALL 稳定（同一服务端同一原始名每次得到同一结果）且总长 ≤128。
- **原始名是唯一线上名**：`tools/call` 的 `params.name` SHALL 是服务端原始名，MUST NOT 从公开名反解、MUST NOT 把公开名发给服务端。
- 描述 SHALL 以固定首行开头（`MCP tool "<原始名>" from server "<服务器名>"`），随后是外部工具告知段（见「外部工具的安全告知」要求），最后是服务端 `description` 原文（缺失则省略）。

工具集的更新 SHALL 是**整代替换**：发现失败、或新工具集与已注册公开名冲突（同服务器内两个原始名映射到同一公开名、或响应里出现重复原始名）SHALL 保留上一代工具不变并点名冲突项；MUST NOT 出现「一半新一半旧」的集合，MUST NOT 静默保留其中一个冲突项。

Streamable HTTP 传输下，带 `x-mcp-header` 注解的工具定义 SHALL 被排除（并记一行点名日志）：规范要求客户端把注记参数镜像成 `Mcp-Param-*` 请求头，本版不实现镜像，因此按规范的客户端义务拒绝该工具定义；MUST NOT 把带注解的工具照常暴露后再发不合规请求。stdio 传输 SHALL 忽略该注解（规范允许）。

#### Scenario: 分页把多页拼成一份工具集

- **WHEN** 假服务端第一页回 2 个工具 + `nextCursor`，第二页回 1 个工具且无 `nextCursor`
- **THEN** 该服务器暴露 3 个工具，且第二页请求带上了第一页给的 `cursor`

#### Scenario: 重复游标判定失败

- **WHEN** 假服务端每页都回同一个 `nextCursor`
- **THEN** 发现失败，错误信息含服务器名与重复的游标值；该服务器不注册任何工具（保留上一代，若之前有）

#### Scenario: 带点号与超长原始名

- **WHEN** 服务端返回原始名 `admin.tools.list` 与一个 120 字符的原始名
- **THEN** 前者的公开名被归一化并带 12 位哈希后缀，后者总长 ≤128；两个公开名都能路由回各自的原始名（服务端收到的 `params.name` 与原始名逐字相同）

#### Scenario: schema 原样透传

- **WHEN** 服务端 `inputSchema` 含嵌套对象、数组、枚举与 `required`
- **THEN** 交给模型的 `input_schema` 与它逐字段相等（只发生 `inputSchema` → `input_schema` 的键名翻译）

#### Scenario: 冲突保留上一代

- **WHEN** 某服务器先成功注册 2 个工具，随后刷新时返回两个原始名映射到同一公开名的工具
- **THEN** 刷新被判失败并点名冲突的两项；模型仍看到上一代的 2 个工具

### Requirement: 调用路由与结果映射

模型请求的工具清单 SHALL 包含已发现 MCP 工具（按 `(服务器, 原始名)` 排序，保证同一集合的请求前缀稳定），并在 `tool_use` 命中 `mcp__` 前缀时 SHALL 路由到对应服务器的 `tools/call`（参数用模型给的 `input` 原文，名称用原始名），把结果翻成普通工具结果回喂模型。

结果映射 SHALL 是：`text` 块原文拼接；`image` / `audio` 块 SHALL 变成**可见占位行**（含类型、`mimeType` 与 `data` 的 base64 字节数，并说明本版不转发该类内容）；`resource_link` SHALL 变成含 `name` 与 `uri` 的文本行；`resource` 块有 `text` 时用其原文（前置一行嵌入资源标识），只有 `blob` 时变成可见占位行；未知 `type` SHALL 变成 `unknown content type` 占位行。MUST NOT 静默丢内容。

`isError: true` 的结果 SHALL 变成工具失败（`ok:false`，错误文本是映射后的内容），使模型能自我纠正。JSON-RPC 协议错误 SHALL 变成可归因失败（含服务器名、`code` 与 `message`）。显式调用时限到达时 SHALL 变成可归因失败并写出实际毫秒数，未配置总时限时不得仅因经过固定时长而失败。`resultType: "input_required"`（MRTR）SHALL 变成可归因失败（说明该工具需要客户端交互、本版不支持），MUST NOT 假装成功、MUST NOT 自动重试。`structuredContent` 在 `content` 为空时 SHALL 以 JSON 文本形式交给模型。

对未连接、已移除或未知的 `mcp__` 工具名，调用 SHALL 返回可归因失败（含名字、服务器与原因），MUST NOT 落到通用 `Unknown tool` 文案、MUST NOT 静默成功。

同一轮里并发在途的多个 MCP 调用 SHALL 用互不相同的请求 id 并各自配对响应，MUST NOT 把 A 的结果交给 B（工具调用允许并发段，见 `agent-runtime`）。

#### Scenario: 正常往返

- **WHEN** 模型对 `mcp__fixture__echo` 发起 `tool_use`，参数是 `{"text":"hi"}`
- **THEN** 假服务端收到 `tools/call`，其 `params.name` 为 `echo`、`params.arguments` 为 `{"text":"hi"}`；工具结果文本等于服务端 `text` 块内容，工具卡片状态为完成

#### Scenario: 图片块给出可见占位

- **WHEN** 服务端 `tools/call` 回一个 `{type:"image", mimeType:"image/png", data:<base64>}` 块
- **THEN** 工具结果含 `image` 字样、`image/png` 与字节数，并说明本版不转发图片；MUST NOT 是空结果

#### Scenario: 工具执行错误交给模型

- **WHEN** 服务端回 `{result:{content:[{type:"text",text:"invalid date"}], isError:true}}`
- **THEN** 该次调用是失败（`ok:false`），错误文本含 `invalid date`，工具卡片状态为 error

#### Scenario: 协议错误与超时都可归因

- **WHEN** 服务端对 `tools/call` 回 JSON-RPC 错误 `{code:-32602,message:"Unknown tool: x"}`，另一端配置了明确的调用时限且对另一个工具永不回包
- **THEN** 前者错误文本含 `-32602` 与 `Unknown tool: x`；后者在 `tool_call_timeout_ms` 后失败，文本含实际毫秒数与工具名

#### Scenario: MRTR 显式不支持

- **WHEN** 服务端回 `resultType: "input_required"`
- **THEN** 该次调用失败，错误文本说明需要客户端输入、本版不支持；服务端没有收到任何 `inputResponses` 重试请求

#### Scenario: 服务器断开后的调用

- **WHEN** 某服务器的子进程已退出，模型调用它的一个 `mcp__` 工具
- **THEN** 调用触发一次重连尝试；重连失败时结果失败并含服务器名与原因，MUST NOT 静默成功或挂起到无限

#### Scenario: 已移除的工具名

- **WHEN** 模型调用一个曾存在但当前已从服务端工具集中消失的 `mcp__` 名字
- **THEN** 结果失败并点名该名字与服务器，MUST NOT 返回通用 `Unknown tool`

#### Scenario: 缺省长任务和断开

- **WHEN** 未设置调用总时限，调用持续超过 120 秒且服务仍正常处理
- **THEN** 保留原请求并可取消。无关事件不能冒充本次进展，失联或授权撤销及时结束等待，不能自动重发有副作用的操作

### Requirement: 连接生命周期与进程回收

启动时 MCP 连接与发现 SHALL 与既有启动流程**并发**进行且**不阻塞**「工具清单就绪」门禁：第一轮请求可以不含 MCP 工具（发现完成的下一轮才有），MUST NOT 为等 MCP 而延迟或拒绝发送。每个服务器 SHALL 独立按 `connect_timeout_ms` 连接，一项失败只影响该项。

配置写盘后的进程内同步 SHALL 按服务器做差量：项逐字段相同 ⇒ 保留现有连接；改动或新增 ⇒ 关闭旧的并按新配置连接；删除 ⇒ 关闭并移除其工具。MUST NOT 因一项变化重连全部服务器。

断线恢复 SHALL 是**按需重连**：`tools/call` 前若连接不可用，SHALL 尝试重连一次（受 `connect_timeout_ms` 约束）并刷新工具集；仍失败则本次调用返回可归因失败。MUST NOT 在后台自动重试、MUST NOT 为重连发明退避次数或间隔常量、MUST NOT 自动重发上一次调用（工具可能非幂等）。

stdio 子进程关闭 SHALL 按「关闭 stdin → 等它自行退出（不超过 `shutdown_timeout_ms`）→ 强制终止」的顺序，Windows 上强制终止 SHALL 杀进程树（例如 `taskkill /PID <pid> /T /F`），MUST NOT 留下孙进程孤儿。无头核心停机、旧界面框架 应用退出、以及管理器被关闭 SHALL 都执行该回收；MUST NOT 依赖「父进程退出会带走子进程」这种不成立的假设。关闭期间在途调用 SHALL 以可归因失败结束（不静默丢弃、不永远挂起）。

#### Scenario: 慢/坏服务端不阻塞发送

- **WHEN** 配置了一个永远不回包的 stdio 服务端，应用启动后立刻发送一条消息
- **THEN** 该轮请求 SHALL 正常发出（工具清单里没有该服务器的工具），而不是被挡住或延迟

#### Scenario: 改配置原地重连

- **WHEN** 运行中把服务器 A 的 `args` 改一项并写盘同步，服务器 B 不变
- **THEN** A 被关闭并按新配置重连（日志可辨），B 的连接不被关闭（无重连日志）

#### Scenario: 删除服务器后工具消失

- **WHEN** 同步后的 `mcp.servers` 不再含服务器 A
- **THEN** A 的进程被关闭、其 `mcp__A__*` 工具从下一次装配的工具清单中消失

#### Scenario: 断线后重连成功

- **WHEN** 假 stdio 服务端进程被杀掉，随后模型调用它的一个工具且该服务端可再次启动
- **THEN** 调用触发一次重连、重连成功后按原始名发出 `tools/call` 并返回结果

#### Scenario: 关闭不留孤儿

- **WHEN** 一个假服务端脚本自身再起一个子进程，连接随后被关闭
- **THEN** 关闭返回后两个进程都不在运行（按 pid 检查），且关闭耗时不超过 `shutdown_timeout_ms` 加合理余量

### Requirement: 状态与可观测性

系统 SHALL 为每个配置的服务器维护可读状态：名字、传输、状态（`disabled` / `connecting` / `connected` / `failed`）、时代与协商版本、工具数、最后错误。连接、发现、重连、关闭、失败 SHALL 各写一行日志，含服务器名与可归因原因；stdio 的 stderr SHALL 逐行进日志但 MUST NOT 被当作错误判定（规范明确 stderr 不是错误信号）。

无头核心 SHALL 提供 `mcp.status` 方法返回这些状态（按名字排序；未配置时返回空列表而不是错误）；方法名 SHALL 出现在 `kCoreRpcMethodNames` 且与 `_registerMethods` 一致（漏注册抛错），并出现在用户文档的 RPC 表里（按表行核对）。

#### Scenario: 状态反映三种情形

- **WHEN** 配置里有一个连上的服务器、一个连不上的服务器、一个 `enabled:false` 的服务器，调用 `mcp.status`
- **THEN** 返回三项：连上的 `state=connected` 且 `toolCount` 为其工具数、带 `era`/`protocolVersion`；连不上的 `state=failed` 且 `lastError` 非空；禁用的 `state=disabled` 且未建立连接

#### Scenario: 未配置时是空表

- **WHEN** 没有 `mcp` 配置时调用 `mcp.status`
- **THEN** 返回 `{servers: []}`（成功响应，不是错误码）

#### Scenario: 方法清单与文档一致

- **WHEN** 核心启动并注册方法，对照 `Docs/user-guide/web-core-shim.md` 的 RPC 表
- **THEN** `mcp.status` 可被调用、`kCoreRpcMethodNames` 与实现一致，且文档 RPC 表里有它独立一行

#### Scenario: 失败日志可归因

- **WHEN** 一个 stdio 服务器的可执行文件不存在
- **THEN** 日志有一行含该服务器名、`command` 原文与「找不到 / 无法启动」这类原因；stderr 行（若有）单独出现

### Requirement: 外部工具的安全告知

MCP 工具的描述 SHALL 含固定告知段，向模型如实说明：该工具由外部 MCP 服务端程序提供（不是 AliasAgent 自带）；它在工作区边界之外、以本应用用户的权限运行；**没有沙箱、没有审批提示、效果不可撤销**；其名称、描述与参数 schema 由该服务端提供且未经验证。

本能力 MUST NOT 增加工具执行前的确认弹窗、权限模式、危险操作拦截或沙箱（本产品是零审批的全权限设计，见 `CLAUDE.md` 与 `Docs/rejected-approaches.md` 第 24、25 条）；MUST NOT 把「没有沙箱 / 没有审批」写成缺陷或待办。服务端 `instructions` MUST NOT 被注入系统提示词。

#### Scenario: 描述含告知段

- **WHEN** 读取任一已发现 MCP 工具的定义
- **THEN** 其 `description` 含「external MCP server」「no sandbox」「no approval」「cannot be undone」等告知字样，以及原始名与服务器名

#### Scenario: 不新增审批或沙箱

- **WHEN** 模型调用任一 MCP 工具
- **THEN** 执行路径上没有任何「等待用户确认」的分支或权限模式开关；工具直接执行并把结果回喂

#### Scenario: 不注入服务端 instructions

- **WHEN** `server/discover`（或 legacy `initialize`）的结果里带 `instructions`
- **THEN** 实际请求的系统提示词不因它而改变（该字段只进日志/状态，不进入提示词）

### Requirement: MCP 目录分页保留有效进展

MCP 发现 SHALL 区分连接、单页和整体发现过程，逐页核对游标与当前身份。MUST NOT 因整次发现超过一次连接等待就丢弃正常推进的分页。

#### Scenario: 多页进展或重复游标
- **WHEN** 每页均按时返回但总耗时较长，或后续响应重复前一游标
- **THEN** 前者允许读到完整目录，后者停止并报告原因。不能用不完整数据覆盖已确认目录或自动调用工具

### Requirement: agent 自助注册工具（mcp_register / mcp_unregister / mcp_list）

系统 SHALL 提供三个内置工具：`mcp_register`（注册或更新一个 MCP 服务器，参数 = 服务器名 + 与「MCP 服务器配置块」要求同形的 stdio 或 Streamable HTTP 传输配置 + 可选 `enabled`）、`mcp_unregister`（按名注销）、`mcp_list`（返回各服务器状态，薄适配既有状态快照）。三者 SHALL 注册进现行核心工具目录并进入基础工具清单；模板用工具子集排除时 SHALL NOT 出现在该 Agent 请求里。三者 SHALL 是核心注册服务的薄适配器，MUST NOT 自带第二份校验或写盘逻辑。

`mcp_list` SHALL 只读状态。`mcp_register` 和 `mcp_unregister` 的工具描述 SHALL 告知两者会**修改持久应用配置**（写入 `config.json` 的 `mcp` 块、重启后仍生效）；stdio 服务器将**以本机用户权限启动进程**；没有沙箱、没有审批提示、效果不可撤销（沿用「外部工具的安全告知」的诚实告知立场，MUST NOT 增加确认弹窗或权限模式）。`mcp_register` 的描述 SHALL 说明：注册成功后新工具从**下一次模型请求**起可用（当前在途请求不含它们）。

校验 SHALL 先于写盘：服务器名违反 `[A-Za-z0-9_-]{1,32}`、同时给 `command` 与 `url`、两者都不给、`args`/`env`/`headers` 形状非法、`enabled` 非布尔——SHALL 返回 `ok:false` 且 `config.json` 未被修改，错误可归因（哪个键、什么原因）。`mcp_unregister` 对不存在的名字 SHALL 返回可归因失败，MUST NOT 静默成功。

#### Scenario: 成员缺少工作授权

- **WHEN** 成员未领取任务或执行授权已经失效，且没有适用的工具豁免
- **THEN** 注册与注销 SHALL 在写入或启动服务前被拒绝，MCP 来源重绑后旧的工具豁免 SHALL NOT 继续生效

#### Scenario: 注册成功并返回发现工具清单

- **WHEN** 模型调用 `mcp_register` 注册一个可连接的假 stdio 服务器
- **THEN** 结果 `ok:true`、`state:"connected"`，且 `tools` 列出该服务器全部 `mcp__<名>__*` 公开名（只列名，不含 schema）；`config.json` 的 `mcp.servers` 含该条目

#### Scenario: 校验失败不写盘

- **WHEN** 模型调用 `mcp_register` 同时给 `command` 与 `url`（或服务器名含空格）
- **THEN** 结果 `ok:false` 且错误点名原因；`config.json` 与注册前逐字节相同，无任何连接动作

#### Scenario: 已注册但连不上

- **WHEN** 模型注册一个 command 不存在的 stdio 服务器
- **THEN** 结果 `ok:true`、`state:"failed"` 且 `error` 含可归因原因；条目保留在 `config.json`（与手编的死服务器同待遇），`mcp_list` 可见其为 failed

#### Scenario: 注销与未知名字

- **WHEN** 先注销一个已注册服务器，再注销一次同名
- **THEN** 第一次 `ok:true` 且条目从 `config.json` 移除；第二次 `ok:false` 点名该名字不存在

#### Scenario: 模板排除后工具不出现

- **WHEN** 某 Agent 模板的工具清单不含 `mcp_register`
- **THEN** 该 Agent 的请求工具定义里没有它（其余模板不受影响）

### Requirement: 注册写路径与持久化

注册/注销 SHALL 走唯一写路径：读**最新** `config.json` → 修改 `mcp` 块 → 整份写回（沿用「保存配置不丢 mcp 块」的保真口径，providers / agent_types / profile 等其它块 MUST NOT 受影响）→ 触发现有 Rust MCP 管理器的差量同步。写盘 SHALL 串行（复用核心配置写回路径），MUST NOT 引入第二把锁或与 `config.save` 竞争的并行写。

注册条目 SHALL 持久化：核心重启后按既有启动路径自动连接（与用户手编 config.json 完全等价）。同名注册 SHALL 等价于更新：旧连接关闭、按新配置重连（复用既有差量场景「改配置原地重连」），MUST NOT 发明第二套更新语义。

#### Scenario: 写路径不动其它块

- **WHEN** 在含 providers、agent_types、profile 与既有 mcp 服务器的配置上注册新服务器
- **THEN** 写回后其它块逐字段不变，既有服务器条目不变，仅 `mcp.servers` 多一项

#### Scenario: 重启后仍在

- **WHEN** agent 注册一个服务器后核心重启
- **THEN** 启动路径按 `config.json` 的 `mcp` 块自动连接该服务器，其工具出现在装配清单（与用户手编等价）

#### Scenario: 同名注册即更新

- **WHEN** 对已连接的服务器 A 以不同 `args` 再次 `mcp_register`
- **THEN** A 的旧连接被关闭、按新配置重连（日志可辨），其它服务器连接不动；结果反映新配置的发现结果

### Requirement: 注册的即时生效

注册写盘且发现完成后，**下一次装配**的请求工具清单 SHALL 含新服务器的 `mcp__*` 工具（沿用装配每轮现读），MUST NOT 要求重启、重建 Agent 实例或用户再发一条特定消息。注销后下一轮装配 SHALL 不再含其工具。`mcp_register` 返回前 SHALL await 该服务器的连接与 `tools/list`（受 `connect_timeout_ms` 约束），使结果里的工具清单是真实发现结果而非预期。

#### Scenario: 注册后下一次请求即可调用

- **WHEN** 模型在第 N 轮调用 `mcp_register` 成功，第 N+1 轮对其中一个新工具发起 `tool_use`
- **THEN** 第 N+1 轮请求的 tools 含该 `mcp__` 工具，调用按既有路由到达服务器并返回结果

#### Scenario: 注销后下一轮消失

- **WHEN** 模型调用 `mcp_unregister` 注销服务器 A
- **THEN** 下一轮装配的工具清单不含 `mcp__A__*`，再调用该名按「已移除的工具名」可归因失败

#### Scenario: 一次发送的后续请求与过期调用

- **WHEN** 网关在一次用户发送内再次请求模型，或者核心重新装配外部工具桥
- **THEN** 核心 SHALL 同步更新定义和来源快照，保持只允许纠错工具的请求限制。已发出的调用在对应来源被替代或删除重建后 SHALL 被拒绝。当前外部客户端已缓存的目录不作热更新保证。

#### Scenario: 注册禁用项或非法参数

- **WHEN** 本机传入 name 和扁平传输字段
- **THEN** enabled 为 false 时 SHALL 保存 disabled 且不启动。显式 null、跨传输键、畸形配置和不存在的注销 SHALL 在任何写盘或连接前拒绝，旧配置也不触发迁移。等待被替代时 SHALL 返回 superseded。配对设备 SHALL NOT 获得本机注册权限。

### Requirement: MCP 注册的 RPC 面

无头核心 SHALL 提供 `mcp.register` 与 `mcp.unregister` 方法，参数与结果同 agent 工具面（同一实现）；方法名 SHALL 在 Rust RPC 分发与管理 CLI 方法清单中一致，写入仅向受信本机管理调用方开放，并出现在用户文档的 RPC 表里（按表行核对）。`mcp.status` 行为不变。

#### Scenario: RPC 注册与工具注册等价

- **WHEN** 客户端经 `mcp.register` 注册假服务器，随后装配获准成员的工具清单
- **THEN** 该服务器工具出现（与 agent 工具注册后的状态一致），`mcp.status` 显示 connected

#### Scenario: 方法清单与文档一致

- **WHEN** 核心启动并注册方法，对照 `Docs/user-guide/web-core-shim.md` 的 RPC 表
- **THEN** `mcp.register` / `mcp.unregister` 可被调用、清单与实现一致，且文档 RPC 表里各有独立一行

### Requirement: 按启动事实与实际效果确认服务能力

成员注册 SHALL 保留原传输、授权及裸解释器校验。工具效果 MUST 绑定可信能力、具体资源和服务代次，不能仅从名称或环境变量推导。

#### Scenario: 同名程序行为不同

- **WHEN** 无参独立程序恰与解释器同名，或已识别的裸解释器改了文件名但仍没有入口
- **THEN** 前者按有效配置走授权发现流程，后者在写入和启动前提示补全。输入未核实时不得谎报已连接

#### Scenario: 等价读取与非读取

- **WHEN** 两种公开工具采用不同参数名读取同一资源，其他调用仅列目录、指向其他服务或未能读取
- **THEN** 仅契约与回执能证实的读取按目标逐项计入。未知效果保留为未知，不能只据调用成功宣布读到内容

#### Scenario: 只调整全局超时

- **WHEN** 连接条目和工具定义不变，修改全局连接或调用时间限制
- **THEN** 连接和代次保留，原在途操作和有效回执不因这次修改被作废。新限制用于后续相应操作，真实服务变更仍撤销旧身份

#### Scenario: 逐项确认实际读取

- **WHEN** 已确认的适配器返回批量结果，或其他服务返回与请求 URI 对应的内嵌文本
- **THEN** 仅确认当前执行、实际代次及目标可唯一对齐的成功资源。普通调用、链接、部分错误、缺项和不明确的分隔不能代替缺失的目标

#### Scenario: 连接和服务资源分别表达

- **WHEN** 存量工作含 serviceName 和 path，新任务只用文字说明连接和读取要求
- **THEN** 原约束按旧证据保留。新派工不接收这些目标字段，实际接入与读取工具继续核对自身参数、对应服务及真实执行回执

