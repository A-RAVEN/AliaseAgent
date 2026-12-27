## 1. 实施前审查与准备

- [ ] 1.1 启动独立只读子 Agent 对本 change（`proposal.md`、`design.md`、`specs/`、`tasks.md`）对照 `fold.rs`、`projection.rs`、`sources.rs`、`TODO.md` R1–R4 压缩硬约束及主规格执行前审，确认零阈值偏离与零跨变更冲突并修订工件。

## 2. 核心实现（优先交由 AliasAgent 开发群执行）

- [ ] 2.1 在 `rust/core-host/src/native/chat/model/projection.rs` 抽取 `history_range(conn, sid, member, min_seq, max_seq)`（`history_at` 委托实现）及仅按指定消息 ID 水合少量保留消息的辅助查询，保持原 SQL 过滤、作者归属与证明字段语义完全一致。
- [ ] 2.2 改造 `rust/core-host/src/native/chat/sources.rs`，使摘要来源定位与 `read_context_source` 按目标摘要实际来源区间调用 `history_range`，不改变递归来源依赖、成员可见范围与预算边界。
- [ ] 2.3 改造 `rust/core-host/src/native/chat/fold.rs`，引入按 `(session_id, member_id)` 键控且受 `summary_nodes` 有效证明、`history_messages` 修订水位、`history_labels` 与会话/成员删除生命周期约束的轻量前缀规划缓存，稳态轮次仅完整水合未覆盖尾部与 `context_retention` 保留消息，任何水位变更或重算需求自动回退全量路径，并在测试可见的加载统计结构中记录水合行数与回退状态。

## 3. 确定性差分与回归测试

- [ ] 3.1 在 Rust 单测中构造 1,000+ 条消息的长会话（含 L1+L2 摘要、`context_retention` 保留消息与多成员可见边界），完成全量路径 vs 有界路径的差分等价测试，断言：① 投影输出逐项一致；② 稳态轮次水合行数严格等于未覆盖尾部 + 保留行数；③ 历史编辑/标签变动/删除会话后自动回退全量核验并正确识别 `stale`；④ `read_context_source` 仅扫描目标区间且过滤结果与原实现一致。
- [ ] 3.2 运行全量 Rust 6-crate workspace 测试（`cargo test --workspace`）与 `compaction_*` / `fold` / `recall` 专项回归，确认全部通过且 0 警告。

## 4. 唯一开发版真实路径验收与独立复审

- [ ] 4.1 原地构建唯一开发版（`E:/Projects/AliasAgent/shell/dist/AliasAgent.Desktop.exe`），在 `%USERPROFILE%/.aliasagent-dev` 下持续监控 stderr `desktop.alert`（须 `ALERTS=0`），复用既有含真实 L1/L2 摘要的开发版群或新建隔离群经真实网关模型执行多轮对话与 `group.view` / `context.history` 核对，确认投影、摘要复用与保留消息均正常，留存同窗只读 GUI 截图并保留原群聊天不删。
- [ ] 4.2 同步回归手册（`python scripts/sync_regression_cases.py --check`）、源码检查（`python scripts/check_native_sources.py`）与 `openspec validate bound-long-session-projection-history-load --strict`，由未参与实施的独立子 Agent 完成交付复审并获 `VERDICT: PASS`。
