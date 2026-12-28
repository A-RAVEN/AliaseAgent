## Context

1. `rust/core-host/src/bin/aliasagent/dev_group.rs` 提供外部编程 Agent 使用的 `open`、`list`、`delegate-wait`、`wait`、`summary` 五个子命令（经 `aliasagent.rs:395-400` 转发），并通过 `mcp_server.rs` 以标准 stdio MCP 暴露（当前 11 工具，`--participant-only` 为 6 工具）。
2. 阶段 J1–J3 真实使用暴露出三个确切源码问题：
   - `dev_group.rs:196-200` 仅支持 `--text <val>`，不支持文件或 stdin 输入；
   - `dev_group.rs:280-284, 753-757, 789-793` 将 `--request-id` 一律按 `clientRequestId` 发送给 `participant receipt`，而 `rust/core-host/src/native/chat/independent.rs:158-163` 仅匹配 `r.client_key = ?`（且 `:208` 字段白名单仅含 `"clientRequestId"`），未匹配 `r.request = ?`；同时 `mcp_server.rs:78-90, 159-171, 479-491` 的 `aliasagent_dev_group_wait` 与 `aliasagent_participant_receipt` 亦仅接受 `clientRequestId`；
   - `rust/core-host/src/native/store/database.rs:146-175` 依 `openspec/specs/group-task-authorization/spec.md` 规定在重启后保留多人群正式工单的 `state='active'` 与非视频工具的 `work_audit.decision='started'`（标记 `work_grants.ended='core_restarted'`，视频工具转 `'unknown'`），外部调用方缺少只读入口一眼看到阻塞态与进行中进度。

## Goals / Non-Goals

- **Goals**：
  - 为 `dev-group delegate-wait` 增加 `--text-file <路径>` 与 `--text -`（UTF-8 先剥离前导 BOM 再判空，读取/UTF-8 失败统一返回 `Error::Input` 退出码 `2`，拒互斥混用）；
  - 让 `participant receipt` 在保持 `r.participant = ?` 隔离不变量的前提下支持按 `clientRequestId` 或 `requestId` 查询，并让 `dev-group wait`、MCP `aliasagent_dev_group_wait` 与 MCP `aliasagent_participant_receipt` 无缝兼容两者；
  - 新增纯只读 `dev-group status` 与 MCP `aliasagent_dev_group_status`（12/6 目录），组合 `group.chain`、`group.work.list`、按需 `group.work.get` 及可选 `group.delegation.get`/`group.task.get` 输出清晰进展与精准的 `restartBlocked` 诊断及 `group.work.resolve` 模板。
- **Non-Goals**：
  - **绝不**修改 `database.rs` 重启恢复逻辑去自动撤销正式工单或静默清理 `operations.started`（严守 `work_restart_never_resurrects_grants` 安全不变量）；
  - 不改变 `--participant-only` 仅 6 个受限 `aliasagent_participant_*` 工具的边界；
  - 不改动 `participant events` 无正文、`participant receipt` 的 `can_read` 边界或旧版 `dev-group open/list/summary` 输出字段。

## Decisions

1. **`dev-group delegate-wait` 文本输入扩展（`dev_group.rs`）**：
   - 新增 `--text-file <路径>` 选项；`--text`（含 `--text -`）与 `--text-file` 严格互斥，重复传 `--text` 或重复传 `--text-file` 均返回 `Error::Input`（退出码 `2`）。
   - 解析为 `DelegateTextSource::{Inline(String), Stdin, File(PathBuf)}`；独立纯函数 `resolve_delegate_text` 负责加载：`File` 经 `std::fs::read_to_string`（IO/UTF-8 错误一律转 `Error::Input`，不得落入连接错误 `exit=3`），`Stdin` 从 `std::io::stdin()` 读至 EOF；统一先 `.strip_prefix('\u{feff}')` 剥离可选 UTF-8 BOM，再校验 `!trimmed.is_empty()`（仅含 BOM 或空白一律报 `Error::Input` 退出码 `2`）。
2. **`participant receipt` 与 `dev-group wait` / MCP 双 ID 兼容（`independent.rs` + `dev_group.rs` + `mcp_server.rs`）**：
   - `independent.rs`：
     - `:208` 动作字段白名单改为 `"receipt" => "clientRequestId requestId"`；
     - `receipt()` 使用既有 `opt(&p, "clientRequestId")?` 与 `opt(&p, "requestId")?`（自动拒空串/空白/非字符串），两者皆 `None` 报 `-32602`；
     - SQL 增加选择 `r.client_key`，按传入组合精确绑定：
       - 仅 `clientRequestId` → `WHERE r.participant=?1 AND r.client_key=?2`；
       - 仅 `requestId` → `WHERE r.participant=?1 AND r.request=?2`（普通 `post` 的 `r.request IS NULL`，天然不会误命中 `published`）；
       - 两者同传 → `WHERE r.participant=?1 AND r.client_key=?2 AND r.request=?3`（不匹配即拒绝）；
     - 返回 JSON 的 `"clientRequestId"` 取自 `r.get::<_, String>(...)`（表内真实 `r.client_key`，不再硬编码入参），且所有分支强制绑定当前未撤销的 `r.participant = ?1`（来自 `access(&c, id, &p, "send")?`）。
   - `dev_group.rs::wait_for_delegation_with`：
     - 接收 `client_request_id: Option<String>` 与 `request_id: Option<String>`（或针对 CLI `--request-id <K>` 的自动探测）：
       - 若调用方同时传了 `clientRequestId` 与 `requestId`（MCP 场景），直接一并透传给 `participant receipt` 校验一致性，绝不丢弃任一字段；
       - 若 CLI 仅传 `--request-id <K>` / `--client-request-id <K>`，先以 `{"groupId": group, "clientRequestId": K}` 查 `participant receipt`；**仅当**返回 `Error::Method` 且核心错误码 `-32602` 含 `"找不到这条回执"` 时，回退以 `{"groupId": group, "requestId": K}` 重查一次（权限拒绝/撤销等其他 `-32602` 绝不误触发二次查询），并将后续轮询固定到命中的查询键；两次均未命中保持 `Error::Method`（退出码 `4`）；
       - 返回 JSON 的 `"clientRequestId"` 与 `"requestId"` 均从 `latest` 回执回填规范值（而非照抄入参）。
   - `mcp_server.rs`：
     - `aliasagent_dev_group_wait`：schema 声明可选 `clientRequestId` 与 `requestId`（`required: ["groupId"]`，处理器校验两者至少其一；两者同传时透传核对一致性）；
     - `aliasagent_participant_receipt`：schema 同步新增可选 `requestId`，`required` 从 `["clientRequestId"]` 放宽为至少提供 `clientRequestId` 或 `requestId` 其一。
3. **只读 `dev-group status` 与 MCP `aliasagent_dev_group_status`**：
   - CLI：`aliasagent [环境选项] dev-group status --group G [--request-id K] [--send-id S]`
   - MCP：`aliasagent_dev_group_status`（参数 `{ groupId, requestId?, clientSendId? }`，与 `aliasagent_dev_group_summary` 命名完全统一），纳入管理侧工具集（总目录 12 工具，`--participant-only` 保持 6 工具并隐藏全部 6 个 `aliasagent_dev_group_*` 工具）。
   - 数据来源（纯只读）：
     - 调用 `group.chain` 获取 `status`、`rounds`、`triggerSeq`、`stopReason`、`error`、`runningMemberIds`、`steps` 计数；
     - 调用 `group.work.list` 遍历全量工单（覆盖 `active` / `stopping` 等全部状态）与 `pendingDirectOperations[]`；对存在 `operations.started > 0` 或 `operations.unknown > 0` 的工单按需调用 `group.work.get`，**在同一条 `executions[]` 记录行内**对齐 `work.rs:568-571` 判定：
       - `restartBlocked = executions.any(|e| e.decision == "started" && e.live == false && e.endReason == "core_restarted")`（避免早期历史重启已核销而当前有新执行 `live: true` 在跑时的跨行误报）；
       - `hasUnknownOperation = executions.any(|e| e.decision == "unknown")`（覆盖重启时视频工具转 `unknown` 的可核销场景）；
       - 两者任一为真时，在工单诊断对象中附带标准核销模板 `resolveHint: { method: "group.work.resolve", params: { groupId: G, id: work.id, requestId: "<new-idempotency-key>" }, executionIds: [...] }`（严格使用真实 `group.work.resolve` 必填键 `groupId`/`id`/`requestId`，`executionIds` 仅作只读上下文）。
     - 若传入 `--request-id K`：先查 `group.delegation.get({"requestId": K})`，若未命中则按真实协议以 `group.delegation.get({"sourceGroupId": "@caller", "clientRequestId": K})` 回退并在客户端按 `groupId == G`（设置了 `ALIASAGENT_CALLER` 时优先匹配 `callerId`）筛选；拿到 `clientSendId`（或直接传入 `--send-id` / `clientSendId`）后，调用 `group.task.get`（`pageSize: 100`，沿 `nextCursor` 翻页汇总 `publicMessageCount`/`toolSummaryCount`/`workEventCount`，设安全翻页上限如 20 页并在达上限时显式标注 `truncated: true`）。
   - 聚合逻辑提取为无网络纯函数 `build_status_report(...)`，便于完整单测。

## Risks / Trade-offs

- **安全边界**：`participant receipt` 新增 `requestId` 查询条件时，绝不放松 `r.participant = ?` 绑定；将在 `independent/tests.rs` 覆盖正例（同参与者按 `requestId` 查回执、返回真实 `clientRequestId`）与负例（跨调用者、撤销重授新 `participantId`、同时传不匹配 `clientRequestId`+`requestId`、对 `published` 普通消息传 `requestId` 均拒绝）。
- **工具目录与文档同步**：MCP 工具数从 11 增至 12 时，同步更新 `usage.txt`、`mcp_server.rs` 单测、`Docs/user-guide/external-dev-workflow.md` 与 `Docs/user-guide/agent-management-cli.md`（顺带修正后者旧 9 工具描述）。

## Acceptance & User Path

- **用户/外部 Agent 看到什么**：
  1. 用 `aliasagent --profile dev dev-group delegate-wait --group <G> --text-file <多行含引号文件>` 或 `--text -` 无需手工转义即可正常派发；
  2. 超时后把返回 JSON 中的 `requestId` 或 `clientRequestId` 任一传给 `aliasagent --profile dev dev-group wait --group <G> --request-id <ID>` 均可正常续等并读回规范的 `clientRequestId` / `requestId` 与交付；
  3. 运行 `aliasagent --profile dev dev-group status --group <G>` 立即看到活跃工单、执行者、工具计数及重启残留阻塞工单诊断（含准确的 `group.work.resolve` 参数模板）。
- **验证路径（确定性集成 + 唯一开发版真实路径）**：
  - **Rust 端到端集成测试（Task `3.1`）**：在真实临时 SQLite 中构造正式工单 `work_audit.decision='started'` → 模拟核心重启 `database::open`（确认 `work_restart_never_resurrects_grants` 保持不退化）→ 调用真实 `work::rpc` `group.work.list`/`group.work.get` + `build_status_report`，确定性验证 `restartBlocked=true`、`resolveHint` 精确使用 `{groupId, id, requestId}`、且历史已核销重启 + 当前新 `live=true` 执行不误报 `restartBlocked`；
  - **唯一开发版真实路径（Task `4.1`）**：原地重建唯一开发版（`E:/Projects/AliasAgent/shell/dist/AliasAgent.Desktop.exe`，`%USERPROFILE%/.aliasagent-dev`，`ALERTS=0`）：① 用 `--text-file`（含 UTF-8 BOM、多行中文与英文双引号）派发到网关群并短超时 `exit=5`，随后以服务端 `requestId` 调 `dev-group wait` 返回 `exit=0`，并通过原群 `message.query` / `group.view` 核对落库正文无 BOM 且双引号原样保留；② 实测 `--text -`（stdin）派发；③ 对正常群（含分别传 `clientRequestId` 与服务端 `requestId`）运行 `dev-group status`，并通过 `dev-group list` / `group.work.list` 只读检查当前 dev 库是否存在既有重启残留工单并复核（不硬编码历史群 ID、不强杀核心制造故障）；④ 实测 stdio `mcp-server`（12/6 工具、`aliasagent_dev_group_status`、`aliasagent_dev_group_wait` 与 `aliasagent_participant_receipt` 传 `requestId`）；⑤ 截存同窗只读 GUI 截图并保留原群聊天。
- **失败判据**：`--text-file` 无法处理含引号/UTF-8 BOM 文件、`participant receipt` 放宽 `participantId` 隔离、`dev-group wait` 仍对服务端 `requestId` 报 `exit=4`、`restartBlocked` 跨行误报、`group.work.resolve` 模板参数错误、`--participant-only` 泄露管理端工具、或 `work_restart_never_resurrects_grants` 退化，均判整体失败。
