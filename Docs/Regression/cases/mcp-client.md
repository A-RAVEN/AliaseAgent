# mcp-client

[全测说明](../README.md) · [规格目录](../specs.md)。禁止额外采集对话数据。以下为用例合同，旧版或在途合同不授权执行与当前规则冲突的操作。

### S-d2943b94761fbb83.fdca2c5cfadc7ca7 没有 mcp 块时行为不变

**MCP 服务器配置块** · 主规格

- **WHEN** 配置文件里没有 `mcp` 键（或 `servers` 为空对象）时启动
- **THEN** 请求里的工具清单与改动前逐字一致（不含任何 `mcp__` 前缀的工具），且不出现任何 MCP 日志、子进程或网络连接

### S-23430362df4c3645.147f9d3d7c375c87 stdio 与 HTTP 两种服务器都能配置

**MCP 服务器配置块** · 主规格

- **WHEN** `servers` 同时含 `{command: <可执行路径>, args: [...]}` 与 `{url: <本机假 HTTP 服务端>}` 两项
- **THEN** 两项都解析成功（前者判为 stdio、后者判为 Streamable HTTP），各自按自己的传输去连接

### S-836481881289a665.33ca9972fd01b37d 非法项点名且不拖垮其它项

**MCP 服务器配置块** · 主规格

- **WHEN** `servers` 里一项同时给了 `command` 与 `url`、另一项完全合法
- **THEN** 非法项的失败信息含其服务器名与「同给 command 与 url」这类原因；合法项仍连接成功并暴露工具；应用启动不被阻塞

### S-2b1768d26650ee96.1c0ca8e51c05a9b8 服务器名不合法

**MCP 服务器配置块** · 主规格

- **WHEN** `servers` 的键含空格、中文或超过 32 字符
- **THEN** 该服务器被拒绝并点名（原因说明允许的字符集与长度），其它服务器不受影响

### S-f01b6302771391ec.17387bad13f1fa0d 超时非法回落缺省并留日志

**MCP 服务器配置块** · 主规格

- **WHEN** `connect_timeout_ms` 写成 `0`、负数或字符串
- **THEN** 生效值等于缺省 `60000`，且日志有一行点名键名与实际值（只报一次，不重复刷屏）

### S-1c7fc05fb3099bbf.01bc4e0b9bffacbc 保存配置不丢 mcp 块

**MCP 服务器配置块** · 主规格

- **WHEN** 读入一份含 `mcp` 块的配置，改一个 provider 的 `api_key` 后整份保存，再读回
- **THEN** `mcp` 块与其中每个服务器项逐字段相同（含 `env` / `headers` / `enabled`）

### S-9afeb1c3081ed570.b8e24c4b14067d27 显式长调用时限

**MCP 服务器配置块** · 主规格

- **WHEN** 用户设置 `tool_call_timeout_ms` 为 900000，保存后重新读取配置并查看状态
- **THEN** 显示和执行均使用 900000 毫秒，不回退到 120000。非法值说明具体字段、原因与实际采用的策略，不能静默替换或溢出

### S-2a74f4851050acd9.6bda7e95c6701959 modern 服务端

**协议时代判定与版本协商** · 主规格

- **WHEN** 假服务端对 `server/discover` 回 `{result:{supportedVersions:["2026-07-28"], capabilities:{tools:{}}}}`
- **THEN** 连接判为 modern，版本为 `2026-07-28`；后续 `tools/list` 请求的 `_meta` 含该版本与客户端能力，HTTP 传输下 `MCP-Protocol-Version` 头等于该版本

### S-c4ee283aefb99736.cc9df485b0901456 legacy 服务端回退 initialize

**协议时代判定与版本协商** · 主规格

- **WHEN** 假服务端对 `server/discover` 回 JSON-RPC 错误 `-32601`，而对 `initialize` 回 `{protocolVersion:"2025-06-18", capabilities:{tools:{}}}`
- **THEN** 连接判为 legacy：客户端发出 `initialize` 后发出 `notifications/initialized`（该通知不带 id），后续请求不带 modern `_meta`；HTTP 传输下后续请求带 `Mcp-Session-Id`

### S-63791cf20869843b.c1759421353fab30 版本不支持时失败可见

**协议时代判定与版本协商** · 主规格

- **WHEN** modern 服务端对首选版本回 `-32022` 且 `data.supported` 只有一个本端不支持的版本
- **THEN** 连接失败，错误信息含服务端支持的版本列表与本端支持的版本，且不发出 `tools/list`

### S-74e62dca879e1495.eb9fbdb9faa774b9 探针无响应回退 legacy，两段原因都写出

**协议时代判定与版本协商** · 主规格

- **WHEN** 假服务端对 `server/discover` 永不回包，对 `initialize` 也不回包
- **THEN** 探针在 `connect_timeout_ms` 后按 legacy 回退并发出 `initialize`；`initialize` 也超时后连接失败，错误信息同时含「探针超时 N ms」与「initialize 失败/超时」两段原因，且不含「已经连上」的假成功

### S-162577a07a5de5b8.5177ea375e78efd1 分页把多页拼成一份工具集

**工具发现与翻译** · 主规格

- **WHEN** 假服务端第一页回 2 个工具 + `nextCursor`，第二页回 1 个工具且无 `nextCursor`
- **THEN** 该服务器暴露 3 个工具，且第二页请求带上了第一页给的 `cursor`

### S-3a26888398853075.df4f4d9ddaf73108 重复游标判定失败

**工具发现与翻译** · 主规格

- **WHEN** 假服务端每页都回同一个 `nextCursor`
- **THEN** 发现失败，错误信息含服务器名与重复的游标值；该服务器不注册任何工具（保留上一代，若之前有）

### S-8a32465313de5c70.4e9ad92bc0aa4ab5 带点号与超长原始名

**工具发现与翻译** · 主规格

- **WHEN** 服务端返回原始名 `admin.tools.list` 与一个 120 字符的原始名
- **THEN** 前者的公开名被归一化并带 12 位哈希后缀，后者总长 ≤128；两个公开名都能路由回各自的原始名（服务端收到的 `params.name` 与原始名逐字相同）

### S-8ea5fd25949fc183.84b5259c677f8ed7 schema 原样透传

**工具发现与翻译** · 主规格

- **WHEN** 服务端 `inputSchema` 含嵌套对象、数组、枚举与 `required`
- **THEN** 交给模型的 `input_schema` 与它逐字段相等（只发生 `inputSchema` → `input_schema` 的键名翻译）

### S-a659508d9ff4c0cf.f8c15333e548bc09 冲突保留上一代

**工具发现与翻译** · 主规格

- **WHEN** 某服务器先成功注册 2 个工具，随后刷新时返回两个原始名映射到同一公开名的工具
- **THEN** 刷新被判失败并点名冲突的两项；模型仍看到上一代的 2 个工具

### S-e8af2c2b17a851e2.738e9104bd9c5b79 正常往返

**调用路由与结果映射** · 主规格

- **WHEN** 模型对 `mcp__fixture__echo` 发起 `tool_use`，参数是 `{"text":"hi"}`
- **THEN** 假服务端收到 `tools/call`，其 `params.name` 为 `echo`、`params.arguments` 为 `{"text":"hi"}`；工具结果文本等于服务端 `text` 块内容，工具卡片状态为完成

### S-08ebbde035eaf13c.6991e8b491e2dfd5 图片块给出可见占位

**调用路由与结果映射** · 主规格

- **WHEN** 服务端 `tools/call` 回一个 `{type:"image", mimeType:"image/png", data:<base64>}` 块
- **THEN** 工具结果含 `image` 字样、`image/png` 与字节数，并说明本版不转发图片；MUST NOT 是空结果

### S-74a75e3be45441a4.4217335aea993c65 工具执行错误交给模型

**调用路由与结果映射** · 主规格

- **WHEN** 服务端回 `{result:{content:[{type:"text",text:"invalid date"}], isError:true}}`
- **THEN** 该次调用是失败（`ok:false`），错误文本含 `invalid date`，工具卡片状态为 error

### S-b3453705ee677390.4e83b4577ded3ebb 协议错误与超时都可归因

**调用路由与结果映射** · 主规格

- **WHEN** 服务端对 `tools/call` 回 JSON-RPC 错误 `{code:-32602,message:"Unknown tool: x"}`，另一端配置了明确的调用时限且对另一个工具永不回包
- **THEN** 前者错误文本含 `-32602` 与 `Unknown tool: x`；后者在 `tool_call_timeout_ms` 后失败，文本含实际毫秒数与工具名

### S-ae68d11326a19b62.95ada1d3efc6d9ee MRTR 显式不支持

**调用路由与结果映射** · 主规格

- **WHEN** 服务端回 `resultType: "input_required"`
- **THEN** 该次调用失败，错误文本说明需要客户端输入、本版不支持；服务端没有收到任何 `inputResponses` 重试请求

### S-70d0dc7f3faed8d0.51cbd71f1b4647a2 服务器断开后的调用

**调用路由与结果映射** · 主规格

- **WHEN** 某服务器的子进程已退出，模型调用它的一个 `mcp__` 工具
- **THEN** 调用触发一次重连尝试；重连失败时结果失败并含服务器名与原因，MUST NOT 静默成功或挂起到无限

### S-e39792039ce9d539.51cdd3f8ec17c84d 已移除的工具名

**调用路由与结果映射** · 主规格

- **WHEN** 模型调用一个曾存在但当前已从服务端工具集中消失的 `mcp__` 名字
- **THEN** 结果失败并点名该名字与服务器，MUST NOT 返回通用 `Unknown tool`

### S-733831acc05b5856.273fd931d98a8193 缺省长任务和断开

**调用路由与结果映射** · 主规格

- **WHEN** 未设置调用总时限，调用持续超过 120 秒且服务仍正常处理
- **THEN** 保留原请求并可取消。无关事件不能冒充本次进展，失联或授权撤销及时结束等待，不能自动重发有副作用的操作

### S-21db0d0793415917.c84f5494ba62c853 慢/坏服务端不阻塞发送

**连接生命周期与进程回收** · 主规格

- **WHEN** 配置了一个永远不回包的 stdio 服务端，应用启动后立刻发送一条消息
- **THEN** 该轮请求 SHALL 正常发出（工具清单里没有该服务器的工具），而不是被挡住或延迟

### S-1e804eefa957761a.f37e210b3df03c0b 改配置原地重连

**连接生命周期与进程回收** · 主规格

- **WHEN** 运行中把服务器 A 的 `args` 改一项并写盘同步，服务器 B 不变
- **THEN** A 被关闭并按新配置重连（日志可辨），B 的连接不被关闭（无重连日志）

### S-428d7bc2d8555da5.a534e18a75a6d289 删除服务器后工具消失

**连接生命周期与进程回收** · 主规格

- **WHEN** 同步后的 `mcp.servers` 不再含服务器 A
- **THEN** A 的进程被关闭、其 `mcp__A__*` 工具从下一次装配的工具清单中消失

### S-c4cd1c204f1888e6.6c853650b9d26da3 断线后重连成功

**连接生命周期与进程回收** · 主规格

- **WHEN** 假 stdio 服务端进程被杀掉，随后模型调用它的一个工具且该服务端可再次启动
- **THEN** 调用触发一次重连、重连成功后按原始名发出 `tools/call` 并返回结果

### S-f5e6e09898dbb4b6.2fb132139de5b441 关闭不留孤儿

**连接生命周期与进程回收** · 主规格

- **WHEN** 一个假服务端脚本自身再起一个子进程，连接随后被关闭
- **THEN** 关闭返回后两个进程都不在运行（按 pid 检查），且关闭耗时不超过 `shutdown_timeout_ms` 加合理余量

### S-43b5c80664f3156e.400fa4a7211b7f84 状态反映三种情形

**状态与可观测性** · 主规格 / fix-member-mcp-registration (MODIFIED)

- **WHEN** 配置里有一个连上的服务器、一个连不上的服务器、一个 `enabled:false` 的服务器，调用 `mcp.status`
- **THEN** 返回三项：连上的 `state=connected` 且 `toolCount` 为其工具数、带 `era`/`protocolVersion`；连不上的 `state=failed` 且 `lastError` 非空；禁用的 `state=disabled` 且未建立连接

### S-09bcb3fc116e4d6b.7236ac7c967f25e7 未配置时是空表

**状态与可观测性** · 主规格 / fix-member-mcp-registration (MODIFIED)

- **WHEN** 没有 `mcp` 配置时调用 `mcp.status`
- **THEN** 返回 `{servers: []}`（成功响应，不是错误码）

### S-e14a61b889be8988.ac01fa6527291e03 方法清单与文档一致

**状态与可观测性** · 主规格 / fix-member-mcp-registration (MODIFIED)

- **WHEN** 核心启动并注册方法，对照 `Docs/user-guide/web-core-shim.md` 的 RPC 表
- **THEN** `mcp.status` 可被调用、`kCoreRpcMethodNames` 与实现一致，且文档 RPC 表里有它独立一行

### S-de3074bf01e77091.d1011954de34eb7e 失败日志可归因

**状态与可观测性** · 主规格

- **WHEN** 一个 stdio 服务器的可执行文件不存在
- **THEN** 日志有一行含该服务器名、`command` 原文与「找不到 / 无法启动」这类原因；stderr 行（若有）单独出现

### S-de3074bf01e77091.5ac466bdebd16dd9 失败日志可归因

**状态与可观测性** · fix-member-mcp-registration (MODIFIED)

- **WHEN** 一个 stdio 服务器的可执行文件不存在
- **THEN** 日志有一行含该服务器名、启动阶段与「找不到 / 无法启动」这类原因；stderr 行（若有）只以独立安全标记出现。不得泄漏 command、args、路径、环境变量、请求头或服务反射值

### S-b772b55f027eeea7.033a0d897366e12d 描述含告知段

**外部工具的安全告知** · 主规格

- **WHEN** 读取任一已发现 MCP 工具的定义
- **THEN** 其 `description` 含「external MCP server」「no sandbox」「no approval」「cannot be undone」等告知字样，以及原始名与服务器名

### S-33168a265a251e38.8c8b371ae2798f1c 不新增审批或沙箱

**外部工具的安全告知** · 主规格

- **WHEN** 模型调用任一 MCP 工具
- **THEN** 执行路径上没有任何「等待用户确认」的分支或权限模式开关；工具直接执行并把结果回喂

### S-cb6edf1cff3e9814.ab71d160f242195e 不注入服务端 instructions

**外部工具的安全告知** · 主规格

- **WHEN** `server/discover`（或 legacy `initialize`）的结果里带 `instructions`
- **THEN** 实际请求的系统提示词不因它而改变（该字段只进日志/状态，不进入提示词）

### S-62dbfbe2b7942c2f.8e2ba17fb6185d9f 多页进展或重复游标

**MCP 目录分页保留有效进展** · 主规格

- **WHEN** 每页均按时返回但总耗时较长，或后续响应重复前一游标
- **THEN** 前者允许读到完整目录，后者停止并报告原因。不能用不完整数据覆盖已确认目录或自动调用工具

### S-44a73c5f62d42ebc.b7e6b64038453f41 成员缺少工作授权

**agent 自助注册工具（mcp_register / mcp_unregister / mcp_list）** · 主规格 / fix-member-mcp-registration (MODIFIED)

- **WHEN** 成员未领取任务或执行授权已经失效，且没有适用的工具豁免
- **THEN** 注册与注销 SHALL 在写入或启动服务前被拒绝，MCP 来源重绑后旧的工具豁免 SHALL NOT 继续生效

### S-c9d636b984baf76e.7abadb54a70d5066 注册成功并返回发现工具清单

**agent 自助注册工具（mcp_register / mcp_unregister / mcp_list）** · 主规格

- **WHEN** 模型调用 `mcp_register` 注册一个可连接的假 stdio 服务器
- **THEN** 结果 `ok:true`、`state:"connected"`，且 `tools` 列出该服务器全部 `mcp__<名>__*` 公开名（只列名，不含 schema）；`config.json` 的 `mcp.servers` 含该条目

### S-c9d636b984baf76e.72d2c8e61008b596 注册成功并返回发现工具清单

**agent 自助注册工具（mcp_register / mcp_unregister / mcp_list）** · fix-member-mcp-registration (MODIFIED)

- **WHEN** 模型调用 `mcp_register_stdio` 注册一个可连接的假 stdio 服务器
- **THEN** 结果 `ok:true`、`state:"connected"`，且 `tools` 列出该服务器全部 `mcp__<名>__*` 公开名（只列名，不含 schema）；`config.json` 的 `mcp.servers` 含该条目

### S-3ce5a9f08901c2b6.bf27059df1244d47 校验失败不写盘

**agent 自助注册工具（mcp_register / mcp_unregister / mcp_list）** · 主规格 / fix-member-mcp-registration (MODIFIED)

- **WHEN** 模型调用 `mcp_register` 同时给 `command` 与 `url`（或服务器名含空格）
- **THEN** 结果 `ok:false` 且错误点名原因；`config.json` 与注册前逐字节相同，无任何连接动作

### S-6510936b66b57bc2.5a2055bedf9aed46 已注册但连不上

**agent 自助注册工具（mcp_register / mcp_unregister / mcp_list）** · 主规格 / fix-member-mcp-registration (MODIFIED)

- **WHEN** 模型注册一个 command 不存在的 stdio 服务器
- **THEN** 结果 `ok:true`、`state:"failed"` 且 `error` 含可归因原因；条目保留在 `config.json`（与手编的死服务器同待遇），`mcp_list` 可见其为 failed

### S-3a85a95f732ddef8.e3ea35f4094c3d90 注销与未知名字

**agent 自助注册工具（mcp_register / mcp_unregister / mcp_list）** · 主规格 / fix-member-mcp-registration (MODIFIED)

- **WHEN** 先注销一个已注册服务器，再注销一次同名
- **THEN** 第一次 `ok:true` 且条目从 `config.json` 移除；第二次 `ok:false` 点名该名字不存在

### S-f67a4b170198de02.4e47982ad2fb9bcc 模板排除后工具不出现

**agent 自助注册工具（mcp_register / mcp_unregister / mcp_list）** · 主规格

- **WHEN** 某 Agent 模板的工具清单不含 `mcp_register`
- **THEN** 该 Agent 的请求工具定义里没有它（其余模板不受影响）

### S-f67a4b170198de02.f226d9c83602da30 模板排除后工具不出现

**agent 自助注册工具（mcp_register / mcp_unregister / mcp_list）** · fix-member-mcp-registration (MODIFIED)

- **WHEN** 某 Agent 模板的工具清单不含 `mcp_register`
- **THEN** 该 Agent 的请求工具定义里没有任何注册入口，直接指定别名也不能取得权限，其余模板不受影响

### S-e516b1bad07ad2bb.28a244ceaf5f1d49 写路径不动其它块

**注册写路径与持久化** · 主规格

- **WHEN** 在含 providers、agent_types、profile 与既有 mcp 服务器的配置上注册新服务器
- **THEN** 写回后其它块逐字段不变，既有服务器条目不变，仅 `mcp.servers` 多一项

### S-dd9d01c126e82b10.5f5766b6dce85831 重启后仍在

**注册写路径与持久化** · 主规格

- **WHEN** agent 注册一个服务器后核心重启
- **THEN** 启动路径按 `config.json` 的 `mcp` 块自动连接该服务器，其工具出现在装配清单（与用户手编等价）

### S-4d1e35c2ec792c15.35970e94acabfcc2 同名注册即更新

**注册写路径与持久化** · 主规格

- **WHEN** 对已连接的服务器 A 以不同 `args` 再次 `mcp_register`
- **THEN** A 的旧连接被关闭、按新配置重连（日志可辨），其它服务器连接不动；结果反映新配置的发现结果

### S-ff16f19409c33da0.3776cc24fb2cfe34 注册后下一次请求即可调用

**注册的即时生效** · 主规格

- **WHEN** 模型在第 N 轮调用 `mcp_register` 成功，第 N+1 轮对其中一个新工具发起 `tool_use`
- **THEN** 第 N+1 轮请求的 tools 含该 `mcp__` 工具，调用按既有路由到达服务器并返回结果

### S-cc246349b2cbaa35.5a0f75d7b9f5aa1a 注销后下一轮消失

**注册的即时生效** · 主规格

- **WHEN** 模型调用 `mcp_unregister` 注销服务器 A
- **THEN** 下一轮装配的工具清单不含 `mcp__A__*`，再调用该名按「已移除的工具名」可归因失败

### S-241fe9dcc8645b5e.bdc8995f23a51356 一次发送的后续请求与过期调用

**注册的即时生效** · 主规格

- **WHEN** 网关在一次用户发送内再次请求模型，或者核心重新装配外部工具桥
- **THEN** 核心 SHALL 同步更新定义和来源快照，保持只允许纠错工具的请求限制。已发出的调用在对应来源被替代或删除重建后 SHALL 被拒绝。当前外部客户端已缓存的目录不作热更新保证。

### S-c6e0a51271353783.a106c7b5830db2ae 注册禁用项或非法参数

**注册的即时生效** · 主规格

- **WHEN** 本机传入 name 和扁平传输字段
- **THEN** enabled 为 false 时 SHALL 保存 disabled 且不启动。显式 null、跨传输键、畸形配置和不存在的注销 SHALL 在任何写盘或连接前拒绝，旧配置也不触发迁移。等待被替代时 SHALL 返回 superseded。配对设备 SHALL NOT 获得本机注册权限。

### S-402feffd36179e7b.0ddf7df933fd5bff RPC 注册与工具注册等价

**MCP 注册的 RPC 面** · 主规格

- **WHEN** 客户端经 `mcp.register` 注册假服务器，随后装配获准成员的工具清单
- **THEN** 该服务器工具出现（与 agent 工具注册后的状态一致），`mcp.status` 显示 connected

### S-fe5649c9da3c8d81.7bfb08774ca9156f 方法清单与文档一致

**MCP 注册的 RPC 面** · 主规格

- **WHEN** 核心启动并注册方法，对照 `Docs/user-guide/web-core-shim.md` 的 RPC 表
- **THEN** `mcp.register` / `mcp.unregister` 可被调用、清单与实现一致，且文档 RPC 表里各有独立一行

### S-215296b8ea539d48.cf2f551ba006fbce 同名程序行为不同

**按启动事实与实际效果确认服务能力** · fix-mcp-and-template-tool-selection (ADDED)

- **WHEN** 无参独立程序恰与解释器同名，或已识别的裸解释器改了文件名但仍没有入口
- **THEN** 前者按有效配置走授权发现流程，后者在写入和启动前提示补全。输入未核实时不得谎报已连接

### S-89a48ebb70eb862b.a87f0f567c7c7bb4 等价读取与非读取

**按启动事实与实际效果确认服务能力** · fix-mcp-and-template-tool-selection (ADDED)

- **WHEN** 两种公开工具采用不同参数名读取同一资源，其他调用仅列目录、指向其他服务或未能读取
- **THEN** 仅契约与回执能证实的读取按目标逐项计入。未知效果保留为未知，不能只据调用成功宣布读到内容

### S-196993d610b7e545.35e073dfd9bb4b84 只调整全局超时

**按启动事实与实际效果确认服务能力** · fix-mcp-and-template-tool-selection (ADDED)

- **WHEN** 连接条目和工具定义不变，修改全局连接或调用时间限制
- **THEN** 连接和代次保留，原在途操作和有效回执不因这次修改被作废。新限制用于后续相应操作，真实服务变更仍撤销旧身份

### S-ead7b9c376f8b1a5.71a3dddfa36f08e0 逐项确认实际读取

**按启动事实与实际效果确认服务能力** · fix-mcp-and-template-tool-selection (ADDED)

- **WHEN** 已确认的适配器返回批量结果，或其他服务返回与请求 URI 对应的内嵌文本
- **THEN** 仅确认当前执行、实际代次及目标可唯一对齐的成功资源。普通调用、链接、部分错误、缺项和不明确的分隔不能代替缺失的目标

### S-e3d224fe20a06f44.18bad33348d3f1b3 连接和服务资源分别表达

**按启动事实与实际效果确认服务能力** · fix-mcp-and-template-tool-selection (ADDED)

- **WHEN** 存量工作含 serviceName 和 path，新任务只用文字说明连接和读取要求
- **THEN** 原约束按旧证据保留。新派工不接收这些目标字段，实际接入与读取工具继续核对自身参数、对应服务及真实执行回执

### S-998ac77ae04fa4f2.1122532e49f3e0f5 只呈现所选传输需要的参数

**agent 自助注册工具（mcp_register / mcp_unregister / mcp_list）** · fix-member-mcp-registration (MODIFIED)

- **WHEN** 获准成员获取工具定义
- **THEN** 本地模型定义要求 name、command、args，无参程序填空数组，仅另允许 env、cwd、enabled。服务端兼容无参独立程序，启用裸 Node 且未指定脚本、启动选项或预载时先提示补全 args，不写入或启动。HTTP 入口要求 name、url，仅另允许 headers、enabled。两者禁止额外字段，服务端独立校验，不根据错误输入静默切换传输

### S-6e259750e48b42a7.6f152ff5b3d74dda 旧调用和实际连接结果

**agent 自助注册工具（mcp_register / mcp_unregister / mcp_list）** · fix-member-mcp-registration (MODIFIED)

- **WHEN** 旧调用或 RPC 提交合法的单一传输配置
- **THEN** 使用相同授权和注册服务，保持原配置、持久化和连接状态语义。注册结果以实际发现为准，不将已保存等同于已连接

### S-bef6a2f07597cd41.ceb0aad5dccbdca3 漏填与冲突

**注册错误可安全纠正** · fix-member-mcp-registration (ADDED)

- **WHEN** 兼容调用既未给 command 也未给 url、同时给两者，或专用入口缺必填项、跨传输、字段为空或类型错误
- **THEN** 对应错误准确区分原因。下一次允许纠错的模型输入包含必要的字段结构和纠正方向，不写盘、不联网、不启动服务

### S-356509533a4d2bc4.f53359ca81bdbdc0 保护敏感值并允许有效修订

**注册错误可安全纠正** · fix-member-mcp-registration (ADDED)

- **WHEN** 参数包含本地路径、命令、请求头、URL、环境变量、未知键或服务反射值
- **THEN** 新旧名称及桥接调用的历史、上下文、回执和诊断只保留安全的已知字段结构与必要分类，不回显敏感键值。用户原消息保持原样
- **AND** 同一权限下真正修正参数后可继续，不能因统一脱敏占位误判为重复，也不能靠更换调用编号或无关字段无限重试

### S-2f26a4190fab2a4e.01f752629d4f5631 接入并读取文件

**成员实际使用新服务的依据** · fix-member-mcp-registration (ADDED)

- **WHEN** 成员受托接入指定服务并通过新工具读取文件
- **THEN** 注册成功后下一次可用业务工具的模型请求含对应原生工具。本次授权来源的真实读取成功才具备读取依据，公开结果须能与实际文件核对

### S-6045567689146939.1b043aec2ed8e66c 保存后失败或来源已改变

**成员实际使用新服务的依据** · fix-member-mcp-registration (ADDED)

- **WHEN** 已写入配置但连接失败、被禁用、服务被替换、缺少所需工具或调用返回业务错误
- **THEN** 如实区分已保存和未完成的部分，不能确认已接通并读取。仅要求保存禁用配置时按该目标核对，不强求启动
