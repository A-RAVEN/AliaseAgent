## ADDED Requirements

### Requirement: 外部成员投递尊重 `history_labels` 且阶段/工具进度同步至活跃步骤

外部执行器（Codex 与 Antigravity）在群聊正常增量投递（`Delivery::load`）与 thread 丢失重建恢复（`recovery_bootstrap`）时，SHALL 一致优先读取 `history_labels` 呈现其他消息的不可变作者标签（包括已获本群委托权限的正式委托 `应用外委托方（已获本群委托权限） <name> [<id>]` 与普通外部发言 `应用外参与者（非用户授权） <name> [<id>]`）。

外部执行器生命周期发出的瞬态阶段（`external.phase`，含 `starting`、`thread`、`sending`、`recovered`）SHALL 同步更新对应活跃成员步 `RunningStep` 的基底阶段（`base_phase`/`base_phase_label`）、递增 `progressSeq` 并广播无正文 `group.step.progress`（严格保持重建首轮 `recovered` 不被 `"sending"` 覆写，且工具执行结束后回显原基底阶段）；MCP 工具桥 SHALL 在全部前置鉴权与参数校验通过之后通过 RAII 守卫维护 `activeTool` 与 `toolCallsCompleted`（未授权前置拒调不闪现工具名且不计入完成数，严禁与内置层双重计数）。当外部成员在当前轮已通过 `group_react` 或 `group_route` 合法交卷后再次调用其他工具时，桥端 SHALL 返回包含 `本轮已提交` 且明确提示无需再调用其他工具、如需后续操作请等待下一轮的拒绝说明。

#### Scenario: 外部成员实时阶段与工具调用同步反映在 `runningSteps` 且交卷后重复调用给出明确引导

- **WHEN** 外部 Codex 成员起跑并依次经历 `starting`/`thread`/`sending`（或 `recovered`）阶段、通过 MCP 桥执行 `group_work(claim)` 与 `run_command`，随后先调用 `group_react` 合法交卷再尝试调用 `group_work`
- **THEN** `runningSteps` 与 `group.step.progress` 实时反映阶段、`activeTool` 与递增的 `toolCallsCompleted`（不含任何工具参数或私有正文；重建首轮 `recovered` 不被 `"sending"` 覆写），工具结束即清空 `activeTool`；交卷后的重复 `group_work` 调用返回包含 `本轮已提交` 与明确收尾引导的错误文本且不修改工单状态
