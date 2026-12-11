## 1. 核心注册服务（写路径，design D1/D2/D6）

- [ ] 1.1 新增 MCP 注册服务（`lib/services/mcp/` 下）：`registerMcpServer(name, entry)` / `unregisterMcpServer(name)`——复用 `McpConfig` 校验规则（先于写盘，可归因文案）→ 读最新配置 → `copyWith(mcp:)` → 整份写回 → `McpManager.applyConfig` → 对目标服务器 await 连接 + `tools/list`（受 `connect_timeout_ms` 约束）→ 返回三分支结构化结果（校验失败 ok:false 不写盘 / connected 带公开名清单 / failed 保留条目带原因）。`test/unit` 用例：校验失败 config 逐字节不变、写回不动 providers/agent_types/profile/既有 mcp 条目、三分支结果映射、同名注册走差量更新。判据：校验失败仍写盘、或写回丢其它块，用例红。

## 2. agent 工具面（design D3/D4）

- [ ] 2.1 `lib/services/tool_bootstrap.dart` / `tool_catalog.dart` 注册 `mcp_register` / `mcp_unregister` / `mcp_list` 三个工具定义（进 `kBaseToolNames`；描述含「修改持久配置 / stdio 以本机用户权限起进程 / 无沙箱无审批不可撤销 / 下一次请求起可用」告知段）+ `agent.dart` 分发薄适配到 1.1 服务与 `McpManager.statuses`。`test/unit` 用例：三工具在目录与基础清单、描述含告知字样、模板排除后不出现。判据：描述缺告知段、或排除后仍出现，用例红。
- [ ] 2.2 `test/integration` 端到端（复用 `fixtures/fake_mcp_server.dart`）：经工具注册假服务器 → 结果带公开名清单 → 下一次装配含 `mcp__*` → 对该工具发起调用按既有路由到达假服务器 → `mcp_unregister` 后下一轮装配不含且再调用按「已移除」可归因失败。判据：注册后下一轮仍无工具、或注销后仍可见，用例红。

## 3. RPC 面（design D5）

- [ ] 3.1 `lib/core/headless_core.dart` 注册 `mcp.register` / `mcp.unregister`（进 `kCoreRpcMethodNames` 与 `_registerMethods`，薄适配 1.1 同一服务）。`test/integration` RPC 用例（仿 `mcp_status_rpc_test.dart`）：两方法可调、`kCoreRpcMethodNames` 与实现一致、经 RPC 注册后装配含工具且 `mcp.status` 为 connected。判据：漏注册或行为与工具面不一致，用例红。

## 4. 文档同步与守卫

- [ ] 4.1 更新 `Docs/user-guide/mcp.md`（agent 自助注册节：三个工具、三分支结果、即时生效口径、告知段含义）与 `Docs/user-guide/web-core-shim.md`（RPC 表加 `mcp.register` / `mcp.unregister` 两行）；`README.md` 索引如需同步。
- [ ] 4.2 文档守卫用例：user-guide 的工具名/RPC 表行与代码 grep 一致（能失败的验收：文档缺行或名字不符即红）。

## 5. live 与验证清单

- [ ] 5.1 `integration_test/mcp_live_test.dart` 扩展（或新增用例）：真实模型驱动 `mcp_register` 注册真实 MCP 服务器（如本机 filesystem 类），随后真实调用其一个工具；断言前输出实际工具调用（名/完整 input/result），留截图 `test/live_visual/` 供 `read_image` 验收。判据：真模型完成「注册→下轮调用」全链；只断言 ok 不看现场视为不规范。
- [ ] 5.2 验证清单逐层跑并贴实际输出：`flutter analyze`（改动文件无新增问题）→ `scripts/sync_sidecar_dll.ps1` 后全量 `flutter test`（含 1.x/2.x/3.x/4.2 与 `test/unit/openspec_proposal_test.dart` 守卫）→ live（5.1，`--tags live`，截图 `read_image` 验收）→ `openspec validate` 通过。