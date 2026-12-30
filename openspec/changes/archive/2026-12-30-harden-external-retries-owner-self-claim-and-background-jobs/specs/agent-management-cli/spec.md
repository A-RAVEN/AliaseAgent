## ADDED Requirements

### Requirement: 纯 CLI 暴露运行中后台作业元数据与 `group.job.kill` 控制方法

管理 CLI SHALL 保持纯 CLI 入口（严禁引入或恢复 `mcp-server`）：在 `methods.json` 与 `public_extensions_v1.json` 紧跟 `group.step.skip`（`after: true`）登记仅限本机控制方法 `group.job.kill`（`required: ["groupId", "jobId"]`，可选 `memberId`），并在 `dev-group status` 顶层输出中透传 `backgroundJobs`（向后兼容未返回该字段的老核心时回退为 `[]`），使开发者或外部 Agent 无需翻看私有日志即可发现卡住/长时静默的后台命令并通过 `aliasagent call group.job.kill` 精准中止单个后台命令。

#### Scenario: `dev-group status` 透传 `backgroundJobs` 并配合 `call group.job.kill` 止损
- **WHEN** 群内存在在途后台命令时调用 `aliasagent --profile dev dev-group status`，随后使用其返回的 `jobId` 调用 `aliasagent --profile dev call group.job.kill`
- **THEN** `dev-group status` 顶层直接返回含 `jobId`、`kind`、`memberId`、`memberName`、`startedAt`、`elapsedMs`、`lastOutputAt`、`silentMs`、`stdoutBytes`、`stderrBytes`、`progressSeq`、`canKill` 的 `backgroundJobs`（零命令正文与输出正文），老核心缺省该字段时返回 `[]`；`call group.job.kill` 仅受理该后台命令终止而不取消整个委托或并发成员
