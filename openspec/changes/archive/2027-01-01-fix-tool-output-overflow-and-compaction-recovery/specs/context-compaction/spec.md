## MODIFIED Requirements

### Requirement: Near-zone oversized tool_result body elision

普通网关近区与历史工具结果投影 SHALL 遵循 `tool-result-continuation` 的全工具单条与单轮序列化总预算有界规则（数据库完整原件无损保留且可经 `read_tool_result` 或工具既有专用游标逐字拼回），不再在 128K 等窗口下强制全文内联超预算的历史大工具结果；同时 MUST 完整保留工具输入、原始已交付分页内容及其续读引用，保持工具调用与工具结果配对及消息交替结构完整，不得要求重复执行工具，完整底层原件继续受原有访问控制保护。

旧版仅存截断标记时 SHALL 保留该原件并明确缺口。禁止重新抓取网站、读取变动文件来冒充原始结果。

#### Scenario: 近区大工具结果按单条与单轮总预算有界投影并可逐字续读

- **WHEN** 普通网关成员近区历史包含超出单条或单轮总预算的工具结果
- **THEN** 投影按最终序列化字节预算展示有界预览与稳定续读句柄（数据库完整原件及原始分页/续读引用无损，可通过 `read_tool_result` 或工具既有专用游标按原权限逐字拼回），不破坏既有权限校验与无重复执行约束

#### Scenario: Round structure preserved on replay

- **WHEN** a large or paginated result is replayed
- **THEN** no tool_use/tool_result pair is folded or split, and the message remains valid alternation

#### Scenario: 仅有网址的历史缺口

- **WHEN** 被裁掉正文的那次工具调用没有 `path` 参数、只有 `url`（例如 `web_fetch`）
- **THEN** 保留已有标记和来源，说明历史正文缺失，不调用网址补造

#### Scenario: 两者都没有时说清取不回

- **WHEN** 被裁掉正文的那次工具调用既没有 `path` 也没有 `url`
- **THEN** 标记 SHALL 写明无法自动再取并明确原有缺口，不虚构正文

### Requirement: 群聊有界可见性下的可持久化 L1 切分与无损发布

在多成员群聊中，当一次投影运行持有有界 `visibilitySeq` 租约时，系统 SHALL 在完整 `view.history` 上计算距离分带（`plan.bands` / `plan.closed`），在不扩大本步对他人公开消息可见范围（严格保持他员公开消息 `seq <= visibilitySeq`）且不放宽 `publish()` 覆盖校验的前提下，前台与步内压缩 SHALL 仅对以实际夹入的未见他人公开消息为分界、能够通过 `publish()` 完整覆盖证明的连续区间生成并发布 L1 摘要；步内压缩允许纳入本成员已落盘的前序私有工具行，同时强制保留当前最后一组 `[assistant(tool_use), user(tool_result)]` 留在未压缩尾部，其余 `seq > visibilitySeq` 的未压私有工具消息 MUST 在步骤结束后由清空了 `visibilitySeq`（`Value::Null`）的后台压缩（`Turn::fold_when_idle`）统一纳入。该约束 SHALL 严格维持 `compaction_plan.rs` 全部既有百分比派生阈值（`window × percent / 100`，无条数门槛、无写死绝对 token 上限）与 Stage A `summary_inputs` 排他性不变量（严禁重复摘要已预留区间），并在 `group.view` 暴露最近一次压缩校验或发布失败诊断。

#### Scenario: 多人并发群步内压缩遇他员新公开消息不触发覆盖证明冲突

- **WHEN** 编码成员在长工具循环中产生多条私有工具行期间，同群审查员发出一条 `seq > visibilitySeq` 的新公开消息，随后该编码成员触发步内前台压缩
- **THEN** 步内压缩不泄露该未见公开消息，仅对夹入公开消息之前能通过 `publish()` 完整覆盖证明的连续区间发布 L1 摘要，保留最后一组工具交换与本步临时输入，不报 `摘要覆盖范围已变更`
- **AND** 本步结束后 `Turn::fold_when_idle` 以 `visibilitySeq = null` 运行后台压缩，后续越过阈值的未压私有工具消息亦可正常落盘

#### Scenario: 内置默认压缩与自定义压缩在无本人发言批次下正确抑制自指标记且失败可见

- **WHEN** 群聊成员（无论使用内置默认压缩或自定义压缩模板）在某一待压缩 L1 批次中不包含任何本人发言（`"A"` 不在 `authors.names`）
- **THEN** 摘要提示词明确禁止使用任何作者标记（绝不要求 `- <@A>`），不误触发 `unsafe_tag` / `invalid_summary_speaker`；若确有校验或发布失败，除记录尝试原件外还在 `group.view` 暴露可归因诊断状态

## ADDED Requirements

### Requirement: 工具循环内动态压缩、上游超窗步内自救 1 次与 `overflow` 占用释放恢复

在不改变 `compaction_plan.rs` 百分比阈值（严格 `>` 等待门槛）与合法切分规则的前提下，主循环与压缩器 SHALL 完整支持步内动态压缩、上游明确超窗步内自救最多 1 次、L1 纯函数有界装配与 `overflow` 占用释放恢复：
1. **最终 `fit()` 前的工具循环内动态压缩**：在 `model.rs` 工具循环最终 `fit()` 拒发之前，复用预算预检结果，仅当 `purpose == "tool"` 且 `max(localInputTokens, candidateTokens) > waitThreshold` 或预检 `fits != true` 时触发步内前台压缩，**仅替换实际被压缩的历史前缀**（保留未压缩尾部、最后一组工具交换、本步指令/纠错/已取提醒与待发媒体块），并区分摘要复用与新增可执行批次防止无新增批次时徒劳重跑；压缩完成后再执行最终 `fit()`；
2. **上游明确超窗步内自救最多 1 次**：`fold::overflow()` SHALL 统一识别明确 HTTP `400/413/422` 上下文超窗；每步最多触发 1 次步内自救：延迟 `media::release()` 至重试决策后，保留首次失败终态记录，触发强制前台压缩（跳过等待门槛但仍守批次门槛与合法切分），仅在载荷严格缩减且过最终 `fit()` 后以 `retryOf` 重试 1 次；
3. **L1 纯函数有界装配与安全切分 `overflow` 释放**：L1 摘要装配使用纯函数无写库全工具通用有界投影；`checkpoint.rs` 对首次明确 HTTP 拒绝 `status IN ('failed','overflow')` 释放占用；`summaries.rs` 遇 `overflow` 时先经 `split_at_safe_boundary()` 确认**真实存在严格更小的合法子切片**才释放父占用并立即转入子切片处理（不可分单元二次失败保留占用）；`fold.rs` 规划读取时仅对 `retryOf IS NULL` + 无 `compaction_parts` + 明确 HTTP `400/413/422` 的旧版遗留 `overflow` 占用释放一次；
4. **主请求放行与保守 `resolve_output()`**：仅阻断原样重发已证超窗载荷，若主请求经有界投影已缩减且过自身预算则允许继续；当 `local_remaining > 0 && candidateTokens > localInputTokens` 时，`Config::resolve_output()` SHALL 取原有效上限与 `max(1, window - candidateTokens)` 的较小值（保持目录上限、省略规则与 `fits` 准入不变）。

#### Scenario: 长工具循环越过等待线或撞上上游超窗后步内自救并保留媒体与提醒

- **WHEN** 成员在单步长工具循环中预检越过 `waitThreshold`（或首轮遇明确 HTTP `400/413/422` 超窗）
- **THEN** 步内压缩仅替换已压历史前缀并保留本步提醒、待发媒体与最后一组工具交换；超窗自救每步最多重试 1 次（带 `retryOf`）且仅在载荷严格缩减时发出，否则干净止损

#### Scenario: 历史已污染超大消息解锁后按预算恢复且不可分批次不死循环

- **WHEN** 某成员历史中已存在数 MB 原始工具输出且此前留下 `retryOf IS NULL` 的 `status='overflow'` 僵死占用，升级后重新执行
- **THEN** 旧版首次 `overflow` 占用释放一次，历史大工具结果在主投影与 L1 摘要装配中均转为有界投影（若 L1 被采纳则发布，若投影已足够小使 L1 评估不采纳但主请求过自身预算亦正常继续）；不可切分批次二次 `overflow` 保留占用不再跨轮死循环
