## ADDED Requirements

### Requirement: `dev-group delegate-wait` 与 `dev-group wait` 检出未结单工单并返回独立退出码 `7`
当 `dev-group delegate-wait` 或 `dev-group wait` 观察到委托终态 `status == "completed"`，且回执 `delivery.works` 中包含至少一个非终态工单（状态不属于 `done`、`cancelled`、`withdrawn`、`rejected`、`failed`）时，CLI SHALL 保持 stdout JSON 中的 `status: "completed"` 如实反映核心状态，同时附带 `incompleteWorks: true`、`unfinishedWorks`（未结单工单数组）与可读 `hint`，向 stderr 输出一行提示，并以独立退出码 **`7`** 退出；当 `delivery.works` 为空、全部工单已处于终态或无 `delivery` 字段时，CLI SHALL 保持退出码 `0`。

#### Scenario: 群主仅创建 open 工单未派活时返回退出码 7 与 unfinishedWorks
- **WHEN** `dev-group delegate-wait` 或 `dev-group wait` 收到的回执为 `status: "completed"` 且 `delivery.works` 包含 `{"id":"W1","state":"open","title":"..."}`
- **THEN** CLI 以退出码 `7` 退出，stdout JSON 包含 `"status":"completed"`、`"incompleteWorks":true`、`"unfinishedWorks":[{"id":"W1","state":"open",...}]` 及 `"hint"`，stderr 输出一行未结单提示

#### Scenario: 全部工单已结单或纯问答无工单时保持退出码 0
- **WHEN** `dev-group delegate-wait` 或 `dev-group wait` 收到的回执为 `status: "completed"` 且 `delivery.works` 为空或所有工单均为 `done`/`cancelled`/`withdrawn`/`rejected`/`failed`
- **THEN** CLI 以退出码 `0` 退出，stdout JSON 不包含 `incompleteWorks: true`

### Requirement: `dev-group open` 对外部执行器模板缺工具套用 `rolePreset` 时提供如实沙箱桥接提示
当 `dev-group open` 对 `providerKind` 为外部执行器（`codex` 或 `antigravity`）的模板应用 `rolePreset`（如 `:dev-owner`）且交集计算产生非空 `omittedTools` 时，CLI SHALL 严格保留“只收紧不越权”的 `overrides.toolsSubset` 与真实 `omittedTools`，不得置空或伪造工具清单，同时在 `appliedPresets` 对应项中补充 `providerKind` 与可读 `hint`（并向 stderr 输出一行提示），说明群聊中外部执行器运行于只读沙箱且依赖模板勾选的 AliasAgent 工具桥、缺失工具可通过模板编辑或 `template.save` 补勾。

#### Scenario: 缺项 Codex 模板套用 `:dev-owner` 保留真实 omittedTools 并输出修复指引
- **WHEN** `dev-group open` 对 `providerKind: "codex"` 且未勾选部分预设工具的模板指定 `:dev-owner`
- **THEN** `overrides.toolsSubset` 仍严格等于模板与预设工具的交集，`appliedPresets` 保留真实 `omittedTools` 并附带 `providerKind: "codex"` 与沙箱桥接补勾 `hint`，同时 stderr 输出对应提示

### Requirement: Windows 下 `--auto-start-background` 优先脱离父 Job Object 并在受限时回退提示
在 Windows 平台执行 `dev-group ... --auto-start-background` 自动拉起 `AliasAgent.Desktop.exe --background` 时，CLI SHALL 在 `CreateProcessW` 中优先传入 `CREATE_BREAKAWAY_FROM_JOB`（结合 `CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW | DETACHED_PROCESS`），使后台桌面壳与核心在父命令执行器关闭 Job Object（如 `delegate-wait` 超时退出码 `5`）后继续存活；若父作业明确禁止 breakaway（`ERROR_ACCESS_DENIED`），CLI SHALL 使用重新构造的命令行缓冲自动回退为不含 `CREATE_BREAKAWAY_FROM_JOB` 的常规后台启动，并在 stderr 输出一行明确提示说明当前父环境可能随命令退出终止后台核心。

#### Scenario: 父 Job Object 允许 breakaway 时后台进程在作业关闭后继续存活
- **WHEN** 在配置了 `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_BREAKAWAY_OK` 的 Windows Job Object 内经隔离测试子进程触发后台拉起逻辑，随后关闭该父 Job Object
- **THEN** 被拉起的后台进程脱离该测试作业并保持存活，不被连带终结

#### Scenario: 父 Job Object 禁止 breakaway 时回退启动并向 stderr 发出警告
- **WHEN** 父 Windows Job Object 未授予 breakaway 权限导致带 `CREATE_BREAKAWAY_FROM_JOB` 的 `CreateProcessW` 返回 `ERROR_ACCESS_DENIED`
- **THEN** CLI 自动回退以常规后台标志成功拉起进程，并在 stderr 输出明确提示告知父环境限制

## MODIFIED Requirements

### Requirement: 提供纯 CLI 一键续跑命令 `dev-group resume`
管理 CLI SHALL 在保持纯 CLI 入口（绝不引入 `mcp-server`）的前提下，为 `dev-group` 新增组合子命令 `aliasagent [环境选项] dev-group resume --group <G> [--caller-id <ID>] [--request-id <K>|--client-request-id <K>] [--previous-request-id <P>] [--note <说明>] [--timeout-ms <毫秒>] [--dry-run] [--auto-start-background]`，复用既有只读状态接口（`group.chain`、`group.work.list`、`group.work.get`）与外部参与者委托等待通道：
1. **运行中保护**：若目标群链当前仍在运行（`chain.status == "running"`，或 `runningSteps` / `chain.runningMemberIds` / `backgroundJobs` 任一非空），CLI SHALL 拒绝发送续跑委托，以退出码 `4` 向 stderr 输出结构化 JSON 诊断，引导改用 `dev-group wait`、`dev-group status` 或按需 `group.job.kill`。
2. **重启阻塞保护**：在筛选未结单状态之前，若全量 `works[]` 中任一工单处于核心重启阻塞态或未知操作态（`restartBlocked == true` 或 `hasUnknownOperation == true`），或顶层 `pendingDirectOperations` 非空，CLI SHALL 拒绝自动续跑，以退出码 `4` 向 stderr 输出结构化阻塞清单及标准 `resolveHint`（`group.work.resolve` 模板），MUST NOT 自动核销或绕过重启安全边界。
3. **无待续项幂等返回**：按核心终态语义排除 `done` / `cancelled` / `withdrawn` / `rejected` / `failed` 后的未结单工作为空、且无 `chain.error` 且未传入 `--note` 时，CLI SHALL 向 stdout 输出 `{"groupId": G, "resumed": false, "reason": "nothing_to_resume", ...}` 并返回退出码 `0`，不发送空委托。
4. **`--dry-run` 只读预览**：传入 `--dry-run` 时，CLI SHALL 在通过上述检查后向 stdout 输出结构化续跑预览 JSON（含 `resumed: false`、`dryRun: true`、`prompt`、`pendingWorks`、`chainStatus`、`chainError`）并退出 `0`，不向群发送消息也不要求强制提供 `--caller-id`。
5. **结构化续跑委托、等待与跨轮未结单复核**：正式执行时（须提供 `--caller-id` 或 `ALIASAGENT_CALLER`），CLI SHALL 将上次链失败/中断原因、全部未结单工单（含 `id`、`title`、`state`、`runner`）与可选 `--note` 拼装为结构化续跑提示，经 `participant delegate` 提交并复用既有等待循环，使用 `0`（完成且无未结单工单）/ `2`（输入错误）/ `3`（连接或身份错误）/ `4`（核心或前置守门拒绝）/ `5`（等待超时）/ `6`（委托失败或中断）/ `7`（委托收尾但仍有未结单工单）退出码，并在 stdout 输出 JSON 中包含 `resumed: true`、`resumePrompt` 与 `pendingWorkCount`。当续跑委托以 `completed` 结束且本轮 `delivery.works` 未检出未结单工单、但原待续 `pendingWorks` 非空时，CLI SHALL 追加一次只读 `group.work.list` 复核原待续工单 ID 是否仍处于非终态；若仍存在未结单工单，同样在 stdout JSON 中写入 `incompleteWorks: true`、`unfinishedWorks` 与 `hint`，向 stderr 输出一行提示并以退出码 `7` 退出。
6. **帮助与外部 Agent 提示词同步**：`usage.txt` 与同源 `external_guide`（`guide external-agent` / `external.guide`）SHALL 同步记录 `dev-group resume` 与退出码 `7` 用法。

#### Scenario: 群链失败且存在未结单工单时通过 `--dry-run` 预览并一键续跑
- **WHEN** 某开发群处于空闲/失败态且存在未结单工作，调用方先运行 `aliasagent dev-group resume --group <G> --dry-run`，再运行 `aliasagent dev-group resume --group <G> --caller-id <C>`
- **THEN** `--dry-run` 返回退出码 `0`、`dryRun: true`、`resumed: false` 及包含未结单工单 ID/标题/状态与上次链错误的 `prompt`，且不向群写入任何消息；正式运行发送该结构化续跑委托并等待终态，输出包含 `resumed: true`、`pendingWorkCount`、`requestId` 与标准委托回执

#### Scenario: 续跑后原前轮 open 工单仍未被认领结单时返回退出码 7
- **WHEN** `dev-group resume` 针对原 `pendingWorks` 中的 `open` 工单 `W1` 发出新委托，新委托以 `completed` 收尾且新轮 `delivery.works` 为空，只读复核 `group.work.list` 显示 `W1` 仍为 `open`
- **THEN** CLI 写入 `incompleteWorks: true`、`unfinishedWorks`（含 `W1`）与 `hint`，向 stderr 输出提示并以退出码 `7` 退出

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
- **THEN** 输出中包含 `dev-group resume` 子命令与退出码 `7` 说明，且不包含任何 `mcp-server` 入口
