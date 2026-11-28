## Why

用户问「接完后能像 DSH 一样调用外部 MCP 服务吗」，并据此要求立项（`TODO.md` 的候选条「MCP 客户端接入 —— 候选，独立」）。现状是：本产品的工具全部是**编译期/启动期写死**的（`read_file`…`run_command` 共十一项基础工具 + 按可用性条件注册的搜索/浏览器工具 + 无条件的 `load_skill`），没有任何途径把**外部**工具接进来。MCP（Model Context Protocol）已是外部工具的事实标准，而本产品自己的模型端点**永远无法**替我们做这件事：DeepSeek 的 Anthropic 兼容端点明确**忽略 `mcp_servers`**、**不支持 `mcp_tool_use` / `mcp_tool_result` 内容块**（`Docs/DeepSeekAPIDoc.md` 的兼容表与内容块表）。因此唯一可行的路线是**由 AliasAgent 自己当 MCP 客户端**：连接外部 MCP 服务端、发现它的工具、翻成现有工具定义交给模型、模型调用时路由到服务端并把结果回喂。模型只看到普通工具，端点不需要任何 MCP 支持 —— 这恰好绕开上面的限制，也是 DSH 的做法（配置 server → 发现工具 → 暴露模型 → 路由调用）。

## What Changes

- **配置**：`config.json` 新增可选 `mcp` 块（`servers` → 每项是 stdio：`command`/`args`/`env`/`cwd`，或 Streamable HTTP：`url`/`headers`），另有 `enabled` 与三个超时配置键。缺省为空 = 行为与今天完全一致；非法项**可归因**（点名服务器与原因），不静默丢弃；`mcp` 块随 `toJson`/`copyWith` 读写（沿用 `spill`/`profile` 块先例）。
- **MCP 客户端（新增能力的核心，全在 Dart 核心侧）**：
  - **传输**：stdio（起子进程，换行分隔 JSON-RPC，stderr 进日志）与 Streamable HTTP（单端点 POST、`Accept` 双类型、JSON 或 SSE 响应、modern 头）。**不做**已弃用的 HTTP+SSE 传输（`2024-11-05`）。
  - **双时代**：按规范最新版（`2026-07-28`）与旧版（`<= 2025-11-25`）共存的状态设计。先发 `server/discover` 探针判时代；**modern** 走逐请求 `_meta`（`protocolVersion`/`clientInfo`/`clientCapabilities`）+ HTTP 必需头；**legacy** 回退 `initialize` 握手 + `notifications/initialized`（HTTP 另带 `Mcp-Session-Id`）。规范原文见新增的 `Docs/MCPDoc.md`。
  - **发现与翻译**：`tools/list`（跟随 `nextCursor` 分页、重复游标即失败）→ 每个工具翻成现有定义形状 `{name, description, input_schema}`；公开名 `mcp__<server>__<raw>`（非法字符归一 + 必要时 12 位 SHA-256 后缀，保证 ≤128 字符的端点硬限）；**原始名只用于线上**（`tools/call` 永远发原始名），完整原始名写进工具说明。
  - **路由**：`Agent` 的请求工具清单无条件追加已发现的 MCP 工具（与 `load_skill` 同层的「全局追加」先例，不进模板清单、不进 `ToolCatalog`）；`tool_use` 命中 `mcp__` 前缀 → 交 MCP 客户端 `tools/call` → 结果块翻成工具结果回喂。
  - **结果语义**：`text` 原样；`image`/`audio`/资源链接/嵌入资源/未知块 → **可见占位说明**（含类型与字节数，不静默丢）；`isError: true` 走工具失败；JSON-RPC 协议错误带 code/message；`resultType: input_required`（MRTR）**不支持**但必须显式报错，不假装成功。
- **生命周期**：启动后并发连接（**不**阻塞既有「工具清单就绪」门禁），配置写盘后原地重连改动的服务器，断线后**按需重连**（下一次调用前重连，成功则刷新工具集；不设自动重试次数/退避参数），stdio 子进程关闭走「关 stdin → 等 → 强杀（Windows 杀进程树）」，核心停机与 Flutter 退出都回收进程（不留孤儿）。
- **可观测**：`[MCP]` 日志逐条点名服务器与原因；工具卡片呈现真实调用与结果；新增核心 RPC `mcp.status` 返回每个服务器的状态/时代/工具数/最后错误。
- **文档**：新增 `Docs/MCPDoc.md`（协议事实源，标抓取时间与来源 URL）、`Docs/user-guide/mcp.md`（怎么配、怎么确认能用、失败长什么样、已知限制）、`Docs/user-guide/configuration.md` 的 `mcp` 块与配置键表、`README.md` 功能索引。
- **明确不做**：MCP 管理界面（`web-management-ui` 的「设置菜单恰好两项」口径刚定，不擅自推翻；状态走 `mcp.status` + 日志 + 工具卡片，管理页留后续 change）；不做沙箱/审批/危险操作确认（零审批产品口径 + `Docs/rejected-approaches.md` 第 24、25 条）；不做 resources/prompts/sampling/elicitation/auth 流程；不把服务端 `instructions` 注入系统提示词；不订阅 `listChanged`。

## Capabilities

### New Capabilities

- `mcp-client`: 本产品作为 MCP 客户端的完整行为规范 —— 配置块、两种传输、双时代判定与版本、工具发现与改名翻译、调用路由与结果映射、连接/重连/进程回收生命周期、可观测性、外部工具的安全告知口径。

### Modified Capabilities

- `agent-runtime`: 「Agent 按生效配置过滤实际工具与请求参数」——工具清单在既有「目录 ∩ 模板清单 + `load_skill` 无条件追加」之上再追加已发现的 MCP 工具；MCP 工具不在 `ToolCatalog`、不进模板清单、也不因模板清单不含它们而消失；`mcp__` 前缀的调用必须路由到 MCP 客户端，未连上/不存在的 MCP 工具必须给可归因失败（不走 `Unknown tool` 静默路径）。
- `startup-tool-readiness`: 明确「MCP 发现**不是**就绪门禁的一部分」——启动时的 MCP 连接与发现可以与第一轮并发进行；门禁仍只覆盖本地工具 + 条件注册的动态工具，第一轮可以看不到 MCP 工具（发现完成后下一轮才有），且不得因此延迟或拒绝发送。
- `web-core-shim`: 新增 `mcp.status` RPC 要求 —— 返回每个配置的服务器的名字、传输、状态、时代/协议版本、工具数、最后错误；方法名进 `kCoreRpcMethodNames` 与用户文档 RPC 表，未配置时返回空表而不是错误。
- `user-documentation`: 新增 MCP 用法文档要求 —— 有 `Docs/user-guide/mcp.md` 并在 README 索引里；`mcp` 块的全部配置键与 `configuration.md` 的配置键表双向一致；MCP 工具名是**运行时发现**的，文档不得声称固定的工具清单；失败症状与已知限制（无沙箱、无审批、不支持 MRTR/HTTP+SSE/管理界面）必须写清。

## Impact

- **代码（Dart 核心，新增）**：`lib/models/mcp_config.dart`（`mcp` 块解析与校验，含 server 名校验、传输推断、超时默认值）；`lib/services/mcp/` 下的客户端层（`mcp_client.dart` 请求-响应/超时/时代判定、`mcp_transport.dart`（`StdioMcpTransport` / `StreamableHttpMcpTransport`）、`mcp_tools.dart`（发现结果 → 公开名与工具定义、结果块 → 文本）、`mcp_manager.dart`（按配置管理连接的进程级单例 + 状态））。
- **代码（Dart 核心，改动）**：`lib/models/app_config.dart`（`mcp` 字段与读写）；`lib/services/agent.dart`（`toolDefinitions` 追加 MCP 工具、`_dispatchToolCall` 路由 `mcp__`）；`lib/services/tool_catalog.dart`（**不改**目录内容，只在注释里说明 MCP 工具为何不入目录）；`lib/core/headless_core.dart`（启动时非阻塞启动 MCP、`config.save` 后原地同步、`core.shutdown` 回收、`mcp.status` 注册与序列化）；`lib/main.dart`（Flutter 侧同样的启动/同步/退出回收）。
- **代码（web）**：不动。MCP 没有新增界面；`mcp.status` 是给后续管理页与测试用的机器可读面。
- **C++ sidecar**：**不动**（MCP 客户端在 Dart 侧，不经 FFI；`sidecar/` 与 `sidecar/test` 零改动）。
- **依赖**：**不新增** pub 依赖（自实现 JSON-RPC 分帧与 SSE 解析；`dart_mcp` 等第三方 SDK 对 `2026-07-28` 时代的支持未核实，不作为依据，见 `Docs/MCPDoc.md` §7）。
- **配置兼容**：`mcp` 是新增可选块，旧配置读作空；旧版本应用读新配置会在保存时丢掉该块（与 `profile`/`core` 块的降级边界同类），需在 `configuration.md` 写明「升级前备份」。
- **测试**：纯逻辑 `test/unit`（配置解析、名字映射/schema 翻译、结果块映射）；协议层 `test/integration`（假 MCP server：stdio 子进程夹具 + 本地 `HttpServer` 假服务端，覆盖两种传输 × 两个时代、超时、错误、分页、进程回收）；装配与路由 `test/integration`（假 sidecar 端到端）；核心 RPC `test/integration`；真模型 + 真 MCP 服务端 `integration_test` + `--tags live`。
- **文档**：`Docs/MCPDoc.md`（新）、`Docs/user-guide/mcp.md`（新）、`Docs/user-guide/configuration.md`、`README.md`，以及 `test/unit/user_docs_test.dart` / `web_core_docs_test.dart` 两个既有守卫的解析路径与新锚点。
