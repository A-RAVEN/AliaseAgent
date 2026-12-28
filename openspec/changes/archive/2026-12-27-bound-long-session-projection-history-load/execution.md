# Stage J2 (`bound-long-session-projection-history-load`) 执行与验收记录

> 仅经官方 CLI / 只读 SQLite 核对原群原件，不另采/复制库，保留全部原群聊天不删。`compaction_plan.rs` 零修改（严格遵守 `TODO.md` R1–R4 压缩比例阈值硬约束）。

## 1. 实施前审查与修订
- 独立前审子 Agent `1b73303a` 首轮提出 8+2 项修订意见（修正 `recall/sources.rs` 路径、分离 `visibility_limit` 与硬区间 `min_seq`/`max_seq`、补齐切片兼容的 `recall::revalidate` 递归复核与 `recall::handle` 缓存、补全 9 类失效指纹与前缀未选中/空洞/实际生成回退条件、覆盖 `recall/sources.rs` 全部 4 处调用并收严开发版必须实测含真实 L1/L2 摘要群），全部修订后复核 **`VERDICT: PASS`**。

## 2. AliasAgent 开发群实施、外审加固与全量单测回归
- 经唯一开发版外部调用者 `92476551-7d34-473d-af25-a3423fda9f28` 打开开发群 `实战·阶段J2 长会话有界投影载入`（`ad53128d-c3e0-4534-9c51-2eb0b446c2f7`，套用 `dev-owner` / `dev-coder` / `dev-reviewer` 预设），由群成员完成 `2.1`–`2.3` 主体实现：
  - `rust/core-host/src/native/chat/model/projection.rs` 与 `model.rs`：新增 `projection::history_range` 与 `model::history_range`，严格分离 `?3`（`visibility_limit` + `OR m.author=?2`）与硬边界 `?4`/`?5`（`min_seq`/`max_seq`）；
  - `rust/core-host/src/native/chat/recall/sources.rs` 与 `recall.rs`：`read`/`list`/`validate_nodes`/`check_upload` 全部切换为按目标包围盒有界读取，`revalidate` 对 `ref_hi < row_seq` 切片外引用执行有界递归复核，并新增 `contribution_summary` 与 `handle_cached`；
  - `rust/core-host/src/native/chat.rs`、`store/sessions.rs` 与 `fold.rs`：在 `chat::Slot` 生命周期内挂接按 `(core.root, member_id)` 隔离的 `Prefix` 缓存（`forget`/`forget_deleted`/成员变更自动清理），实现含 `summary_originals` 必查在内的完整 9 类失效指纹与 `ProjectLoadStats`。
- 外部主 Agent 审计并补强 3 处关键边界：
  1. `fold.rs` `selected_prefix_len` + `digest_through`：缓存仅截留连续已选摘要覆盖的前缀行，同时指纹校验水位覆盖 `max(covered, max_available_node_hi)`，防止缓存未覆盖尾部行或漏检尾部未选摘要区间内的编辑；
  2. `fold.rs` `view.offset > 0` 路径下 `shouldCompact == true` 但无实际新 L1/L2/seam 生成时直接 `settle` 并返回 `baseline`，避免携带全局索引落入切片 `view.rows`；
  3. `recall/sources.rs::bounds` 递归 CTE 限定仅 `L2 -> L1` 下钻（`JOIN summary_nodes p ON p.id=n.id AND p.level=2`），避免 L1 参考依赖向前回溯扩张扫描区间。
- 确定性回归结果：
  - `git diff --stat -- rust/core-host/src/compaction_plan.rs` 为空（零 R1–R4 漂移）；
  - 新增 `fold::tests::bounded_prefix_cache_matches_full_projection_on_long_session_and_all_invalidations`（1,050 条消息、20 个 L1 + 2 个 L2 摘要、`context_retention` 保留消息、多成员 `history_after_seq` 边界、跨摘要 `read_context_source` 调用：断言稳态 `hydrated_rows == 40` / `cached_prefix_rows == 1000` / `fallback_full == false` 且 `messages`/`retained_ids`/`markers` 逐项等于全量路径；追加新尾部后 `hydrated_rows == 41`；逐项验证 `UPDATE history_labels`、`group_members` 改名与 `legacy_until_seq`/`history_after_seq` 变更、`summary_originals` 篡改报错、`visibilitySeq < covered_through`、`seq=0`/`NULL`、切大窗口使 L1 未选中、禁用 `read_context_source`、前缀空洞、前缀 `DELETE FROM messages` 全部正确回退并与全量等价）；
  - 新增 `recall::tests::recall_sources_read_is_bounded_and_preserves_cross_summary_reference`（验证硬 `max_seq` 排除成员在 `seq > hi` 的自有私有消息、切片内跨摘要引用不被误清洗、参考依赖不回扩范围，且源消息被改后清洗结果与 `history_at` 逐项一致）；
  - Rust 6-crate workspace 全量测试 **515 通过 / 0 失败 / 0 警告**（`aliasagent.rs` 20/20、`main.rs` 480/480 [其中 `codex_job_shutdown_timeout_keeps_tail_and_reports_failure` 经 `--test-threads=1` 复核 1/1 通过]、`task_cli` 1/1、`audio-contract` 2/2、`audio-edit` 2/2、`audio-local` 2/2、`music-analysis` 3/3、`music-transcription` 5/5）。

## 3. 唯一开发版真实路径验收（`4.1`）
- 原地重建唯一开发版（`scripts/start_development.ps1 -BuildOnly` → `E:\Projects\AliasAgent\shell\dist\AliasAgent.Desktop.exe`，`%USERPROFILE%\.aliasagent-dev`，持续监控 stderr `desktop.alert`，全程 `ALERTS=0`）。
- 选取含**真实有效 L2 + L1 摘要**的开发版网关群 `阶段A·真实二级压缩与重启复用·DeepSeek`（`sessionId=a517eb00-7058-4c36-bafc-809a03ea560c`，成员 `林` `14202af1-fe99-4edf-a5a6-7a5fa116219c`，模板 `阶段A·二级压缩实测·DeepSeek`，含 4 条 L1 摘要 `3469..3479` 与 1 条 L2 摘要 `3469..3476`）：
  - **轮前有界回查**：`context.retention.list` 返回 `items=0, sources=2`（L2 `bd23b7f0-892d-425f-99b1-2f183538f11f` `3469..3476`、L1 `6b73f93c-4dde-443b-966f-ad505f8afdca` `3477..3479`）；`context.source.read` 实读 L2 返回 `historical=True, items=4, truncated=True`，实读 L1 返回 `historical=True, items=2, truncated=False`；
  - **真实网关连续两轮对话**：第 1 轮（`seq=4156` → 回复 `seq=4157`，冷启动全量加载并建立 L2+L1 前缀缓存，准确复述前文压缩主题）与第 2 轮（`seq=4158` → 回复 `seq=4159` `J2-CACHE-OK`，命中稳态缓存前缀仅水合新尾行）；
  - **轮后官方 CLI 读回核验**：`group.view` 证实快照同时保留 L2（`层级2`）与 L1（`更早上下文(压缩xN,非用户发言)`）摘要并包含 `J2-CACHE-OK`；`context.history` 返回 `events=8, gap=null, unresolved=0`；`context.retention.list` 与 `context.source.read` 再次实读 L2 `bd23b7f0...` 正常返回；
  - **同窗只读 GUI 截图**：`build/history-review/stage-j2-dev-accept.png`（`2578×1558`，254,753 字节），确认窗口标题为 `AliasAgent 开发版`、主屏完整显示群 `阶段A·真实二级压缩与重启复用·DeepSeek` 及第 1/2 轮真实回复 `J2-CACHE-OK`；
  - 原群聊天全部保留，本组开发版进程已通过 `--exit-stdin` 礼停（`ALERTS=0`）并释放端口 `16706`。

## 4. 独立后审（`4.2`）
- 独立后审子 Agent `be891aeb` 核查全部 Rust diff 与 `compaction_plan.rs` 零漂移、复跑新增两条核心测试（0 警告、2/2 通过）、只读核查 `%USERPROFILE%\.aliasagent-dev\aliasagent.db` 原群 `a517eb00` 的 L2+L1 摘要节点与 `summary_originals`、`context_sources`、`seq=4156..4159`、`gateway_attempts`（`cc9633fd`/`51925229`）及 LZ4 `request` 原件 SHA-256（`digest_ok=True`）、亲眼核查实窗截图 `build/history-review/stage-j2-dev-accept.png` 及静态校验，返回 **`VERDICT: PASS`**。
