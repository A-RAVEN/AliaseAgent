## ADDED Requirements

### Requirement: 供应商故障在聊天界面、过程行与诊断出口明确标注受影响供应商、模型与可读中文原因，配对移动端剥离原始诊断

Rust 核心在包装模型网关错误时 SHALL 附带当时生效的公开供应商名称与模型名称（不含凭据），并将封闭故障分类码（`provider_auth_failed`、`provider_billing_exhausted`、`provider_permission_denied`、`provider_rate_limited`、`provider_upstream_error`、`gateway_timeout`、`gateway_transport_error`、`context_length_exceeded`）与该步实际使用的公开 `provider`/`model` 持久化到失败步骤记录：
1. `group.task.get(publicOnly=true)` SHALL 在白名单中放行上述封闭 `reasonCode` 与步骤级公开 `provider`/`model` 字段（不从当前模板倒推历史归属），继续剥离原始 `step.error` 与 `receipt`；
2. 面向配对移动端（`device.is_some()`）的 `group.chain`、`send.status`、`agent.send`、`group.send`（含幂等重放回执）、`group.step.retry`、`group.step.end` 响应以及 `turn.failed` 广播 MUST 经同一脱敏投影剥离原始 `error`（含嵌套回执与链快照步骤中的 `error`）诊断正文，仅保留封闭 `reasonCode`、`retryable` 与公开 `provider`/`model` 归属（桌面端与无损历史原件保持不变）；
3. `fold/checkpoint` 终态释放集合 SHALL 包含 `402`；`dev-group status` 在内存 `chain.error` 为空时 SHALL 从持久化任务证据（优先最新重试步骤尝试，否则发送回执）回退展示失败分类与错误；
4. Web `userError.ts`、`GroupView`、`GroupCorrectionNotice` 与 `GroupProcessRow` SHALL 在共享群聊横幅与过程行中对已识别的封闭故障分类展示受影响供应商/模型与清晰中文原因及下一步建议，未知错误保持既有通用兜底文案（不暴露原始诊断）；`<details>` 原始诊断 MUST 仅在桌面非远程（`!remote`）成员视图可见。

#### Scenario: 混编群中某供应商返回 HTTP 402 时桌面、移动端过程行与 CLI 均清晰指出供应商与余额不足原因且移动端零原文泄露

- **WHEN** 混编群中成员 A（供应商 P1/模型 M1）与成员 B（供应商 P2/模型 M2）调用网关收到 `HTTP 402` 导致步骤与链失败
- **THEN** 桌面群聊横幅与 `publicOnly` 过程行分别展示各自受影响的供应商/模型名称及「余额或额度不足（HTTP 402）」中文说明；配对移动端经 `group.task.get`/`group.chain`/`send.status`/`turn.failed` 同样展示清晰中文供应商故障说明，但收不到任何原始 `step.error` 或 `<details>` 原始诊断；未知内部错误（如 `group_host_ended`）在共享群聊仍保持通用兜底文案；`dev-group status` 在核心重启后仍可展示该持久化错误与分类码
