## MODIFIED Requirements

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

## ADDED Requirements

### Requirement: MCP 目录分页保留有效进展

MCP 发现 SHALL 区分连接、单页和整体发现过程，逐页核对游标与当前身份。MUST NOT 因整次发现超过一次连接等待就丢弃正常推进的分页。

#### Scenario: 多页进展或重复游标
- **WHEN** 每页均按时返回但总耗时较长，或后续响应重复前一游标
- **THEN** 前者允许读到完整目录，后者停止并报告原因。不能用不完整数据覆盖已确认目录或自动调用工具
