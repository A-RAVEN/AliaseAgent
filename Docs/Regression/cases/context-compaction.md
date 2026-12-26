# context-compaction

[全测说明](../README.md) · [规格目录](../specs.md)。禁止额外采集对话数据。以下为用例合同，旧版或在途合同不授权执行与当前规则冲突的操作。

### S-a6722180057f20df.136466d13ed8a1cf Below the threshold sends as-is

**Context budget trigger** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** the accumulated token total is at or below the batch threshold `T`
- **THEN** the full conversation history is sent without compression if it fits the hard dispatch bound; otherwise the hard-capacity recovery rule applies

### S-38ac76a76b075329.1e92dc511f44970d Crossing the threshold folds, even with room to spare

**Context budget trigger** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** the accumulated raw token total exceeds the batch threshold `T` (even though the complete input plus output reserve still fits inside `maxContextTokens`)
- **THEN** the oldest accumulated batch is folded one level up — on the background folding lifecycle when the app is idle, or before the request goes out when the send-time projection exceeds the wait gate; and a turn whose send-time projection stays at or below the wait gate SHALL be sent WITHOUT waiting for that fold (no summarization request for that turn, see "Send-time wait gate")

### S-4ef39f9a9566f530.41019eb2cb1715c6 The budget stays the stop and omit bound

**Context budget trigger** · 主规格

- **WHEN** after folding and roll-up the complete input plus output reserve still exceeds the instance window (`I + R > C`)
- **THEN** omit eligible level-2 summaries oldest first, preserving all stored data. If the request still cannot fit, report the shortfall before dispatch. The budget does not change the folding threshold

### S-14281841a3a8b068.fd09371cf63c2096 Effective window at instance creation

**Context budget trigger** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** the selected provider model has a positive `context_window` at creation
- **THEN** the system uses the catalog window even if the template specifies another value, and retains the resolved window for the running instance

### S-26e79aa917bfeb90.d645416f7c4fd14c Catalog window missing

**Context budget trigger** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** the catalog has no positive window but the template supplies a positive integer
- **THEN** creation uses that template window

### S-06875c01e63b3d85.e5bd1f03789663e2 No valid window from either source

**Context budget trigger** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** neither the catalog nor the template provides a valid window
- **THEN** creation fails through the existing `InvalidAgentContextWindowException` path without opening a setup dialog

### S-170af9ea0abcb441.c0623a5dc1dd98a1 Threshold scales with the model window

**Context budget trigger** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** the same history is compacted with the same configured percentage under a model whose context window is twice as large
- **THEN** the batch threshold `T` is twice as large (derived, not hard-coded), and the number of level-1 batches does not increase

### S-6f5a6a3f20034f6e.b9a9f538ebebab8a Percentage is configurable per agent type

**Context budget trigger** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** `compaction_threshold_percent` is absent from the agent config
- **THEN** the default percentage (25) applies; when it is present, that percentage applies instead — with no other value anywhere in the mechanism needing to change

### S-9cc802819ff0d93d.085ee6659db9536b Summary output length is model-governed

**Context budget trigger** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** a summarization request is sent on the summary profile
- **THEN** its output length is not capped by a compaction-design constant, and the "summary must be measured smaller than the batch it replaced" rule is what rejects a bloated summary

### S-2ac4aa70c4c4cf6c.7e83f64686a736ec Recent verbatim

**Recency-gradient hierarchical compaction** · 主规格

- **WHEN** the accumulated raw token total exceeds `T`
- **THEN** the newest content whose accumulated raw tokens stay under `T` is kept verbatim (its round structure replayed unchanged; an oversized tool_result BODY may be elided per the near-zone elision requirement), and older content is folded one level up

### S-39d19f9a99cf37d4.3533622e8ba65706 Summary of summaries

**Recency-gradient hierarchical compaction** · 主规格

- **WHEN** the level-1 summaries not yet covered by a level-2 have measured tokens whose accumulated total (oldest-first) first exceeds `T`
- **THEN** those level-1 summaries are folded into a level-2 summary of summaries — the threshold alone authorizes it, with no minimum count of segments

### S-736806f00e970480.f7849bfc2123f956 A level-2 that is not far enough back yet stays out of the projection

**Recency-gradient hierarchical compaction** · 主规格

- **WHEN** a level-2 summary exists but part of its covered span is still nearer than `2T` (its span has not wholly reached the farthest band)
- **THEN** the projection represents that span by its level-1 summaries and does NOT contain the level-2 summary — the same request SHALL NOT contain both the level-1 and the level-2 text of the same span

### S-f460d4390286ed4a.f7587c90e46f20ca Once the whole span is far enough, the level-2 replaces it and the middle band keeps its own level-1s

**Recency-gradient hierarchical compaction** · 主规格

- **WHEN** a level-2 summary's whole covered span has reached the farthest band, and separately some level-1 summaries lie in the middle band (`T`–`2T`)
- **THEN** the projection contains the level-2 summary for that far span AND the middle band's level-1 summaries for their own span — each span exactly once

### S-861d3b5278e0daa3.d3b67ed0ff03a466 A band with no summary yet falls back to the finer representation

**Recency-gradient hierarchical compaction** · 主规格

- **WHEN** the middle band contains content that has not been folded into a level-1 summary yet
- **THEN** that content is projected as raw text (never as an empty span and never as a summary that does not exist yet)

### S-1f829d41213184a0.eaf34ed07894a059 Invariant never collapsed

**Non-compressible anchor (guard)** · 主规格

- **WHEN** a far-old turn carries a hard invariant ("don't touch X")
- **THEN** that invariant is preserved (re-injected) and never folded into a summary

### S-70a1e47523807d6c.12454074c991f51f Anchor re-injected each turn

**Non-compressible anchor (guard)** · 主规格

- **WHEN** a turn is sent
- **THEN** the preserved anchors are injected each turn

### S-5c0863606ef02037.f13c47728caef110 Tool round atomic

**Segments never split a tool round** · 主规格

- **WHEN** a segment boundary is chosen
- **THEN** it never falls between an assistant tool_use message and its synthetic tool_result user message

### S-e41f46cd4209e586.0d10eb14cf4b5fa3 Tool round survives compaction

**Segments never split a tool round** · 主规格

- **WHEN** a segment containing a tool round is compacted
- **THEN** the whole tool round is folded together (or kept verbatim, structure replayed), never partially — an oversized tool_result BODY may be elided to a marker only per the Near-zone elision requirement, never the round structure

### S-dd3d990b488ff87f.30a53bc850059b06 Cut on real user text

**Safe segment boundary choice** · 主规格

- **WHEN** the history reaches a real user text message
- **THEN** a segment boundary may be placed there

### S-96d260f134e84fef.8c748e472ef7a470 Never cut mid-tool

**Safe segment boundary choice** · 主规格

- **WHEN** the history has an assistant message with unresolved tool_calls
- **THEN** no segment boundary is placed there

### S-4e45f4abd99611d3.2f5204453300f7e9 Summary is user-role text

**Compressed output is plain text** · 主规格

- **WHEN** a segment is folded
- **THEN** the summary is a role:user text message with a marker (e.g., "## 更早上下文(压缩xN,非用户发言)")

### S-86c21b6ba88bc03c.9d4802156a6424fb No synthesized blocks

**Compressed output is plain text** · 主规格

- **WHEN** a fold produces a summary
- **THEN** it contains no fabricated tool_use, tool_result, or thinking blocks

### S-034ce904b1eecb06.999194a13cca190a Originals preserved

**Original conversation retained on disk (immutable)** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** compaction folds a segment
- **THEN** the original messages remain in the messages table, unchanged

### S-c9dbfe4d188c2935.cee0136586a276ca Summaries persisted (level-1 and level-2)

**Original conversation retained on disk (immutable)** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** a segment is folded to a level-1 summary, or level-1 summaries are rolled up to a level-2 summary
- **THEN** the summary is stored in summary_nodes with its level, unchanged, and is never deleted by later compaction

### S-fc12cf98879545dd.be3fffc18ecbdf8a Omitting from projection never deletes data

**Original conversation retained on disk (immutable)** · 主规格

- **WHEN** the coarsest (level-2) summary alone still exceeds the budget and the oldest content is omitted from the request projection
- **THEN** that content is simply not sent to the model; the original messages and all summaries remain persisted on disk and can be re-expanded on demand

### S-13191808de03dc07.ddcf9d0c9a9478ea Re-expand path

**Original conversation retained on disk (immutable)** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** a summary is not detailed enough
- **THEN** the harness can re-expand the original segment from disk on demand

### S-e97ef5585f6f6ff4.11a1c4311c39c0f2 Fold runs when idle

**Background folding lifecycle** · 主规格

- **WHEN** a user turn completes, a segment is ready to fold, and the app is idle
- **THEN** a background fold is triggered on the summary profile

### S-b69c85bbb2fe64f8.03c5c89d60e5ede4 User send overlaps a fold

**Background folding lifecycle** · 主规格

- **WHEN** a user sends while a fold is in flight
- **THEN** the active request continues and a send that fits below both gates proceeds without waiting. A send requiring folding rechecks the published history after joining the active work.

### S-690fb6c2b5c97f72.d07400e027d3d33a Fold persists transactionally

**Background folding lifecycle** · 主规格

- **WHEN** a fold completes
- **THEN** the summary node is written to summary_nodes and tree_version is bumped in a single transaction

### S-b3ca96b51697682c.84259dafa9f45cee Closed segment is frozen

**Segment closure and summary immutability** · 主规格

- **WHEN** a segment is delimited by two cut markers
- **THEN** its content and its summary never change and are reused verbatim from the persisted node on all later turns

### S-bc5807faaf66ae31.56b17e0731e474ee Progressive closure at the tail

**Segment closure and summary immutability** · 主规格

- **WHEN** new messages are appended to a growing conversation
- **THEN** the system folds only the not-yet-closed tail into new closed segments; existing closed segments and their summaries remain untouched

### S-fda2e372385f099f.4c228f4f3bde3ae1 Summary persisted once and reused

**Segment closure and summary immutability** · 主规格

- **WHEN** a segment is first closed
- **THEN** its summary is materialized to summary_nodes exactly once and is reused (not regenerated) on every later turn

### S-5f378bc1d9e21e5a.084abd81f29f4498 Closure does not bar a level-2 roll-up

**Segment closure and summary immutability** · 主规格

- **WHEN** a persisted level-1 summary is one of the accumulated inputs to a level-2 roll-up on a later turn
- **THEN** its stored text is reused unchanged as roll-up input (no re-summarization of its original messages), and the level-2 node is persisted alongside it — the level-1 node is neither rewritten nor deleted

### S-76aed2b75da3d7cb.e3a0a8f592d8b04b Oversized near tool_result body elided

**Near-zone oversized tool_result body elision** · 主规格

- **WHEN** a kept (verbatim) near tool round has a tool_result body exceeding a size threshold
- **THEN** its body is replaced by a truncation marker + refetch record, while the tool_use block and the round structure remain intact and unchanged

### S-96cb3f4c42953b35.79194b8f63fd85fa Round structure preserved on elision

**Near-zone oversized tool_result body elision** · 主规格

- **WHEN** an oversized near tool_result body is elided
- **THEN** no tool_use/tool_result pair is folded or split, and the message remains valid alternation

### S-e4de4a0c7b04f5a7.1e0de48e430cc035 只在 url 上成立的结果也有再取入口

**Near-zone oversized tool_result body elision** · 主规格

- **WHEN** 被裁掉正文的那次工具调用没有 `path` 参数、只有 `url`（例如 `web_fetch`）
- **THEN** 标记里的再取记录 SHALL 用那个 `url` 拼出可照抄的再取动作；把 `url` 分支去掉 SHALL 让对应用例失败

### S-b825ea0e469c2350.dcd6c7adcde08d83 两者都没有时说清取不回

**Near-zone oversized tool_result body elision** · 主规格

- **WHEN** 被裁掉正文的那次工具调用既没有 `path` 也没有 `url`
- **THEN** 标记 SHALL 写明无法自动再取，SHALL NOT 留一段空的再取记录

### S-b825ea0e469c2350.089d6566a801eb88 两者都没有时说清取不回

**Near-zone oversized tool_result body elision** · preserve-lossless-agent-history (MODIFIED)

- **WHEN** 被裁掉正文的那次工具调用既没有 `path` 也没有 `url`
- **THEN** 标记 SHALL 写明无法自动再取并明确原有缺口，不虚构正文

### S-f5dfda978fea0fdc.be328ff5aa6b0756 Deterministic which-segments-fold

**Deterministic fold plan** · 主规格

- **WHEN** the same history, config, and closed-segmentation are provided twice
- **THEN** both produce the same fold plan (same eligible segments, budget, cover topology)

### S-08d18ea9469dafd2.a410483941b1641f LLM only fills chosen leaves

**Deterministic fold plan** · 主规格

- **WHEN** a fold is executed
- **THEN** LLM output populates the summary content of an already-chosen leaf and does not add or remove segments

### S-d724929cfe3b355b.60bf6e4c238337a2 One threshold value, derived once

**Deterministic fold plan** · 主规格

- **WHEN** any batch boundary, group boundary, or stop condition is computed
- **THEN** it uses `T` derived from `maxContextTokens` × the configured percentage — no independently hard-coded token constant (such as a fixed floor or a fixed summary length) participates

### S-61de6f4bb58d01ec.b6fcf15ca8831ee9 Boundary at topic seam

**Semantic boundary selection (topic seams)** · 主规格

- **WHEN** multiple safe cut points exist for a fold
- **THEN** the system picks the one that avoids splitting a topic cluster

### S-6700f40ed38ce3cf.06073732f1c87b98 Memoized boundary

**Semantic boundary selection (topic seams)** · 主规格

- **WHEN** the same content is rebuilt
- **THEN** the same boundary selection is reused from cache

### S-58db1f6d7ff35949.f05ab846cb441eed seq monotonic under same-millisecond inserts

**Stable message ordering (seq)** · 主规格

- **WHEN** multiple messages are inserted in the same millisecond (tool loop)
- **THEN** each receives a strictly increasing seq

### S-34eb99aeaf24ae68.69c638cee78b1a87 Tree spans use seq

**Stable message ordering (seq)** · 主规格

- **WHEN** a summary node records its coverage
- **THEN** it uses (start_seq, end_seq), not message UUIDs

### S-fd477161dfacdf02.aaf76a752fe4426e A group member's summary node carries its member scope

**Stable message ordering (seq)** · 主规格

- **WHEN** a summary node is persisted for a group member's projected view
- **THEN** the row records that member's id alongside (start_seq, end_seq), and a lookup for one member never returns another member's node for the same span

### S-90e1d50e1c4ce197.88cb1397a2d09e26 A single-agent session keeps the old key

**Stable message ordering (seq)** · 主规格

- **WHEN** a summary node is persisted for a single-agent session
- **THEN** its member scope is empty and the existing (session_id, start_seq, end_seq) lookup path is unchanged

### S-572e4d1c8f0c31c5.7de3aad77b9d773c Accumulated level-1 tokens exceed the threshold

**Level-2 roll-up is threshold-only and accumulates across folds** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** uncovered level-1 summaries in one contiguous eligible run have measured tokens whose accumulated total first exceeds `T` (oldest-first)
- **THEN** that oldest group is rolled up into ONE level-2 summary, and the projection is re-measured after the roll-up

### S-5c3ec264f982d039.9a62800f0435c6c5 The threshold is enough on its own

**Level-2 roll-up is threshold-only and accumulates across folds** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** the accumulated measured tokens within one contiguous eligible level-1 run exceed `T` while the conversation is still within budget (the projection would fit without any roll-up)
- **THEN** the roll-up still happens — reaching the threshold is sufficient, and the roll-up does not wait for the budget

### S-1e6388b36aa0ad95.085e894ad203611c Level-2 actually reaches the request projection

**Level-2 roll-up is threshold-only and accumulates across folds** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** such a roll-up happens and its whole covered span has reached the farthest band
- **THEN** the request projection actually sent to the model contains the level-2 summary (the level-2 marker), and a `level = 2` row exists in `summary_nodes` whose covered span is the union of the rolled-up level-1 spans; the middle band's own level-1 summaries are projected for their own span, each span exactly once

### S-45d25b030d442494.bfccc1811fae9fbd Rolled-up level-1s are not duplicated

**Level-2 roll-up is threshold-only and accumulates across folds** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** a level-2 covers a span and is projected
- **THEN** the level-1 summaries inside that span are not also sent as separate projection entries — every span is projected with exactly one representation

### S-4818283d69d226f4.37614434ce2402ff A roll-up never removes a middle-band level-1 from the projection

**Level-2 roll-up is threshold-only and accumulates across folds** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** a roll-up runs while some level-1 summaries still lie in the middle band (distance `T`–`2T`)
- **THEN** the roll-up proceeds on the token rule as before, and those middle-band level-1 summaries are still projected (their distance, not the level-2's coverage, decides their representation)

### S-6f71de8092f44cad.cf23636c6a66d73a Accumulation spans folds

**Level-2 roll-up is threshold-only and accumulates across folds** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** a level-1 summary was persisted by an earlier fold, the accumulated total has not yet exceeded `T`, and a later fold runs
- **THEN** that earlier level-1 summary is still an eligible roll-up input within the same contiguous run (reused, not re-summarized, not frozen out), so the total can reach the threshold across turns

### S-6b58164bf81effd7.dc9fbb068839e784 Below the threshold nothing rolls up

**Level-2 roll-up is threshold-only and accumulates across folds** · 主规格

- **WHEN** the accumulated measured tokens in each eligible level-1 run stay at or below `T`
- **THEN** no level-2 is produced (the threshold, not a count, is what authorizes a roll-up); if the projection still does not fit the budget, the OLDEST level-2 summaries SHALL be left out of the request projection, one at a time (projection only — no data is ever deleted), and level-1 summaries and raw content SHALL NOT be left out; if even that does not fit, dispatch SHALL stop with a capacity diagnosis

### S-6b58164bf81effd7.33b5f7cbfa305f2b Below the threshold nothing rolls up

**Level-2 roll-up is threshold-only and accumulates across folds** · preserve-lossless-agent-history (MODIFIED)

- **WHEN** the accumulated measured tokens in each eligible level-1 run stay at or below `T`
- **THEN** no level-2 is produced. If the complete projection still cannot fit, dispatch SHALL stop with a capacity diagnosis, without omitting any span

### S-958792b54522d0df.e8d04c40fe264947 No count gate blocks a single large level-1

**Level-2 roll-up is threshold-only and accumulates across folds** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** a single level-1 summary alone already exceeds `T`
- **THEN** the roll-up is attempted on the token rule alone (no "at least two" gate blocks it), and its content is whichever side has fewer tokens — the produced level-2 when that is smaller, otherwise that level-1 summary's own text

### S-01f877b93c69b1dc.8ee08125ca3b1bb9 Level-2 is never rolled up again

**Level-2 roll-up is threshold-only and accumulates across folds** · 主规格

- **WHEN** a level-2 summary exists
- **THEN** it is never an input to another level-2 summary; level-2 summaries are the ONLY entries that may be left out of the request projection, oldest first, and only when `I + R > C` (projection only — the data is never deleted); if leaving all of them out still does not fit, dispatch stops with a capacity diagnosis

### S-01f877b93c69b1dc.6d1ad1bbe4b1fd3c Level-2 is never rolled up again

**Level-2 roll-up is threshold-only and accumulates across folds** · preserve-lossless-agent-history (MODIFIED)

- **WHEN** a level-2 summary exists
- **THEN** it is never an input to another level-2 summary. It MUST NOT be omitted to fit capacity. If legal recovery cannot preserve coverage, stop before dispatch

### S-83b1d77a74558bb9.aeee39f65f49fa50 Below the wait bound sends without waiting and without any summarization call

**Send-time wait gate** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** the accumulated raw total exceeds `T`, but the request fits the hard dispatch bound and the complete input at send time satisfies `I ≤ W`
- **THEN** the request is sent without waiting; no summarization request is issued for that turn; the projection carries only already-persisted summaries, with content not yet summarized sent as raw text

### S-adc561c63476acb8.72db4ef770ed0b67 Above the wait bound the turn waits

**Send-time wait gate** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** a batch is eligible for folding, the request fits the hard dispatch bound, and `I > W`
- **THEN** the turn waits for the fold to finish before its request goes out, and the compaction status indicator is shown while it waits

### S-ebdf84ca0d092da2.dfd2839b70bdf680 The wait bound scales with the window

**Send-time wait gate** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** the same history is sent with the same configured percentages against a model whose context window is twice as large
- **THEN** the wait bound is twice as large (derived, not hard-coded)

### S-e9d2d332f0c8147c.f176698de2a4f514 Wait percentage is configurable, with a default

**Send-time wait gate** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** `compaction_wait_threshold_percent` is absent from the agent config
- **THEN** the default percentage (75) applies; when present, that percentage applies instead — no other value in the mechanism changes

### S-31ca089f1805964b.18cf8e9450154835 Invalid wait percentage falls back to the default

**Send-time wait gate** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** `compaction_wait_threshold_percent` is set to `0`, a negative number, a value above `100`, a fractional number, or a string
- **THEN** it is treated as absent (the default 75 applies) and the app logs one line saying so — the same rule the batch-threshold percentage already follows

### S-020ea6320f5d1e77.0b0cfd2aea057bf3 No indefinite wait

**Send-time wait gate** · 主规格

- **WHEN** `I + R > C` after folding and roll-up
- **THEN** leave out only eligible L2 nodes oldest first, rechecking the complete request each time. If all legal recovery is exhausted, stop before dispatch with a capacity diagnosis. A verbatim fallback is sent only if it fits. Exceeding W alone never permits omission.

### S-020ea6320f5d1e77.42f4a1f4843904b0 No indefinite wait

**Send-time wait gate** · preserve-lossless-agent-history (MODIFIED)

- **WHEN** `I + R > C` after folding and roll-up
- **THEN** stop before dispatch with a capacity diagnosis. Exceeding W alone never permits omission

### S-1967b47167b99df1.3efed90681e24c4b The gate never issues a summary call to decide

**Send-time wait gate** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** a turn's projection share is computed
- **THEN** it is computed from the deterministic local estimator without any model call, so deciding whether to wait costs nothing

### S-a0ab8b87b29d79ca.a14888250aebc5fc The first fold carries no reference context

**Summarizer reference context is bounded and kept apart from the text being summarized** · 主规格

- **WHEN** the oldest batch of a single-agent session is folded and no eligible earlier summary exists
- **THEN** the request carries only the folded messages plus today's system text and the existing summarize instruction — no reference block, no extra header, no behavior change from today

### S-0be6cfbc325bc98b.9d6cfcd947106fc7 A later fold carries the reference and the text as separate messages

**Summarizer reference context is bounded and kept apart from the text being summarized** · 主规格

- **WHEN** a batch is folded while eligible earlier summaries exist
- **THEN** the request carries the reference block and the text-to-be-summarized block as separate messages with their own headers, each carried summary accompanied by the sequence range it covers, and the system text requires a faithful concise summary in the language of the transcript and prohibits restating the reference

### S-3fa392779d1d3caa.d116207d4ff20b85 The reference context stays bounded no matter how long the session gets

**Summarizer reference context is bounded and kept apart from the text being summarized** · 主规格

- **WHEN** the session holds many more than two eligible earlier summaries
- **THEN** the request carries at most two of them (the most recent level-1 summary and the highest-level summary), never the whole summary history

### S-2140e1b4f0c8452c.d806f01f2037ea14 Only summaries that end before the batch are eligible

**Summarizer reference context is bounded and kept apart from the text being summarized** · 主规格

- **WHEN** a summary's covered span overlaps the batch being summarized (for example a level-2 produced later in the same pass)
- **THEN** it is not carried as reference context

### S-47ca33b639e4cc7b.a9465483d2de9d71 The same span is never carried twice

**Summarizer reference context is bounded and kept apart from the text being summarized** · 主规格

- **WHEN** the coarser summary's covered span wholly contains the finer summary's covered span
- **THEN** only the coarser one is carried, so those messages are never represented by two different texts in the same request

### S-03e2693b3015d2e9.bec6ac683d76bbc0 The summary store being unavailable changes nothing

**Summarizer reference context is bounded and kept apart from the text being summarized** · 主规格

- **WHEN** a fold runs with the summary store not open, or with no persisted summary that ends before the batch
- **THEN** the request omits the reference block and uses the ordinary no-reference instruction for its session type

### S-f0ee62dda09a1281.ac598e13ef99ccaa A summary that echoes the reference is still accepted

**Summarizer reference context is bounded and kept apart from the text being summarized** · 主规格

- **WHEN** the model returns a summary whose wording repeats part of the reference context
- **THEN** that summary is accepted and persisted as it is — never retried, rejected or rewritten on account of its wording

### S-4bc4aa54b71f8079.00bb7b537c14c8f4 The level-2 roll-up chain input is unchanged

**Summarizer reference context is bounded and kept apart from the text being summarized** · 主规格

- **WHEN** level-1 summaries are rolled up into a level-2 summary, or the sub-span level-1 calls that feed that roll-up run
- **THEN** those requests carry only their own inputs and instructions, including member perspective for native gateway groups, with no reference block added

### S-b3073f4807646fcf.b6ecd247b593259b A group member's reference context is member-scoped

**Summarizer reference context is bounded and kept apart from the text being summarized** · 主规格

- **WHEN** member B folds a batch while member A has persisted summaries whose spans end before that batch
- **THEN** none of A's summaries is carried in B's reference context; only B's own persisted summaries are eligible

### S-9e8a690c83423dac.eb1f7e28579aca52 Single-agent sessions keep today's reference behavior

**Summarizer reference context is bounded and kept apart from the text being summarized** · 主规格

- **WHEN** a single-agent session folds a batch with eligible earlier summaries
- **THEN** the reference block is assembled exactly as before (member scope empty changes nothing)

### S-73d2f505676b74d1.27840a917c8cb421 The input token count is recorded for every call

**Summarization cost is observable per call** · 主规格

- **WHEN** a level-1 fold or a level-2 roll-up completes
- **THEN** that call's measured input token count appears on the observability channel next to its output count

### S-4861ad3246acdab8.4206ce6028b24fc7 The input token count never reaches the model

**Summarization cost is observable per call** · 主规格

- **WHEN** a summarization call completes
- **THEN** its input token count appears only on the observability channel, never in the content sent to a model

### S-d84b24a2ad9fd043.7fe08f000831647b Input tokens never decide whether a summary is kept

**Summarization cost is observable per call** · 主规格

- **WHEN** a summarization call reports large input tokens but the produced summary is smaller than the content it replaces
- **THEN** that summary is accepted — validity is still decided by the measured output size alone

### S-414ed0b4d54b0d35.639fce7fc9c1f8a0 一级压不短时按原文发、不丢

**压缩取值：取小者，绝不因压不短而丢内容** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** 某一批原文的摘要实测 token 不比这批原文的估算 token 少
- **THEN** 这一级的内容 SHALL 是这批原文本身，投影里 SHALL 出现这批原文（工具块与思考块完整），SHALL NOT 出现那条更长的摘要，SHALL NOT 有任何内容被丢掉

### S-47e700ca99e48ca5.dead2ecea07546a2 二级压不短时取那几条一级

**压缩取值：取小者，绝不因压不短而丢内容** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** 二级摘要的实测 token 不比它要替换的那几条一级之和少
- **THEN** 这一级的正文 SHALL 是那几条一级文本的拼接，SHALL NOT 有任何内容被丢掉

### S-7edfca7ca18c6858.b9acc43b51f3ae9c 压缩后更短时按今天的行为走

**压缩取值：取小者，绝不因压不短而丢内容** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** 压缩后的实测 token 比压缩前少
- **THEN** 取压缩后的摘要（那一侧胜出），投影里出现的是模型写的那条摘要，SHALL NOT 出现压缩前的那一段

### S-f95721fc592cf02d.56269db538275899 超容量时从最旧的二级摘要开始拿掉

**压缩取值：取小者，绝不因压不短而丢内容** · 主规格

- **WHEN** 完整输入与输出预留之和超出模型容量（I + R > C），而这一趟还有二级摘要
- **THEN** SHALL 从最旧的那条二级摘要开始把它们从这次请求里拿掉，一次一条、每拿一条重新量一次总量；原文与一级摘要 SHALL NOT 被拿掉

### S-4aea6f0daf235a68.a9cdbcc7b3c3f93a 一级摘要与原文不许丢

**压缩取值：取小者，绝不因压不短而丢内容** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** 完整输入与输出预留之和超出模型容量（I + R > C），而这一趟只剩一级摘要与原文
- **THEN** 它们一条 SHALL NOT 被拿掉

### S-8ce1adc64d9914b9.26ce56897e315d2b 拿掉二级只是这次不发

**压缩取值：取小者，绝不因压不短而丢内容** · 主规格

- **WHEN** 一条二级摘要因为超容量没有被发出去
- **THEN** `summary_nodes` 里那一行 SHALL 原样还在，它盖住的原文 SHALL 原样还在 `messages` 表里，SHALL NOT 删除任何数据

### S-7fc4c366eae1daa7.2e4923331f000b91 可省略的二级用尽后报告容量不足

**压缩取值：取小者，绝不因压不短而丢内容** · 主规格

- **WHEN** 可省略的二级摘要已经用尽，仍有 I + R > C
- **THEN** 系统 SHALL 结束该次请求并报告差额；受保护的原文和一级摘要仍可恢复

### S-7ebf8aed5c7ce5eb.078c43c737051b4f 投影里没有洞

**压缩取值：取小者，绝不因压不短而丢内容** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** 一趟压缩里既有"取小者"选到原文的段，也有正常摘要的段
- **THEN** 历史里每一段内容 SHALL 仍恰好有一种表示，SHALL NOT 出现谁也不管的空档

### S-336e4dcc850b6bde.b8bfaf31bb3bec36 两级用的是同一条规则

**压缩取值：取小者，绝不因压不短而丢内容** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** 分别核对"原文⇒一级"与"一级⇒二级"两处取值
- **THEN** 两处的判据 SHALL 都是"取较小的一侧"，SHALL NOT 存在只对其中一级生效的特殊分支

### S-5d1759d13c042e4e.8e8bb7b07306c178 同一段原文、两个视图、两套折叠结构

**压缩输入是各成员自己的投影视图** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** 同一段组原文分别由两个窗口不同的成员视图压缩
- **THEN** 两份折叠结构由各自的 `T` 与各自的视图内容决定，互不影响；两个成员各拿到自己的摘要

### S-8460fba51922577d.2f7bb4ad8e44d36e 阈值逐成员窗口派生

**压缩输入是各成员自己的投影视图** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** 成员「甲」的模型窗口是 1M、成员「乙」的是 200k，两者用同一个配置百分比
- **THEN** 两者的 `T` 按各自窗口实时算出且成比例（不是一个共享阈值，也不是写死的数）

### S-e714a7426c1b51e0.ca24eb505ae42876 同一 span 两条摘要互不覆盖

**压缩输入是各成员自己的投影视图** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** 「甲」「乙」的视图各自折叠了同一段原文
- **THEN** `summary_nodes` 里该 span 有两行、`member_id` 不同，写入其中一条不会删掉另一条

### S-cba68930e9fb0bac.47c21cf9f7344b90 摘要锚定原始 seq

**压缩输入是各成员自己的投影视图** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** 视图剔除了中间若干条他人私有行之后做压缩
- **THEN** 摘要节点记录的仍是原始 seq 区间，投影替换的是该区间内的可见项，不会把别的成员的行算进覆盖范围

### S-054517bfd1787226.96ae9132708eb5aa 摘要输入只含该成员视图

**压缩输入是各成员自己的投影视图** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** 成员「乙」的视图触发一次折叠
- **THEN** 摘要请求实际收到的被折叠文本与参考块都只含乙视图里的内容（甲的私有行与甲的摘要都不在其中）

### S-e5ad2fdd6d1cd514.dbedbdb827261d66 摘要请求带归属纪律

**压缩输入是各成员自己的投影视图** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** 成员视图触发一次摘要
- **THEN** 摘要请求的系统文本含"保留他人归属（「Y 说」不改写）"的纪律常量，且不含"自包含 + 文件指针"这类公开回复纪律

### S-d35f817392a90e5b.43f5e0b1dc2f0354 单 agent 会话走原路径

**压缩输入是各成员自己的投影视图** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** 一个普通单会话触发压缩
- **THEN** 输入的仍是会话原始行序列（与变更前逐字一致），摘要 `member_id` 为空

### S-d2898634e1f24cde.1097c1219b369f15 不引入共享摘要

**压缩输入是各成员自己的投影视图** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** 一个组会话的任意成员触发压缩
- **THEN** 不会产生 `member_id` 为空的摘要行，也不会产生一份被多个视图共用的摘要文本

### S-4673b52c092d834f.e21e1ff41ff5d291 跨两次发送及重开检查原文缺口

**已发布摘要只覆盖本作用域实际参与合并的可见消息** · 主规格

- **WHEN** 第 1–2、5–6 条各有一个 L1，第 3–4 条为可见原文，两个 L1 的 token 之和超过折叠门槛
- **THEN** 两者不能单独生成声称覆盖 1–6 的 L2；在该原文仍应保留时，当前轮、下一轮及重开会话后的请求均包含第 3–4 条，各一次，次序正确

### S-47d8195d97dd0d40.64165ef6b1efc982 私有历史造成的序号跳跃

**已发布摘要只覆盖本作用域实际参与合并的可见消息** · 主规格

- **WHEN** 两个同成员 L1 之间仅有其他成员独有的行，且该成员可见投影中的两段确实连续，合计超过 T
- **THEN** 可以合并；输入、覆盖证明及恢复投影均限于该成员的可见历史

### S-6cd957557263aa3d.10146c629dc9909a 两个层级分别收到截断

**发布摘要须有完整终态和有效的覆盖证据** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** 摘要返回非空文本、成功传输码和明确的输出上限终态，分别用于生成一级和二级
- **THEN** 残文不会进入当前请求、已发布节点或下次合并；下轮可分别读回原文及已有一级摘要

### S-70b69a9985af360f.78962c6f104be7e3 成功、抢占与迟到回包

**发布摘要须有完整终态和有效的覆盖证据** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** 正常完整结束的候选符合取小规则，或候选在发布前被用户发送抢占并于之后返回
- **THEN** 前者可跨重启复用；后者不覆盖新版本、不推进覆盖水位，再次执行不会产生重复覆盖

### S-86e9c4015bdc1f6d.ef014379dc67a804 停止原因和协议结束事件分别校验

**发布摘要须有完整终态和有效的覆盖证据** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** 原生网关分别收到三条含正文的流：正常停止原因加协议结束事件、`max_tokens` 加 `[DONE]`、正常停止原因后直接 EOF 且缺少该协议要求的结束事件
- **THEN** L1 和 L2 均只允许第一种在满足取小和覆盖条件后发布。后两种保留原文或可信子节点，当前请求与重开后的请求均不能复用残文

### S-35576d3d1144bc70.6d5d70b8641eb7fd 两个成员先后恢复同一条更新过的公共消息

**发布摘要须有完整终态和有效的覆盖证据** · 主规格

- **WHEN** A、B 均已保存覆盖同一条公共消息的摘要，该消息的可见内容更新，A 先完成重建，随后关闭重开会话，由 B 发言
- **THEN** B 的请求反映更新后的内容；B 的过期摘要不得用于投影、合并或前文参考，A 已重建的节点仍可复用。系统 SHALL 分别确认各成员的重建进度

### S-35576d3d1144bc70.6d60bd03fab87bb8 两个成员先后恢复同一条更新过的公共消息

**发布摘要须有完整终态和有效的覆盖证据** · preserve-lossless-agent-history (MODIFIED)

- **WHEN** A、B 均已保存覆盖同一条公共消息的摘要，该消息有后续修订，A 先读到修订，随后关闭重开会话，由 B 发言
- **THEN** B 的请求反映更新。两人旧摘要原件均可定位但不可冒充新内容。按授权投影可信来源与修订，不重新摘要已完成段

### S-4804d16ead008a0a.503c6540291a79ae 旧库含跨缺口二级节点和无停止记录的一级节点

**历史摘要升级后按证据恢复** · 主规格

- **WHEN** 升级后首次打开该会话，重建中断并再次重开
- **THEN** 两次均能从可信子段或原文装配请求；旧 L2 不遮蔽缺口，无完成证据的旧 L1 不因正文看似完整而获信任，重建成功后可重复读回，其他成员不受影响

### S-4804d16ead008a0a.7c68697ebce4743d 旧库含跨缺口二级节点和无停止记录的一级节点

**历史摘要升级后按证据恢复** · preserve-lossless-agent-history (MODIFIED)

- **WHEN** 升级后首次打开该会话，迁移中断并再次重开
- **THEN** 旧节点保留、缺口可查。旧 L2 不遮蔽缺口，未验证 L1 不冒充有效摘要。可信子段或原文可用时按序装配，不调用模型重建

### S-26e3d3366ae4f036.431fc4ac46d812b2 旧摘要不能作为前文参考流入新摘要

**历史摘要升级后按证据恢复** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** 同一成员较新的未验证旧摘要和较早的有效摘要分别含有原文里没有的唯一标记，且两条均在待压缩批次之前
- **THEN** 实际发给 L1 摘要模型的参考块包含有效标记，排除旧标记；无有效候选时省略参考块

### S-bf07d3d9bc64973d.9d89c9dac1781d88 可信节点前的历史缺口可以重建

**历史摘要升级后按证据恢复** · 主规格

- **WHEN** 第 1–4 条只有未验证的旧摘要，第 5–6 条已有可信摘要，前段满足现行安全分段与折叠门槛
- **THEN** 仅为 1–4 请求重建，5–6 复用已有节点。成功后重开，两段的可信节点均可读回，模型请求中每段按序各有一种表示，后段没有被重新摘要

### S-401052bdbeff6d6d.5fd34cc0f1d463a8 输出默认值无法容纳

**完整模型请求的发送预算** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** C = 2,000，辅助请求的已知生效默认值为 4,096，输入已缩至必需内容
- **THEN** 预检以 R = 4,096 判定超限，该次请求发送 0 次

### S-e27fd5e94abd9c49.291890a09122e373 仅改变系统提示即可跨越硬边界

**完整模型请求的发送预算** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** 两例为省略输出字段且无目录上限的兼容请求，均取 C = 8,192、R = 410，工具、历史和当前消息相同，无可回收内容，短提示使 I ≤ 7,782，长提示使 I > 7,782
- **THEN** 短例发送一次，完整输入可与实际出站体对照。长例从完整候选计算差额并在本地拒发，主请求为零

### S-b63212497bcf0c4e.ee8f44de8a725102 输出预留匹配实际请求模式

**完整模型请求的发送预算** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** 核对普通 disabled、adaptive 及使用 summary 模式的选段和摘要请求
- **THEN** 主请求不按推理档设置常量。辅助请求省略 `max_tokens` 时按生效默认值或明确标记的估算预留，估算值不得写回出站字段

### S-3f5a9da76498ca0d.0e76464bc16de3bc 顶层图片和工具结果内的图片

**完整模型请求的发送预算** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** 当前请求含顶层图片，或工具续轮、历史回放包含 `read_image` 写入 `tool_result.content[]` 的图片
- **THEN** 每个实际图片块 SHALL 按该模型的图片策略计一次。同模型、同尺寸与同包装下改变 base64 长度不得扩大文本估算。降级为文本时仅计实际出站文本，普通文本块中的类似 base64 字符仍按文本计数

### S-3e8785caa486621a.7b3aa9933b6c9665 软门槛与硬边界

**完整模型请求的发送预算** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** 分别构造 I = W 且符合硬边界、I + R = C，以及 I ≤ W 且 I + R = C + 1 的请求
- **THEN** 第一例可直接发送，第二例按软门槛处理后可在等号处发送。第三例执行容量恢复或报告差额。调整 R 不改变 T

### S-4e152fd57e488f95.107fac7080946a47 工具续轮与群协议暂停后恢复

**完整模型请求的发送预算** · 主规格

- **WHEN** 工具已执行并持久化结果，同一群步骤经现有协议纠错暂停后恢复，内存还持有工具结果、被拒提交及提醒，而组装后的候选超限
- **THEN** 系统 SHALL 以互不重叠的历史前缀与当前步骤消息重建成员可见载荷，按原协议顺序保留各并行调用 ID 的调用与结果，以及仅在内存的纠错内容，各出现一次。合法缩小后重新检查并发送，原用户事件及已执行工具不得重放

### S-4e152fd57e488f95.142ff2ef5bc4061e 工具续轮与群协议暂停后恢复

**完整模型请求的发送预算** · preserve-lossless-agent-history (MODIFIED)

- **WHEN** 工具已执行并持久化结果，同一群步骤经现有协议纠错暂停后恢复，内存还持有工具结果、被拒提交及提醒，而组装后的候选超限
- **THEN** 系统 SHALL 以互不重叠的历史前缀与当前步骤消息重建成员可见载荷，按原协议顺序保留各并行调用 ID、结果及已持久化的纠错内容，各一次。合法缩小后重新检查，原用户事件及已执行工具不得重放

### S-021a3e0efb0c427a.a7bfc3c071b0c479 续轮无法合法缩小

**完整模型请求的发送预算** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** 工具执行后的续轮用尽合法恢复方式，或必需固定开销与 R 已经超窗
- **THEN** 本次续轮发送 0 次主请求，沿用现有步骤失败与回执，记录差额并保留历史及已完成的工具结果

### S-237220950921eca9.d08896cd47fb2585 供应商明确返回上下文过长

**完整模型请求的发送预算** · 主规格

- **WHEN** 本地检查通过且供应商返回明确标识输入上下文超限的错误
- **THEN** 保留原始错误归因。只有能构造符合本地预算、I 严格减小的新载荷才允许一次容量重试，同一载荷不得重发，已完成工具不得再次执行

### S-237220950921eca9.3d44ef3f86f9a271 供应商明确返回上下文过长

**完整模型请求的发送预算** · preserve-lossless-agent-history (MODIFIED)

- **WHEN** 本地检查通过且供应商返回明确标识输入上下文超限的错误
- **THEN** 保留原始错误归因。仅在完整覆盖不变、符合本地预算且输入严格减小时允许一次容量重试。禁止移除二级摘要或原件，禁止重发同一载荷、重做摘要或工具

### S-b263ad28104d158a.6e4d5b3d434ec181 其他供应商错误与结束原因

**完整模型请求的发送预算** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** 只得到一般 HTTP 400、鉴权、配额或限流、网络或流中断，或正常响应以输出达到上限结束
- **THEN** 保留对应错误或结束语义，容量恢复重试次数为零

### S-bc34df6a1a16b7c9.d57fc6d10412bba9 辅助请求有独立预算

**完整模型请求的发送预算** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** 选段、L1 或 L2 请求装入指令、参考与原料后超限
- **THEN** 选段可回退到安全算术边界。摘要可减少可选参考或合法分批。每个新请求均须通过自己的预算，仍无法容纳时保留原有表示。不得递归发起同样超限的辅助请求

### S-45dd81a87f925eac.7a20dd116e24fe7d 同一次认领分别进入成员和群主的一级摘要

**群成员私有摘要在各压缩层级锚定本人身份** · 主规格

- **WHEN** 用户要求分工，小林公开认领修改文件，在自己的私有工具轮次中写入失败，群主只看得到认领
- **THEN** 小林的摘要以 `你[小林]` 记录认领和失败，群主的摘要以“小林”记录公开认领，两份摘要都保留用户的要求，群主的摘要不包含该私有失败

### S-90995981b71af1e1.e25b3bb9cb72ffd6 改名后合并多层摘要

**群成员私有摘要在各压缩层级锚定本人身份** · 主规格

- **WHEN** 小林改名为小岚，另一成员随后使用“小林”作显示名，系统为原成员合并多个已发布节点
- **THEN** 系统按原成员 ID 读取带名的下层节点，经模型重写的新节点以 `你[小岚]` 记录原成员的行动，旧节点保留原名，另一成员的发言仍归其本人

### S-b6bf78eec85ac04e.930253b8f4de4944 摘要来源仅含他人的行为

**群成员私有摘要在各压缩层级锚定本人身份** · 主规格

- **WHEN** 当前成员旁听，全部可见行动均来自用户或其他成员
- **THEN** 摘要按原作者归属记录，不为满足人称格式虚构本人的承诺或动作

### S-26e38c764bc3c518.dd5cc67a4c1e9f8a 叙述与引语里出现同一个标记

**仅在对应成员的行动请求中简化已确认的本人标记** · 主规格

- **WHEN** 已保存的小林摘要为“你[小林]答应修改文件。用户说：‘请保留你[小林]这个写法。’”
- **THEN** 小林行动时读到“你答应修改文件。用户说：‘请保留你[小林]这个写法。’”，数据库和后续合并仍读取完整带名正文

### S-610a0dc4d71fe39a.b9a7afccf2555961 同名成员、恢复和工具续轮使用相同归属规则

**仅在对应成员的行动请求中简化已确认的本人标记** · 主规格

- **WHEN** 两个具有相同显示名的成员分别恢复对话，或发出工具请求后继续行动
- **THEN** 每个请求只读取其本人的私有摘要并简化经确认的本人叙述，实际请求中每个摘要块只有一个标题

### S-a753ebfbdb8b7be0.616cf0b4839d0bed 读到旧摘要或位置元数据损坏

**仅在对应成员的行动请求中简化已确认的本人标记** · 主规格

- **WHEN** 节点满足既有来源完整性要求，但缺少可用的人称元数据，或位置与正文不匹配
- **THEN** 请求保留该节点正文原文，后续合并可按原作用域读取；未通过来源完整性校验的节点仍按既有覆盖回退规则处理

### S-993c4daa335a49cf.3232ff1410643b80 混合旧摘要的拼接及模型合并

**仅在对应成员的行动请求中简化已确认的本人标记** · 主规格

- **WHEN** L2 输入同时包含缺少人称证据的旧正文与不同名字快照的新节点
- **THEN** 旧正文内归属不明的代词保持原样；直接拼接时保留原名并平移每个有效标记的位置，模型合并只可重新表达有归属证据的本人行动

### S-824078caab8acfe0.f93823cce3b46571 英文摘要与结构化开销

**仅在对应成员的行动请求中简化已确认的本人标记** · 主规格

- **WHEN** 英文摘要写入本人片段和字面引语，且模型输出结构化格式使实测 token 增加
- **THEN** 存储与行动分别显示带名和无名的英文第二人称，引语保持原话；取小以实测生成开销决定，行动请求以最终投影计量

### S-8dfb10e51d705255.3844496ea8c379c1 多轮成员压缩与重启

**正式核心的压缩决策与发布确认** · 主规格

- **WHEN** 同一群主和成员的可见历史经多轮折叠后重新打开
- **THEN** 在固定模型输出下，新旧实现的覆盖范围、任务归属和未办事项一致，成员私有内容不跨域，只有本人请求简化已验证的本人标记

### S-4aa1909c1ad63ccd.cc5387436eb889a7 发送边界与完整工具轮

**正式核心的压缩决策与发布确认** · 主规格

- **WHEN** 包含系统提示、工具定义、图片和历史校准的请求触及预算边界
- **THEN** 按原规则判断是否等待与发送，保留保护区，不切开工具轮，不向模型发送超预算请求

### S-8828336ed4eb63df.787236bec534fa0a 提交未获确认

**正式核心的压缩决策与发布确认** · 主规格

- **WHEN** 生成中断、授权投影变化、事务回滚或写入结果无法确认
- **THEN** 不得把未确认结果作为已发布节点继续上卷，保留原始消息并从持久化证据恢复

### S-6a846e855e286207.e6eff8bc4cc4ca85 两级压缩未缩短

**正式核心的压缩决策与发布确认** · 主规格

- **WHEN** L1 或 L2 模型输出与输入成本相等
- **THEN** L1 原样重放，L2 保留子摘要原文及可信的姓名快照，引文中的同形文字仍逐字保留

### S-065c0e16d7a172fc.8d6dc62a30a88a7f 工具续轮被供应商拒绝

**正式核心的压缩决策与发布确认** · 主规格

- **WHEN** 供应商拒绝实际发送的完整请求
- **THEN** 恢复不能重发相同或不更小的请求，不得拆散工具轮或损坏已有合法候选

### S-e197eb0ddede992b.747d7b36f6fccc31 连续追加与保守采用

**发送预算仅复用可证明的连续输入** · 主规格

- **WHEN** 上次 B₀ = 1800，A₀ = 2200，本次追加后 B = 2100
- **THEN** I′ 为 2500，对照期用 2100，启用后用 2500。若上次实际仅 1600，启用后仍用 2100。不得以本次响应修改本次事前记录

### S-ef78114b003f318f.fb73dcbfde45225b 失去连续性

**发送预算仅复用可证明的连续输入** · 主规格

- **WHEN** 摘要替换了原文、工具集改变、发生换模或权限变动、最近调用失败或缺少可信用量、重启丢失比对依据
- **THEN** 重新估算完整输入并标明回退原因，不跳过缺口沿用旧值。下一次以新的已确认请求重新建立依据

### S-29cba684250c6c3a.a3068c14629a7317 触发、等待与容量分别受控

**校准不改变分层压缩规则** · 主规格

- **WHEN** 窗口从 500000 换为 1000000，按默认百分比，原文或连续 L1 分别等于 T 和超过 T 一个 token
- **THEN** T 从 125000 变为 250000，W 从 375000 变为 750000。等于 T 不触发，超过就进入既有折叠流程，单份 L1 也可触发。无条数条件或等待窗口用满的要求

### S-724ba07633d36ac0.9d7ce5e026de2397 校准改变发送判断

**校准不改变分层压缩规则** · 主规格

- **WHEN** B ≤ W 而采用值 I > W 且有可折叠批次，或 I + R 超过 C
- **THEN** 前者按现行规则等待本次折叠并重新核算。后者先合法恢复，仍超限则记录差额并拒发。I = W 时容量允许即可直接发送，I + R = C 时符合硬边界。不得重复执行工具或丢失受保护内容

### S-69471c5aecba95ac.69b1678f0f64d688 回退与外部执行

**校准不改变分层压缩规则** · 主规格

- **WHEN** 某条规则被撤回，或执行器为 Codex、Antigravity
- **THEN** 普通网关恢复本地估算并保留原有证据。外部原生会话始终沿用自身上下文机制，不进入本地分层压缩和校准

### S-a0d70d5c02fd5dc6.238d76e51ae5db56 失败后从断点恢复

**压缩生成按可见分段复用** · 主规格

- **WHEN** 一批分为甲乙丙，甲乙已验证，丙网络失败，随后重启
- **THEN** 甲乙不再出站，只有丙重新发起，整批通过前仍可读取原文

### S-a0d70d5c02fd5dc6.11d18ca88b01e95e 失败后从断点恢复

**压缩生成按可见分段复用** · preserve-lossless-agent-history (MODIFIED)

- **WHEN** 一批分为甲乙丙，甲乙已验证，丙有明确的系统中断且未完成证据，随后重启
- **THEN** 甲乙不再出站，只有丙重新发起，整批通过前仍可读取原文

### S-972231d8e11aa330.ef0c1e47027cf10b 前后台需要同一输入

**压缩生成按可见分段复用** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** 后台已发送，前台新消息到达
- **THEN** 前台可依原预算直发，需等待时共享完成结果，同一份工作最多一个在途生成。显式取消和删除仍有效

### S-439eaec5bce69590.8705557a6401c5bc 变更与不变的输入

**压缩生成按可见分段复用** · 主规格

- **WHEN** 追加新消息、改写旧消息、修改模板或切换成员
- **THEN** 追加不使旧段失效。内容或依赖改变时仅重算受影响部分。不同成员永不共享。已发布有效摘要不因模板更换批量重写

### S-439eaec5bce69590.5a628b74501c4fb3 变更与不变的输入

**压缩生成按可见分段复用** · preserve-lossless-agent-history (MODIFIED)

- **WHEN** 追加新消息、改写旧消息、修改模板或切换成员
- **THEN** 追加只处理新段。修订追加为新事件。已生成来源不得再算，当前不可用的摘要改用可信子层或原文。成员之间不共享私有摘要

### S-a837d8fe97963430.cd0a8858d05a30e5 无收益与截断

**压缩生成按可见分段复用** · 主规格

- **WHEN** 生成结果不短于输入或被截断
- **THEN** 无收益沿用取小规则并避免相同输入再发。截断只能在安全边界拆小后生成，不丢原文，不使用不完整输出

### S-a837d8fe97963430.6a82ad3d0094e6d4 无收益与截断

**压缩生成按可见分段复用** · preserve-lossless-agent-history (MODIFIED)

- **WHEN** 生成结果不短于输入或被截断
- **THEN** 无收益结果仍永久保留并沿用取小规则。截断残文保留且不可发布。只有可证系统原因未完成时才允许续缺段，不得拆分重做已完成部分

### S-41043720fe22181a.735f0e22f8767ccc 同一标识出现在行动和引语

**群摘要使用可校验的 Markdown 成员标识** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** 摘要以确认的本人标识开头，代码块、引语或路径另有同样字符
- **THEN** 仅行动行首生成本人标记，显示名来自成员记录，字面部分保持原样。无本人证据不得生成本人标记

### S-98568b2803d67474.9269fd7f765f1953 个别标识异常

**群摘要使用可校验的 Markdown 成员标识** · 主规格

- **WHEN** 只有某个片段存在错误
- **THEN** 可确定的语法错误在本地修复。需要模型时仅提供问题片段及允许的作者证据，仍不可确认时保留原料，并记录原因和对应尝试

### S-98568b2803d67474.3141d324c2bd6b4d 个别标识异常

**群摘要使用可校验的 Markdown 成员标识** · preserve-lossless-agent-history (MODIFIED)

- **WHEN** 只有某个片段存在错误
- **THEN** 可确定的语法错误仅在本地生成可追溯的显示修正，原件不变。无法确认时保留原料并标明原因，禁止再次请求模型改写。

### S-608da02437ea2206.3652d1eff1ad4db2 整理模型窗口更小

**整理模型与使用方分别预算** · 主规格

- **WHEN** 加入完整原料、整理要求与参考后超出整理模型窗口
- **THEN** 缩减可选参考后仍超限时按安全边界分批。不能拆散工具轮或发布不完整覆盖，不改变使用方压缩百分比和主请求预算

### S-42d0940272bc85f3.4123cd96f912bef5 不同模型对同一输出的计数不同

**整理模型与使用方分别预算** · 主规格

- **WHEN** 生成成本看似变小，但使用方实际投影估算不再缩短
- **THEN** 分别读回两种成本，保留原文或子摘要拼接。不得用另一个模型较小的计数绕过取小者规则

### S-a0d060ca94a416b4.ce607f5623751ac2 跨服务失败或取消

**整理模型与使用方分别预算** · 主规格

- **WHEN** 配置指向的服务失效、身份不符、请求失败或成员取消
- **THEN** 记录可定位阶段，不静默切换目标。失败部分不写为成功摘要，已完成的业务工具不重放，旧摘要保持可读

### S-b7b3689c609cd0af.7076541e1a4189cd 从近期原文变为远期摘要

**保留正文逐次投影且只计一次** · 主规格

- **WHEN** 受保护消息先原样发送，之后由 L1 和 L2 覆盖并重启
- **THEN** 每次主请求该来源都只有一份完整正文，摘要不能代替逐字原文。保留状态随成员恢复，摘要层级、阈值和既有节点不因标记改变

### S-6aa7a487330fce73.b92cbeb58ce4968b 保留块超出预算

**保留正文逐次投影且只计一次** · 主规格

- **WHEN** 必需的原文、固定开销和输出预留已超过窗口
- **THEN** 预检报告差额及可解除的项目，保留原状态并拒绝超预算出站，不静默删减或反复压缩。回查返回的资料计入续轮预算

### S-3a4fb5e34374a7c2.5d2b7bc04b6a9a95 非法类型不阻断发送

**存量压缩阈值在决策前独立规范化** · correct-context-calibration-and-threshold-fallback (ADDED)

- **WHEN** 存量阈值为字符串、小数、越界整数或其他非法类型，另一项合法
- **THEN** 异常项按缺省处理并给出脱敏诊断，批量默认 25%，等待默认 75%。另一项保持原值，不能因该非法值令整次请求在出站前失败

### S-d23ea335e870e023.42ebf69085ef42e9 缺省、边界和新写入

**存量压缩阈值在决策前独立规范化** · correct-context-calibration-and-threshold-fallback (ADDED)

- **WHEN** 存量配置缺省、为合法整数边界，或新写入非法百分比
- **THEN** 缺省正常继承，合法值不被重置。新写入维持原校验，不能把其他无效预算参数或真实调用失败吞掉

### S-35278b4fda8f77ec.0a19b00b2e4ec56f The budget stops dispatch without removing history

**Context budget trigger** · preserve-lossless-agent-history (MODIFIED)

- **WHEN** after folding and roll-up the complete input plus output reserve still exceeds the instance window (`I + R > C`)
- **THEN** preserve complete coverage and stop before dispatch with the shortfall if legal folding and budgeting cannot make it fit. The budget does not change the folding threshold

### S-68926e60128e5059.1f64318f17bd509a Coarsest history cannot fit

**Original conversation retained on disk (immutable)** · preserve-lossless-agent-history (MODIFIED)

- **WHEN** a valid representation including the coarsest summaries cannot fit
- **THEN** nothing is dispatched and the original messages and all summaries remain persisted and re-expandable

### S-f94e32f5924c70b3.d7efc9d531546913 Oversized near tool result

**Near-zone oversized tool_result body elision** · preserve-lossless-agent-history (MODIFIED)

- **WHEN** a kept (verbatim) near tool round has a tool_result body exceeding a size threshold
- **THEN** keep the complete tool round or report capacity failure, never introduce a new elision

### S-ad025e445c3802c9.9ab0cf5ffff59a86 Round structure preserved on replay

**Near-zone oversized tool_result body elision** · preserve-lossless-agent-history (MODIFIED)

- **WHEN** a large or paginated result is replayed
- **THEN** no tool_use/tool_result pair is folded or split, and the message remains valid alternation

### S-a5f2dec3bfd3ca62.1f469c128bb63cfb 仅有网址的历史缺口

**Near-zone oversized tool_result body elision** · preserve-lossless-agent-history (MODIFIED)

- **WHEN** 被裁掉正文的那次工具调用没有 `path` 参数、只有 `url`（例如 `web_fetch`）
- **THEN** 保留已有标记和来源，说明历史正文缺失，不调用网址补造

### S-64f0e3a8beee875f.cdd018723be299f1 超容量保留最早的二级摘要

**压缩取值：取小者，绝不因压不短而丢内容** · preserve-lossless-agent-history (MODIFIED)

- **WHEN** 完整输入与输出预留之和超出模型容量（I + R > C），而这一趟还有二级摘要
- **THEN** SHALL 保留全部覆盖，禁止逐条移出二级摘要。合法恢复不足时不发送并报告差额

### S-cd2c7f24604b7e93.858e33668026c90c 发送失败不删除任何内容

**压缩取值：取小者，绝不因压不短而丢内容** · preserve-lossless-agent-history (MODIFIED)

- **WHEN** 存在二级摘要且容量不足导致请求未发送
- **THEN** `summary_nodes` 里那一行 SHALL 原样还在，它盖住的原文 SHALL 原样还在 `messages` 表里，SHALL NOT 删除任何数据

### S-974139bb8b5ffa25.e0b96f0b99c5d9ce 合法恢复用尽后报告容量不足

**压缩取值：取小者，绝不因压不短而丢内容** · preserve-lossless-agent-history (MODIFIED)

- **WHEN** 首次合法折叠和输出预算调整后仍有 I + R > C
- **THEN** 系统 SHALL 结束该次请求并报告差额，原文和所有层级摘要可查

### S-5ebd9279508149f0.afea8379149fdad6 可信节点前的历史缺口不能重发

**历史摘要升级后按证据恢复** · preserve-lossless-agent-history (MODIFIED)

- **WHEN** 第 1–4 条只有未验证的旧摘要，第 5–6 条已有可信摘要，前段满足现行安全分段与折叠门槛
- **THEN** 前段回退原文并标明旧节点缺证，后段复用，重开前后同段摘要请求均为零

### S-61675ac9c125aed0.deb01c2db2da5752 内容完整但发布失败或不可用

**同一来源每层只生成一次** · preserve-lossless-agent-history (ADDED)

- **WHEN** 摘要未缩短、格式不符、被抢占、晚到、索引失败、依赖变化，或模板、名字、模型、阈值、权限改变
- **THEN** 新增同源同级生成请求为零。保留全部原文、各级输出、证据及依赖，能本地恢复则恢复，不能使用时回退到仍有权的可信子层或原文，缺口不得被掩盖

### S-8811a79e90ad8295.46e35d41bf0e2cf4 明确系统故障且确实未完成

**同一来源每层只生成一次** · preserve-lossless-agent-history (ADDED)

- **WHEN** 系统故障证据与协议终态均表明该单元未生成完整结果且原授权仍有效
- **THEN** 先核对在途任务与已存结果。只允许续做未完成单元，原尝试、残片和原因均保留并与续做关联，不自动无限循环

### S-1088bcab701a3cdd.2bef9245ce13b738 无法判断或用户中止

**同一来源每层只生成一次** · preserve-lossless-agent-history (ADDED)

- **WHEN** 请求已发而远端结果未知、用户取消、旧库缺证、已有完整输出但持久化中断，或仅发现校验失败
- **THEN** 不得将其当作可重做的系统未完成。禁止重新生成，能核实的恢复原件，不能核实的标明缺口

### S-49351a2195652ace.3b9a588bb6d66fb5 并发与重分段

**同一来源每层只生成一次** · preserve-lossless-agent-history (ADDED)

- **WHEN** 前后台并发抢同段，或更新阈值使新候选与已完成来源交叉
- **THEN** 同一作用域同层每个来源最多被一个首次生成消费，已完成部分重发零次。按实际网关尝试验证，不能只数已发布行
