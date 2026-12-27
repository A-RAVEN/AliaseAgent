## Context

1. Web 前端（`web/src/chat/paging.ts`）与移动端已通过 `message.query` 尾锚分页（`anchor=tail` / `before=prevCursor`）加载聊天界面，不再全量拉取整会话消息。
2. 当前仍存在全会话全量载入的两处核心热点都在 Rust `core-host` 侧：
   - `rust/core-host/src/native/chat/model/projection.rs::history_at`：始终从 `seq > history_after_seq` 扫到 `visibilitySeq`，对每一行解析 `tool_calls`、`thinking_json`、构造完整 `proof` JSON，并对所有行调用 `video::annotate` 与 `recall::revalidate`；
   - `rust/core-host/src/native/chat/sources.rs`：回查单个摘要节点来源时调用全量 `history_at`，把整条会话全部加载到内存后再按 `start_seq..=end_seq` 筛选。
3. **压缩规则硬约束自检（`TODO.md` R1–R4）**：
   - 本变更**不改动** `compaction_plan.rs` 中的任何触发、合并、停止或窗口百分比阈值计算；
   - 本变更**不引入**任何条数阈值、固定历史窗口上限或绝对 token 截断数；
   - 本变更属于纯粹的**底层读取范围与水合优化**：优化前后的模型投影输出（`Projection.messages`、`retained_ids`、`coveredThrough`、失效重算决策）在所有正常与异常场景下均须**逐字节完全一致**。

## Goals / Non-Goals

- **Goals**：
  - 为 `projection.rs` 增加 `seq` 下界/上界范围查询能力 `history_range`，并将 `sources.rs` 的摘要回查改为按目标节点覆盖区间 `[min_seq, max_seq]` 有界读取；
  - 在 `fold.rs` 投影稳态路径中，利用已验证有效摘要的 `source_proof` 与会话消息修订水位（`history_messages` 最大 `revision` / 消息数与最大 `seq`），避免在每轮工具循环中重复完整反序列化已覆盖旧前缀的 `tool_calls`、`thinking_json` 与 `video::annotate`；
  - 通过确定性差分测试证明：对含 1,000+ 条消息、L1+L2 摘要、`context_retention` 保留消息及中途修改历史消息触发 `stale` 失效的长会话，有界加载与全量加载产出**完全一致的投影**，且稳态轮次仅完整水合尾部未覆盖行与保留行。
- **Non-Goals**：
  - 不修改 SQLite schema 版本，不新增后台迁移；
  - 不改动 Web `message.query` 分页协议；
  - 不改变任何摘要生成规则、L1/L2 合并算法或 `source_proof` 算法。

## Decisions

1. **区间有界投影读取（`projection.rs::history_range`）**：
   - 在现有 `history_at(conn, sid, member, limit)` 基础上抽象出 `history_range(conn, sid, member, min_seq: Option<i64>, max_seq: Option<i64>)`，SQL 增加 `AND (?4 IS NULL OR m.seq >= ?4)`，充分利用 `messages(session_id, seq)` 索引。
   - `history_at` 委托为 `history_range(conn, sid, member, None, limit)`，保持全部既有调用方零破坏。
   - 对 `sources.rs` 中基于目标摘要节点 `node`（已知其 `start_seq` / `end_seq` 或递归来源子区间最小/最大 `seq`）的回查路径，改调 `history_range(..., Some(min_seq), Some(max_seq))`，仅扫描相关序号范围，原有递归成员依赖与可见性校验逻辑一字不减。
2. **已覆盖前缀的修订水位校验与惰性水合（`fold.rs`）**：
   - 为每个 `(session_id, member_id)` 在进程内维护轻量只读前缀缓存（无写盘、不持久化、进程重启自然重建），记录：
     - 校验时的 `covered_through_seq`、有效摘要签名集合（各有效节点的 `id` + `source_proof`）、以及该区间内 `history_messages` 最大 `revision` 与 `messages` 计数/最大 `seq` 水位；
     - 该已覆盖前缀内各行的极简规划摘要 `Vec<HistoryPlanItem>`（仅 `seq`、`role`、`has_tools`、`raw_cost`，不保留完整 `content`/`toolCalls`/`thinking` 载荷）。
   - 稳态投影请求进入 `fold::project` 时：
     - 先用 O(1) 索引查询核对 `summary_nodes` 有效摘要集合、`history_messages` 修订水位与 `messages` 前缀行数是否全部未变；
     - 若全部未变且本次无须对已覆盖前缀执行 `stale`/`rebuild`：仅经 `history_range(conn, sid, member, Some(covered_through_seq + 1), visibility_seq)` 完整加载尾部未覆盖消息，并按主键精准补读 `context_retention` 指向的极少数保留消息，与缓存的前缀 `HistoryPlanItem` 拼接后输入完全相同的 `plan.bands` / `plan.closed` / `plan.tree` 与 `render`；
     - 若任一水位变化（例如历史消息被编辑、成员入群边界变化、摘要新增/失效、或 `plan.tree` 触发重算涉及前缀区间）或缓存未命中：立刻无缝走原全量 `model::history` 路径并刷新前缀缓存。
   - **进程内缓存容量边界**：复用 `core-host` 既有会话句柄生命周期（随 `forget_deleted` / 会话删除或成员移除同步失效清理，避免已删会话常驻内存；不引入拍脑袋的条数/消息截断上限）。
3. **可观测的确定性验证**：
   - 在单元测试中注入/统计实际完整水合的消息行数（或直接暴露可测试的 `ProjectLoadStats { hydrated_rows, cached_prefix_rows, fallback_full }`），用 1,000+ 消息长会话断言：
     - 稳态投影与全量投影输出 `Projection` 完全相等；
     - 稳态轮次 `hydrated_rows` 严格等于未覆盖尾部行数 + 保留行数（远小于总消息数）；
     - 编辑已覆盖区间内任意一条消息后，水位检测立刻触发回退全量路径并准确检出 `stale` 摘要；
     - `read_context_source` 仅扫描目标摘要区间的消息行，且两级交错摘要过滤结果与原实现一致。

## Risks / Trade-offs

- **缓存失效遗漏风险**：若某个路径修改了已覆盖区间内消息、标签（`history_labels`）或保留状态（`context_retention`）而未触发缓存失效，可能产出过时投影。缓解：校验条件同时包含 `summary_nodes` 有效集合、`history_messages` 区间最大 `revision`、`history_labels` 计数、`context_retention` 直接实时查库补水合，以及 `forget_deleted` / 成员变更显式清缓存；任何不确定条件一律无条件回退全量路径。
- **内存占用权衡**：前缀缓存仅保存每条已覆盖消息的 4 个标量字段（`seq`/`role`/`has_tools`/`raw_cost`，单行约数十字节），不缓存任何正文、`tool_calls` 或 `thinking` 文本，在数千条消息下内存开销可忽略不计。

## Acceptance & User Path

- **用户看到什么**：长会话发送消息、多轮工具调用与摘要原文回查的界面表现与回答内容与优化前完全一致，无新增按钮或配置，长会话场景下后端不再每轮全量解析历史消息。
- **失败判据**：有界加载与全量加载产生任何投影差异、遗漏 `context_retention` 保留消息、漏检历史编辑导致的摘要失效、改动了 R1–R4 压缩阈值规则、或稳态轮次仍全量水合已覆盖前缀，均判整体失败。
