## MODIFIED Requirements

### Requirement: Context budget trigger
The system SHALL keep the API request's total context within a configurable budget. At instance creation the system SHALL resolve the effective window C from the model catalog or template according to `agent-config`, and use that instance window for budgeting. The system SHALL measure the RAW conversation size for batch selection using a deterministic local estimator (sum of per-message proxy tokens), which requires **no compression-ratio assumption** — and SHALL fold content one level up **as soon as the accumulated token total exceeds the batch threshold `T`**, WITHOUT waiting for that projection to reach `maxContextTokens`: crossing `T` is sufficient, so content is folded even while the request would still fit inside the budget (the budget remains the stop bound, it is NOT the switch that decides when folding starts). **Folding and waiting are two different decisions:** crossing `T` SHALL still fold the batch (WHEN folding runs is unchanged — see "Background folding lifecycle"), but whether a user turn WAITS before its request goes out SHALL be decided by the send-time wait gate alone (see "Send-time wait gate") — a share of the window, never `T`. The wait applies to the SEND-TIME fold (the fold that turn itself needs before its request can go out); it SHALL NOT delay a send below the wait and capacity gates merely because a background fold is running. A turn requiring the same work SHALL join that generation and recheck the published result. Two token quantities SHALL be kept apart when reading this requirement: the RAW conversation size (sum of per-message proxy tokens) is what `T` is compared against, while the send-time wait gate and the budget bound compare the complete outbound input estimate defined in 'Send-time wait gate'; the hard dispatch bound additionally includes the request's output reserve. The system SHALL **NOT** estimate a summary's token size via any assumed compression ratio; instead it SHALL measure each summary's real token count at runtime from the actual `/v1/messages` usage block (`input_tokens`/`output_tokens`, Anthropic-format; DeepSeek field naming live-verified 2026-08-26) of the summarization call. Compression SHALL be a uniform batched rule: starting from the OLDEST, accumulate estimated raw tokens for L1. For L1→L2, accumulate measured L1 tokens within each contiguous eligible run in the current session or member's visible history. Fold a batch when its own total exceeds `T`. **`T` SHALL be derived from the model's context window — never a fixed constant: `T = maxContextTokens × P / 100`, where `P` is a per-agent-type configured percentage (`compaction_threshold_percent`, default `25`, i.e. the window × 25%).** **No threshold in this mechanism SHALL be a count**: every trigger, group boundary, and stop condition SHALL be expressed as a token amount (`T` or a value derived from it) — no "at least N summaries", no "N consecutive segments". A compression is **valid only if** the produced summary's measured token count is LESS than the batch it replaced; the NEWEST content SHALL be kept verbatim (原文); the system SHALL fold only while the accumulated total exceeds `T` (the threshold is what triggers a fold, NOT the budget), and SHALL keep the complete request within `I + R ≤ C` by stopping before dispatch when legal folding and output budgeting are not enough. The system SHALL NOT impose a design-side absolute cap on a summary's output length (no fixed `max_tokens` constant in the compaction design): the summarization request's output length SHALL be governed by the model/provider profile, and the "smaller than what it replaced" check SHALL be the only size guarantee.

#### Scenario: Below the threshold sends as-is
- **WHEN** the accumulated token total is at or below the batch threshold `T`
- **THEN** the full conversation history is sent without compression if it fits the hard dispatch bound; otherwise the hard-capacity recovery rule applies

#### Scenario: Crossing the threshold folds, even with room to spare
- **WHEN** the accumulated raw token total exceeds the batch threshold `T` (even though the complete input plus output reserve still fits inside `maxContextTokens`)
- **THEN** the oldest accumulated batch is folded one level up — on the background folding lifecycle when the app is idle, or before the request goes out when the send-time projection exceeds the wait gate; and a turn whose send-time projection stays at or below the wait gate SHALL be sent WITHOUT waiting for that fold (no summarization request for that turn, see "Send-time wait gate")

#### Scenario: The budget stops dispatch without removing history
- **WHEN** after folding and roll-up the complete input plus output reserve still exceeds the instance window (`I + R > C`)
- **THEN** preserve complete coverage and stop before dispatch with the shortfall if legal folding and budgeting cannot make it fit. The budget does not change the folding threshold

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

### Requirement: Original conversation retained on disk (immutable)
The system SHALL keep the full original conversation in SQLite, and SHALL persist BOTH the level-1 per-segment summaries AND the level-2 "summary of summaries" as immutable derived data in `summary_nodes` (keyed by level). The compaction tree SHALL be a derived index; no original message and no persisted summary SHALL be deleted or overwritten by compaction. Every visible span SHALL be represented once. All versions and all candidates remain persisted and re-expandable.

#### Scenario: Originals preserved
- **WHEN** compaction folds a segment
- **THEN** the original messages remain in the messages table, unchanged

#### Scenario: Summaries persisted (level-1 and level-2)
- **WHEN** a segment is folded to a level-1 summary, or level-1 summaries are rolled up to a level-2 summary
- **THEN** the summary is stored in summary_nodes with its level, unchanged, and is never deleted by later compaction

#### Scenario: Coarsest history cannot fit
- **WHEN** a valid representation including the coarsest summaries cannot fit
- **THEN** nothing is dispatched and the original messages and all summaries remain persisted and re-expandable

#### Scenario: Re-expand path
- **WHEN** a summary is not detailed enough
- **THEN** the harness can re-expand the original segment from disk on demand

### Requirement: Near-zone oversized tool_result body elision
For a verbatim tool round the system SHALL preserve the tool input and full delivered result, including the original page and continuation reference if pagination was used at execution. Replay MUST NOT elide a body, substitute a preview or require re-execution. Full underlying results SHALL remain available under the original access controls.

旧版仅存截断标记时 SHALL 保留该原件并明确缺口。禁止重新抓取网站、读取变动文件来冒充原始结果。

#### Scenario: Oversized near tool result

- **WHEN** a kept (verbatim) near tool round has a tool_result body exceeding a size threshold
- **THEN** keep the complete tool round or report capacity failure, never introduce a new elision

#### Scenario: Round structure preserved on replay

- **WHEN** a large or paginated result is replayed
- **THEN** no tool_use/tool_result pair is folded or split, and the message remains valid alternation

#### Scenario: 仅有网址的历史缺口

- **WHEN** 被裁掉正文的那次工具调用没有 `path` 参数、只有 `url`（例如 `web_fetch`）
- **THEN** 保留已有标记和来源，说明历史正文缺失，不调用网址补造

#### Scenario: 两者都没有时说清取不回

- **WHEN** 被裁掉正文的那次工具调用既没有 `path` 也没有 `url`
- **THEN** 标记 SHALL 写明无法自动再取并明确原有缺口，不虚构正文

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
- **THEN** no level-2 is produced. If the complete projection still cannot fit, dispatch SHALL stop with a capacity diagnosis, without omitting any span

#### Scenario: No count gate blocks a single large level-1

- **WHEN** a single level-1 summary alone already exceeds `T`
- **THEN** the roll-up is attempted on the token rule alone (no "at least two" gate blocks it), and its content is whichever side has fewer tokens — the produced level-2 when that is smaller, otherwise that level-1 summary's own text

#### Scenario: Level-2 is never rolled up again

- **WHEN** a level-2 summary exists
- **THEN** it is never an input to another level-2 summary. It MUST NOT be omitted to fit capacity. If legal recovery cannot preserve coverage, stop before dispatch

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
- **THEN** stop before dispatch with a capacity diagnosis. Exceeding W alone never permits omission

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

当 I + R > C 时，系统 SHALL 保留可见历史的全部区间。合法首次折叠和预算调整后仍放不下必须停止，禁止在发送或重试中省略旧二级摘要。

每个生成结果包括未被取用者均须保留，禁止为了得到更短的文本再次生成。

#### Scenario: 一级压不短时按原文发、不丢

- **WHEN** 某一批原文的摘要实测 token 不比这批原文的估算 token 少
- **THEN** 这一级的内容 SHALL 是这批原文本身，投影里 SHALL 出现这批原文（工具块与思考块完整），SHALL NOT 出现那条更长的摘要，SHALL NOT 有任何内容被丢掉

#### Scenario: 二级压不短时取那几条一级

- **WHEN** 二级摘要的实测 token 不比它要替换的那几条一级之和少
- **THEN** 这一级的正文 SHALL 是那几条一级文本的拼接，SHALL NOT 有任何内容被丢掉

#### Scenario: 压缩后更短时按今天的行为走

- **WHEN** 压缩后的实测 token 比压缩前少
- **THEN** 取压缩后的摘要（那一侧胜出），投影里出现的是模型写的那条摘要，SHALL NOT 出现压缩前的那一段

#### Scenario: 超容量保留最早的二级摘要

- **WHEN** 完整输入与输出预留之和超出模型容量（I + R > C），而这一趟还有二级摘要
- **THEN** SHALL 保留全部覆盖，禁止逐条移出二级摘要。合法恢复不足时不发送并报告差额

#### Scenario: 一级摘要与原文不许丢

- **WHEN** 完整输入与输出预留之和超出模型容量（I + R > C），而这一趟只剩一级摘要与原文
- **THEN** 它们一条 SHALL NOT 被拿掉

#### Scenario: 发送失败不删除任何内容

- **WHEN** 存在二级摘要且容量不足导致请求未发送
- **THEN** `summary_nodes` 里那一行 SHALL 原样还在，它盖住的原文 SHALL 原样还在 `messages` 表里，SHALL NOT 删除任何数据

#### Scenario: 合法恢复用尽后报告容量不足

- **WHEN** 首次合法折叠和输出预算调整后仍有 I + R > C
- **THEN** 系统 SHALL 结束该次请求并报告差额，原文和所有层级摘要可查

#### Scenario: 投影里没有洞

- **WHEN** 一趟压缩里既有"取小者"选到原文的段，也有正常摘要的段
- **THEN** 历史里每一段内容 SHALL 仍恰好有一种表示，SHALL NOT 出现谁也不管的空档

#### Scenario: 两级用的是同一条规则

- **WHEN** 分别核对"原文⇒一级"与"一级⇒二级"两处取值
- **THEN** 两处的判据 SHALL 都是"取较小的一侧"，SHALL NOT 存在只对其中一级生效的特殊分支

### Requirement: 压缩输入是各成员自己的投影视图

组会话的压缩对象 SHALL 是**每个成员自己的投影视图**（该成员看到的那份序列，见 `agent-group-chat` 的视图投影规则），SHALL NOT 是共享原文，也 SHALL NOT 是任何一份服务全组的共享摘要。摘要请求的输入整体（被折叠文本 + 参考上下文块）SHALL 只含该成员视图内的内容。

本要求只换输入与存储作用域，既有压缩规则 SHALL 原样适用于该视图：阈值仍只有 `CompactionEngine.thresholdTokens(maxContextTokens, percent)` 这一个计算点，`maxContextTokens` 取**该成员实例自己的**生效窗口；`T` 仍只由 token 派生，SHALL NOT 因视图而新增任何条数、轮次或层级门槛；档位边界仍由同一个 `T` 派生（`CompactionEngine.substitutesSpan` / `bandFloorTokens` 的 1T / 2T 规则不变）；确定性、工具轮原子性、近区工具原文保真、二级汇总、"取小者"等既有要求一条不推翻。

摘要区域 SHALL 锚定**原始 `seq`**（视图剔除中间行时不漂移），投影时 SHALL 按成员把被摘要覆盖区域内的可见项替换成该成员的摘要文本，每个 span 仍恰好一种表示。摘要节点 SHALL 按 (session_id, member_id, start_seq, end_seq) 作用域存储：同一段原文在两个成员的视图里可以各有一条摘要，两条互不覆盖。

摘要请求的系统文本 SHALL 追加"保留归属"纪律（他人的发言在摘要里仍是「Y 说」，不得改写成第一人称）；该纪律 SHALL NOT 包含面向公开回复的"自包含 + 文件指针"要求（摘要私有，跨成员不读）。

单 agent 会话的压缩输入 SHALL 保持今天的"会话原始行序列"，`member_id` 为空，行为不变。

#### Scenario: 同一段原文、两个视图、两套折叠结构

- **WHEN** 同一段组原文分别由两个窗口不同的成员视图压缩
- **THEN** 两份折叠结构由各自的 `T` 与各自的视图内容决定，互不影响；两个成员各拿到自己的摘要

#### Scenario: 阈值逐成员窗口派生

- **WHEN** 成员「甲」的模型窗口是 1M、成员「乙」的是 200k，两者用同一个配置百分比
- **THEN** 两者的 `T` 按各自窗口实时算出且成比例（不是一个共享阈值，也不是写死的数）

#### Scenario: 同一 span 两条摘要互不覆盖

- **WHEN** 「甲」「乙」的视图各自折叠了同一段原文
- **THEN** `summary_nodes` 里该 span 有两行、`member_id` 不同，写入其中一条不会删掉另一条

#### Scenario: 摘要锚定原始 seq

- **WHEN** 视图剔除了中间若干条他人私有行之后做压缩
- **THEN** 摘要节点记录的仍是原始 seq 区间，投影替换的是该区间内的可见项，不会把别的成员的行算进覆盖范围

#### Scenario: 摘要输入只含该成员视图

- **WHEN** 成员「乙」的视图触发一次折叠
- **THEN** 摘要请求实际收到的被折叠文本与参考块都只含乙视图里的内容（甲的私有行与甲的摘要都不在其中）

#### Scenario: 摘要请求带归属纪律

- **WHEN** 成员视图触发一次摘要
- **THEN** 摘要请求的系统文本含"保留他人归属（「Y 说」不改写）"的纪律常量，且不含"自包含 + 文件指针"这类公开回复纪律

#### Scenario: 单 agent 会话走原路径

- **WHEN** 一个普通单会话触发压缩
- **THEN** 输入的仍是会话原始行序列（与变更前逐字一致），摘要 `member_id` 为空

#### Scenario: 不引入共享摘要

- **WHEN** 一个组会话的任意成员触发压缩
- **THEN** 不会产生 `member_id` 为空的摘要行，也不会产生一份被多个视图共用的摘要文本

### Requirement: 发布摘要须有完整终态和有效的覆盖证据

L1/L2 候选 SHALL 在正常完成、正文有效、作用域与覆盖仍有效后才能按既有取小规则原子发布。输出截断、取消、异常断流、无可靠完成证据或写入失败时 SHALL 保留原文或已有有效子摘要及其恢复信息。

#### Scenario: 两个层级分别收到截断

- **WHEN** 摘要返回非空文本、成功传输码和明确的输出上限终态，分别用于生成一级和二级
- **THEN** 残文不会进入当前请求、已发布节点或下次合并；下轮可分别读回原文及已有一级摘要

#### Scenario: 成功、抢占与迟到回包

- **WHEN** 正常完整结束的候选符合取小规则，或候选在发布前被用户发送抢占并于之后返回
- **THEN** 前者可跨重启复用；后者不覆盖新版本、不推进覆盖水位，再次执行不会产生重复覆盖

#### Scenario: 停止原因和协议结束事件分别校验

- **WHEN** 原生网关分别收到三条含正文的流：正常停止原因加协议结束事件、`max_tokens` 加 `[DONE]`、正常停止原因后直接 EOF 且缺少该协议要求的结束事件
- **THEN** L1 和 L2 均只允许第一种在满足取小和覆盖条件后发布。后两种保留原文或可信子节点，当前请求与重开后的请求均不能复用残文

#### Scenario: 两个成员先后恢复同一条更新过的公共消息

- **WHEN** A、B 均已保存覆盖同一条公共消息的摘要，该消息有后续修订，A 先读到修订，随后关闭重开会话，由 B 发言
- **THEN** B 的请求反映更新。两人旧摘要原件均可定位但不可冒充新内容。按授权投影可信来源与修订，不重新摘要已完成段

### Requirement: 历史摘要升级后按证据恢复

读取旧节点时系统 SHALL 检查覆盖和完成证据。证据不足保留节点、原件和可验证依赖，退至可信子段或原文。禁止把证据缺失当作系统故障未完成，禁止为旧段重发摘要请求。

摘要模型的前文参考 SHALL 只从同一作用域、覆盖和完成证据有效、依赖仍然有效的节点中选择。过滤后再按既有层级、距离和数量规则选择参考。

#### Scenario: 旧库含跨缺口二级节点和无停止记录的一级节点

- **WHEN** 升级后首次打开该会话，迁移中断并再次重开
- **THEN** 旧节点保留、缺口可查。旧 L2 不遮蔽缺口，未验证 L1 不冒充有效摘要。可信子段或原文可用时按序装配，不调用模型重建

#### Scenario: 旧摘要不能作为前文参考流入新摘要

- **WHEN** 同一成员较新的未验证旧摘要和较早的有效摘要分别含有原文里没有的唯一标记，且两条均在待压缩批次之前
- **THEN** 实际发给 L1 摘要模型的参考块包含有效标记，排除旧标记；无有效候选时省略参考块

#### Scenario: 可信节点前的历史缺口不能重发

- **WHEN** 第 1–4 条只有未验证的旧摘要，第 5–6 条已有可信摘要，前段满足现行安全分段与折叠门槛
- **THEN** 前段回退原文并标明旧节点缺证，后段复用，重开前后同段摘要请求均为零

### Requirement: 完整模型请求的发送预算

对每次内置模型请求，系统 SHALL 在发送前核对最终输入估算 I、输出预留 R 与实例窗口 C，并记录来源。仅 I + R ≤ C 的候选可发送。I SHALL 根据最终系统提示、工具定义和实际消息块计算，计入摘要包装、协议内容与工具结果。R SHALL 使用有依据的生效默认值或 ceil(C × 5%) 估算，估算不超过已知目录输出能力。主模型和视觉委托另记录最终请求上限，取正数目录上限和剩余窗口的较小值。未知时仅必填端使用剩余窗口，其余省略，溢出重试不得放大。可显式下调的主请求与视觉委托在最终剩余正数不足估算时 SHALL 下调预留和实际请求至该余量。原生必填端摘要同样按目录和剩余窗口给出动态上限。容量不足时 SHALL 在既有失败通道报告窗口、主要占用及差额，保留原消息、工具结果与成员可见范围。

#### Scenario: 输出默认值无法容纳
- **WHEN** C = 2,000，辅助请求的已知生效默认值为 4,096，输入已缩至必需内容
- **THEN** 预检以 R = 4,096 判定超限，该次请求发送 0 次

#### Scenario: 仅改变系统提示即可跨越硬边界
- **WHEN** 两例为省略输出字段且无目录上限的兼容请求，均取 C = 8,192、R = 410，工具、历史和当前消息相同，无可回收内容，短提示使 I ≤ 7,782，长提示使 I > 7,782
- **THEN** 短例发送一次，完整输入可与实际出站体对照。长例从完整候选计算差额并在本地拒发，主请求为零

#### Scenario: 输出预留匹配实际请求模式
- **WHEN** 核对普通 disabled、adaptive 及使用 summary 模式的选段和摘要请求
- **THEN** 主请求不按推理档设置常量。辅助请求省略 `max_tokens` 时按生效默认值或明确标记的估算预留，估算值不得写回出站字段

#### Scenario: 顶层图片和工具结果内的图片
- **WHEN** 当前请求含顶层图片，或工具续轮、历史回放包含 `read_image` 写入 `tool_result.content[]` 的图片
- **THEN** 每个实际图片块 SHALL 按该模型的图片策略计一次。同模型、同尺寸与同包装下改变 base64 长度不得扩大文本估算。降级为文本时仅计实际出站文本，普通文本块中的类似 base64 字符仍按文本计数

#### Scenario: 软门槛与硬边界
- **WHEN** 分别构造 I = W 且符合硬边界、I + R = C，以及 I ≤ W 且 I + R = C + 1 的请求
- **THEN** 第一例可直接发送，第二例按软门槛处理后可在等号处发送。第三例执行容量恢复或报告差额。调整 R 不改变 T

#### Scenario: 工具续轮与群协议暂停后恢复
- **WHEN** 工具已执行并持久化结果，同一群步骤经现有协议纠错暂停后恢复，内存还持有工具结果、被拒提交及提醒，而组装后的候选超限
- **THEN** 系统 SHALL 以互不重叠的历史前缀与当前步骤消息重建成员可见载荷，按原协议顺序保留各并行调用 ID、结果及已持久化的纠错内容，各一次。合法缩小后重新检查，原用户事件及已执行工具不得重放

#### Scenario: 续轮无法合法缩小
- **WHEN** 工具执行后的续轮用尽合法恢复方式，或必需固定开销与 R 已经超窗
- **THEN** 本次续轮发送 0 次主请求，沿用现有步骤失败与回执，记录差额并保留历史及已完成的工具结果

#### Scenario: 供应商明确返回上下文过长
- **WHEN** 本地检查通过且供应商返回明确标识输入上下文超限的错误
- **THEN** 保留原始错误归因。仅在完整覆盖不变、符合本地预算且输入严格减小时允许一次容量重试。禁止移除二级摘要或原件，禁止重发同一载荷、重做摘要或工具

#### Scenario: 其他供应商错误与结束原因
- **WHEN** 只得到一般 HTTP 400、鉴权、配额或限流、网络或流中断，或正常响应以输出达到上限结束
- **THEN** 保留对应错误或结束语义，容量恢复重试次数为零

#### Scenario: 辅助请求有独立预算
- **WHEN** 选段、L1 或 L2 请求装入指令、参考与原料后超限
- **THEN** 选段可回退到安全算术边界。摘要可减少可选参考或合法分批。每个新请求均须通过自己的预算，仍无法容纳时保留原有表示。不得递归发起同样超限的辅助请求

### Requirement: 压缩生成按可见分段复用

系统 SHALL 按数据根、会话、稳定成员、层级和有序来源版本冻结已生成分段与选段决定。分段不得单独代替已发布摘要。发布原子复核历史及依赖。重启、无关追加、模型和配置变化不得令成功工作重发。

#### Scenario: 失败后从断点恢复
- **WHEN** 一批分为甲乙丙，甲乙已验证，丙有明确的系统中断且未完成证据，随后重启
- **THEN** 甲乙不再出站，只有丙重新发起，整批通过前仍可读取原文

#### Scenario: 前后台需要同一输入
- **WHEN** 后台已发送，前台新消息到达
- **THEN** 前台可依原预算直发，需等待时共享完成结果，同一份工作最多一个在途生成。显式取消和删除仍有效

#### Scenario: 变更与不变的输入
- **WHEN** 追加新消息、改写旧消息、修改模板或切换成员
- **THEN** 追加只处理新段。修订追加为新事件。已生成来源不得再算，当前不可用的摘要改用可信子层或原文。成员之间不共享私有摘要

#### Scenario: 无收益与截断
- **WHEN** 生成结果不短于输入或被截断
- **THEN** 无收益结果仍永久保留并沿用取小规则。截断残文保留且不可发布。只有可证系统原因未完成时才允许续缺段，不得拆分重做已完成部分

### Requirement: 群摘要使用可校验的 Markdown 成员标识

普通群成员摘要 SHALL 使用核心分配的作者标识，由程序验证与渲染，保留原有可信身份元数据和旧节点读取。已完成结果的格式问题不得触发任何整段或局部模型改写。

#### Scenario: 同一标识出现在行动和引语
- **WHEN** 摘要以确认的本人标识开头，代码块、引语或路径另有同样字符
- **THEN** 仅行动行首生成本人标记，显示名来自成员记录，字面部分保持原样。无本人证据不得生成本人标记

#### Scenario: 个别标识异常
- **WHEN** 只有某个片段存在错误
- **THEN** 可确定的语法错误仅在本地生成可追溯的显示修正，原件不变。无法确认时保留原料并标明原因，禁止再次请求模型改写。

## ADDED Requirements

### Requirement: 同一来源每层只生成一次

系统 SHALL 在模型出站前按稳定作用域和有序来源原子判断生成资格，记录所有选段、尝试、分片、候选、采纳及引用关系。一级首次处理新增未封原文，二级首次合并尚未合并的连续一级，禁止以换批、换配置、重新切分、换标识或手动重试绕过。完成与有效、采纳、发布分开。任何完整输出均永久保留且不得重新生成。

#### Scenario: 内容完整但发布失败或不可用
- **WHEN** 摘要未缩短、格式不符、被抢占、晚到、索引失败、依赖变化，或模板、名字、模型、阈值、权限改变
- **THEN** 新增同源同级生成请求为零。保留全部原文、各级输出、证据及依赖，能本地恢复则恢复，不能使用时回退到仍有权的可信子层或原文，缺口不得被掩盖

#### Scenario: 明确系统故障且确实未完成
- **WHEN** 系统故障证据与协议终态均表明该单元未生成完整结果且原授权仍有效
- **THEN** 先核对在途任务与已存结果。只允许续做未完成单元，原尝试、残片和原因均保留并与续做关联，不自动无限循环

#### Scenario: 无法判断或用户中止
- **WHEN** 请求已发而远端结果未知、用户取消、旧库缺证、已有完整输出但持久化中断，或仅发现校验失败
- **THEN** 不得将其当作可重做的系统未完成。禁止重新生成，能核实的恢复原件，不能核实的标明缺口

#### Scenario: 并发与重分段
- **WHEN** 前后台并发抢同段，或更新阈值使新候选与已完成来源交叉
- **THEN** 同一作用域同层每个来源最多被一个首次生成消费，已完成部分重发零次。按实际网关尝试验证，不能只数已发布行
