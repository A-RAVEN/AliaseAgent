## Context

`add-mcp-client`（2026-11-29 归档）已交付：`McpManager.applyConfig` 按服务器差量原地重连（逐字段相同保留、改动/新增关旧连新、删除关闭移除）；`config.save` 等写盘成功后已触发它；装配每轮现读 `McpManager.toolDefinitions`（`agent.dart`），发现完成的下一轮请求即带新工具；`refreshTools(server)` 已存在；`fake_mcp_server.dart` 测试夹具与 unit/integration/live 测试层齐全。缺口：`config.save` RPC 只接受 `providers`，`mcp` 块只能手编；agent 没有任何 MCP 管理工具。

**信任定性**：stdio MCP server = 本地起进程，agent 自助注册等价于 agent 执行本地命令——`run_command` 本就全权限，产品立场零审批（`CLAUDE.md`、台账 #24/#25），**不引入新的信任类别**，不加审批/确认分支。

## Goals / Non-Goals

**Goals:**
- agent 用工具自助注册/更新/注销/查看 MCP 服务器，无需用户手编 config.json。
- 注册持久化（写进 config.json，重启仍在）且即时生效（下一次装配带新工具）。
- 结果诚实三分支：校验失败不写盘；成功带发现工具清单；连不上保留条目并报 failed。
- RPC 面与工具面共用同一实现，供 web 管理面与外部管家 CLI 复用。

**Non-Goals:**
- 不做 MCP 管理界面（mcp-client Purpose 明列排除，本 change 不越界）。
- 不改 `McpManager` 差量/重连/回收机制（只调用）。
- 不做 OAuth、resources/prompts、审批或沙箱。
- 不动群聊工具可见性口径（MCP 工具无条件追加的 D4 现状不变）。

## Decisions

**D1：写路径收在一个核心服务函数。** `registerMcpServer(name, entry)` / `unregisterMcpServer(name)`：校验（复用 `McpConfig` 的规则与可归因文案）→ `_readLatestConfig()` → `copyWith(mcp: …)` → 整份写回 → `applyConfig` → 对目标服务器 **await 连接 + `tools/list`**（受 `connect_timeout_ms` 约束）→ 返回结构化结果。工具与 RPC 都薄适配到它，避免两份写盘逻辑。备选「工具直改 McpManager 不落盘」否决——重启即丢，与「注册」语义不符。

**D2：结果三分支。** ① 校验失败 ⇒ `ok:false`，config.json 未动（错误含哪个键、什么原因，复用配置块要求的可归因口径）；② 写盘 + 连接成功 ⇒ `ok:true`、`state:connected`、`tools:[公开名…]`；③ 写盘成功但连接/发现失败 ⇒ `ok:true`、`state:failed`、`error`——条目保留（与手编的死服务器同待遇，重启/`mcp_refresh` 会再试），MUST NOT 回滚配置假装没注册，也 MUST NOT 报假成功。

**D3：工具面三个，进基础清单。** `mcp_register` / `mcp_unregister` / `mcp_list`（薄适配 `McpManager.statuses`）。进 `ToolCatalog` 与 `kBaseToolNames`（与 `run_command` 同一全权限立场；模板可用工具子集排除）。描述含告知段：会**修改持久应用配置**、stdio 服务器以本机用户权限起进程、无沙箱无审批不可撤销。子 agent 继承（不加排除——子 agent 注册与父注册同权，与 run_command 一致）。

**D4：即时生效 = 下一次装配。** 发现完成后，`agent.dart` 每轮现读工具定义，下一次模型请求即带新 `mcp__*` 工具；当前在途请求不变（工具定义在请求里，收不回——如实写进工具描述）。同名注册 = 更新：走既有差量（关旧连新），不发明第二套更新语义。注销后下一轮消失（既有「删除服务器后工具消失」场景已覆盖该行为）。

**D5：RPC 面 `mcp.register` / `mcp.unregister`。** 进 `kCoreRpcMethodNames` 与 `_registerMethods`（漏注册抛错），用户文档 RPC 表各加一行；参数与工具一致，结果同一实现。`mcp.status` 不变。

**D6：并发与串行。** 注册/注销经 `McpManager.applyConfig` 的既有串行队列（`_applyQueue`）执行，与 config.save 触发的同步天然互斥；写盘走 ConfigService 的既有整份写回，不引入第二把锁。

## Risks / Trade-offs

- [模型注册了起不来的服务器，留下 failed 条目] → 结果如实报 failed + 原因；条目可见（`mcp_list`/`mcp.status`）；注销工具可清理。
- [提示词注入诱导注册恶意 stdio 服务器] → 与 run_command 同级风险，产品立场已接受（零审批全权限）；工具描述如实告知「以本机用户权限起进程」。
- [注册工具的结果把工具清单塞爆上下文] → 结果只列公开名（名单），不带 schema；schema 在下一轮请求的工具定义里自然出现。
- [`kBaseToolNames` 增项影响既有断言] → 实现时同步更新断言基础清单的用例（属预期改动，非降低标准）。

## Migration Plan

纯增量：无 mcp 块时行为逐字不变；既有模板工具清单不含新工具则不受影响（新工具进基础清单只影响新模板与旧默认迁移）。回滚 = 移除工具与 RPC，已注册的 mcp 块配置仍合法（手编等价物）。

## Open Questions

无阻塞项。web 管理面是否加 MCP 页另议（本 change 只交 RPC）。