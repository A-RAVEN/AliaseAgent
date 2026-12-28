## Context

1. Web 前端（`web/src/chat/paging.ts`）与移动端已通过 `message.query` 尾锚分页加载聊天界面，不再全量拉取整会话消息。
2. 当前仍存在全会话全量载入的两处核心热点都在 Rust `core-host` 侧：
   - `rust/core-host/src/native/chat/model/projection.rs::history_at`：始终从 `seq > history_after_seq` 扫到 `visibilitySeq`，对每一行解析 `tool_calls`、`thinking_json`、构造完整 `proof` JSON，并对所有行调用 `video::annotate` 与 `recall::revalidate`；
   - `rust/core-host/src/native/chat/recall/sources.rs` 的 4 处全量调用：`read`、`check_upload`（工具结果循环内）、`list`、`validate_nodes`（每轮在 `Projection::check`/`Projection::activate` 被调用多次）。
3. **压缩规则硬约束自检（`TODO.md` R1–R4）**：
   - 本变更**不改动** `compaction_plan.rs` 中的任何触发、合并、停止或窗口百分比阈值计算；
   - 本变更**不引入**任何条数阈值、固定历史窗口上限或绝对 token 截断数；
   - 本变更属于纯粹的**底层读取范围与水合优化**：优化前后的模型投影输出（`Projection.messages`、`retained_ids`、`coveredThrough`、失效重算与 `summary_originals` 篡改拦截）在所有正常与异常场景下均须**逐项完全一致**。

## Goals / Non-Goals

- **Goals**：
  - 在 `projection.rs` 抽取硬边界与可见边界分离的 `history_range`，并让 `recall::revalidate` 兼容切片内对更早摘要的 `read_context_source` 引用复核；
  - 将 `recall/sources.rs` 的 `read`、`check_upload`、`list`、`validate_nodes` 全部切换为按目标摘要实际 `[min_seq, max_seq]` 有界读取；
  - 在 `fold.rs` 稳态投影路径中，基于完整多维度失效指纹缓存已验证前缀规划项、全部 `available: Vec<Node>` 及各节点的 `recall::contribution` `(seal, has_public_text)`，稳态轮次仅完整水合未覆盖尾部消息（`context_retention` 保留消息继续由既有 `fold::visible_pins` 经 `recall::retained` 单独读取），并在前缀存在未选中/空洞 span、进入实际摘要生成或任一指纹变化时无条件回退全量路径；
  - 通过涵盖全部边界的差分测试证明有界路径与全量路径输出完全等价，且稳态轮次水合行数严格等于未覆盖尾部行数。
- **Non-Goals**：
  - 不修改 SQLite schema 版本，不新增后台迁移；
  - 不改动 Web `message.query` 分页协议；
  - 不改变任何摘要生成规则、L1/L2 合并算法或 `source_proof` 算法。

## Decisions

1. **分离 `visibility_limit` 与硬区间 `min_seq`/`max_seq`（`projection.rs::history_range`）**：
   - 签名：底层 `projection::history_range(conn, sid, member, visibility_limit: Option<i64>, min_seq: Option<i64>, max_seq: Option<i64>) -> Result<Vec<Value>, RpcError>`，并在 `model` 侧配套提供 `model::history_range(turn, conn, min_seq: Option<i64>, max_seq: Option<i64>)`（保留 `turn.lease["visibilitySeq"].as_i64()` 以及 `Config::load_from` 检查，在模板禁用 `read_context_source` 时调用 `recall::revalidate(..., false)`）。
   - SQL 保留 `AND (?3 IS NULL OR m.seq <= ?3 OR m.author = ?2)`（`visibility_limit`），**另行**附加硬边界 `AND (?4 IS NULL OR m.seq >= ?4) AND (?5 IS NULL OR m.seq <= ?5)`，确保 `recall/sources.rs` 传入 `max_seq = Some(hi)` 时不会漏扫 `mid` 在 `seq > hi` 的后续自有消息。
   - `history_at(conn, sid, member, limit)` 委托为 `projection::history_range(conn, sid, member, limit, None, None)`，`model::history(turn, conn)` 委托为 `model::history_range(turn, conn, None, None)`，保持既有调用方零破坏。
2. **切片兼容的 `recall::revalidate` 与 `recall/sources.rs` 4 处有界化**：
   - 在 `recall/sources.rs::revalidate` 中，若当前 `rows` 是区间切片、且遇到某条 `read_context_source` 调用引用了落在当前切片之前的摘要节点 `ref_node`（其覆盖上界 `ref_hi < row_seq`，在 `ORDER BY m.seq, m.rowid` 下与 `info.end <= i` 数学等价且严格单调递减无环），则按 `ref_node` 的实际 `[ref_lo, ref_hi]` 调用有界 `projection::history_range(..., visibility_limit, Some(ref_lo), Some(ref_hi))` 完成 `contribution` 校验，绝不因切片而误清洗合法历史回查。
   - 将 `recall/sources.rs` 的 4 处调用全部按目标摘要（及递归子摘要）包围盒 `[min_lo, max_hi]` 有界化（目标集合为空时直接返回，不扫 `messages` 表）：
     - `read` 与 `list`（原调 `projection::history_at(..., None)`）改为调用 `projection::history_range(c, sid, Some(mid), None, Some(min_lo), Some(max_hi))`；
     - `validate_nodes` 与 `check_upload`（原调 `model::history(turn, c)`）改为调用 `model::history_range(turn, c, Some(min_lo), Some(max_hi))`，完整保留 `turn.lease["visibilitySeq"]` 与 `Config::load_from` 清洗逻辑。
3. **完整防陈旧指纹的 `fold.rs` 前缀规划缓存（挂在 `chat::Slot` 生命周期内）**：
   - **归属与隔离**：将前缀缓存保存在会话对应的 `chat::Slot` 中（或按 `(core.root, sid, member_id)` 键控并在 `forget` / `forget_deleted` / 成员变更时同步清除），确保已删会话不常驻且并行单测复用 `sid` 互不串扰。
   - **缓存载荷**：记录 `covered_through_seq`、有效 `occupied_l1_floor`、全部已验证 `available: Vec<Node>`、每个已验证节点预先核对好的 `recall::contribution` 结果 `Option<(seal, has_public_text)>`（供 `fold::render` 直接执行 O(1) 的 `context_sources` 查询/写入而不需前缀完整 `rows`）、前缀极简规划项 `Vec<HistoryPlanItem>`（仅 `seq`、`role`、`has_tools`、`raw_cost`）、`has_media_reads: bool` 及 `has_prefix_recall_calls: bool`。
   - **每次命中前必须核对的完整失效指纹（任一项不匹配或不可判定即无条件回退全量路径）**：
     1. **始终先执行 `summary_originals` 篡改校验**（与 `fold.rs` 现有校验完全一致，篡改必须立即报错 `"摘要与保存的原件不一致，已停止发送"`，绝不放行缓存）；
     2. **`seq <= 0` 或 `seq IS NULL` 护栏**：若该会话存在任何 `seq IS NULL OR seq <= 0` 消息，禁用缓存走全量（对齐 `fold.rs` 原有早退分支）；
     3. **`visibilitySeq` 边界**：要求 `turn.lease["visibilitySeq"]` 为 `None` 或 `>= covered_through_seq`（较早并发 lease 隐藏前缀他人消息时必须回退全量）；
     4. **全量摘要拓扑指纹**：覆盖该 `(sid, member_id)` 下全部 `summary_nodes`（含 `source_proof IS NULL` 失效 L1）、`summary_dependencies` 与 `summary_legacy_ranges` 的有序摘要指纹（涵盖 `fold::load` 读取的全部列：`id`/`level`/`start_seq`/`end_seq`/`covered_min_seq`/`covered_max_seq`/`token_cost`/`summary_prompt_version`/`source_proof`/`summary_json`）；
     5. **前缀消息编辑与删除指纹**：前缀内（`seq <= covered_through_seq`）消息行数 `COUNT(*)`、最大 `seq` 及 `history_messages` 区间最大 `revision`（同时捕获 `UPDATE` 与 `DELETE`）；
     6. **前缀标签内容指纹**：`seq <= covered_through_seq` 关联的 `history_labels(message, label)` 排序哈希（捕获原地 `UPDATE history_labels SET label = ...`）；
     7. **成员与外部参与者身份指纹**：该会话 `group_members(id, name, history_after_seq, legacy_until_seq, removed_at)` 与 `external_participants(id, name, source)` 排序哈希（行数极少 O(members)，覆盖改名、入群边界与历史界变动）；
     8. **回查权限与来源指纹**：记录 `cfg_has_read_context_source: bool`（模板关闭 `read_context_source` 时立即失效）；若 `has_prefix_recall_calls == true`，附加 `context_sources` 关联行指纹；
     9. **媒体读注解指纹**：若 `has_media_reads == true`，附加对应 `gateway_attempts` 状态指纹（`has_media_reads == false` 时零额外开销）。
   - **稳态渲染与回退条件**：
     - 命中指纹后，仅经 `model::history_range(turn, conn, Some(covered_through_seq + 1), None)` 完整水合尾部消息（自动保留 `visibilitySeq` 与 `Config::load_from` 权限检查），与缓存前缀规划项拼接后执行**未修改的** `plan.bands` / `plan.closed` / `plan.tree`。
     - 若规划结果中任意落入 `0..prefix_len` 的 span 满足 `span.node.is_none() || !span.selected(&bands)`（如切大窗口后某旧 L1 未被选中，或前缀中存在未覆盖空洞），**或** `project_inner` 实际进入 LLM 摘要生成（`choices` 非空、存在 `node.is_none() && summary == true` 的新 L1 段、或存在待合并的 L2 `rollup_candidate`；不以复用旧摘要时恒为真的 `shouldCompact` 误判），则自动回退全量加载并刷新缓存。
     - `fold::visible_pins` 继续按既有机制通过 `recall::retained` 独立加载 `context_retention` 保留消息，无需额外按 ID 水合辅助函数。
   - **可观测统计**：在测试可见的结构（如 `ProjectLoadStats { hydrated_rows, cached_prefix_rows, fallback_full }`）记录每次投影的实际水合行数与是否回退，供单测直接断言。

## Risks / Trade-offs

- **指纹漏项导致陈旧投影**：通过上述 9 项完备指纹与“任何不确定条件一律回退全量”原则兜底，并在差分单测中逐项构造对应变异验证必回退。
- **规划阶段仍需前缀轻量项**：缓存仅保存每条已覆盖消息的 4 个标量字段（`seq`/`role`/`has_tools`/`raw_cost`），不含正文、`tool_calls` 或 `thinking` 文本，在数千条消息下内存开销极低且与 `compaction_plan.rs` 100% 兼容。

## Acceptance & User Path

- **用户看到什么**：长会话发送消息、多轮工具调用与摘要原文回查的界面表现与回答内容与优化前完全一致，无新增按钮或配置，长会话稳态轮次后端不再重复全量解析已覆盖历史消息。
- **唯一开发版真实验收路径**：在 `%USERPROFILE%/.aliasagent-dev` 下选取**真实存在有效 L1/L2 摘要**的开发版群（如阶段 A 留存的真实二级摘要群，或新建隔离群经真实网关模型跨过百分比阈值生成真实 L1 摘要），执行新一轮对话并调 `group.view`、`context.history`、`context.retention.list` 及（若可用）`context.source.read` 核对投影、摘要复用与保留消息，截存同窗只读 GUI 截图，全程 `ALERTS=0`，保留原群聊天不删。
- **失败判据**：有界加载与全量加载产生任何投影差异、切片导致合法 `read_context_source` 被误清洗、9 类失效场景任一漏检、改动 R1–R4 压缩阈值规则、或稳态轮次仍全量水合已覆盖前缀，均判整体失败。
