# Design — `fix-group-kv-cache-and-compaction-reliability`

## Context

2026-12-29 实测群 `b8f33007-2976-456a-926b-d6d944d8487b` 的真实上下文与用量日志暴露出三条相互放大的链路问题：
1. **前缀每步抖动击穿 KV Cache**：`model.rs` 每次工具循环重建 `system` 与 `defs`，其中 `work::configure` 把含自增 `operations` 计数器的活体 `jobs` JSON 写入 `system` 第 340 字符，`work::surface` 随同群他人工作状态改写 `group_work`/`group_route` schema 与描述（并在单人自动直接工作 Step 1→2 之间反转 `system` 与工具描述），`participation::roster` / `group_prompts::round` 在 `system` 写入每步/跨轮动态片段。结果编码员 366 次请求缓存命中率仅 **2.8%**（1.255 亿全价未命中输入）。
2. **`usage.rs` 拒绝所有标准 `/v1/messages` 分拆计量且观测断层**：`confirmed()` 对 `messages.split.v1` 强制要求额外存在 `prompt_tokens` 或 `prompt_cache_hit_tokens`，导致 `magpie` 604/604 请求全为 `unverified_split`、`actualInputTokens = null`，估算器持续低估 30–44%；`group.task.get` 无运行中顶层 `metering`，`dev-group status|summary` 亦未透出缓存命中率与前缀变化。
3. **群聊并发下 L1 摘要 `publish()` 必败 + 内置压缩说话人提示缺陷**：批次切分包含了 `seq > visibilitySeq` 的本人私有工具消息，而 `fold::publish` 清空 `visibilitySeq` 重查全群历史，卷入其他成员在 `(visibilitySeq, hi]` 并发写入的公开消息，必报 `摘要覆盖范围已变更`；`Turn::fold_when_idle` 后台压缩也未清空陈旧 `visibilitySeq`；此外 `fold/summaries.rs` 的 `matches!(cfg.compaction, Ok(Some(_)))` 漏掉了内置默认压缩（`Ok(None)`），导致无本人发言的批次仍要求模型输出 `- <@A>` 触发 `unsafe_tag` / `invalid_summary_speaker`。

## Goals / Non-Goals

- **Goals**：
  1. 在同一多成员活跃工作或单人自动工作内，连续任意次工具调用以及同群其他成员并发发布/认领/完成工作时，当前成员出站请求的 `tools`、`system` 与历史前缀 `messages[0..k]` **100% 逐字节不变**（`prefixChanged == false`）。
  2. 保持阶段 F2 `unlockedTools`、阶段 I1/I3 `dispatch::constrain` 纠错、阶段 I2 受锁能力披露、乐观并发版本核验（`proof::remember` / `work_version_changed`）、每步实时撤权核验与外部执行器（`cfg.external()`）工作上下文均零回退。
  3. 恢复标准 `/v1/messages` 无歧义互斥分拆的真实输入确认与影子校准，在 `group.task.get`（运行中及终态）、`context.usage.list`、`dev-group status|summary` 与 Web 诊断区清晰呈现缓存指标，对缓存雪崩主动告警与可控保护（且对无缓存字段的本地模型零误报）。
  4. 根治多成员群聊 `visibilitySeq` 与 `publish()` 范围证明冲突及内置压缩无本人发言说话人缺陷，确保有效 L1/L2 摘要一次落盘并在下轮真正缩减上下文，同时严格遵守 `TODO.md` R1–R4 与 Stage A `summary_inputs` 排他性铁律。
- **Non-Goals**：
  - 不改动 `compaction_plan.rs` 的 R1–R4 百分比派生模型（绝不引入条数门槛或写死的绝对 token 上限，也不引入 `Docs/rejected-approaches.md` #22 否决的“停摆压缩护栏”）；
  - 不放宽 Stage A `summary_inputs` 排他性不变量（不重复摘要已预留区间）；
  - 不修改外部 harness（Codex / Antigravity）底层协议或 MCP 客户端能力；
  - 不通过“每批换新群”等人工规避流程掩盖长群聊问题；
  - 不外派给 AliasAgent 开发群执行本 change 的任何任务。

---

## Decisions

### Decision 1 — 静态前缀 / 尾部增量（Static Prefix / Dynamic Suffix）架构与完整性守卫

- **原则**：凡是会随工具调用、单步状态或同群其他成员活动而变化的数据，**严禁写入 `system` 或改写已有 `tools` schema**；必须统一以**尾部增量**（回合入口 `user` 引导消息或 `tool_result`）表达，或由模型按需调用只读 `group_work(action="list")` 查询。
- **`system` 静态化（覆盖全部 5 类隐藏前缀变动源）**：
  1. `work::configure`（[work.rs](file:///e:/Projects/AliasAgent/rust/core-host/src/native/chat/work.rs)）**不再**将 `\n当前工作（数据）：{jobs}`（含 `operations` 计数器与他人工作状态）拼进 `system`；仅保留静态协作说明（如外部群主角色声明）；
  2. `participation::roster`（[participation.rs](file:///e:/Projects/AliasAgent/rust/core-host/src/native/chat/participation.rs)）移出 `system`；同时移除 `participation::roster` 中向 `system` 追加的 `waking(turn)` 提示（该提示已在 `fold.rs` 尾部 `user` 引导消息处存在，无需在 `system` 重复导致跨轮失效）；
  3. `model/group_prompts.rs::round` 中的 `forced` 差异提示不再改写 `system` 前缀，改为静态统一群规（`forced` 要求放入回合尾部 `user` 引导消息）；
  4. `work/surface.rs` 移除三处向 `system` 动态拼接的瞬态语句：
     - 单人自动直接工作 `if direct { system.push_str("\n可直接使用当前工具，系统自动记录工作。"); }` → 移至静态单人协作说明或尾部引导，且自动工作 Step 1→2 保持工具描述前缀一致，消除单人自动工作第 2 步 100% 缓存击穿；
     - `published_here` 后的 `\n本步骤已发布工作，同一步不能认领...` → 改由 `group_work(publish)` 的 `tool_result` 返回（并同步更新 `model.rs` 相关测试）；
     - `if running { system.push_str("\n后台作业仍在运行，完成后会通知你。"); }` → 改为尾部附注（与 `group::attach_notices` 同位）。
  5. **回合尾部工作快照与 `proof::remember` 同步（解决 BLOCKER-3）**：
     - 将精简后的初始工作清单（显式剔除 `operations`、`executionId`、`updatedAt`、`acceptance`、`historicalTargets`）与 `participation::roster` 统一在**回合入口**注入到末尾 `user` 引导消息（`fold.rs` 尾部 `finish` 处），且**仅在向模型实际展示该工作快照时调用 `proof::remember(turn, &jobs)`**（以及在 `group_work(action="list")` 返回和本步提交工作变更时更新 `proof::remember`），**绝不**在后续工具循环中对模型未看见的新版本静默推进 `turn.review_versions`，从而同时保证 `group_route(continueWork)` 正常可用且 `work_version_changed` 乐观并发检查完整生效；
     - 对绕过 `fold::project` 的外部执行器路径（`model.rs` `if cfg.external()`），显式保留初始工作快照 + `participation::roster` 投递与 `proof::remember(turn, &jobs)`，确保 Codex / Antigravity 成员不丢失工作与外部参与者信息。
- **`tools`（`defs`）稳定化与实时权限核验**：
  - `group_work` 的 `action.enum`、`properties` 与基础 `description` 改为按**静态角色（群主 / 普通成员）**固定；受锁能力披露（F2/I2/J1 的 `needs_work` 列表）仅依据该成员的静态模板/策略/`delegated_by` 与自身是否持有活跃工作计算，**不再**引用他人动态状态（如 `actions.contains(&"claim")` 或 `published_here`）；
  - `group_route` 的 `continueWork` 不再把活体工作 ID 列表塞进 `enum`（改为 `{"type":"string","description":"可选，安排原负责人继续执行的工作编号。只选接话成员不授予执行权限。"}`，服务端 `handoff` 继续按现行规则严格校验编号、归属、版本与 `work_version_changed`）；
  - `work::surface` 保留本人授权态跃迁（`idle` ↔ `active_work` / `unknown_recovery`）对业务工具目录的单次切换（完整保留 F2 `unlockedTools` 契约）；单人自动直接工作在 Step 1（`auto == true`）与 Step 2（`has_work && automated`）输出完全一致的工具描述；
  - **热循环实时授权与 `dispatch::constrain` 守卫（解决 BLOCKER-4）**：`model.rs` 每轮工具循环**照常**刷新实时授权态（`turn.work_execution`、`turn.dispatch` 标志、`outcome_unknown`、实时撤权、`work::dispatch::pending(turn)` 与 `recovery::closing`）并执行 `dispatch::constrain`（确保撤权拦截与 Stage I1/I3 混批纠正零回归），但因为输出端 `(system, defs)` 已彻底静态化（去除 `operations`、他人工作状态、单人 `auto` 翻转与动态 `enum`），同一活跃工作内连续任意步工具调用自然产出 **100% 逐字节相同的 `(system, defs)`**；`mcp::refresh` 仅在 MCP 绑定版本/列表哈希确实变化时才重建 `candidates`。

### Decision 2 — `sidecar` 按会话与成员隔离 `metadata.user_id`

- 在 `sidecar/include/sidecar_api.h`、`sidecar/src/sidecar_api.cpp`、`sidecar/src/model_gateway.h` 与 `sidecar/src/model_gateway.cpp` 新增可选 C ABI：`SIDECAR_API void set_gateway_user_id(void* gateway, const char* user_id);`（不改动现有 `send_gateway_message` 签名，100% 向后兼容）。
- C++ 侧校验传入 `user_id` 非空、长度 ≤ 512 且每字节属于 `[a-zA-Z0-9\-_]`，否则安全回退 `"aliasagent"`；并在每次请求结束的 `ExecuteCleanup` 中重置 per-request `user_id`，避免复用句柄串染。
- `rust/core-host/src/gateway.rs` 复用既有 `windows_sys::Win32::System::LibraryLoader::GetProcAddress` 可选加载 `set_gateway_user_id`（旧版 `sidecar.dll` 缺符号时静默跳过）。
- Rust 侧为每次请求派生确定性 `cache_scope_id`：`format!("aliasagent-{}", &sha256(format!("{}:{}:{}", profile, sid, member.unwrap_or("single")))[..24])`（35 字节，纯 `[a-z0-9\-]`），并同步更新 `rust/core-host/src/native/chat/model/media.rs::wire_size` 计入实际 `user_id` 长度而非硬编码 `"aliasagent"`。

### Decision 3 — 前缀稳定性不变量、`/v1/messages` 无歧义校准、实时聚合计量与雪崩保护

- **每笔尝试落账（`usage::Record` / `gateway_attempts`）**：
  - 记录 `prefixHash = sha256(tools_json + "\0" + system_prompt)`；与本成员上一笔同 `configHash` 主/工具请求比对，记录 `prefixChanged: bool` 与 `prefixChangeReason`（`"initial"` / `"auth_state_transition"` / `"dispatch_constraint"` / `"config_changed"` / `"unexpected_mutation"`）；
  - 记录 `cacheMetrics`：
    - 当响应包含任意缓存读/写字段（`cache_read_input_tokens` / `cache_creation_input_tokens` / `prompt_cache_hit_tokens` / `cached_tokens`）时，写入 `{ uncachedInputTokens, cacheReadInputTokens, cacheCreationInputTokens, cacheHitRatio }`；
    - 当端点**完全未上报**任何缓存字段（例如本地 Qwen 等非缓存模型）时，`cacheReadInputTokens = null`、`cacheHitRatio = null`（绝不填 `0.0`），确保非缓存模型完全免疫缓存雪崩误报。
- **修复 `usage::confirmed`（[usage.rs](file:///e:/Projects/AliasAgent/rust/core-host/src/native/chat/usage.rs)）**：
  - 对 `messages.split.v1`（同时存在 `input_tokens`、`cache_read_input_tokens`、`cache_creation_input_tokens`），在既有 `prompt.total.v1` / `prompt.hit_miss.v1` 之后新增版本化规则 **`messages.exclusive_proven.v1`**：
    1. **条件 A（单次数学排他自证）**：`protocol == "messages"` 且 `cache_read_input_tokens > 0 && input_tokens < cache_read_input_tokens`（若 `input_tokens` 已包含缓存，必有 `input_tokens >= cache_read_input_tokens`，故 `<` 100% 数学证明互斥），确认 `total = input_tokens + cache_read_input_tokens + cache_creation_input_tokens`；
    2. **条件 B（同进程同上游凭据已证互斥）**：按 `usage/forecast.rs::binding()` 同源键 `(provider_id, credential_revision, normalized_base_url, model, protocol="messages")` 在进程内记录已由条件 A 自证互斥的端点；该键下后续请求若三元组完整且 `total` 落在本地估算合理比例界（`0.25x .. 4.0x`）内，亦按 `messages.exclusive_proven.v1` 确认；
    3. 首次冷启动 `cache_read == 0` 且无 `prompt_tokens`、或尚未自证的未知代理仍保守保留 `actualInputTokens = null, reason = "unverified_split"`（严格遵守 `gateway-context-usage` 规格）；
  - 同步更新 `web/src/components/ContextRing.tsx` 将 `'messages.exclusive_proven.v1'` 正确映射为 `'含缓存分项'`。
- **运行中与终态聚合计量 + 缓存雪崩可恢复保护**：
  - `group.task.get`（[ledger.rs](file:///e:/Projects/AliasAgent/rust/core-host/src/native/chat/ledger.rs)）新增顶层实时聚合 `metering`（直接按 `gateway_attempts WHERE session_id = ? AND client_send_id = ?` 聚合 `requests`、`uncached_input_tokens`、`cache_read_input_tokens`、`cache_creation_input_tokens`、`cache_hit_ratio`、`prefix_changes`、`cacheAnomaly`，无论运行中或已结算均可读；`publicOnly: true` 移动端路径按隐私边界剥离内部诊断明细，仅保留安全摘要或省略）；`dev-group status` 与 `dev-group summary`（`dev_group.rs`）直接透出该计量与 `cacheAnomaly`；
  - **缓存雪崩告警与可恢复保护（严守 `Docs/rejected-approaches.md` #22）**：
    - 绝不关闭压缩，绝不使用“压缩次数上限”；
    - 仅统计**明确上报了缓存字段**（`cacheHitRatio.is_some()`）或出现 **`unexpected_mutation`** 的大上下文工具请求（估算输入 > `window × 5%`）：连续 3 次满足 `cacheHitRatio < 0.20` 或 `unexpected_mutation` 时记录结构化 `cacheAnomaly`；
    - 单次运行中若满足“上报了缓存字段且累计 `uncachedInputTokens > window × 30` 且整体 `cacheHitRatio < 0.30`”，核心以显式 `reasonCode = "cache_miss_storm_stopped"`（在 `group.rs` 映射并在 `web/src/chat/userError.ts` 给出清晰中文原因）可控中止当前运行，保留全部历史与已完成工作且可恢复。

### Decision 4 — 群聊有界 `visibilitySeq` 精确切分 + `fold_when_idle` 清理 + 内置压缩说话人修复

1. **修复 `Turn::fold_when_idle`（[chat.rs](file:///e:/Projects/AliasAgent/rust/core-host/src/native/chat.rs)，解决 BLOCKER-1）**：
   - `Turn::fold_when_idle` 在 `turn.member().is_some()` 时（以及 `fold::project` 当 `background == true` 时）显式设置 `turn.lease["visibilitySeq"] = Value::Null`。由于 `fold_when_idle` 在步骤结束后运行且 `messages.seq` 在单事务内单调分配，清空 `visibilitySeq` 后读取到的 `[lo, hi]` 是全局完备前缀，不存在后续并发插队改写历史 `seq` 的可能。
2. **精确拆分 `plan.bands`/`plan.closed` 与有界 `plan.tree`（[fold.rs](file:///e:/Projects/AliasAgent/rust/core-host/src/native/chat/fold.rs)，解决 BLOCKER-2）**：
   - `plan.bands` 与 `plan.closed` 始终运行在**完整** `view.history` 上，保证 `T` / `2T` 距离分带、既有 L1/L2 选择与 `cached_view` 索引完全精确；
   - 仅当 `turn.member().is_some()` 且 `turn.lease["visibilitySeq"]` 为 `Some(limit)` 时，按与 `view.history` 1:1 对齐的 `view.items` 计算 `settled_end = view.items.partition_point(|item| item.seq <= limit)`（兼顾 `view.offset > 0` 缓存命中路径）：
     - 将 `&view.history[..settled_end]`（复用相同的 `window`、`percent`、`closed`、`floor`）传给 `plan.tree(generate = true)` 规划新 L1 批次；
     - 随后把 `settled_end..view.history.len()` 作为 verbatim 段（`summary: false, reuse: None`）拼接回 `tree["segments"]`；
   - 这样 **`compaction_plan.rs` 零修改**（100% 守住 R1–R4），每个新 L1 批次数学上必然满足 `node.hi <= limit`，`publish()` 清空 `visibilitySeq` 复核时 `proof(&visible) == expected` 稳定通过，且 `shouldCompact` 不再对不可发布尾部空转或反复弃用 `cached_view`。
3. **严守 Stage A `summary_inputs` 排他性不变量并消除必拒空转（[fold/checkpoint.rs](file:///e:/Projects/AliasAgent/rust/core-host/src/native/chat/fold/checkpoint.rs)，解决 MAJOR-6）**：
   - 绝不放宽 `summary_inputs` 排他性（不重复摘要已预留原文，确保 `ownership_survives_rebatching_and_unknown_outcomes` 等全部 Stage A 测试保持全绿）；
   - 瞬时 `publish()` 失败继续走零费用 `compaction_parts` 本地复用重发；
   - 对历史上已遗留的孤儿不可发布预留记录（例如已有旧群 `b8f33007` 中的残留行），规划阶段参照既有 `occupied_l1_floor` 避免每轮重复排入必拒预检，并把最近一次压缩失败诊断（`compactionLastError`）透出到 `group.view`。
4. **修复内置压缩无本人发言说话人 Bug（[fold/summaries.rs](file:///e:/Projects/AliasAgent/rust/core-host/src/native/chat/fold/summaries.rs) & [fold/speakers.rs](file:///e:/Projects/AliasAgent/rust/core-host/src/native/chat/fold/speakers.rs)，解决 MAJOR-5）**：
   - 根因：`fold/summaries.rs` 的 `if matches!(cfg.compaction, Ok(Some(_))) && !authors.names.contains_key("A")` 仅覆盖了自定义压缩模板，遗漏了默认内置压缩（`cfg.compaction == Ok(None)`），导致无本人发言的批次仍通过 `authors.instructions()` 要求模型输出 `- <@A>`，进而必报 `invalid_summary_speaker` / `unsafe_tag`；
   - 修复：移除 `matches!(cfg.compaction, Ok(Some(_)))` 限制，并在 `Speakers::instructions()` 中确保当 `!self.names.contains_key("A")` 时明确禁止使用 `<@A>` 标记；同时修正 `fold.rs::first_marker_kind` 诊断（区分真正非法的标记类型与 `empty_action`，不再把合法 `<@A>` 误标为罪魁祸首），完全守住防串人/防伪造安全底线。

### Decision 5 — 强制对照 `TODO.md` R1–R4 自检五问

1. **是否全都是 token 数判据，无条数/轮次/层级数？** 是。`compaction_plan.rs` 零修改，所有触发/合并/停止判据全部为纯 token 数（`T = context_window × compaction_threshold_percent / 100`、`wait = context_window × compaction_wait_threshold_percent / 100`）；新增缓存雪崩保护亦由 `window` 派生（`window × 5%`、`window × 30`）且绝不关闭压缩。
2. **阈值是算出来的还是写死的？在哪个函数算？** 全部由 `compaction_plan::threshold` 实时按 `window * percent / 100` 计算；零写死绝对 token 上限。
3. **换成 1M 窗口模型是否自动翻倍？** 是（`25% × 1M = 262,144`、`75% × 1M = 786,432`），`ord=4430` 实证在 1M 模型下正是于 270k 触发 L1 并把上下文压至 15k，仅因 `visibilitySeq` Bug 未能落盘。
4. **是否为了机制跑起来加了计数门槛？** 否，零计数门槛。
5. **修复后真的够得着阈值并落盘吗？** 是。修复 `fold_when_idle` 清空 `visibilitySeq`、`settled_end` 精确切分、`usage.rs` 校准与 `summaries.rs` 内置压缩说话人指令后，1M 与小窗口模型均在首次越过 `T` 时一次成功落盘至 `summary_nodes`。

### Decision 6 — 纯主 Agent 实施与真实验收门槛

- 严格遵守用户裁定：`tasks.md` 全部条目归属主 Agent，**严禁调用 `dev-group` 外派给 AliasAgent**；
- 确定性验收先在本地全量覆盖（见 `tasks.md` 4.1 全部场景）；
- 最终真实路径验收（待 `magpie` 额度恢复或用户指定替代已获准网关后在唯一开发版可见窗口执行）：在**同一个多成员群**内跑连续多步工具调用 + 并发工作状态变化 + 触发 L1 压缩，核对原件证明：
  1. 认领后连续工具调用 `prefixChanged == false` 且真实 `cache_read_input_tokens` 命中率 **≥ 90%**；
  2. 所有命中条件 A（`cache_read > 0 && input < cache_read`）的请求及同 `(provider_id, credential_revision, base_url, model, protocol)` 后续请求均经 `messages.exclusive_proven.v1` 正常确认 `actualInputTokens`（进程冷启动首笔 `cache_read == 0` 仍按规格保守保留 `unverified_split`）；
  3. L1 摘要在多成员并发下成功写入 `summary_nodes` 并在下一轮投影中真实缩减输入、无 `摘要覆盖范围已变更` 与无本人发言误报 `unsafe_tag`；
  4. 实窗截图 + `DEV_ALERTS=0` + 优雅退出释放端口 `16706`。

## Risks / Trade-offs

- **既有单测对齐**：将 `work::configure` / `work::surface` / `group_prompts` 静态化后，部分直接检查 `system` 含 `当前工作（数据）`、单人 `published_here` 系统句或 `group_work` 动态 `enum` 的既有 Rust 单测需同步改为验证尾部引导/`tool_result` 与服务端拦截，确保权限与 F2/I1/I2/I3 契约零退化。
- **C++ Sidecar 原地同步**：修改 `sidecar/src/{sidecar_api.cpp,model_gateway.h,model_gateway.cpp}` 后必须经 `scripts/rebuild_sidecar.ps1` 重新编译并同步开发版 Release `sidecar.dll`，通过全部 Catch2 与 Rust 真 DLL 测试；Rust 端 `GetProcAddress` 可选加载确保旧 DLL 零崩溃。
- **真实网关额度外部依赖**：若实施完毕时 `magpie` 仍处于 `HTTP 402`，须如实将 Task `5.1` 标为外部受阻、保持未归档，绝不用本地小模型冒充网关验收。
