## Why

在阶段 J（J1–J3）持续将真实开发任务交由 AliasAgent 开发群执行的实战过程中，暴露出三处直接影响外部编程 Agent 委托体验与排障效率的确定性缺口：

1. **Windows 命令行长文本与引号传参脆弱**：`dev-group delegate-wait` 仅支持 `--text <内容>` 内联传参；在 Windows PowerShell 5.1 中传入多行文本或英文双引号会劈裂原生进程 argv，迫使外部调用方手工规避引号或拆短需求。
2. **`dev-group wait --request-id` 与服务端 `requestId` 语义错位**：`dev-group delegate-wait` 超时（退出码 `5`）返回 JSON 中同时包含 `clientRequestId` 与服务端生成的 `requestId`，但 `dev-group wait` 将 `--request-id` 与 `--client-request-id` 都当作 `clientRequestId` 传给 `participant receipt`，而 `rust/core-host/src/native/chat/independent.rs::receipt`（`:158-163`）仅按 `caller_receipts.client_key` 查询，导致调用方把超时返回的 `requestId` 传给 `dev-group wait --request-id` 时必然触发 `exit=4`（`当前参与身份下找不到这条回执`）。
3. **长任务等待缺少只读进度视图与重启阻塞诊断**：当开发群执行 5–10 分钟的多文件改动或核心中途重启后，外部调用方在等待期间无法一眼查清当前活跃工单、执行者、已跑工具数与阻塞原因；特别是核心按 `group-task-authorization` 规格在重启后保留 `group_work.state='active'` 与 `work_audit.decision='started'`（`endReason='core_restarted'`）时，新委托会触发 `exit=6`，却缺少统一的只读状态入口将其清晰暴露并指引使用既有 `group.work.resolve`（`{"groupId", "id", "requestId"}`）核销。

## What Changes

- **为 `dev-group delegate-wait` 补齐文件与标准输入传参**：支持 `--text-file <路径>`（读取 UTF-8 文件，先剥离可选 UTF-8 BOM 再校验非空）与 `--text -`（从 stdin 读取至 EOF），与内联 `--text` 严格互斥且保持原 `--text <非空字符串>` 100% 向后兼容；空正文、仅 BOM/空白、缺失/非 UTF-8 文件或互斥混用一律返回输入错误（退出码 `2`）。
- **修复 `participant receipt` 与 `dev-group wait` / MCP 的双 ID 查找**：
  - 在 `rust/core-host/src/native/chat/independent.rs` 中扩展 `participant receipt` 白名单（`"clientRequestId requestId"`）与查询逻辑，支持按 `clientRequestId` 或服务端 `requestId` 查询（至少提供其一、同传须指向同一条回执，且返回表内真实 `r.client_key`），严守 `r.participant = ?` 隔离不变量；
  - 在 `dev-group wait --request-id`、MCP `aliasagent_dev_group_wait` 与 MCP `aliasagent_participant_receipt` 同步支持 `clientRequestId` 或服务端 `requestId`（两者同传时透传核对一致性），回执命中后回填规范的 `clientRequestId` 与 `requestId`。
- **新增只读 `dev-group status` 与 MCP `aliasagent_dev_group_status`**：
  - 复用既有只读 RPC（`group.chain`、`group.work.list`、对含 `operations.started`/`unknown` 的全量工单按需查 `group.work.get`，以及可选 `--request-id`/`--send-id` 时的 `group.delegation.get`（含 `sourceGroupId="@caller"` 回退）与按 `nextCursor` 翻页的 `group.task.get`），零新增核心状态机或放宽授权；
  - 输出结构化 JSON，覆盖群链状态、活跃与阻塞工单列表（在同一 `executions[]` 记录行内精确识别 `decision=="started" && live==false && endReason=="core_restarted"` 或 `decision=="unknown"` 标注 `restartBlocked` / `unknownOperation`，并给出标准 `group.work.resolve` 核销参数模板 `{"groupId", "id", "requestId"}`）及指定委托/发送的进展；
  - 同步在 `aliasagent mcp-server` 暴露 `aliasagent_dev_group_status`（参数 `groupId`, `requestId?`, `clientSendId?`；完整目录由 11 扩至 12 工具，`--participant-only` 严守 6 个受限工具不变，隐藏全部 6 个 `aliasagent_dev_group_*` 工具）。
- **同步 CLI 帮助与文档**：更新 `rust/core-host/src/bin/aliasagent/usage.txt`、`Docs/user-guide/external-dev-workflow.md` 与 `Docs/user-guide/agent-management-cli.md`（并同步修正后者旧的 9 工具描述为 6 子命令 / 12 工具）。

## Capabilities

### New Capabilities

无。

### Modified Capabilities

- `agent-management-cli`：修订既有 `dev-group` 与 `mcp-server` 契约（5→6 子命令、11→12 工具、`--participant-only` 隐藏 6 个管理工具、`wait` 与 `aliasagent_participant_receipt` 支持双 ID），并新增 `--text-file`/`--text -`、双 ID 续等与只读 `dev-group status` / `aliasagent_dev_group_status` 要求。
- `independent-agent-access`：明确 `participant receipt` 在严守当前 `participantId` 权限边界前提下，同时支持按 `clientRequestId` 或服务端 `requestId` 查询同一参与者的回执。

## Impact

- 涉及 `rust/core-host/src/native/chat/independent.rs`、`rust/core-host/src/native/chat/independent/tests.rs`、`rust/core-host/src/bin/aliasagent/{dev_group.rs,mcp_server.rs,usage.txt,tests.rs}`、`Docs/user-guide/{external-dev-workflow.md,agent-management-cli.md}`；**不改动** `database.rs` 重启恢复安全不变量，**不放宽** `group-task-authorization` 正式工单核销边界，不修改 SQLite schema。
- 用户/外部 Agent 体验：长需求可通过 `--text-file` 或 stdin 零转义派发；`delegate-wait` 超时后无论传 `clientRequestId` 还是 `requestId` 给 `dev-group wait` 都能直接续等；随时运行 `dev-group status` 可看清当前执行者、工具进展与是否存在重启残留阻塞工单及可执行核销模板。
- 适合优先通过 AliasAgent `1.8.3` 开发群完成 Rust 编码、单测与只读审查，再由外部主 Agent 在唯一开发版完成实窗 CLI/MCP 真实验收与独立复审。
