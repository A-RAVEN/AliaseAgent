## Why

桌面与移动端界面已通过 `message.query` 实现分页载入，但在 Rust 核心的上下文投影与摘要原文回查路径中，超长会话仍存在全量扫表与全量 JSON 反序列化开销：

1. `rust/core-host/src/native/chat/model/projection.rs` 的 `history_at` 仅支持带 `OR m.author = ?2` 语义的可见上界 `visibility_limit`，没有硬性序号下界 `min_seq` 与硬性序号上界 `max_seq`；
2. `rust/core-host/src/native/chat/recall/sources.rs` 中的 4 处路径（`read`、`check_upload`、`list`、`validate_nodes`）均调用全量 `history_at`，仅为定位/复核局部摘要区间却把整条会话从第一条扫到末尾（其中 `validate_nodes` 每轮调用多次、`check_upload` 在工具结果循环内调用）；
3. `rust/core-host/src/native/chat/fold.rs` 的 `project` 在每轮工具循环与发送时都对整条会话所有历史行反序列化完整 `content`、`tool_calls`、`thinking_json` 与附件注释，即使前段已被有效且未失效的 L1/L2 摘要稳定覆盖。

随着群聊和长任务对话增长到数千条消息，这类每轮全量载入会导致显著的 CPU 与峰值内存占用。

## What Changes

- 在 `rust/core-host/src/native/chat/model/projection.rs` 抽取 `history_range(conn, sid, member, visibility_limit, min_seq, max_seq)`，严格分离 `visibility_limit`（保留 `OR m.author = ?2`）与硬性序号范围 `min_seq`/`max_seq`，并在 `recall::revalidate` 中支持对引用更早摘要的 `read_context_source` 调用按递归有界区间复核，避免切片下误判失效。
- 改造 `rust/core-host/src/native/chat/recall/sources.rs` 的 `read`、`check_upload`、`list`、`validate_nodes` 4 处调用，按目标摘要（及递归子摘要）的实际 `[min_seq, max_seq]` 区间调用 `history_range`，不改变递归依赖过滤、去重与权限边界。
- 改造 `rust/core-host/src/native/chat/fold.rs` 的投影载入路径：在 `chat::Slot` 生命周期内维护按 `(core.root, session_id, member_id)` 隔离的轻量已验证前缀缓存（保存前缀极简规划项、全部已验证 `available: Vec<Node>` 及各节点的 `recall::contribution` `(seal, has_public_text)` 结果）；每次投影均先执行 `summary_originals` 篡改校验与完整多维度指纹校验（覆盖 `summary_nodes`/`summary_dependencies`/`summary_legacy_ranges`、前缀行数与 `seq <= 0 / NULL` 检测、`history_messages` 最大修订号、`visibilitySeq >= covered_through_seq`、`history_labels` 内容指纹、`group_members`/`external_participants` 快照、`cfg` 含 `read_context_source` 状态与 `context_sources`/`gateway_attempts` 媒体读状态）；稳态轮次仅完整水合未覆盖尾部消息（`context_retention` 保留消息继续由 `visible_pins` 经 `recall::retained` 单独读取），遇到任何指纹变动、前缀未选中/空洞 span 或进入实际 LLM 摘要生成路径时无缝回退全量核验。
- 严格保持与既有上下文压缩规则（`TODO.md` R1–R4 纯 token 比例阈值）、无损原件表与模型实际上传上下文的**逐字节等价**。

## Capabilities

### New Capabilities

无。

### Modified Capabilities

- `session-persistence`：明确长会话投影可按已验证摘要边界与完整修订指纹有界载入尾部行，减少稳态全量历史常驻开销，同时保持所有编辑/篡改/失效检测语义不变。
- `context-source-recall`：明确摘要来源回查与校验按目标摘要实际覆盖区间有界读取底层消息行，并兼容切片内跨摘要引用复核。

## Impact

- 涉及 `rust/core-host/src/native/chat/model/projection.rs`、`rust/core-host/src/native/chat/recall/sources.rs`、`rust/core-host/src/native/chat/fold.rs`（及 `chat::Slot` 生命周期联动）与对应 Rust 单元/差分测试；无需改动 SQLite 表结构，不删除或改写任何原件消息或摘要。
- 用户体验：超长会话在每轮发送、多步工具循环和摘要原文回查时响应更快、内存峰值更低，用户界面、操作步骤与对话结果零变化；发生历史修改、权限变化或缓存失配时自动无感回退全量路径，不丢数据不报错。
- 适合优先通过 AliasAgent `1.8.2` 开发群（`dev-owner` + `dev-coder` + `dev-reviewer`）完成代码重构、差分等价测试与只读代码审查，再由外部主 Agent 在唯一开发版完成原地构建、含真实 L1/L2 摘要群的实测验收与独立复审。
