## 1. 实施前审查与准备

- [x] 1.1 启动独立只读子 Agent（`1b73303a`）对本 change 执行前审并逐项修订工件（已修正 `recall/sources.rs` 路径、分离 `visibility_limit` 与硬区间 `min_seq`/`max_seq`、补齐切片兼容的 `recall::revalidate` 与 `recall::handle` 缓存、补全 9 类失效指纹与前缀未选中/空洞/生成回退条件、覆盖 `recall/sources.rs` 全部 4 处调用并收严开发版必须实测含真实 L1/L2 摘要群，已交回 `1b73303a` 复核）。

## 2. 核心实现（优先交由 AliasAgent 开发群执行）

- [x] 2.1 在 `rust/core-host/src/native/chat/model/projection.rs` 抽取 `projection::history_range(conn, sid, member, visibility_limit, min_seq, max_seq)` 与配套 `model::history_range(turn, conn, min_seq, max_seq)`（`history_at` / `model::history` 分别委托实现，保持 `?3` `visibility_limit` 与硬边界 `?4`/`?5` 严格分离并完整保留 `visibilitySeq` 与 `Config::load_from` 权限校验）。
- [x] 2.2 改造 `rust/core-host/src/native/chat/recall/sources.rs`：① 在 `revalidate` 中对切片外引用的更早摘要节点（`ref_hi < row_seq`）采用有界 `projection::history_range` 递归复核，防止合法 `read_context_source` 被误清洗；② 将 `read`/`list` 改为调用 `projection::history_range(..., None, Some(min_lo), Some(max_hi))`，将 `validate_nodes`/`check_upload` 改为调用 `model::history_range(turn, c, Some(min_lo), Some(max_hi))`。
- [x] 2.3 改造 `rust/core-host/src/native/chat/fold.rs`（联动 `chat::Slot` 生命周期与 `core.root` 隔离），实现含完整 9 项失效指纹（`summary_originals` 必查、`seq<=0/NULL`、`visibilitySeq`、`summary_nodes/dependencies/legacy_ranges`、前缀行数/`revision`、`history_labels` 哈希、`group_members/external_participants` 哈希、`cfg_has_read_context_source`/`context_sources`、媒体读 `gateway_attempts`）的轻量前缀规划与 `recall::contribution` 缓存；稳态轮次仅水合未覆盖尾部行（`visible_pins` 继续走既有 `recall::retained`），遇到前缀未选中/空洞 span 或进入实际 LLM 摘要生成时自动回退全量路径，并暴露测试可见的 `ProjectLoadStats`。

## 3. 确定性差分与回归测试

- [x] 3.1 在 Rust 单测中构造 1,000+ 条消息的长会话（含 L1+L2 摘要、`context_retention` 保留消息、多成员可见边界及跨摘要 `read_context_source` 调用），完成全量路径 vs 有界路径差分等价测试，断言：① 投影 `messages`/`retained_ids`/`coveredThrough` 逐项一致且稳态 `hydrated_rows` 严格等于未覆盖尾部行数；② 逐项触发并验证全部失效/回退场景（原地 `UPDATE history_labels`、前缀 `DELETE FROM messages`、`group_members` 改名/改界、`summary_originals` 篡改报错、`visibilitySeq < covered_through`、`seq IS NULL/<=0`、切大窗口使旧 L1 未选中、前缀空洞、切换禁用 `read_context_source`）；③ `recall/sources.rs::read` 仅扫描 `[lo, hi]`（不含 `mid` 在 `seq > hi` 的自有消息）且切片含引用更早摘要的 `read_context_source` 仍正常通过。
- [x] 3.2 运行全量 Rust 6-crate workspace 测试（`cargo test --workspace`）与 `compaction_*` / `fold` / `recall` 专项回归，确认全部通过且 0 警告。

## 4. 唯一开发版真实路径验收与独立复审

- [x] 4.1 原地构建唯一开发版（`E:/Projects/AliasAgent/shell/dist/AliasAgent.Desktop.exe`），在 `%USERPROFILE%/.aliasagent-dev` 下持续监控 stderr `desktop.alert`（须 `ALERTS=0`），选取**真实存在有效 L1/L2 摘要**的开发版群（或新建隔离群经真实网关模型跨过百分比阈值触发真实 L1 摘要），执行新一轮真实网关对话并用官方 CLI 核对 `group.view`、`context.history`、`context.retention.list` 及摘要来源读取，留存同窗只读 GUI 截图并保留原群聊天不删。
- [x] 4.2 同步回归手册（`python scripts/sync_regression_cases.py --check`）、源码检查（`python scripts/check_native_sources.py`）与 `openspec validate bound-long-session-projection-history-load --strict`，由未参与实施的独立子 Agent 完成交付复审并获 `VERDICT: PASS`。
