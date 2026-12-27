## Why

桌面与移动端界面已通过 `message.query` 实现分页载入，但在 Rust 核心的上下文投影与摘要原文回查路径中，超长会话仍存在全量扫表与全量 JSON 反序列化开销：

1. `rust/core-host/src/native/chat/model/projection.rs` 的 `history_at` 仅支持上界 `limit`（`visibilitySeq`），没有下界 `min_seq`；
2. `rust/core-host/src/native/chat/sources.rs` 在执行 `read_context_source` / 摘要原文定位时调用全量 `history_at`，仅为定位单个摘要区间的若干消息却把整条会话从第一条扫到末尾；
3. `rust/core-host/src/native/chat/fold.rs` 的 `project` 在每轮工具循环与发送时都对整条会话所有历史行反序列化完整 `content`、`tool_calls`、`thinking_json` 与附件注释，即使前段已被有效且未失效的 L1/L2 摘要稳定覆盖。

随着群聊和长任务对话增长到数千条消息，这类每轮全量载入会导致显著的 CPU 与峰值内存占用。

## What Changes

- 在 `rust/core-host/src/native/chat/model/projection.rs` 新增支持精确序号区间的 `history_range(conn, sid, member, min_seq, max_seq)` 与只读轻量元数据查询（仅取规划与证明核对所需字段），供上层按需加载。
- 改造 `rust/core-host/src/native/chat/sources.rs`，使 `read_context_source` / 摘要来源定位仅加载目标摘要覆盖区间 `[start_seq, end_seq]`（并保持既有的严格依赖成员与可见性过滤，绝不把无关区间消息泄漏给调用者）。
- 改造 `rust/core-host/src/native/chat/fold.rs` 的投影载入路径：当会话中已存在经 `source_proof` 核验有效且底层 `history_messages` 修订水位未变的已覆盖前缀摘要时，仅完整反序列化并水合**未被有效摘要覆盖的尾部消息 + `context_retention` 显式保留消息 + 待重算/失效区间消息**；一旦检测到历史修订、摘要失效或缓存未命中，自动无缝回退全量核验。
- 严格保持与既有上下文压缩规则（`TODO.md` R1–R4 纯 token 比例阈值）、无损原件表与模型实际上传上下文的**逐字节等价**。

## Capabilities

### New Capabilities

无。

### Modified Capabilities

- `session-persistence`：明确长会话投影与区间查询可按已验证摘要覆盖边界与序号范围有界载入，减少稳态全量历史常驻开销，同时保持编辑/失效检测语义不变。
- `context-source-recall`：明确摘要来源回查按目标摘要实际覆盖区间有界读取底层消息行，不改变递归依赖过滤、去重与权限边界。

## Impact

- 涉及 `rust/core-host/src/native/chat/model/projection.rs`、`rust/core-host/src/native/chat/sources.rs`、`rust/core-host/src/native/chat/fold.rs` 及对应 Rust 单元/差分基准测试；无需改动 SQLite 表结构，不删除或改写任何原件消息或摘要。
- 用户体验：超长会话在每轮发送、多步工具循环和摘要原文回查时响应更快、内存峰值更低，用户界面、操作步骤与对话结果零变化；发生历史修改或缓存失配时自动无感回退全量路径，不丢数据不报错。
- 适合优先通过 AliasAgent `1.8.2` 开发群（`dev-owner` + `dev-coder` + `dev-reviewer`）完成代码重构、差分等价测试与只读代码审查，再由外部主 Agent 在唯一开发版完成原地构建、真实长会话/摘要验证与独立复审。
