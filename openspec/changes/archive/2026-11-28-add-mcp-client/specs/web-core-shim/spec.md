## ADDED Requirements

### Requirement: MCP 服务器状态 RPC

核心 SHALL 暴露 JSON-RPC 方法 `mcp.status`（无参数），返回当前配置的每个 MCP 服务器的状态，用于界面/测试读取「谁连上了、谁失败了、暴露了几个工具」。响应形状 SHALL 是 `{"servers": [{"name", "transport", "state", "era", "protocolVersion", "toolCount", "lastError", "lastConnectedAt"}]}`：

- `name`：配置里的服务器名；`transport`：`stdio` 或 `streamable-http`；
- `state`：`disabled` / `connecting` / `connected` / `failed` 之一（闭集）；
- `era`：`modern` / `legacy` / `null`（未连接时为 null）；`protocolVersion`：协商出的版本或 `null`；
- `toolCount`：该服务器当前暴露给模型的工具数（未连接为 `0`）；
- `lastError`：最近一次失败的可读原因或 `null`；`lastConnectedAt`：最近一次成功连接的 ISO-8601 时间或 `null`。

未配置 `mcp` 块时 SHALL 返回 `{"servers": []}`（成功响应，MUST NOT 是错误码、MUST NOT 是 `null`）。服务器列表 SHALL 按 `name` 排序，使同一配置的响应稳定。该方法只读：调用 MUST NOT 触发连接、重连或进程动作。

方法名 SHALL 出现在 `kCoreRpcMethodNames` 里、与 `_registerMethods` 的实现一致（少一个实现即抛错），并 SHALL 在 `Docs/user-guide/web-core-shim.md` 的 RPC 表里占独立一行（该文档守卫按 RPC 表第一列逐行核对，整篇子串出现不算过）。

#### Scenario: 未配置时返回空表

- **WHEN** 配置里没有 `mcp` 块，客户端调用 `mcp.status`
- **THEN** 返回 `{"servers": []}`，没有错误码，也没有因此启动任何 MCP 进程

#### Scenario: 三种状态都能读到

- **WHEN** 配置里有一个已连上的假服务端、一个连不上的服务端、一个 `enabled:false` 的服务端，调用 `mcp.status`
- **THEN** 响应按名字排序含三项：连上的 `state=connected`、`toolCount` 等于其工具数、`era`/`protocolVersion` 非空；连不上的 `state=failed` 且 `lastError` 含原因；禁用的 `state=disabled`、`toolCount=0`、`lastError=null`

#### Scenario: 只读不动连接

- **WHEN** 连续调用 `mcp.status` 两次，且期间没有任何配置变化
- **THEN** 两次响应的 `servers` 内容一致（除 `lastConnectedAt` 不变），且没有新增连接/重连日志、没有新进程

#### Scenario: 方法与清单、文档一致

- **WHEN** 核心启动并注册方法，对照 `kCoreRpcMethodNames` 与 `Docs/user-guide/web-core-shim.md` 的 RPC 表
- **THEN** `mcp.status` 可被调用；`kCoreRpcMethodNames` 与 `_registerMethods` 一致（漏注册抛 `StateError`）；文档 RPC 表第一列有 `mcp.status` 独立一行
