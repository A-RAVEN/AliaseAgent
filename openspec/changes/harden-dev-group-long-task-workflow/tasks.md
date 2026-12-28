## 1. 实施前审查与准备

- [x] 1.1 启动独立只读子 Agent（`b92f188d`）对本 change 执行前审并逐项修订工件（已补齐 `MODIFIED Requirements` 同步 6 子命令/12 工具、修正 `group.delegation.get` `@caller` 回退与 `group.task.get` 分页汇总、修正 `group.work.resolve` 参数模板为 `{groupId, id, requestId}` 与同行 `restartBlocked`/`hasUnknownOperation` 防误报判定、补齐 MCP `aliasagent_dev_group_wait`/`aliasagent_participant_receipt` 双 ID 与 `clientSendId` 统一、补齐真实 SQLite 重启集成测试与原群实证验收，已交回 `b92f188d` 复核并获 `VERDICT: PASS`）。

## 2. 核心与 CLI/MCP 实现（优先交由 AliasAgent `1.8.3` 开发群执行）

- [ ] 2.1 在 `rust/core-host/src/native/chat/independent.rs` 扩展 `participant receipt` 白名单（`"clientRequestId requestId"`）与查询逻辑，支持按 `clientRequestId` 或 `requestId`（两者至少其一、同传须一致，返回表内真实 `r.client_key`）查询，严格保留 `r.participant = ?` 隔离边界；在 `independent/tests.rs` 补充正例与跨调用者/撤销重授/ID 不匹配/`published` 负例。
- [ ] 2.2 在 `rust/core-host/src/bin/aliasagent/dev_group.rs` 为 `dev-group delegate-wait` 实现 `--text-file <路径>` 与 `--text -`（先剥离前导 UTF-8 BOM 再判空，错误统一返回 `Error::Input` 退出码 `2`，严禁互斥混用），并在 `dev-group wait` 及 `mcp_server.rs`（`aliasagent_dev_group_wait`、`aliasagent_participant_receipt`）实现对 `clientRequestId` 与服务端 `requestId` 的兼容查找（精准匹配 `-32602` + `"找不到这条回执"` 回退，双传透传校验，规范字段回填）。
- [ ] 2.3 在 `rust/core-host/src/bin/aliasagent/{dev_group.rs,mcp_server.rs,usage.txt}` 新增纯只读 `dev-group status --group <G> [--request-id <K>] [--send-id <S>]` 与 MCP `aliasagent_dev_group_status`（参数 `groupId`/`requestId?`/`clientSendId?`；完整目录 12 工具，`--participant-only` 维持 6 工具），聚合 `group.chain`、`group.work.list`、按需 `group.work.get`（同行判定 `restartBlocked` 与 `hasUnknownOperation`，输出标准 `group.work.resolve` `{groupId, id, requestId}` 模板）、`group.delegation.get`（含 `sourceGroupId="@caller"` 回退）与按 `nextCursor` 翻页的 `group.task.get`。
- [ ] 2.4 同步更新 `Docs/user-guide/external-dev-workflow.md` 与 `Docs/user-guide/agent-management-cli.md`（修正后者旧 9 工具描述为 6 子命令 / 12 工具），补充 `--text-file`/`--text -`、`dev-group wait` / `participant receipt` 双 ID 与 `dev-group status` / `aliasagent_dev_group_status` 示例。

## 3. 确定性单测、集成测试与全量 Rust 回归

- [ ] 3.1 在 `rust/core-host/src/bin/aliasagent/tests.rs` 与 `rust/core-host/src/native/chat/independent/tests.rs` 及 `store/tests.rs` 补充全套单测与端到端 SQLite 重启集成测试（`--text-file`/仅 BOM/非 UTF-8/`--text -`/互斥校验、`dev-group wait` 服务端 `requestId` 回退与权限拒绝不误回退、真实 `database::open` 重启恢复后 `group.work.list`/`group.work.get` + `build_status_report` 验证 `restartBlocked=true` 与历史重启+当前 `live=true` 不误报、`group.task.get` 多页聚合、`mcp-server` 12/6 目录与双 ID 参数校验）。
- [ ] 3.2 运行全量 Rust 6-crate workspace 测试（`cargo test --workspace`）与 `work_restart_never_resurrects_grants` 回归，确认全部通过且 0 警告。

## 4. 唯一开发版真实路径验收与独立复审

- [ ] 4.1 原地重建唯一开发版（`E:/Projects/AliasAgent/shell/dist/AliasAgent.Desktop.exe`），在 `%USERPROFILE%/.aliasagent-dev` 下持续监控 stderr `desktop.alert`（须 `ALERTS=0`）：① 用 `--text-file`（含 UTF-8 BOM、多行中文与英文双引号）向真实网关群派发委托并短超时（`exit=5`），随后用返回的服务端 `requestId` 调用 `dev-group wait` 成功收尾（`exit=0`），并用 `message.query`/`group.view` 核对原群正文无 BOM 且引号原样保留；② 实测 `--text -`（stdin）派发；③ 对该群分别传 `clientRequestId` 与服务端 `requestId` 运行 `dev-group status`，并经 `dev-group list`/`group.work.list` 只读检查当前 dev 库是否已有重启残留工单（如有则一并核对 `restartBlocked`）；④ 实测本机 stdio `aliasagent mcp-server`（12 工具、`aliasagent_dev_group_status`、`aliasagent_dev_group_wait`/`aliasagent_participant_receipt` 传 `requestId`）与 `--participant-only`（6 工具）；⑤ 留存同窗只读 GUI 截图并保留所有原群聊天不删。
- [ ] 4.2 运行 `python scripts/sync_regression_cases.py` 同步回归手册并核对新增/修订场景，再运行 `python scripts/sync_regression_cases.py --check`、`python scripts/check_native_sources.py` 与 `openspec validate harden-dev-group-long-task-workflow --strict`，由未参与实施的独立子 Agent 完成交付复审并获 `VERDICT: PASS`。
