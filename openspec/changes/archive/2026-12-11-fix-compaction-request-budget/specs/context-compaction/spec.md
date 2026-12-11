## MODIFIED Requirements

### Requirement: Context budget trigger
The system SHALL keep the API request's total context within a configurable budget. At instance creation the system SHALL resolve the effective window C from the model catalog or template according to `agent-config`, and use that instance window for budgeting. The system SHALL measure the RAW conversation size for batch selection using a deterministic local estimator (sum of per-message proxy tokens), which requires **no compression-ratio assumption** — and SHALL fold content one level up **as soon as the accumulated token total exceeds the batch threshold `T`**, WITHOUT waiting for that projection to reach `maxContextTokens`: crossing `T` is sufficient, so content is folded even while the request would still fit inside the budget (the budget remains the stop/omit bound, it is NOT the switch that decides when folding starts). **Folding and waiting are two different decisions:** crossing `T` SHALL still fold the batch (WHEN folding runs is unchanged — see "Background folding lifecycle"), but whether a user turn WAITS before its request goes out SHALL be decided by the send-time wait gate alone (see "Send-time wait gate") — a share of the window, never `T`. The wait applies to the SEND-TIME fold (the fold that turn itself needs before its request can go out); it SHALL NOT be read as waiting for the background fold, which the user's send preempts by design. Two token quantities SHALL be kept apart when reading this requirement: the RAW conversation size (sum of per-message proxy tokens) is what `T` is compared against, while the send-time wait gate and the budget bound compare the complete outbound input estimate defined in 'Send-time wait gate'; the hard dispatch bound additionally includes the request's output reserve. The system SHALL **NOT** estimate a summary's token size via any assumed compression ratio; instead it SHALL measure each summary's real token count at runtime from the actual `/v1/messages` usage block (`input_tokens`/`output_tokens`, Anthropic-format; DeepSeek field naming live-verified 2026-08-26) of the summarization call. Compression SHALL be a uniform batched rule: starting from the OLDEST, accumulate estimated raw tokens for L1. For L1→L2, accumulate measured L1 tokens within each contiguous eligible run in the current session or member's visible history. Fold a batch when its own total exceeds `T`. **`T` SHALL be derived from the model's context window — never a fixed constant: `T = maxContextTokens × P / 100`, where `P` is a per-agent-type configured percentage (`compaction_threshold_percent`, default `25`, i.e. the window × 25%).** **No threshold in this mechanism SHALL be a count**: every trigger, group boundary, and stop condition SHALL be expressed as a token amount (`T` or a value derived from it) — no "at least N summaries", no "N consecutive segments". A compression is **valid only if** the produced summary's measured token count is LESS than the batch it replaced; the NEWEST content SHALL be kept verbatim (原文); the system SHALL fold only while the accumulated total exceeds `T` (the threshold is what triggers a fold, NOT the budget), and SHALL keep the complete request within `I + R ≤ C` by leaving eligible level-2 summaries, oldest first, out of the projection (data never deleted) when folding and roll-up are not enough. The system SHALL NOT impose a design-side absolute cap on a summary's output length (no fixed `max_tokens` constant in the compaction design): the summarization request's output length SHALL be governed by the model/provider profile, and the "smaller than what it replaced" check SHALL be the only size guarantee.

#### Scenario: Below the threshold sends as-is
- **WHEN** the accumulated token total is at or below the batch threshold `T`
- **THEN** the full conversation history is sent without compression if it fits the hard dispatch bound; otherwise the hard-capacity recovery rule applies

#### Scenario: Crossing the threshold folds, even with room to spare
- **WHEN** the accumulated raw token total exceeds the batch threshold `T` (even though the complete input plus output reserve still fits inside `maxContextTokens`)
- **THEN** the oldest accumulated batch is folded one level up — on the background folding lifecycle when the app is idle, or before the request goes out when the send-time projection exceeds the wait gate; and a turn whose send-time projection stays at or below the wait gate SHALL be sent WITHOUT waiting for that fold (no summarization request for that turn, see "Send-time wait gate")

#### Scenario: The budget stays the stop and omit bound
- **WHEN** after folding and roll-up the complete input plus output reserve still exceeds the instance window (`I + R > C`)
- **THEN** omit eligible level-2 summaries oldest first, preserving all stored data. If the request still cannot fit, report the shortfall before dispatch. The budget does not change the folding threshold

#### Scenario: Effective window at instance creation
- **WHEN** the selected provider model has a positive `context_window` at creation
- **THEN** the system uses the catalog window even if the template specifies another value, and retains the resolved window for the running instance

#### Scenario: Catalog window missing
- **WHEN** the catalog has no positive window but the template supplies a positive integer
- **THEN** creation uses that template window

#### Scenario: No valid window from either source
- **WHEN** neither the catalog nor the template provides a valid window
- **THEN** creation fails through the existing `InvalidAgentContextWindowException` path without opening a setup dialog

#### Scenario: Threshold scales with the model window
- **WHEN** the same history is compacted with the same configured percentage under a model whose context window is twice as large
- **THEN** the batch threshold `T` is twice as large (derived, not hard-coded), and the number of level-1 batches does not increase

#### Scenario: Percentage is configurable per agent type
- **WHEN** `compaction_threshold_percent` is absent from the agent config
- **THEN** the default percentage (25) applies; when it is present, that percentage applies instead — with no other value anywhere in the mechanism needing to change

#### Scenario: Summary output length is model-governed
- **WHEN** a summarization request is sent on the summary profile
- **THEN** its output length is not capped by a compaction-design constant, and the "summary must be measured smaller than the batch it replaced" rule is what rejects a bloated summary

### Requirement: Level-2 roll-up is threshold-only and accumulates across folds

The system SHALL decide a level-2 "summary of summaries" roll-up by ONE token threshold and nothing else — the same uniform rule and the same `T` as the level-1 fold, applied one level up: within each contiguous eligible run in the current session or member's visible history, start from the OLDEST uncovered level-1 and accumulate MEASURED level-1 tokens. Required verbatim content and existing level-2 coverage separate runs. Rows invisible to this member do not separate a run. Roll the group up as soon as its own total exceeds `T` (= the model context window × the configured percentage — the same derived threshold, no second constant). **Exceeding the threshold within one eligible run SHALL be sufficient: the roll-up SHALL NOT wait for the budget, and SHALL NOT depend on whether the current projection still fits — the trigger SHALL be independent of the budget.** The system SHALL NOT gate the roll-up on any count of segments. The level-2's content SHALL be the SMALLER of its two sides: if the produced level-2's measured token count is LESS than the summed measured tokens of the level-1 summaries it replaces, its content is the produced text; otherwise its content SHALL BE those level-1 summaries' own text concatenated in order — a roll-up SHALL NOT cause content to be dropped from the projection, and SHALL NOT delete data. Persisted level-1 summaries SHALL remain eligible roll-up inputs on later turns — they SHALL NOT be frozen out of the level-2 input set — so that the accumulated total can actually reach the threshold; their stored text SHALL be reused, never regenerated. A level-2 summary SHALL never be an input to another level-2 (exactly two levels).

#### Scenario: Accumulated level-1 tokens exceed the threshold

- **WHEN** uncovered level-1 summaries in one contiguous eligible run have measured tokens whose accumulated total first exceeds `T` (oldest-first)
- **THEN** that oldest group is rolled up into ONE level-2 summary, and the projection is re-measured after the roll-up

#### Scenario: The threshold is enough on its own

- **WHEN** the accumulated measured tokens within one contiguous eligible level-1 run exceed `T` while the conversation is still within budget (the projection would fit without any roll-up)
- **THEN** the roll-up still happens — reaching the threshold is sufficient, and the roll-up does not wait for the budget

#### Scenario: Level-2 actually reaches the request projection

- **WHEN** such a roll-up happens and its whole covered span has reached the farthest band
- **THEN** the request projection actually sent to the model contains the level-2 summary (the level-2 marker), and a `level = 2` row exists in `summary_nodes` whose covered span is the union of the rolled-up level-1 spans; the middle band's own level-1 summaries are projected for their own span, each span exactly once

#### Scenario: Rolled-up level-1s are not duplicated

- **WHEN** a level-2 covers a span and is projected
- **THEN** the level-1 summaries inside that span are not also sent as separate projection entries — every span is projected with exactly one representation

#### Scenario: A roll-up never removes a middle-band level-1 from the projection

- **WHEN** a roll-up runs while some level-1 summaries still lie in the middle band (distance `T`–`2T`)
- **THEN** the roll-up proceeds on the token rule as before, and those middle-band level-1 summaries are still projected (their distance, not the level-2's coverage, decides their representation)

#### Scenario: Accumulation spans folds

- **WHEN** a level-1 summary was persisted by an earlier fold, the accumulated total has not yet exceeded `T`, and a later fold runs
- **THEN** that earlier level-1 summary is still an eligible roll-up input within the same contiguous run (reused, not re-summarized, not frozen out), so the total can reach the threshold across turns

#### Scenario: Below the threshold nothing rolls up

- **WHEN** the accumulated measured tokens in each eligible level-1 run stay at or below `T`
- **THEN** no level-2 is produced (the threshold, not a count, is what authorizes a roll-up); if the projection still does not fit the budget, the OLDEST level-2 summaries SHALL be left out of the request projection, one at a time (projection only — no data is ever deleted), and level-1 summaries and raw content SHALL NOT be left out; if even that does not fit, dispatch SHALL stop with a capacity diagnosis

#### Scenario: No count gate blocks a single large level-1

- **WHEN** a single level-1 summary alone already exceeds `T`
- **THEN** the roll-up is attempted on the token rule alone (no "at least two" gate blocks it), and its content is whichever side has fewer tokens — the produced level-2 when that is smaller, otherwise that level-1 summary's own text

#### Scenario: Level-2 is never rolled up again

- **WHEN** a level-2 summary exists
- **THEN** it is never an input to another level-2 summary; level-2 summaries are the ONLY entries that may be left out of the request projection, oldest first, and only when `I + R > C` (projection only — the data is never deleted); if leaving all of them out still does not fit, dispatch stops with a capacity diagnosis

### Requirement: Send-time wait gate

系统 SHALL 在每次主模型请求前估算完整输入 I，包括实际系统提示、工具定义、最终历史投影与新增内容。等待门槛 W 为 `floor(C × compaction_wait_threshold_percent / 100)` 个 token，等待百分比默认 75%。在硬容量允许的前提下，I ≤ W 时 SHALL 复用已有表示直接发送，I > W 且存在可折叠批次时 SHALL 等待本次折叠并显示既有状态。判断在本地完成。折叠后超过 W 本身不触发省略或持续等待；真正发送还须满足完整输入与本次输出预留之和不超过窗口。

L1、L2 沿用相同的既有 token 批次门槛 T。空闲折叠和抢占规则继续生效。硬容量不足时遵守“完整模型请求的发送预算”，包括折叠失败后准备回退到原文的情况。

#### Scenario: Below the wait bound sends without waiting and without any summarization call

- **WHEN** the accumulated raw total exceeds `T`, but the request fits the hard dispatch bound and the complete input at send time satisfies `I ≤ W`
- **THEN** the request is sent without waiting; no summarization request is issued for that turn; the projection carries only already-persisted summaries, with content not yet summarized sent as raw text

#### Scenario: Above the wait bound the turn waits

- **WHEN** a batch is eligible for folding, the request fits the hard dispatch bound, and `I > W`
- **THEN** the turn waits for the fold to finish before its request goes out, and the compaction status indicator is shown while it waits

#### Scenario: The wait bound scales with the window

- **WHEN** the same history is sent with the same configured percentages against a model whose context window is twice as large
- **THEN** the wait bound is twice as large (derived, not hard-coded)

#### Scenario: Wait percentage is configurable, with a default

- **WHEN** `compaction_wait_threshold_percent` is absent from the agent config
- **THEN** the default percentage (75) applies; when present, that percentage applies instead — no other value in the mechanism changes

#### Scenario: Invalid wait percentage falls back to the default

- **WHEN** `compaction_wait_threshold_percent` is set to `0`, a negative number, a value above `100`, a fractional number, or a string
- **THEN** it is treated as absent (the default 75 applies) and the app logs one line saying so — the same rule the batch-threshold percentage already follows

#### Scenario: No indefinite wait

- **WHEN** `I + R > C` after folding and roll-up
- **THEN** leave out only eligible L2 nodes oldest first, rechecking the complete request each time. If all legal recovery is exhausted, stop before dispatch with a capacity diagnosis. A verbatim fallback is sent only if it fits. Exceeding W alone never permits omission.

#### Scenario: The gate never issues a summary call to decide

- **WHEN** a turn's projection share is computed
- **THEN** it is computed from the deterministic local estimator without any model call, so deciding whether to wait costs nothing

### Requirement: 压缩取值：取小者，绝不因压不短而丢内容

一级与二级 SHALL 用同一条取值规则：把「压缩前」和「压缩后」的 token 数比一下，取**较小**的那一侧作为**下一级**的内容。原文⇒一级比较「那一批原文的估算 token（仓库既有估算器）」与「模型给的一级摘要的实测 token」；一级⇒二级比较「那几条一级的实测 token 之和」与「模型给的二级摘要的实测 token」。

两边 token 数**相等**时 SHALL 取压缩前那一侧 —— 压缩既然一点没变小，就没有理由引入一条摘要。（用户原话只说了"取较小的那一个"、没提相等；这一条是本变更自行定的口径，实现上写成严格小于 `afterTokens < beforeTokens`。）

压缩 SHALL NOT 因为"结果不比压缩前短"而从投影里丢掉任何内容，SHALL NOT 因此删除任何数据。原来那条"折半重试、切到原子就把那一条丢掉"的路径 SHALL 被删除。

当**压缩前**一侧胜出时：

- 原文⇒一级：这一级的内容就是那段原文；发出去时 SHALL 走原文渲染路径（保留 tool_use / tool_result / 思考块），SHALL NOT 把它拼成一段纯文本当摘要发出 —— `Compressed output is plain text` 要求摘要不带这些块，文本化等于把它们换成一段文字。
- 一级⇒二级：这一级的正文 SHALL 是那几条一级的文本按原顺序拼接。

当 I + R > C、需要从历史投影移出摘要时，SHALL **只**把最旧的合格二级摘要从这次请求里拿掉（一次一条、每拿一条重新量一次总量），一级摘要与原文 SHALL NOT 被拿掉。这一步只影响这次请求：原文与摘要 SHALL NOT 从库里删除（`Original conversation retained on disk (immutable)`）。把所有二级摘要都拿掉之后仍然装不下，系统 SHALL 在发出请求前报告容量不足及差额，并保留可恢复的历史。

这一条与既有规范里那两处「最旧的内容会被从投影里拿掉」的措辞是对齐的、不是推翻它们：被拿掉的正是**最旧的那一层**（二级摘要代表的就是最旧的内容）。本要求只把可拿掉的范围从"一级摘要与这一趟新产出的段"收紧成"二级摘要"。

#### Scenario: 一级压不短时按原文发、不丢

- **WHEN** 某一批原文的摘要实测 token 不比这批原文的估算 token 少
- **THEN** 这一级的内容 SHALL 是这批原文本身，投影里 SHALL 出现这批原文（工具块与思考块完整），SHALL NOT 出现那条更长的摘要，SHALL NOT 有任何内容被丢掉

#### Scenario: 二级压不短时取那几条一级

- **WHEN** 二级摘要的实测 token 不比它要替换的那几条一级之和少
- **THEN** 这一级的正文 SHALL 是那几条一级文本的拼接，SHALL NOT 有任何内容被丢掉

#### Scenario: 压缩后更短时按今天的行为走

- **WHEN** 压缩后的实测 token 比压缩前少
- **THEN** 取压缩后的摘要（那一侧胜出），投影里出现的是模型写的那条摘要，SHALL NOT 出现压缩前的那一段

#### Scenario: 超容量时从最旧的二级摘要开始拿掉

- **WHEN** 完整输入与输出预留之和超出模型容量（I + R > C），而这一趟还有二级摘要
- **THEN** SHALL 从最旧的那条二级摘要开始把它们从这次请求里拿掉，一次一条、每拿一条重新量一次总量；原文与一级摘要 SHALL NOT 被拿掉

#### Scenario: 一级摘要与原文不许丢

- **WHEN** 完整输入与输出预留之和超出模型容量（I + R > C），而这一趟只剩一级摘要与原文
- **THEN** 它们一条 SHALL NOT 被拿掉

#### Scenario: 拿掉二级只是这次不发

- **WHEN** 一条二级摘要因为超容量没有被发出去
- **THEN** `summary_nodes` 里那一行 SHALL 原样还在，它盖住的原文 SHALL 原样还在 `messages` 表里，SHALL NOT 删除任何数据

#### Scenario: 可省略的二级用尽后报告容量不足

- **WHEN** 可省略的二级摘要已经用尽，仍有 I + R > C
- **THEN** 系统 SHALL 结束该次请求并报告差额；受保护的原文和一级摘要仍可恢复

#### Scenario: 投影里没有洞

- **WHEN** 一趟压缩里既有"取小者"选到原文的段，也有正常摘要的段
- **THEN** 历史里每一段内容 SHALL 仍恰好有一种表示，SHALL NOT 出现谁也不管的空档

#### Scenario: 两级用的是同一条规则

- **WHEN** 分别核对"原文⇒一级"与"一级⇒二级"两处取值
- **THEN** 两处的判据 SHALL 都是"取较小的一侧"，SHALL NOT 存在只对其中一级生效的特殊分支

## ADDED Requirements

### Requirement: 完整模型请求的发送预算

对每次内置模型请求，系统 SHALL 在发送前核对最终输入估算 I、输出预留 R 与实例窗口 C，并记录来源。仅 I + R ≤ C 的候选可发送。I SHALL 根据最终系统提示、工具定义和实际消息块计算，计入摘要包装、协议内容与工具结果。R SHALL 优先采用该请求的实际输出上限，其次使用有依据的生效默认值。只有目录最大输出能力或完全未知时，R 取 ceil(C × 5%) 并标明估算。容量不足时 SHALL 在既有失败通道报告窗口、主要占用及差额，保留原消息、工具结果与成员可见范围。

#### Scenario: 输出预留独自超过窗口
- **WHEN** C = 2,000，普通 disabled 主请求的出站配置为 4,096，输入已缩至必需内容
- **THEN** 预检以 R = 4,096 判定超限，该次主请求发送 0 次

#### Scenario: 仅改变系统提示即可跨越硬边界
- **WHEN** 两例均取 C = 8,192、R = 4,096，工具、历史和当前消息相同，无可回收内容，短提示使 I ≤ 4,096，长提示使 I > 4,096
- **THEN** 短例发送一次，完整输入可与实际出站体对照。长例从完整候选计算差额并在本地拒发，主请求为零

#### Scenario: 输出预留匹配实际请求模式
- **WHEN** 核对普通 disabled、adaptive 及使用 summary 模式的选段和摘要请求
- **THEN** 主请求按当前实际出站上限分别使用 4,096 和 16,000。辅助请求省略 `max_tokens` 时按生效默认值或明确标记的估算预留，估算值不得写回出站字段

#### Scenario: 顶层图片和工具结果内的图片
- **WHEN** 当前请求含顶层图片，或工具续轮、历史回放包含 `read_image` 写入 `tool_result.content[]` 的图片
- **THEN** 每个实际图片块 SHALL 按该模型的图片策略计一次。同模型、同尺寸与同包装下改变 base64 长度不得扩大文本估算。降级为文本时仅计实际出站文本，普通文本块中的类似 base64 字符仍按文本计数

#### Scenario: 软门槛与硬边界
- **WHEN** 分别构造 I = W 且符合硬边界、I + R = C，以及 I ≤ W 且 I + R = C + 1 的请求
- **THEN** 第一例可直接发送，第二例按软门槛处理后可在等号处发送。第三例执行容量恢复或报告差额。调整 R 不改变 T

#### Scenario: 工具续轮与群协议暂停后恢复
- **WHEN** 工具已执行并持久化结果，同一群步骤经现有协议纠错暂停后恢复，内存还持有工具结果、被拒提交及提醒，而组装后的候选超限
- **THEN** 系统 SHALL 以互不重叠的历史前缀与当前步骤消息重建成员可见载荷，按原协议顺序保留各并行调用 ID 的调用与结果，以及仅在内存的纠错内容，各出现一次。合法缩小后重新检查并发送，原用户事件及已执行工具不得重放

#### Scenario: 续轮无法合法缩小
- **WHEN** 工具执行后的续轮用尽合法恢复方式，或必需固定开销与 R 已经超窗
- **THEN** 本次续轮发送 0 次主请求，沿用现有步骤失败与回执，记录差额并保留历史及已完成的工具结果

#### Scenario: 供应商明确返回上下文过长
- **WHEN** 本地检查通过且供应商返回明确标识输入上下文超限的错误
- **THEN** 保留原始错误归因。只有能构造符合本地预算、I 严格减小的新载荷才允许一次容量重试，同一载荷不得重发，已完成工具不得再次执行

#### Scenario: 其他供应商错误与结束原因
- **WHEN** 只得到一般 HTTP 400、鉴权、配额或限流、网络或流中断，或正常响应以输出达到上限结束
- **THEN** 保留对应错误或结束语义，容量恢复重试次数为零

#### Scenario: 辅助请求有独立预算
- **WHEN** 选段、L1 或 L2 请求装入指令、参考与原料后超限
- **THEN** 选段可回退到安全算术边界。摘要可减少可选参考或合法分批。每个新请求均须通过自己的预算，仍无法容纳时保留原有表示。不得递归发起同样超限的辅助请求
