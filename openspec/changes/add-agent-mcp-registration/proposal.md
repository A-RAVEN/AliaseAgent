## Why

AliasAgent 已是 MCP 客户端（`add-mcp-client` 已归档），但接入一个新 MCP 服务器只能由用户手编 `config.json`——agent 自己做不到。用户 2026-11-29 提出：让 agent 自己注册 MCP 工具，免得用户手动配置，且注册完立刻生效。热生效机制其实已就位（`McpManager.applyConfig` 按服务器差量原地重连、装配每轮现读工具定义），缺的只是「写 `mcp` 块的入口」和一个 agent 可调的工具面。

## What Changes

- **新增三个 agent 工具**：`mcp_register`（注册/更新一个 MCP 服务器）、`mcp_unregister`（注销）、`mcp_list`（列出各服务器状态）——薄适配器，进 `ToolCatalog` 与基础工具清单（与 `run_command` 同一零审批全权限立场；模板可用工具子集排除）。
- **核心写路径**：校验（复用 `McpConfig` 规则，先于写盘）→ 读最新配置 → 改 `mcp` 块 → 整份写回 `config.json`（持久化，重启仍在）→ `McpManager.applyConfig` 差量重连 → **await 该服务器连接与 `tools/list` 完成**。
- **结果三分支语义**：校验失败（ok:false，不写盘）／注册并连接成功（ok:true + `connected` + 发现工具清单）／已注册但连接失败（ok:true + `failed` + 原因；条目保留，与手编的死服务器同待遇，`mcp_refresh` 口径重试）。
- **即时生效**：发现完成后下一次装配的请求即带新 `mcp__*` 工具；同名注册 = 更新（走既有差量：关旧连新）；注销后下一轮消失。
- **RPC 面**：新增 `mcp.register` / `mcp.unregister`（`kCoreRpcMethodNames` + 用户文档 RPC 表），与 agent 工具共用同一实现——web 管理面与外部管家 CLI 将来走同一条路。
- 工具描述含告知段：这几个工具会**修改持久应用配置**（沿用「外部工具的安全告知」的诚实告知风格，不加审批）。
- 同步用户文档（`Docs/user-guide/mcp.md` 自助注册节、web-core-shim RPC 表）。

## Capabilities

### New Capabilities

（无）

### Modified Capabilities

- `mcp-client`: 新增「agent 自助注册」相关要求——工具面与校验、写路径与持久化、即时生效语义、RPC 面。既有配置块 / 协商 / 发现 / 路由 / 生命周期 / 状态 / 安全告知要求不变（注册路径复用它们）。

## Impact

- Dart 核心：MCP 注册服务（写路径）、`tool_bootstrap`/`tool_catalog`（三个工具定义与分发）、`headless_core`（两个 RPC + 方法清单）、`AppConfig`（`copyWith` 已保真 mcp 块，沿用）。
- 不改 C++ sidecar、不改 `McpManager` 差量机制本身（只调用）。
- 测试：`test/unit`（校验/写盘/结果映射）、`test/integration`（复用 `fixtures/fake_mcp_server.dart`：工具注册→下轮可见→可调用→注销消失；RPC 面）、`integration_test` live（真模型用 `mcp_register` 注册真服务器并使用）、文档守卫。
- 文档：`Docs/user-guide/mcp.md`、`Docs/user-guide/web-core-shim.md`（RPC 表）。
- **BREAKING**：无（纯增量；`kBaseToolNames` 增项只影响新模板与旧默认迁移口径）。