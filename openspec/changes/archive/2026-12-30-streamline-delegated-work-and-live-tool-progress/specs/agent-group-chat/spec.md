## MODIFIED Requirements

### Requirement: 活跃成员步实时重试进度广播与单成员人工跳过控制

系统 SHALL 复用单步独立取消通道为每个运行中的群成员步（含内置网关与外部执行器成员）维护实时进度（`startedAt`、`elapsedMs`、`memberName`、`correctionsUsed`、`gatewayAttempts`、对齐 `model.rs` 现行错误文案的公有白名单脱敏 `lastCorrectionReason`、`canSkip`，以及无正文公共活动元数据 `progressSeq`、`phase`、`phaseLabel`、`activeTool`、`toolCallsCompleted`、`lastActivityAt`），在步启动、阶段切换、非交卷工具开始/结束、发起新请求与触发自动纠正时递增单调 `progressSeq` 并经控制通道（`terminal_notification`）广播轻量无正文 `group.step.progress` 事件，并在 `group.chain`、`group.task.get` 与 `dev-group status` 统一以 `runningSteps` 返回（对配对移动端连接统一置 `canSkip = false`；`activeTool` 仅允许安全工具名字符集，严禁包含任何工具参数、本地路径、消息正文或私有输出）。工具执行路径 MUST 在通过前置鉴权与参数校验后通过 RAII 守卫维护 `activeTool` 与 `toolCallsCompleted`（未授权前置拒调不挂载守卫、取消或异常中断时立即清除 `activeTool` 且不虚增完成数，且不得在外部桥与内置执行层双重计数）；工具结束后 `phase`/`phaseLabel` 回显独立保存的基底阶段（保持 `recovered` 不被 `"sending"` 覆写）。Web 端合并同 `attemptId` 的进度快照时 SHALL 优先以 `progressSeq` 作为权威单调序（缺省时回退 `(correctionsUsed, toolCallsCompleted, gatewayAttempts, lastActivityAt)`），显式由胜出方覆盖动态字段且在 `App` 层同步推进活跃步骤序号防止并发旧快照误删在途外部步，并在过程行与运行条展示当前阶段/正在执行的工具名与已完成工具次数。

系统 SHALL 提供仅本机的高优控制 RPC `group.step.skip`（`device.is_none()`，加入 `rpc.rs` `control` 通道与已归档群拦截，不持锁等待步退出），仅取消目标活跃成员步、停止该成员在本请求的后台作业监听、将本步认领且尚无 `work_reports` 或活跃 `work_audit` 的独占正式工作退回 `state = 'open'` 并写入工作事件、记录 `status = "cancelled"` 与 `reasonCode = "user_skipped"`（`publicOnly: true` 白名单放行）且绝不丢弃瞬间已提交的公开消息原件；`group_execution.rs` SHALL 保证并发跳过不影响其他成员、跳过群主步不静默丢弃同请求已点名的 `@` 成员、且唯一步被跳过时以 `stopReason = "user_skipped"` 收敛而非误报 `all_passed`，同时不增设任何自动硬重试上限。

#### Scenario: 外部与内置成员执行工具期间实时外露阶段、活跃工具名与完成计数

- **WHEN** 外部 Codex 成员或内置网关成员在单步执行中依次经历启动/会话阶段并执行多个非交卷工具（含单轮 `gatewayAttempts = 1` 的外部多工具调用），随后某工具完成或步骤被取消
- **THEN** 核心经控制通道实时广播无正文 `group.step.progress` 并在 `group.chain`、`group.task.get` 与 `dev-group status` 的 `runningSteps` 返回最新 `phase`、`phaseLabel`、`activeTool`（脱敏工具名、不含参数与路径）、递增的 `toolCallsCompleted` 与 `lastActivityAt`；工具结束或步骤取消时 `activeTool` 立即清空且取消中断不虚增 `toolCallsCompleted`；Web 端按单调序更新并在过程行与运行条显示当前阶段/工具与已完成次数

#### Scenario: 运行中多次自动纠正实时外露脱敏进度

- **WHEN** 某群成员在单步执行中连续两次未按约定交卷并触发自动纠正
- **THEN** 核心经控制通道实时广播 `group.step.progress` 并在 `group.chain` 与 `group.task.get` 的 `runningSteps` 返回递增的 `correctionsUsed`（1 → 2）、`gatewayAttempts`、`startedAt`、`elapsedMs`、`memberName` 及不含私有提示词或名单的脱敏 `lastCorrectionReason`。

#### Scenario: 并行群中跳过单个卡顿成员不影响其他成员继续完成并释放独占正式工作

- **WHEN** 并发群内成员 A 与成员 B 同时运行且成员 A 已认领一项尚无汇报的正式工作，本机调用 `group.step.skip` 跳过成员 A 的活跃步骤
- **THEN** 仅成员 A 的活跃步立即终止并记录 `status = "cancelled"`、`reasonCode = "user_skipped"`，其未完独占正式工作退回 `state = 'open'` 可供后续认领且该成员关联的后台作业监听被清理；成员 B 不受干扰继续完成回复，群请求正常收敛。

#### Scenario: 跳过群主步、唯一步、暂停步、已完成步或移动端越权调用被正确处理

- **WHEN** 分别在「含 `@成员` 的群主步」「唯一活跃反应步」「已暂停在 `pauses` 的步」「已正常完成的步」或「配对移动端连接」上调用 `group.step.skip`
- **THEN** 跳过群主步不静默丢弃同请求的 `@成员`；唯一步被跳过时请求以 `stopReason = "user_skipped"` 收敛而非 `all_passed`；已暂停步返回引导改用 `group.step.end` 的明确错误；已完成步不被篡改；重复跳过已跳过步幂等成功；配对移动端收到 `canSkip = false` 且调用 `group.step.skip` 被拒绝。

## ADDED Requirements

### Requirement: 工单收尾角色边界在工具描述与服务端拒绝文本中保持一致清晰

群聊 `group_work` 工具的静态角色描述（按群主/非群主固定，不引入动态字段以保持 KV Cache 前缀稳定）SHALL 明确说明 `complete` 与 `withdraw` 仅群主可操作、执行成员完成任务后应直接通过 `group_react` 汇报结果由群主核实结单。当非群主成员尝试调用 `group_work(action="complete"|"withdraw")` 时，服务端 SHALL 返回保留 `work_role_denied` 前缀且指出上述收尾路径的清晰错误文本，避免群主与成员因角色误解产生额外无效往返。

#### Scenario: 非群主误调 `complete` 或 `withdraw` 收到清晰角色指引

- **WHEN** 非群主群成员在活跃工单期间调用 `group_work(action="complete")` 或 `group_work(action="withdraw")`
- **THEN** 服务端拒绝执行并返回包含 `work_role_denied` 与「仅群主可执行 complete/withdraw，请直接用 group_react 汇报结果，由群主核实结单」指引的错误，工单状态不被修改
