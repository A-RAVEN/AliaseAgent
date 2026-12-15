## ADDED Requirements

### Requirement: 压缩生成按可见分段复用

系统 SHALL 在同一数据根、会话、成员、用途、模型与协议下复用相同可见原料、提示、身份及依赖的已完成分段与选段决定。分段不得单独代替已发布摘要。发布须原子复核历史及依赖，重启、无关追加和未完成的其他分段不得令成功工作失效。

#### Scenario: 失败后从断点恢复
- **WHEN** 一批分为甲乙丙，甲乙已验证，丙网络失败，随后重启
- **THEN** 甲乙不再出站，只有丙重新发起，整批通过前仍可读取原文

#### Scenario: 前后台需要同一输入
- **WHEN** 后台已发送，前台新消息到达
- **THEN** 前台可依原预算直发，需等待时共享完成结果，同一份工作最多一个在途生成。显式取消和删除仍有效

#### Scenario: 变更与不变的输入
- **WHEN** 追加新消息、改写旧消息、修改模板或切换成员
- **THEN** 追加不使旧段失效。内容或依赖改变时仅重算受影响部分。不同成员永不共享。已发布有效摘要不因模板更换批量重写

#### Scenario: 无收益与截断
- **WHEN** 生成结果不短于输入或被截断
- **THEN** 无收益沿用取小规则并避免相同输入再发。截断只能在安全边界拆小后生成，不丢原文，不使用不完整输出

### Requirement: 群摘要使用可校验的 Markdown 成员标识

普通群成员摘要 SHALL 使用核心分配的作者标识，由程序验证与渲染，保留原有可信身份元数据和旧节点读取。格式失败不得原样重发整个输入。

#### Scenario: 同一标识出现在行动和引语
- **WHEN** 摘要以确认的本人标识开头，代码块、引语或路径另有同样字符
- **THEN** 仅行动行首生成本人标记，显示名来自成员记录，字面部分保持原样。无本人证据不得生成本人标记

#### Scenario: 个别标识异常
- **WHEN** 只有某个片段存在错误
- **THEN** 可确定的语法错误在本地修复。需要模型时仅提供问题片段及允许的作者证据，仍不可确认时保留原料，并记录原因和对应尝试

## MODIFIED Requirements

### Requirement: Context budget trigger
The system SHALL keep the API request's total context within a configurable budget. At instance creation the system SHALL resolve the effective window C from the model catalog or template according to `agent-config`, and use that instance window for budgeting. The system SHALL measure the RAW conversation size for batch selection using a deterministic local estimator (sum of per-message proxy tokens), which requires **no compression-ratio assumption** — and SHALL fold content one level up **as soon as the accumulated token total exceeds the batch threshold `T`**, WITHOUT waiting for that projection to reach `maxContextTokens`: crossing `T` is sufficient, so content is folded even while the request would still fit inside the budget (the budget remains the stop/omit bound, it is NOT the switch that decides when folding starts). **Folding and waiting are two different decisions:** crossing `T` SHALL still fold the batch (WHEN folding runs is unchanged — see "Background folding lifecycle"), but whether a user turn WAITS before its request goes out SHALL be decided by the send-time wait gate alone (see "Send-time wait gate") — a share of the window, never `T`. The wait applies to the SEND-TIME fold (the fold that turn itself needs before its request can go out); it SHALL NOT delay a send below the wait and capacity gates merely because a background fold is running. A turn requiring the same work SHALL join that generation and recheck the published result. Two token quantities SHALL be kept apart when reading this requirement: the RAW conversation size (sum of per-message proxy tokens) is what `T` is compared against, while the send-time wait gate and the budget bound compare the complete outbound input estimate defined in 'Send-time wait gate'; the hard dispatch bound additionally includes the request's output reserve. The system SHALL **NOT** estimate a summary's token size via any assumed compression ratio; instead it SHALL measure each summary's real token count at runtime from the actual `/v1/messages` usage block (`input_tokens`/`output_tokens`, Anthropic-format; DeepSeek field naming live-verified 2026-08-26) of the summarization call. Compression SHALL be a uniform batched rule: starting from the OLDEST, accumulate estimated raw tokens for L1. For L1→L2, accumulate measured L1 tokens within each contiguous eligible run in the current session or member's visible history. Fold a batch when its own total exceeds `T`. **`T` SHALL be derived from the model's context window — never a fixed constant: `T = maxContextTokens × P / 100`, where `P` is a per-agent-type configured percentage (`compaction_threshold_percent`, default `25`, i.e. the window × 25%).** **No threshold in this mechanism SHALL be a count**: every trigger, group boundary, and stop condition SHALL be expressed as a token amount (`T` or a value derived from it) — no "at least N summaries", no "N consecutive segments". A compression is **valid only if** the produced summary's measured token count is LESS than the batch it replaced; the NEWEST content SHALL be kept verbatim (原文); the system SHALL fold only while the accumulated total exceeds `T` (the threshold is what triggers a fold, NOT the budget), and SHALL keep the complete request within `I + R ≤ C` by leaving eligible level-2 summaries, oldest first, out of the projection (data never deleted) when folding and roll-up are not enough. The system SHALL NOT impose a design-side absolute cap on a summary's output length (no fixed `max_tokens` constant in the compaction design): the summarization request's output length SHALL be governed by the model/provider profile, and the "smaller than what it replaced" check SHALL be the only size guarantee.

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

### Requirement: Background folding lifecycle

The system SHALL start background folding when idle. A new send may supersede a pending idle timer. Once generation starts, the system SHALL preserve completed parts and share the work with turns that need it. Explicit cancellation and session deletion SHALL remain able to stop the relevant work. The system SHALL persist a complete summary node in a transaction.

#### Scenario: Fold runs when idle
- **WHEN** a user turn completes, a segment is ready to fold, and the app is idle
- **THEN** a background fold is triggered on the summary profile

#### Scenario: User send overlaps a fold
- **WHEN** a user sends while a fold is in flight
- **THEN** the active request continues and a send that fits below both gates proceeds without waiting. A send requiring folding rechecks the published history after joining the active work.

#### Scenario: Fold persists transactionally
- **WHEN** a fold completes
- **THEN** the summary node is written to summary_nodes and tree_version is bumped in a single transaction
