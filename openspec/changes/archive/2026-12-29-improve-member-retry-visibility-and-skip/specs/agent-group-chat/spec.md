## ADDED Requirements

### Requirement: 活跃成员步实时重试进度广播与单成员人工跳过控制

系统 SHALL 复用单步独立取消通道为每个运行中的群成员步（含内置网关与外部执行器成员）维护实时进度（`startedAt`、`elapsedMs`、`memberName`、`correctionsUsed`、`gatewayAttempts`、对齐 `model.rs` 现行错误文案的公有白名单脱敏 `lastCorrectionReason` 与 `canSkip`），在步启动、发起新请求与触发自动纠正时经控制通道（`terminal_notification`）广播轻量无正文 `group.step.progress` 事件，并在 `group.chain` 与 `group.task.get` 统一以 `runningSteps` 返回（对配对移动端连接统一置 `canSkip = false`）。系统 SHALL 提供仅本机的高优控制 RPC `group.step.skip`（`device.is_none()`，加入 `rpc.rs` `control` 通道与已归档群拦截，不持锁等待步退出），仅取消目标活跃成员步、停止该成员在本请求的后台作业监听、将本步认领且尚无 `work_reports` 或活跃 `work_audit` 的独占正式工作退回 `state = 'open'` 并写入工作事件、记录 `status = "cancelled"` 与 `reasonCode = "user_skipped"`（`publicOnly: true` 白名单放行）且绝不丢弃瞬间已提交的公开消息原件；`group_execution.rs` SHALL 保证并发跳过不影响其他成员、跳过群主步不静默丢弃同请求已点名的 `@` 成员、且唯一步被跳过时以 `stopReason = "user_skipped"` 收敛而非误报 `all_passed`，同时不增设任何自动硬重试上限。

#### Scenario: 运行中多次自动纠正实时外露脱敏进度

- **WHEN** 某群成员在单步执行中连续两次未按约定交卷并触发自动纠正
- **THEN** 核心经控制通道实时广播 `group.step.progress` 并在 `group.chain` 与 `group.task.get` 的 `runningSteps` 返回递增的 `correctionsUsed`（1 → 2）、`gatewayAttempts`、`startedAt`、`elapsedMs`、`memberName` 及不含私有提示词或名单的脱敏 `lastCorrectionReason`。

#### Scenario: 并行群中跳过单个卡顿成员不影响其他成员继续完成并释放独占正式工作

- **WHEN** 并发群内成员 A 与成员 B 同时运行且成员 A 已认领一项尚无汇报的正式工作，本机调用 `group.step.skip` 跳过成员 A 的活跃步骤
- **THEN** 仅成员 A 的活跃步立即终止并记录 `status = "cancelled"`、`reasonCode = "user_skipped"`，其未完独占正式工作退回 `state = 'open'` 可供后续认领且该成员关联的后台作业监听被清理；成员 B 不受干扰继续完成回复，群请求正常收敛。

#### Scenario: 跳过群主步、唯一步、暂停步、已完成步或移动端越权调用被正确处理

- **WHEN** 分别在「含 `@成员` 的群主步」「唯一活跃反应步」「已暂停在 `pauses` 的步」「已正常完成的步」或「配对移动端连接」上调用 `group.step.skip`
- **THEN** 跳过群主步不静默丢弃同请求的 `@成员`；唯一步被跳过时请求以 `stopReason = "user_skipped"` 收敛而非 `all_passed`；已暂停步返回引导改用 `group.step.end` 的明确错误；已完成步不被篡改；重复跳过已跳过步幂等成功；配对移动端收到 `canSkip = false` 且调用 `group.step.skip` 被拒绝。
