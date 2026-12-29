## ADDED Requirements

### Requirement: 群聊有界可见性下的可持久化 L1 切分与无损发布

在多成员群聊中，当一次投影运行持有有界 `visibilitySeq` 租约时，系统 SHALL 在完整 `view.history` 上计算距离分带（`plan.bands` / `plan.closed`），但仅允许将 `seq <= visibilitySeq`（对当前成员已全局落定、不会因其他成员并发写入而在区间内部出现未见消息）的连续前缀传入 `plan.tree(generate = true)` 切分可持久化 L1 摘要批次；任何 `seq > visibilitySeq` 的本成员进行中私有工具消息 MUST 保留在 verbatim 尾部，并在步骤结束后由清空了 `visibilitySeq`（`Value::Null`）的后台压缩（`Turn::fold_when_idle`）统一纳入。该约束 SHALL 严格维持 `compaction_plan.rs` 全部既有百分比派生阈值（`window × percent / 100`，无条数门槛、无写死绝对 token 上限）与 Stage A `summary_inputs` 排他性不变量（严禁重复摘要已预留区间），并在 `group.view` 暴露最近一次压缩校验或发布失败诊断。

#### Scenario: 同群其他成员并发发言期间 L1 摘要仍成功落盘且回合后后台压缩纳入尾部工具轮
- **WHEN** 编码员持有 `visibilitySeq=V` 并已执行多步私有工具调用（其 `seq > V`），同时群主或审查员并发写入了 `seq > V` 的公开消息，且编码员在 `seq <= V` 的历史前缀已越过 L1 百分比阈值
- **THEN** 本步仅对 `seq <= V` 的已落定前缀生成 L1 摘要并在 `publish()` 中一次成功写入 `summary_nodes`，不触发 `摘要覆盖范围已变更`
- **AND** 本步结束后 `Turn::fold_when_idle` 以 `visibilitySeq = null` 运行后台压缩，后续越过阈值的 `seq > V` 私有工具消息亦可正常落盘

#### Scenario: 内置默认压缩与自定义压缩在无本人发言批次下正确抑制自指标记且失败可见
- **WHEN** 群聊成员（无论使用内置默认压缩或自定义压缩模板）在某一待压缩 L1 批次中不包含任何本人发言（`"A"` 不在 `authors.names`）
- **THEN** 摘要提示词明确禁止使用任何作者标记（绝不要求 `- <@A>`），不误触发 `unsafe_tag` / `invalid_summary_speaker`；若确有校验或发布失败，除记录尝试原件外还在 `group.view` 暴露可归因诊断状态
