## ADDED Requirements

### Requirement: 提供纯 CLI 一键续跑命令 `dev-group resume`
管理 CLI SHALL 在保持纯 CLI 入口（绝不引入 `mcp-server`）的前提下，为 `dev-group` 新增组合子命令 `aliasagent [环境选项] dev-group resume --group <G> [--caller-id <ID>] [--request-id <K>|--client-request-id <K>] [--previous-request-id <P>] [--note <说明>] [--timeout-ms <毫秒>] [--dry-run] [--auto-start-background]`，复用既有只读状态接口（`group.chain`、`group.work.list`、`group.work.get`）与外部参与者委托等待通道：
1. **运行中保护**：若目标群链当前仍在运行（`chain.status == "running"`，或 `runningSteps` / `chain.runningMemberIds` / `backgroundJobs` 任一非空），CLI SHALL 拒绝发送续跑委托，以退出码 `4` 向 stderr 输出结构化 JSON 诊断，引导改用 `dev-group wait`、`dev-group status` 或按需 `group.job.kill`。
2. **重启阻塞保护**：在筛选未结单状态之前，若全量 `works[]` 中任一工单处于核心重启阻塞态或未知操作态（`restartBlocked == true` 或 `hasUnknownOperation == true`），或顶层 `pendingDirectOperations` 非空，CLI SHALL 拒绝自动续跑，以退出码 `4` 向 stderr 输出结构化阻塞清单及标准 `resolveHint`（`group.work.resolve` 模板），MUST NOT 自动核销或绕过重启安全边界。
3. **无待续项幂等返回**：按核心终态语义排除 `done` / `cancelled` / `withdrawn` / `rejected` / `failed` 后的未结单工作为空、且无 `chain.error` 且未传入 `--note` 时，CLI SHALL 向 stdout 输出 `{"groupId": G, "resumed": false, "reason": "nothing_to_resume", ...}` 并返回退出码 `0`，不发送空委托。
4. **`--dry-run` 只读预览**：传入 `--dry-run` 时，CLI SHALL 在通过上述检查后向 stdout 输出结构化续跑预览 JSON（含 `resumed: false`、`dryRun: true`、`prompt`、`pendingWorks`、`chainStatus`、`chainError`）并退出 `0`，不向群发送消息也不要求强制提供 `--caller-id`。
5. **结构化续跑委托与等待**：正式执行时（须提供 `--caller-id` 或 `ALIASAGENT_CALLER`），CLI SHALL 将上次链失败/中断原因、全部未结单工单（含 `id`、`title`、`state`、`runner`）与可选 `--note` 拼装为结构化续跑提示，经 `participant delegate` 提交并复用既有等待循环，沿用 `0`（完成）/ `2`（输入错误）/ `3`（连接或身份错误）/ `4`（核心或前置守门拒绝）/ `5`（等待超时）/ `6`（委托失败或中断）退出码，并在 stdout 输出 JSON 中包含 `resumed: true`、`resumePrompt` 与 `pendingWorkCount`。
6. **帮助与外部 Agent 提示词同步**：`usage.txt` 与同源 `external_guide`（`guide external-agent` / `external.guide`）SHALL 同步记录 `dev-group resume` 用法。

#### Scenario: 群链失败且存在未结单工单时通过 `--dry-run` 预览并一键续跑
- **WHEN** 某开发群处于空闲/失败态且存在未结单工作，调用方先运行 `aliasagent dev-group resume --group <G> --dry-run`，再运行 `aliasagent dev-group resume --group <G> --caller-id <C>`
- **THEN** `--dry-run` 返回退出码 `0`、`dryRun: true`、`resumed: false` 及包含未结单工单 ID/标题/状态与上次链错误的 `prompt`，且不向群写入任何消息；正式运行发送该结构化续跑委托并等待终态，输出包含 `resumed: true`、`pendingWorkCount`、`requestId` 与标准委托回执

#### Scenario: 群链仍在运行中或存在在途后台作业时拒绝叠发续跑
- **WHEN** 目标群 `chain.status == "running"`、存在活跃 `runningSteps` 或存在在途 `backgroundJobs`，调用方运行 `aliasagent dev-group resume --group <G>`
- **THEN** CLI 以退出码 `4` 向 stderr 输出结构化拒绝诊断并提示改用 `dev-group wait` / `dev-group status`（或在途作业用 `group.job.kill`），绝不发送新的委托

#### Scenario: 存在重启阻塞工单或待决直做操作时拒绝自动续跑并返回核销指引
- **WHEN** 目标群全量 `works[]` 中存在 `restartBlocked == true` 或 `hasUnknownOperation == true` 的工单，或 `pendingDirectOperations` 非空，调用方运行 `aliasagent dev-group resume --group <G>`
- **THEN** CLI 以退出码 `4` 向 stderr 输出阻塞清单与 `group.work.resolve` 核销提示，且不修改数据库或发送委托

#### Scenario: 仅存历史终态工单且无链错误时幂等返回
- **WHEN** 目标群仅包含 `done` / `cancelled` / `withdrawn` / `rejected` / `failed` 终态工单、无 `chain.error` 且未传 `--note`，调用方运行 `aliasagent dev-group resume --group <G>`
- **THEN** CLI 返回退出码 `0`、`resumed: false`、`reason: "nothing_to_resume"`，不把历史终态工单误拼为续跑委托

#### Scenario: 离线帮助与外部 Agent 提示词同步包含 `dev-group resume`
- **WHEN** 调用方运行 `aliasagent --help` 或 `aliasagent guide external-agent`
- **THEN** 输出中包含 `dev-group resume` 子命令与用法说明，且不包含任何 `mcp-server` 入口

## MODIFIED Requirements

### Requirement: `dev-group` 支持显式 `--auto-start-background` 后台拉起

管理 CLI 的 `dev-group` 全部 7 个子命令（`open` / `list` / `delegate-wait` / `wait` / `status` / `summary` / `resume`）SHALL 支持显式可选标志 `--auto-start-background`（默认关闭）：

1. **默认静默不变**：未显式指定 `--auto-start-background` 时，CLI MUST NOT 启动任何桌面壳或核心进程。
2. **仅在端点不可达时同源后台拉起**：显式开启后，仅当首次连接目标端点不可达时，CLI SHALL 按当前 `profile`（仅允许 `daily` 与 `dev`，`test` 返回输入错误退出码 `2`）定位严格同源的 `AliasAgent.Desktop.exe`（发布布局为同目录且存在 `release-manifest.json`，开发布局为同仓 `shell/dist/AliasAgent.Desktop.exe`），以独立分离进程启动 `--profile <profile> --background`（若 CLI 显式指定 `--port`/`--config` 则透传），等待 `core.ping` 就绪并通过 `profile`/数据根/协议身份核验后继续原操作；CLI 结束后后台桌面壳继续常驻托盘。
3. **冲突即止不误拉**：若目标端口已有进程响应但身份或数据根不匹配，CLI MUST 立即返回连接/身份错误（退出码 `3`），MUST NOT 拉起第二个实例或终止已有进程。

#### Scenario: 未运行开发版时通过 `--auto-start-background` 静默后台拉起并完成建群

- **WHEN** 开发版端口 `16706` 未监听，外部编程 Agent 运行 `aliasagent --profile dev dev-group open --auto-start-background ...`
- **THEN** CLI 定位同仓 `shell/dist/AliasAgent.Desktop.exe` 并以 `--profile dev --background` 分离拉起，等待 `core.ping` 核验通过后完成建群与授权返回合法 JSON，且屏幕不弹出可见主窗口、CLI 退出后开发版继续在托盘常驻

#### Scenario: 未传 `--auto-start-background` 或端口身份冲突时不拉起进程

- **WHEN** 目标端口未监听且未传 `--auto-start-background`，或目标端口已被不匹配的实例占用且传了 `--auto-start-background`
- **THEN** CLI 均直接返回连接/身份错误（退出码 `3`），不启动任何新进程也不干扰既有进程

#### Scenario: `--profile test` 拒绝后台拉起

- **WHEN** 调用方对 `--profile test` 传入 `--auto-start-background`
- **THEN** CLI 以输入错误（退出码 `2`）拒绝，不启动任何新进程
