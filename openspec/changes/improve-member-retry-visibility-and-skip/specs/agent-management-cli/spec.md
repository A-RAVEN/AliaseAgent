## ADDED Requirements

### Requirement: 纯 CLI 暴露运行中成员重试进度与 `group.step.skip` 控制方法

管理 CLI SHALL 保持纯 CLI 入口（不引入 `mcp-server`）：在 `methods.json` 与 `public_extensions_v1.json` 登记本机控制方法 `group.step.skip`（锚定 `group.step.end`, `after: true`，`required: ["groupId"]`），并在 `dev-group status`（顶层 `report.runningSteps`）与 `group.task.get` 输出中统一透出运行中成员步的 `stepId`、`attemptId`、`memberId`、`memberName`、`correctionsUsed`、`gatewayAttempts`、`startedAt`、`elapsedMs` 与脱敏 `lastCorrectionReason`，便于外部 Agent 或开发者通过 `aliasagent call group.step.skip` 精准跳过卡住的单个成员步。

#### Scenario: 通过 `dev-group status` 发现卡顿成员步并经纯 CLI 跳过

- **WHEN** 开发群内某成员运行中持续执行或反复纠正，调用 `aliasagent --profile dev dev-group status` 后使用 `report.runningSteps` 返回的 `stepId` 调用 `aliasagent --profile dev call group.step.skip`
- **THEN** `dev-group status` 无需额外查 `group.list` 即可直接展示该成员的活跃 `stepId`、`memberName`、`correctionsUsed` 与 `elapsedMs`，`call group.step.skip` 立即跳过该步且不取消整个委托。
