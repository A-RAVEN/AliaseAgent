## Why

AliasAgent 已是 MCP 客户端（`add-mcp-client` 已归档），但接入一个新 MCP 服务器只能由用户手编 `config.json`——agent 自己做不到。用户 2026-11-29 提出：让 agent 自己注册 MCP 工具，免得用户手动配置，且注册完立刻生效。现有 Rust 核心能刷新 MCP 连接，但还缺少按服务器写入配置的工具和管理方法。

## What Changes

- **新增三个 agent 工具**：`mcp_register`（注册/更新一个 MCP 服务器）、`mcp_unregister`（注销）、`mcp_list`（列出各服务器状态）——薄适配器，进现有工具目录，受模板、群任务和来源身份约束。
- **核心写路径**：校验（复用 Rust MCP 校验规则，先于写盘）→ 读最新配置 → 改 `mcp` 块 → 整份写回 `config.json`（持久化，重启仍在）→ `native/mcp.rs` 的 `apply` 差量重连 → **await 该服务器连接与 `tools/list` 完成**。
- **结果三分支语义**：校验失败（ok:false，不写盘）／注册并连接成功（ok:true + `connected` + 发现工具清单）／已注册但连接失败（ok:true + `failed` + 原因；条目保留，与手编的死服务器同待遇）。
- **即时生效**：发现完成后下一次装配的请求即带新 `mcp__*` 工具；同名注册 = 更新（走既有差量：关旧连新）；注销后下一轮消失。
- **RPC 面**：新增 `mcp.register` / `mcp.unregister`，由本机管理 CLI 使用，与成员工具共用写入实现。
- 工具描述含告知段：这几个工具会**修改持久应用配置**（沿用「外部工具的安全告知」的诚实告知风格，不加审批）。
- 同步用户文档（`Docs/user-guide/mcp.md` 自助注册节、web-core-shim RPC 表）。

## Capabilities

### New Capabilities

（无）

### Modified Capabilities

- `mcp-client`: 新增「agent 自助注册」相关要求——工具面与校验、写路径与持久化、即时生效语义、RPC 面。既有配置块 / 协商 / 发现 / 路由 / 生命周期 / 状态 / 安全告知要求不变（注册路径复用它们）。

## Impact

涉及 Rust 核心的配置变更、MCP 连接状态、群内工具分发、本机 RPC、CLI 清单与用户文档。保留已有模板权限。以无需登录的本机服务核对管理路径，模型自主调用的证据要求见[任务与边界](tasks.md)。
