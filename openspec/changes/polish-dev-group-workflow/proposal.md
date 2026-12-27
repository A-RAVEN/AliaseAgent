## Why

在首次使用 AliasAgent 开发群自举开发 `apply-role-presets-in-dev-group-open` 时，外部 Agent 协作流暴露出三处直接影响日常开发体验的摩擦：
1. `dev-group delegate-wait` 内部每 2 秒轮询 `participant events`，每次都会向 stderr 重复打印 `正在等待新事件，按 Ctrl+C 可停止等待`（5 分钟刷出 150 行噪声）；
2. `dev-group delegate-wait` 在长任务中超时返回退出码 `5` 后，调用方缺少只读续等命令（`dev-group wait`），被迫切回管理侧 `task wait`，且缺少列出已有开发群的 `dev-group list`（按工作区快速查找复用）；
3. `usage.txt` 中关于 `omittedTools` 的离线说明措辞不够精确（独立后审 `7d984d84` 指出应为「模板未开放而跳过的预设工具」）。

## What Changes

- 为 `participant::invoke_action` 增加静默等待提示控制（`invoke_action_with_notice` / `invoke_action_quiet`），使直接调用 `aliasagent participant events` 保持原有单次提示，而 `dev-group delegate-wait`、`dev-group wait` 以及 `mcp-server`（包含全部 `aliasagent_dev_group_*` 与 `aliasagent_participant_*`）不再每 2 秒向 stderr 刷屏（CLI 等待至多输出 1 次等待提示，MCP stdio 模式完全不写等待提示到 stderr）。
- 新增只读子命令 `aliasagent dev-group list [--workspace <目录>] [--limit N]`：复用 `group.list`，将 `id` 映射为 `groupId`、仅统计未移除成员（`removedAt == null`）作为 `memberCount`，按可选规范化工作区路径过滤（忽略 `workspace` 为空/null 的群）并按 `updatedAt` 降序截断（默认 `limit=20`，范围 `1..=200`），输出结构化 `{groups: [{groupId, title, workspace, ownerMemberId, memberCount, updatedAt}], totalMatched: N}`。
- 新增只读续等子命令 `aliasagent dev-group wait --group <ID> --request-id <clientRequestId> [--caller-id <ID>] [--timeout-ms <毫秒>]`：复用 `delegate-wait` 相同的只读等待、回执（含 `delivery`）与公开回复读取逻辑，从 `participant receipt` 回填 `requestId`、拒绝仅 `post` 未委托的 `published` 回执（退出码 `2`），在 `delegate-wait` 超时（退出码 `5`）后凭原 `clientRequestId` 无缝续等且**绝不重复委托**。
- 在本地 stdio `aliasagent mcp-server` 默认模式中新增 `aliasagent_dev_group_list` 与 `aliasagent_dev_group_wait`（默认工具目录由 9 扩充为 11 个），`--participant-only` 模式仍严格只暴露 6 个 `aliasagent_participant_*` 工具并以 `-32601` 拒绝全部 5 个 `aliasagent_dev_group_*` 调用。
- 修正 `usage.txt` 的 `omittedTools` 离线措辞并补充 `dev-group list` / `dev-group wait`（明确 `--request-id` 传入 `clientRequestId`）及新 MCP 工具说明，同步更新 `Docs/user-guide/external-dev-workflow.md` 与单元测试。

## User-Facing Workflow & Acceptance Boundary

- **外部 Agent / 用户要完成的事**：外部编程 Agent 可通过 `dev-group list` 快速找到已有项目开发群、通过 `dev-group delegate-wait` 安静无刷屏地派发任务，超时后用 `dev-group wait` 凭同一 `clientRequestId` 续等结果而无需切回底层管理命令。
- **用户默认看到什么**：GUI 界面无新增按钮或弹窗；终端/MCP 日志不再被 150 行重复等待提示淹没，既有群列表与任务历史完整可查。
- **真实依赖与前置**：仅依赖本机唯一开发版（`shell/dist/AliasAgent.Desktop.exe` + `%USERPROFILE%\.aliasagent-dev`）及已有登记外部调用者与开发群，无需登录或真机。
- **怎样算失败**：`dev-group delegate-wait` / `wait` 多轮等待期间 stderr 仍打印超过 1 行等待提示，或 MCP stdio 模式下打印任何等待提示；`dev-group wait` 触发重复发送、漏填 `requestId`/`messages` 或误匹配历史 `result` 事件；`dev-group list --workspace` 误把其他工作区或已移除成员算入结果；或 `mcp-server --participant-only` 暴露或允许调用新增的 `aliasagent_dev_group_*` 工具。

## Capabilities

### New Capabilities

（无）

### Modified Capabilities

- `agent-management-cli`: 扩充 `dev-group` 客户端组合子命令（新增只读 `list` 与 `wait`、消除轮询 stderr 刷屏）并将本地 stdio `mcp-server` 默认目录由 9 工具扩充为 11 工具（保持 `--participant-only` 严格 6 工具）。

## Impact

- **纯 Rust CLI 改动（不改数据库 schema、不改核心 RPC 协议）**：
  - `rust/core-host/src/bin/aliasagent/participant.rs`
  - `rust/core-host/src/bin/aliasagent/dev_group.rs`
  - `rust/core-host/src/bin/aliasagent/mcp_server.rs`
  - `rust/core-host/src/bin/aliasagent/usage.txt`
  - `rust/core-host/src/bin/aliasagent/tests.rs`
- **文档与规格**：
  - `Docs/user-guide/external-dev-workflow.md`
  - `openspec/specs/agent-management-cli/spec.md` 与 `Docs/Regression/`
