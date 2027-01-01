# Context Compaction — Spec

## Purpose

Keep each API request within the model's context window by replacing older conversation with
summaries, while never deleting anything from disk and never splitting a tool round.
## Requirements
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

### Requirement: Recency-gradient hierarchical compaction
The system SHALL compress the conversation as a hierarchy: recent turns kept verbatim, medium-distance turns replaced by per-segment summaries, and farthest turns by summaries of summaries. The recency gradient SHALL be a deterministic function of history + config, where the set of already-closed segments (delimited boundaries) is a fixed input that is never re-derived or re-shaped (progressive closure — see Segment closure and summary immutability). **The gradient SHALL be driven by the same derived threshold `T` and by token amounts only: the verbatim (recent) span is the bounded newest content whose accumulated raw tokens stay under `T`, and content is folded one level up as soon as the accumulated total exceeds `T` — no count of turns and no count of segments SHALL gate either the fold or the roll-up.** **The PROJECTION SHALL be graded by distance from the newest message, and every band boundary SHALL be a multiple of the same derived `T` (no absolute token constant is introduced anywhere). The distance of a segment SHALL be measured at its OLDEST covered message, as the accumulated RAW (estimated) tokens of everything newer than it — never a summary's measured size (this keeps the gradient a pure function of history + config + the closed segmentation): the newest content whose distance stays under `T` is projected verbatim; content at distance `T`–`2T` is projected as its level-1 summaries; content farther back than `2T` is projected as level-2 summaries. A summary SHALL substitute for finer content in the projection only once that content has reached the band that summary belongs to — generating a summary earlier SHALL NOT substitute it earlier. The unit of that choice SHALL be the summary's whole covered span, and every span of history SHALL be projected with EXACTLY ONE representation (a raw message, a level-1 summary, or a level-2 summary) — never two at once, so no span may appear both as level-1 and as level-2 text. A level-2 summary SHALL be projected only once its WHOLE covered span has reached the farthest band (both edges beyond `2T`); until then that span SHALL be represented by its level-1 summaries (finer than the band would require — that cost is accepted so that nothing is sent twice and nothing is substituted earlier than its position allows). When a span has no summary yet (nothing folded for it yet), the FINER representation SHALL be projected instead (raw text, or its level-1 summaries where those exist) rather than an empty span.**

#### Scenario: Recent verbatim
- **WHEN** the accumulated raw token total exceeds `T`
- **THEN** the newest content whose accumulated raw tokens stay under `T` is kept verbatim (its round structure replayed unchanged; an oversized tool_result BODY may be elided per the near-zone elision requirement), and older content is folded one level up

#### Scenario: Summary of summaries
- **WHEN** the level-1 summaries not yet covered by a level-2 have measured tokens whose accumulated total (oldest-first) first exceeds `T`
- **THEN** those level-1 summaries are folded into a level-2 summary of summaries — the threshold alone authorizes it, with no minimum count of segments

#### Scenario: A level-2 that is not far enough back yet stays out of the projection
- **WHEN** a level-2 summary exists but part of its covered span is still nearer than `2T` (its span has not wholly reached the farthest band)
- **THEN** the projection represents that span by its level-1 summaries and does NOT contain the level-2 summary — the same request SHALL NOT contain both the level-1 and the level-2 text of the same span

#### Scenario: Once the whole span is far enough, the level-2 replaces it and the middle band keeps its own level-1s
- **WHEN** a level-2 summary's whole covered span has reached the farthest band, and separately some level-1 summaries lie in the middle band (`T`–`2T`)
- **THEN** the projection contains the level-2 summary for that far span AND the middle band's level-1 summaries for their own span — each span exactly once

#### Scenario: A band with no summary yet falls back to the finer representation
- **WHEN** the middle band contains content that has not been folded into a level-1 summary yet
- **THEN** that content is projected as raw text (never as an empty span and never as a summary that does not exist yet)

### Requirement: Non-compressible anchor (guard)
The system SHALL never collapse user goals, acceptance criteria, or explicit "don't touch X" invariants, regardless of their age. These anchors SHALL be re-injected on every turn and SHALL be sourced from an explicit standing-requirements mechanism (not LLM-extracted from prose). The anchor set SHALL be bounded, deduplicated, and support staleness/revocation.

#### Scenario: Invariant never collapsed
- **WHEN** a far-old turn carries a hard invariant ("don't touch X")
- **THEN** that invariant is preserved (re-injected) and never folded into a summary

#### Scenario: Anchor re-injected each turn
- **WHEN** a turn is sent
- **THEN** the preserved anchors are injected each turn

### Requirement: Segments never split a tool round
The system SHALL treat an assistant message carrying tool_calls plus its immediately following synthetic user(tool_result) message as a single atomic fold unit, and SHALL never split that unit when segmenting.

#### Scenario: Tool round atomic
- **WHEN** a segment boundary is chosen
- **THEN** it never falls between an assistant tool_use message and its synthetic tool_result user message

#### Scenario: Tool round survives compaction
- **WHEN** a segment containing a tool round is compacted
- **THEN** the whole tool round is folded together (or kept verbatim, structure replayed), never partially — an oversized tool_result BODY may be elided to a marker only per the Near-zone elision requirement, never the round structure

### Requirement: Safe segment boundary choice
The system SHALL place segment boundaries only at safe cut points: a real user text message, or a terminal assistant message with no tool_use, and never on an assistant message carrying tool_calls. **Exemption (the fold's FIRST message, far[0])**: a boundary at the fold region's very first message is permitted even if that message is an assistant carrying tool_calls — there is no foldable message before it to split a tool round WITH, and its synthetic user(tool_result) is emitted from that same assistant Message (never a separate persisted row), so no tool_use/tool_result pairing is divided. This matches the whole-conversation index-0 exemption and does not "cut mid-tool".

#### Scenario: Cut on real user text
- **WHEN** the history reaches a real user text message
- **THEN** a segment boundary may be placed there

#### Scenario: Never cut mid-tool
- **WHEN** the history has an assistant message with unresolved tool_calls
- **THEN** no segment boundary is placed there

### Requirement: Compressed output is plain text
The compressed summary SHALL be a plain role:user text message, clearly marked as non-user speech, and SHALL NOT synthesize thinking/tool_use/tool_result content blocks.

#### Scenario: Summary is user-role text
- **WHEN** a segment is folded
- **THEN** the summary is a role:user text message with a marker (e.g., "## 更早上下文(压缩xN,非用户发言)")

#### Scenario: No synthesized blocks
- **WHEN** a fold produces a summary
- **THEN** it contains no fabricated tool_use, tool_result, or thinking blocks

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

### Requirement: Segment closure and summary immutability
The system SHALL treat a conversation segment delimited by two cut markers as a fixed, immutable unit of history. A closed segment's summary SHALL be computed once, persisted, and reused on every subsequent turn — never re-summarized. Segment closure SHALL be progressive: as the conversation grows, the system closes new segments only from the not-yet-closed tail; previously-closed segments are never re-opened or re-shaped, even if the budget would otherwise prefer a different partition. **Closure freezes a segment's summary against re-derivation from its original messages; it SHALL NOT bar a persisted level-1 summary from being reused as an INPUT to a single level-2 roll-up (see "Level-2 roll-up is threshold-only and accumulates across folds"). A persisted summary's own stored text SHALL never be regenerated by that roll-up.**

#### Scenario: Closed segment is frozen
- **WHEN** a segment is delimited by two cut markers
- **THEN** its content and its summary never change and are reused verbatim from the persisted node on all later turns

#### Scenario: Progressive closure at the tail
- **WHEN** new messages are appended to a growing conversation
- **THEN** the system folds only the not-yet-closed tail into new closed segments; existing closed segments and their summaries remain untouched

#### Scenario: Summary persisted once and reused
- **WHEN** a segment is first closed
- **THEN** its summary is materialized to summary_nodes exactly once and is reused (not regenerated) on every later turn

#### Scenario: Closure does not bar a level-2 roll-up
- **WHEN** a persisted level-1 summary is one of the accumulated inputs to a level-2 roll-up on a later turn
- **THEN** its stored text is reused unchanged as roll-up input (no re-summarization of its original messages), and the level-2 node is persisted alongside it — the level-1 node is neither rewritten nor deleted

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

### Requirement: Deterministic fold plan
The system SHALL deterministically determine the **STRUCTURE** of the fold — the batch boundaries (by accumulated raw token > threshold `T` = the model context window × the configured percentage, oldest-first) and which newest content stays verbatim — as a pure function of history + config + the set of the already-closed segments (the persisted closed segmentation). Determinism means the same (history, config, closed-segmentation) yields the same fold structure; closed segments are fixed inputs, never re-derived or re-shaped (progressive closure). The system SHALL **NOT** fold a summary's token size into this pure function via any assumed compression ratio — a summary size is only known after the summarization call, so it SHALL be **measured at runtime** from the real `/v1/messages` usage (`output_tokens`), and the roll-up/reject decision SHALL be driven by that measured size (fold→measure→adjust) — the budget decides only the oldest-content omission, never when folding starts. LLM output SHALL only fill the content of already-chosen leaves; it SHALL NOT change which segments fold or the cover topology. (The singular LLM-assisted exception — the AI topic seam within a batch, constrained to memoization — see Semantic boundary selection.)

#### Scenario: Deterministic which-segments-fold
- **WHEN** the same history, config, and closed-segmentation are provided twice
- **THEN** both produce the same fold plan (same eligible segments, budget, cover topology)

#### Scenario: LLM only fills chosen leaves
- **WHEN** a fold is executed
- **THEN** LLM output populates the summary content of an already-chosen leaf and does not add or remove segments

#### Scenario: One threshold value, derived once
- **WHEN** any batch boundary, group boundary, or stop condition is computed
- **THEN** it uses `T` derived from `maxContextTokens` × the configured percentage — no independently hard-coded token constant (such as a fixed floor or a fixed summary length) participates

### Requirement: Semantic boundary selection (topic seams)
The system SHALL, among the safe candidate cut points for a chosen fold, select the one that best preserves topic coherence (LLM-assisted), and SHALL memoize this selection (content-hash keyed) so a rebuild reproduces the same selection. This is the ONLY point where LLM output affects the tree shape, and memoization constrains it to be reproducible.

#### Scenario: Boundary at topic seam
- **WHEN** multiple safe cut points exist for a fold
- **THEN** the system picks the one that avoids splitting a topic cluster

#### Scenario: Memoized boundary
- **WHEN** the same content is rebuilt
- **THEN** the same boundary selection is reused from cache

### Requirement: Stable message ordering (seq)
Every message SHALL be assigned a monotonic `seq` at insert; the compaction tree SHALL key its spans by (session_id, member_id, start_seq, end_seq) and never by the non-sortable UUID id. `member_id` SHALL be empty (NULL) for a single-agent session — that session keys its spans by (session_id, start_seq, end_seq) exactly as before — and SHALL name the owning member when the session is a group session whose summaries are produced per member's projected view (see `agent-group-chat`).

#### Scenario: seq monotonic under same-millisecond inserts
- **WHEN** multiple messages are inserted in the same millisecond (tool loop)
- **THEN** each receives a strictly increasing seq

#### Scenario: Tree spans use seq
- **WHEN** a summary node records its coverage
- **THEN** it uses (start_seq, end_seq), not message UUIDs

#### Scenario: A group member's summary node carries its member scope
- **WHEN** a summary node is persisted for a group member's projected view
- **THEN** the row records that member's id alongside (start_seq, end_seq), and a lookup for one member never returns another member's node for the same span

#### Scenario: A single-agent session keeps the old key
- **WHEN** a summary node is persisted for a single-agent session
- **THEN** its member scope is empty and the existing (session_id, start_seq, end_seq) lookup path is unchanged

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

### Requirement: Summarizer reference context is bounded and kept apart from the text being summarized
A level-1 summarization request on the folding path SHALL carry a **reference context** assembled from **already-persisted summaries only**, at most **two** of them: the most recent level-1 summary available for older history, and the highest-level summary available for older history (typically a level-2 summary, but not necessarily). A summary SHALL be eligible only when its whole covered span ends strictly before the oldest message of the batch being summarized — a summary whose covered span overlaps that batch SHALL NOT be carried. Each carried summary SHALL be accompanied by the sequence range it covers, and the same span SHALL NOT be carried twice: when the finer summary's covered span lies wholly inside the coarser one's, only the coarser one is carried. The reference context SHALL NEVER grow with session length: it is a fixed count of summaries, never "all earlier summaries". For single-agent sessions, when no eligible summary exists — the very first fold, or a session whose summary store is not open — the request SHALL be exactly what it is today: the folded messages, today's system text, and the existing summarize instruction, with nothing added and no extra headers.

**Member scope (group sessions).** For a group session the candidate set SHALL be limited to summaries persisted in the **summarizing member's own scope** (that member's `member_id`): the candidate query, the eligibility filter and the reference selection SHALL all be member-scoped. A summary belonging to another member SHALL NEVER be carried as reference context, even when its covered span would otherwise be eligible — the reference block is an input to that member's model and therefore follows the same privacy boundary as the member's projected view. For a single-agent session the scope is empty and the behavior is exactly as before.

Native gateway group requests SHALL use the member-scoped structured summary instruction and author-tagged input even on the first fold. Without an eligible reference they SHALL omit the reference block. With a reference they SHALL preserve its canonical stored wording and distinguish it from the input being folded.

The reference context and the text to be summarized SHALL be carried as **separate messages**, each with an explicit header naming which one it is ("reference context — do not summarize" versus "text to be summarized — summarize only this"). **When and only when** a reference context is carried, the system text SHALL require faithfulness, concision and the language of the transcript **and** additionally state that the reference is there only to resolve references and to judge what has already been said, and SHALL forbid restating it inside the summary. The level-2 roll-up chain SHALL be unchanged: neither the level-1 summaries it merges nor the sub-span level-1 calls that produce them SHALL carry a reference context.

There SHALL be no text-similarity gate: a produced summary SHALL NOT be rejected, retried or rewritten because its wording resembles the reference context. This constrains similarity gates only — the existing structural rule that no span may be represented twice in the projection stays exactly as it is.

#### Scenario: The first fold carries no reference context
- **WHEN** the oldest batch of a single-agent session is folded and no eligible earlier summary exists
- **THEN** the request carries only the folded messages plus today's system text and the existing summarize instruction — no reference block, no extra header, no behavior change from today

#### Scenario: A later fold carries the reference and the text as separate messages
- **WHEN** a batch is folded while eligible earlier summaries exist
- **THEN** the request carries the reference block and the text-to-be-summarized block as separate messages with their own headers, each carried summary accompanied by the sequence range it covers, and the system text requires a faithful concise summary in the language of the transcript and prohibits restating the reference

#### Scenario: The reference context stays bounded no matter how long the session gets
- **WHEN** the session holds many more than two eligible earlier summaries
- **THEN** the request carries at most two of them (the most recent level-1 summary and the highest-level summary), never the whole summary history

#### Scenario: Only summaries that end before the batch are eligible
- **WHEN** a summary's covered span overlaps the batch being summarized (for example a level-2 produced later in the same pass)
- **THEN** it is not carried as reference context

#### Scenario: The same span is never carried twice
- **WHEN** the coarser summary's covered span wholly contains the finer summary's covered span
- **THEN** only the coarser one is carried, so those messages are never represented by two different texts in the same request

#### Scenario: The summary store being unavailable changes nothing
- **WHEN** a fold runs with the summary store not open, or with no persisted summary that ends before the batch
- **THEN** the request omits the reference block and uses the ordinary no-reference instruction for its session type

#### Scenario: A summary that echoes the reference is still accepted
- **WHEN** the model returns a summary whose wording repeats part of the reference context
- **THEN** that summary is accepted and persisted as it is — never retried, rejected or rewritten on account of its wording

#### Scenario: The level-2 roll-up chain input is unchanged
- **WHEN** level-1 summaries are rolled up into a level-2 summary, or the sub-span level-1 calls that feed that roll-up run
- **THEN** those requests carry only their own inputs and instructions, including member perspective for native gateway groups, with no reference block added

#### Scenario: A group member's reference context is member-scoped
- **WHEN** member B folds a batch while member A has persisted summaries whose spans end before that batch
- **THEN** none of A's summaries is carried in B's reference context; only B's own persisted summaries are eligible

#### Scenario: Single-agent sessions keep today's reference behavior
- **WHEN** a single-agent session folds a batch with eligible earlier summaries
- **THEN** the reference block is assembled exactly as before (member scope empty changes nothing)

### Requirement: Summarization cost is observable per call
Each summarization call's measured **input** token count (read from the same `/v1/messages` usage block that already supplies the output count) SHALL be recorded on that call's observability channel — a diagnostic line, never the model-visible content — together with the output count, for every summarization call the system makes. This is observation only: the existing rule that a summary's measured **output** size decides whether that summary is valid (see "Deterministic fold plan" and "Level-2 roll-up is threshold-only and accumulates across folds") SHALL stay exactly as it is, and input tokens SHALL NOT enter the fold or roll-up decision.

#### Scenario: The input token count is recorded for every call
- **WHEN** a level-1 fold or a level-2 roll-up completes
- **THEN** that call's measured input token count appears on the observability channel next to its output count

#### Scenario: The input token count never reaches the model
- **WHEN** a summarization call completes
- **THEN** its input token count appears only on the observability channel, never in the content sent to a model

#### Scenario: Input tokens never decide whether a summary is kept
- **WHEN** a summarization call reports large input tokens but the produced summary is smaller than the content it replaces
- **THEN** that summary is accepted — validity is still decided by the measured output size alone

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

### Requirement: 已发布摘要只覆盖本作用域实际参与合并的可见消息

每个可用于投影或后续合并的摘要 SHALL 属于当前会话及成员作用域，并精确覆盖其声明的连续可见区间。L2 SHALL 在每一段连续可合并的成员可见历史内，从旧到新累计合格 L1 的实测 token，仅在该段累计值超过 T 时触发。必须保留的可见原文以及已经覆盖历史的 L2 都构成边界；跨轮可继续累计同一连续段。

#### Scenario: 跨两次发送及重开检查原文缺口

- **WHEN** 第 1–2、5–6 条各有一个 L1，第 3–4 条为可见原文，两个 L1 的 token 之和超过折叠门槛
- **THEN** 两者不能单独生成声称覆盖 1–6 的 L2；在该原文仍应保留时，当前轮、下一轮及重开会话后的请求均包含第 3–4 条，各一次，次序正确

#### Scenario: 私有历史造成的序号跳跃

- **WHEN** 两个同成员 L1 之间仅有其他成员独有的行，且该成员可见投影中的两段确实连续，合计超过 T
- **THEN** 可以合并；输入、覆盖证明及恢复投影均限于该成员的可见历史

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

### Requirement: 群成员私有摘要在各压缩层级锚定本人身份
系统 SHALL 以普通网关群成员的会话和稳定成员 ID 确定私有摘要的叙述视角。生成摘要和合并下层节点时，指向本人的叙述按摘要语言写为带名的第二人称（中文为 `你[成员名]`，英文如 `you[Lin]`），其他成员保留署名，用户采用相应语言的用户称谓，直接引语保留原话。各层 SHALL 仅使用本视图可见的证据，并保留任务的认领、转述、失败与完成状态。

#### Scenario: 同一次认领分别进入成员和群主的一级摘要
- **WHEN** 用户要求分工，小林公开认领修改文件，在自己的私有工具轮次中写入失败，群主只看得到认领
- **THEN** 小林的摘要以 `你[小林]` 记录认领和失败，群主的摘要以“小林”记录公开认领，两份摘要都保留用户的要求，群主的摘要不包含该私有失败

#### Scenario: 改名后合并多层摘要
- **WHEN** 小林改名为小岚，另一成员随后使用“小林”作显示名，系统为原成员合并多个已发布节点
- **THEN** 系统按原成员 ID 读取带名的下层节点，经模型重写的新节点以 `你[小岚]` 记录原成员的行动，旧节点保留原名，另一成员的发言仍归其本人

#### Scenario: 摘要来源仅含他人的行为
- **WHEN** 当前成员旁听，全部可见行动均来自用户或其他成员
- **THEN** 摘要按原作者归属记录，不为满足人称格式虚构本人的承诺或动作

### Requirement: 仅在对应成员的行动请求中简化已确认的本人标记
系统 SHALL 在装配普通网关群成员的行动请求时，把新版本私有摘要中有明确归属的本人叙述标记投影为摘要语言中原有的第二人称。转换仅作用于对应会话及成员的请求副本。存储正文、下次压缩的来源、原始发言、引语、代码、路径和工具结果 SHALL 保持各自的原文。

#### Scenario: 叙述与引语里出现同一个标记
- **WHEN** 已保存的小林摘要为“你[小林]答应修改文件。用户说：‘请保留你[小林]这个写法。’”
- **THEN** 小林行动时读到“你答应修改文件。用户说：‘请保留你[小林]这个写法。’”，数据库和后续合并仍读取完整带名正文

#### Scenario: 同名成员、恢复和工具续轮使用相同归属规则
- **WHEN** 两个具有相同显示名的成员分别恢复对话，或发出工具请求后继续行动
- **THEN** 每个请求只读取其本人的私有摘要并简化经确认的本人叙述，实际请求中每个摘要块只有一个标题

#### Scenario: 读到旧摘要或位置元数据损坏
- **WHEN** 节点满足既有来源完整性要求，但缺少可用的人称元数据，或位置与正文不匹配
- **THEN** 请求保留该节点正文原文，后续合并可按原作用域读取；未通过来源完整性校验的节点仍按既有覆盖回退规则处理

#### Scenario: 混合旧摘要的拼接及模型合并
- **WHEN** L2 输入同时包含缺少人称证据的旧正文与不同名字快照的新节点
- **THEN** 旧正文内归属不明的代词保持原样；直接拼接时保留原名并平移每个有效标记的位置，模型合并只可重新表达有归属证据的本人行动

#### Scenario: 英文摘要与结构化开销
- **WHEN** 英文摘要写入本人片段和字面引语，且模型输出结构化格式使实测 token 增加
- **THEN** 存储与行动分别显示带名和无名的英文第二人称，引语保持原话；取小以实测生成开销决定，行动请求以最终投影计量

### Requirement: 正式核心的压缩决策与发布确认

正式 Rust 核心 SHALL 对普通网关的发送预算、等待、分段、摘要生成、身份投影和发布作出实际决策，保持既有可见范围、分层规则与历史证据。宿主失败时不得隐式改由旧算法发布。

#### Scenario: 多轮成员压缩与重启

- **WHEN** 同一群主和成员的可见历史经多轮折叠后重新打开
- **THEN** 在固定模型输出下，新旧实现的覆盖范围、任务归属和未办事项一致，成员私有内容不跨域，只有本人请求简化已验证的本人标记

#### Scenario: 发送边界与完整工具轮

- **WHEN** 包含系统提示、工具定义、图片和历史校准的请求触及预算边界
- **THEN** 按原规则判断是否等待与发送，保留保护区，不切开工具轮，不向模型发送超预算请求

#### Scenario: 提交未获确认

- **WHEN** 生成中断、授权投影变化、事务回滚或写入结果无法确认
- **THEN** 不得把未确认结果作为已发布节点继续上卷，保留原始消息并从持久化证据恢复

#### Scenario: 两级压缩未缩短

- **WHEN** L1 或 L2 模型输出与输入成本相等
- **THEN** L1 原样重放，L2 保留子摘要原文及可信的姓名快照，引文中的同形文字仍逐字保留

#### Scenario: 工具续轮被供应商拒绝

- **WHEN** 供应商拒绝实际发送的完整请求
- **THEN** 恢复不能重发相同或不更小的请求，不得拆散工具轮或损坏已有合法候选

### Requirement: 发送预算仅复用可证明的连续输入

系统 SHALL 先按现有算法计算完整候选的本地估算 B。只有同一会话、成员、提供方、模型、协议、可见范围及估算版本下，系统与工具相同且上一次主输入是本次输入的完整前缀时，才允许复用最近一次可信回报 A₀。候选 I′ = A₀ + (B − B₀)。启用前只记录预测，启用后首版采用 I = max(B, I′)。无有效证据时 I = B。辅助请求独立核算。

#### Scenario: 连续追加与保守采用
- **WHEN** 上次 B₀ = 1800，A₀ = 2200，本次追加后 B = 2100
- **THEN** I′ 为 2500，对照期用 2100，启用后用 2500。若上次实际仅 1600，启用后仍用 2100。不得以本次响应修改本次事前记录

#### Scenario: 失去连续性
- **WHEN** 摘要替换了原文、工具集改变、发生换模或权限变动、最近调用失败或缺少可信用量、重启丢失比对依据
- **THEN** 重新估算完整输入并标明回退原因，不跳过缺口沿用旧值。下一次以新的已确认请求重新建立依据

### Requirement: 校准不改变分层压缩规则

校准 SHALL 只影响完整候选的等待判断及容量预检，保留按原文逐条估算和 L1 生成成本分别累计的严格超阈值规则。系统 MUST 在投影改变及工具续轮时重新核对最终可见内容与输出预留，不能按比例分摊 A 来改写历史、摘要或分段。

#### Scenario: 触发、等待与容量分别受控
- **WHEN** 窗口从 500000 换为 1000000，按默认百分比，原文或连续 L1 分别等于 T 和超过 T 一个 token
- **THEN** T 从 125000 变为 250000，W 从 375000 变为 750000。等于 T 不触发，超过就进入既有折叠流程，单份 L1 也可触发。无条数条件或等待窗口用满的要求

#### Scenario: 校准改变发送判断
- **WHEN** B ≤ W 而采用值 I > W 且有可折叠批次，或 I + R 超过 C
- **THEN** 前者按现行规则等待本次折叠并重新核算。后者先合法恢复，仍超限则记录差额并拒发。I = W 时容量允许即可直接发送，I + R = C 时符合硬边界。不得重复执行工具或丢失受保护内容

#### Scenario: 回退与外部执行
- **WHEN** 某条规则被撤回，或执行器为 Codex、Antigravity
- **THEN** 普通网关恢复本地估算并保留原有证据。外部原生会话始终沿用自身上下文机制，不进入本地分层压缩和校准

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

### Requirement: 整理模型与使用方分别预算

系统 SHALL 保留使用方窗口决定的 T、W 和上卷规则，按实际整理模型窗口与输出预留核对每次摘要。记录生成成本、使用方投影成本、实际模型、层级、模板版本、覆盖和请求标识。

#### Scenario: 整理模型窗口更小
- **WHEN** 加入完整原料、整理要求与参考后超出整理模型窗口
- **THEN** 缩减可选参考后仍超限时按安全边界分批。不能拆散工具轮或发布不完整覆盖，不改变使用方压缩百分比和主请求预算

#### Scenario: 不同模型对同一输出的计数不同
- **WHEN** 生成成本看似变小，但使用方实际投影估算不再缩短
- **THEN** 分别读回两种成本，保留原文或子摘要拼接。不得用另一个模型较小的计数绕过取小者规则

#### Scenario: 跨服务失败或取消
- **WHEN** 配置指向的服务失效、身份不符、请求失败或成员取消
- **THEN** 记录可定位阶段，不静默切换目标。失败部分不写为成功摘要，已完成的业务工具不重放，旧摘要保持可读

### Requirement: 保留正文逐次投影且只计一次

系统 SHALL 在每次主请求检查显式保留的有效原文，同一消息已完整出现时不得重复追加。作为引用投递时保留原话、作者和时序。额外开销计入当前预算及对话读数，不重复计入历史压缩批次。

#### Scenario: 从近期原文变为远期摘要
- **WHEN** 受保护消息先原样发送，之后由 L1 和 L2 覆盖并重启
- **THEN** 每次主请求该来源都只有一份完整正文，摘要不能代替逐字原文。保留状态随成员恢复，摘要层级、阈值和既有节点不因标记改变

#### Scenario: 保留块超出预算
- **WHEN** 必需的原文、固定开销和输出预留已超过窗口
- **THEN** 预检报告差额及可解除的项目，保留原状态并拒绝超预算出站，不静默删减或反复压缩。回查返回的资料计入续轮预算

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

### Requirement: Strict-proxy summary fallback preserves single-attempt semantics and lossless records
When a compaction summary attempt fails with HTTP `400` because a proxied upstream requires `max_tokens`, the system SHALL preserve the initial failed attempt and its HTTP status in history, release only that attempt's `summary_inputs` claim for a single chained fallback retry (`parent = initial_attempt_id`) carrying the model's dynamic output ceiling, and SHALL NOT introduce any compaction-chosen `max_tokens` constant or count threshold. Non-400 errors (such as `401`, `403`, `429`, `5xx`, timeouts, or cancellations) SHALL NOT trigger this fallback.

#### Scenario: Initial HTTP 400 attempt and dynamic-limit retry are both preserved losslessly
- **WHEN** an L1 compaction summary to a proxied model fails with HTTP 400 due to omitted `max_tokens` and succeeds on the chained dynamic-limit retry
- **THEN** both the failed HTTP 400 attempt and the succeeded retry attempt remain queryable in lossless history, and the published L1 summary is accepted only after passing the standard measured-smaller check.

#### Scenario: Non-400 failure does not trigger output-limit fallback
- **WHEN** a compaction summary fails with HTTP 401 or HTTP 500
- **THEN** the core does not record `(base_url, model)` in the output-limit cache and does not execute a `max_tokens` fallback retry.

### Requirement: 群聊有界可见性下的可持久化 L1 切分与无损发布

在多成员群聊中，当一次投影运行持有有界 `visibilitySeq` 租约时，系统 SHALL 在完整 `view.history` 上计算距离分带（`plan.bands` / `plan.closed`），在不扩大本步对他人公开消息可见范围（严格保持他员公开消息 `seq <= visibilitySeq`）且不放宽 `publish()` 覆盖校验的前提下，前台与步内压缩 SHALL 仅对以实际夹入的未见他人公开消息为分界、能够通过 `publish()` 完整覆盖证明的连续区间生成并发布 L1 摘要；步内压缩允许纳入本成员已落盘的前序私有工具行，同时强制保留当前最后一组 `[assistant(tool_use), user(tool_result)]` 留在未压缩尾部，其余 `seq > visibilitySeq` 的未压私有工具消息 MUST 在步骤结束后由清空了 `visibilitySeq`（`Value::Null`）的后台压缩（`Turn::fold_when_idle`）统一纳入。该约束 SHALL 严格维持 `compaction_plan.rs` 全部既有百分比派生阈值（`window × percent / 100`，无条数门槛、无写死绝对 token 上限）与 Stage A `summary_inputs` 排他性不变量（严禁重复摘要已预留区间），并在 `group.view` 暴露最近一次压缩校验或发布失败诊断。

#### Scenario: 多人并发群步内压缩遇他员新公开消息不触发覆盖证明冲突

- **WHEN** 编码成员在长工具循环中产生多条私有工具行期间，同群审查员发出一条 `seq > visibilitySeq` 的新公开消息，随后该编码成员触发步内前台压缩
- **THEN** 步内压缩不泄露该未见公开消息，仅对夹入公开消息之前能通过 `publish()` 完整覆盖证明的连续区间发布 L1 摘要，保留最后一组工具交换与本步临时输入，不报 `摘要覆盖范围已变更`
- **AND** 本步结束后 `Turn::fold_when_idle` 以 `visibilitySeq = null` 运行后台压缩，后续越过阈值的未压私有工具消息亦可正常落盘

#### Scenario: 内置默认压缩与自定义压缩在无本人发言批次下正确抑制自指标记且失败可见

- **WHEN** 群聊成员（无论使用内置默认压缩或自定义压缩模板）在某一待压缩 L1 批次中不包含任何本人发言（`"A"` 不在 `authors.names`）
- **THEN** 摘要提示词明确禁止使用任何作者标记（绝不要求 `- <@A>`），不误触发 `unsafe_tag` / `invalid_summary_speaker`；若确有校验或发布失败，除记录尝试原件外还在 `group.view` 暴露可归因诊断状态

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

