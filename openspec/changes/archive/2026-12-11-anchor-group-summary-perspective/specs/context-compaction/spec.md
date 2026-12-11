## ADDED Requirements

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

## MODIFIED Requirements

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
