> **执行纪律（用户 2026-12-29 明确裁定）**：本 change 全部任务均由主 Agent 直接实施与验收，**严禁外派给 AliasAgent 开发群**。在真实同群实测证明缓存命中率 ≥ 90% 且 L1 压缩稳定落盘前，暂停所有 AliasAgent 开发群委派。

## 1. 静态前缀 / 尾部增量架构改造（根治 KV Cache 击穿）

- [ ] 1.1 `[主 Agent：禁止外派给 AliasAgent]` 重构 `rust/core-host/src/native/chat/{work.rs, work/surface.rs, participation.rs, model.rs, model/group_prompts.rs, fold.rs}`：
  - 将 `work::configure` 注入 `system` 的动态 `当前工作（数据）：{jobs}`（彻底清除 `operations` 计数器及他人动态工作行）、`participation::roster`（含 `waking(turn)`）、`group_prompts::round` 的 `forced` 跨轮变动句、`work/surface.rs` 的单人 `direct`/`published_here`/`running` 动态系统句全部迁出 `system` 前缀，统一改为回合尾部 `user` 引导消息或 `tool_result` 承载；
  - 严格对齐 `proof::remember(turn, &jobs)`：仅在回合入口向模型实际注入初始工作快照、`group_work(action="list")` 返回或本步提交工作状态转换时更新 `turn.review_versions`（不在后续工具步静默更新），并确保外部执行器 `cfg.external()` 路径（`model.rs`）同样获得初始工作快照、外部参与者名单与 `proof::remember`；
  - 将 `group_work`（`action.enum`/`properties`/基础 `description`）与 `group_route`（`continueWork` 字符串字段）改为按成员静态角色/能力固定的 schema，不再随他人 `open`/`proposed`/`active` 状态或 `published_here` 抖动；统一单人自动直接工作 Step 1→2 的工具描述前缀，消除单人群第 2 步缓存击穿；
  - 保留成员本人授权态跃迁（空闲 ↔ 认领工作）对 `defs` 的单次切换（维持 F2 `unlockedTools`、I2 受锁能力披露与 `dispatch::constrain` 混批纠错），并在 `model.rs` 工具热循环每步照常刷新实时撤权/恢复/`dispatch::pending` 状态，同时仅在 MCP 绑定哈希实际变动时刷新 `candidates`，确保同一活跃工作内连续工具调用的 `(tools, system)` 100% 逐字节不变。
- [ ] 1.2 `[主 Agent：禁止外派给 AliasAgent]` 在 `sidecar/include/sidecar_api.h`、`sidecar/src/{sidecar_api.cpp, model_gateway.h, model_gateway.cpp}`、`sidecar/test/http_client_test.cpp` 与 `rust/core-host/src/gateway.rs`、`native/chat/{model.rs, model/media.rs}` 增加向后兼容的可选 `set_gateway_user_id`：
  - C++ 侧校验 `[a-zA-Z0-9\-_]` 且 ≤ 512 字节（空值或非法值回退 `"aliasagent"`），并在 `ExecuteCleanup` 重置；
  - Rust 侧通过既有 `GetProcAddress` 可选解析该符号（旧 `sidecar.dll` 缺符号时静默回退），按 `profile + session_id + member_id` 稳定派生 `aliasagent-<24位hex>`，同步更新 `media.rs::wire_size` 计入实际 `user_id` 长度。

## 2. 前缀不变量、`/v1/messages` 无歧义校准、实时缓存观测与雪崩保护

- [ ] 2.1 `[主 Agent：禁止外派给 AliasAgent]` 扩展 `rust/core-host/src/native/chat/{usage.rs, usage/forecast.rs}`：
  - 在 `gateway_attempts` 记录持久化 `prefixHash`、`prefixChanged`、`prefixChangeReason` 与 `cacheMetrics`（未上报任何缓存字段的本地/非缓存模型记 `cacheReadInputTokens = null`、`cacheHitRatio = null`，绝不填 `0.0`）；
  - 为 `usage::confirmed` 新增版本化规则 `messages.exclusive_proven.v1`：条件 A（`protocol == "messages" && cache_read_input_tokens > 0 && input_tokens < cache_read_input_tokens`）单次数学自证互斥，条件 B 按 `(provider_id, credential_revision, normalized_base_url, model, protocol)` 键控的进程内已证互斥（配合本地估算合理比例界 `0.25x..4.0x`），恢复 `actualInputTokens` 落账与影子校准；冷启动首笔零缓存未知代理继续保守保留 `unverified_split`。
- [ ] 2.2 `[主 Agent：禁止外派给 AliasAgent]` 在 `rust/core-host/src/native/chat/{group.rs, ledger.rs, model.rs}`、`bin/aliasagent/dev_group.rs` 与 `web/src/{components/ContextRing.tsx, chat/userError.ts, group/GroupView.tsx}` 补齐实时缓存观测、诊断与雪崩保护：
  - 在 `group.task.get`（直接聚合 `gateway_attempts` 提供运行中与终态顶层 `metering`，遵守 `publicOnly: true` 隐私边界）、`context.usage.list` 与 `dev-group status|summary` 输出 `uncached_input_tokens`、`cache_read_input_tokens`、`cache_creation_input_tokens`、`cache_hit_ratio`、`prefix_changes` 与 `cacheAnomaly`；
  - 在 `model::execute` 工具循环中实现基于模型窗口比例派生的缓存雪崩告警（仅统计上报缓存字段或意外 `prefixChanged` 的请求，非缓存本地模型完全免疫；连续 3 次大上下文低命中即记 `cacheAnomaly`）与可恢复保护中止（累计未命中输入 > `window × 30` 且整体命中率 < 30% 时以 `reasonCode = "cache_miss_storm_stopped"` 可控中止并在 `userError.ts` 清晰提示，绝不关闭压缩）；
  - 更新 `ContextRing.tsx` 将 `'messages.exclusive_proven.v1'` 映射为 `'含缓存分项'` 并在既有成员上下文诊断区展示缓存命中率与压缩失败诊断（不新增顶层菜单或噪音控件）。

## 3. 多成员群聊 L1/L2 压缩并发落盘修复、内置压缩说话人修复与失败可见化

- [ ] 3.1 `[主 Agent：禁止外派给 AliasAgent]` 修复 `rust/core-host/src/native/chat.rs`、`fold.rs`、`fold/checkpoint.rs` 与 `store/sessions.rs`：
  - 修复 `Turn::fold_when_idle`（及 `background == true` 路径）清空陈旧 `turn.lease["visibilitySeq"] = Value::Null`，确保回合结束后的后台压缩能完整纳入 `seq > old_visibilitySeq` 的私有工具消息；
  - 在 `fold::project_inner` 对有界 `visibilitySeq = Some(limit)` 精确拆分：全量 `view.history` 跑 `plan.bands` / `plan.closed`，仅 `&view.history[..settled_end]`（`seq <= limit`）跑 `plan.tree(generate = true)`，再把 `settled_end..len` 拼回 verbatim 尾部（`compaction_plan.rs` 零修改，100% 守住 R1–R4），彻底消除群聊并发 `摘要覆盖范围已变更`；
  - 完整保留 Stage A `summary_inputs` 排他性不变量（不放宽禁重跑、保留零费用 `compaction_parts` 本地复用），同时对历史遗留不可发布预留记录在规划阶段避免重复排入必拒尝试，并在 `group.view` 暴露 `compactionLastError` 等失败诊断。
- [ ] 3.2 `[主 Agent：禁止外派给 AliasAgent]` 修复 `rust/core-host/src/native/chat/fold/{summaries.rs, speakers.rs}` 与 `fold.rs::first_marker_kind`：
  - 移除 `summaries.rs` 中 `matches!(cfg.compaction, Ok(Some(_)))` 限制并加固 `Speakers::instructions()`，确保内置默认压缩（`Ok(None)`）与自定义压缩在批次无本人发言（`"A"` 不在 `authors.names`）时均禁止输出 `- <@A>`，根治 `代码审查员` `ord=4774` 式 `invalid_summary_speaker` / `unsafe_tag`；
  - 修正 `first_marker_kind` 诊断精度（区分合法 `<@A>` 与真正触发拒绝的标记或 `empty_action`），守住防串人/防伪造安全底线。

## 4. 确定性测试、文档同步与全仓工程门禁

- [ ] 4.1 `[主 Agent：禁止外派给 AliasAgent]` 编写完整确定性单测与集成测试（覆盖 Rust、C++ Sidecar、Web）：
  - 多成员并发群内连续 10 步工具调用（含认领前→认领后 `unlockedTools` 切换、随后连续 `read_file`/`edit_file`/`run_command` 及同群他人并发新建/修改/完成工作），强断言认领后每步 `system`、`tools` 与历史前缀 `messages[0..k]` 逐字节一致且 `prefixChanged == false`；
  - 单人自动直接工作（`auto == true`）Step 1→2 前缀逐字节稳定测试；
  - 移除 `system` `jobs` 后的 `group_route(continueWork)` 成功与 `work_version_changed` 乐观并发拒绝测试，以及外部执行器（`cfg.external()`）仍能收到工作快照与外部参与者名单测试；
  - `usage.rs` `messages.exclusive_proven.v1` 条件 A/B 与冷启动负例（仍保守 `unverified_split`）、无缓存字段本地模型（`cacheHitRatio == null`）免疫 `cacheAnomaly`/`cache_miss_storm_stopped` 测试、运行中 `group.task.get`（含 `publicOnly: true` 边界）与 `dev-group status|summary` 缓存/前缀聚合测试；
  - `fold.rs` 多成员并发写入（本人 `seq > visibilitySeq` + 他人并发公开消息）下 L1 切分与 `publish()` 一次落盘、`Turn::fold_when_idle` 清空 `visibilitySeq` 压缩 `seq > old_visibilitySeq` 工具轮、Stage A `summary_inputs` 排他性不回归、内置默认压缩零本人发言批次（`summaries.rs`）通过校验测试；
  - C++ Catch2 `set_gateway_user_id` 合法/非法回退与 `ExecuteCleanup` 重置测试；Web `ContextRing.tsx`（`'messages.exclusive_proven.v1'`）与 `userError.ts`（`cache_miss_storm_stopped`）Vitest 测试；同步更新 `Docs/user-guide/{external-dev-workflow.md, troubleshooting.md}` 与 `Docs/Regression/`。
- [ ] 4.2 `[主 Agent：禁止外派给 AliasAgent]` 原地构建 C++ Release `sidecar.dll`（`scripts/rebuild_sidecar.ps1`）、运行 Catch2 全量（`~[live]`）、Rust 6-crate `cargo test --workspace`（含真 `sidecar.dll` 网关测试）、Web `tsc --noEmit && npm run build && npm test`，并运行 `openspec validate fix-group-kv-cache-and-compaction-reliability --strict`、`python scripts/sync_regression_cases.py`、`python scripts/sync_regression_cases.py --check` 与 `python scripts/check_native_sources.py` 全部通过（0 警告、`compaction_plan.rs` 零修改、保护边界零越界、零 `mcp-server`）。

## 5. 唯一开发版真实同群闭环验收、独立后审与归档

- [ ] 5.1 `[主 Agent：禁止外派给 AliasAgent]` 原地更新唯一开发版 `sidecar.dll`、`aliasagent-core.exe`、`aliasagent.exe` 与 `web/dist`，在实时 stderr 监听（`DEV_ALERTS=0`）下可见启动 `E:/Projects/AliasAgent/shell/dist/AliasAgent.Desktop.exe --profile dev`（不动日常正式版、不删开发版聊天），使用已获准网关模型在**同一个多成员群**内执行受控多步工具调用 + 并发工作状态变更 + 触发 L1 压缩落盘：
  - 经 `context.usage.list`、`group.task.get`、`group.view` 与 `context.history(view="summaries")` 核对真实原件，验证：
    1. 认领后连续工具调用 `prefixChanged == false` 且真实 `cache_read_input_tokens` 命中率 **≥ 90%**；
    2. 全部命中条件 A（`cache_read > 0 && input < cache_read`）及同 `(provider_id, credential_revision, base_url, model, protocol)` 后续请求均经 `messages.exclusive_proven.v1` 确认 `actualInputTokens`（进程冷启动首笔 `cache_read == 0` 仍按规格保留 `unverified_split`）；
    3. L1 摘要在多成员并发下成功写入 `summary_nodes` 并在下一轮投影中真实缩减输入、无 `摘要覆盖范围已变更` 与无本人发言误报 `unsafe_tag`；
  - 取得唯一开发版实窗只读截屏 `build/history-review/stage-n-cache-compaction-accept.png`，经 `core.shutdown` 优雅退出并核实端口 `16706` 释放。（若当时 `magpie` 仍为 `HTTP 402` 且无其他获准网关，须如实记录外部阻塞，不得用本地小模型替代或提前归档。）
- [ ] 5.2 `[主 Agent：禁止外派给 AliasAgent]` 编写 `execution.md`（记录全部原件定位、前后对比数据、截屏与限制），派未参与实施的独立后审子 Agent 逐项复核，修复全部问题并获得 `VERDICT: PASS` 后执行 `openspec archive`，同步更新 `Docs/RoadMap.md`、`TODO.md` 及解除「暂停派发 AliasAgent 开发群」限制。
