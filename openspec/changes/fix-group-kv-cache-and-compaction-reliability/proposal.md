## Why

2026-12-29 07:45–08:53 唯一开发版阶段 L3 开发群（`b8f33007-2976-456a-926b-d6d944d8487b`，模型 `magpie / deepseek/deepseek-flash`）在一小时内消耗了 **152,297,821 全价未命中输入 tokens**（约 ¥140–¥165，而同等 1.68 亿输入若正常命中 95% 缓存仅需约 ¥12）。经直接核查原群 `context.usage.list`、`group.task.get`、`group.view` 与 `desktop-shell.log`，定位到四层相互放大的产品根因：

1. **请求前缀每步被改写，KV Cache 100% 击穿（>90% 异常花费主因）**：
   - `model.rs` 每轮工具循环都会重建 `system` 与 `defs`；
   - `work::configure`（`rust/core-host/src/native/chat/work.rs`）向 `system` 第 340 字符注入 `当前工作（数据）：{jobs}`，其中包含每调一次工具即递增的 `"operations":{"exempt":N,"finished":M,"tool_error":K}`，以及同群其他成员的动态工作行。原件逐字节比对 `开发编码员` 同轮连续两次请求（`attemptId=1e67f3e6` vs `bef5c2a0`，间隔 2.7s）：全部 423 条前缀消息与 `tools` 逐字节一致，仅 `system` 中 `"finished":62 → 63` 变动 1 字节，直接导致后续 38.5 万–53 万 tokens 的 KV Cache 全部作废（`开发编码员` 366 次已上传请求缓存命中率跌至 **2.8%**，243 次 `cache_read=0`）；
   - `work::surface` 与 `work::describe_access`（`work/surface.rs`、`work.rs`）在同群任一成员的工作状态变化时动态改写 `group_work` / `group_route` schema 与工具描述，且单人自动直接工作在 Step 1→2 之间反转 `system` 与工具描述、`published_here` 与 `waking`/`forced` 也会在中途或跨轮改写 `system`；`participation::roster` 每步向 `system` 写入动态外部参与者名单；
   - `sidecar/src/model_gateway.cpp` 所有会话与成员共用固定 `metadata.user_id = "aliasagent"`，缺少按会话/成员隔离的稳定缓存路由标识。
2. **用量校准与缓存观测断层**：
   - `usage::confirmed`（`rust/core-host/src/native/chat/usage.rs`）对标准 Anthropic `/v1/messages` 三元组（`input_tokens` + `cache_read_input_tokens` + `cache_creation_input_tokens`）要求同时出现 OpenAI 风格的 `prompt_tokens` 或 `prompt_cache_hit_tokens`，导致 `b8f33007` 全部 604 次请求全数判定 `unverified_split`、`actualInputTokens = null`，本地估算器永远无法校准（持续低估 30%–44%）；
   - `group.task.get` 当前无运行中顶层 `metering`，`dev-group status|summary` 与成员上下文诊断未暴露 `uncachedInputTokens`、`cacheReadInputTokens`、`cacheHitRatio` 与 `prefixChanged`，且运行时对连续大上下文缓存雪崩零告警、零保护。
3. **多成员群聊 L1 摘要发布竞态与内置压缩说话人提示 Bug 导致有效摘要无法落盘**：
   - `开发编码员` 实际已在 25% 阈值触发并生成两份高质量 L1 摘要（`ord=4430` `5136..5419`：`270,036 → 15,319` tokens；`ord=4731` `5420..5746`：`506,189 → 263,379` tokens，`accepted=true`），但因为批次纳入了 `seq > visibilitySeq` 的本人私有工具消息，而 `fold::publish`（`rust/core-host/src/native/chat/fold.rs`）将 `visibilitySeq` 置 `Null` 重查全群历史，把并发期间其他成员新写入的公开消息卷入区间，导致 `proof(&visible) != expected` 必报 **`摘要覆盖范围已变更`**；且 `Turn::fold_when_idle`（`chat.rs`）在后台压缩时未清空 `visibilitySeq`，令 `seq > visibilitySeq` 的片段在回合结束后依然无法落盘；
   - 同期 `代码审查员`（`ord=4774`）触发 `unsafe_tag` / `invalid_summary_speaker`，根因在 `fold/summaries.rs` 的 `matches!(cfg.compaction, Ok(Some(_)))` 条件遗漏了内置默认压缩（`Ok(None)`），导致该批次内无本人发言时仍错误要求模型输出 `- <@A>`。

这些问题不能拆成“只修一半”的独立变更，也不能靠“每批人工开新群”的流程规避来掩盖产品缺陷。本 change 在严格遵守 `TODO.md` 顶部 R1–R4（压缩阈值永远按 `模型窗口 × 百分比` 派生、无条数门槛、无写死绝对 token 上限）、Stage A“严禁重复摘要”排他性不变量与 `Docs/rejected-approaches.md` 第 21/22/31 条的前提下，**一次性彻底根治群聊前缀缓存稳定性、用量校准/观测告警与多成员并发压缩落盘**。

> **执行归属红线（用户 2026-12-29 明确裁定）**：本 change **严禁外派给 AliasAgent 开发群执行**，全部由主 Agent 直接实施与验收；在真实同群多步工具 + 并发工作 + L1 压缩实测证明缓存命中率与落盘均达标之前，暂停向 AliasAgent 派发任何新任务。

## What Changes

- **静态前缀 / 尾部增量架构（Static Prefix / Dynamic Suffix）**：
  - 将 `work::configure` 中的动态工作清单（彻底剔除 `operations` 计数器）、`participation::roster`、`work::surface` 的瞬态后台/单步/自动工作提示以及跨轮抖动的 `waking`/`forced` 提示迁出 `system` 前缀，改为在回合入口尾部 `user` 引导消息或 `tool_result` 中承载（同步保障外部执行器 `cfg.external()` 路径收到初始工作快照与参与者名单，且 `proof::remember` 严格只在向模型实际展示工作快照、`group_work(list)` 或提交状态转换时更新）；
  - 稳定 `tools`（`defs`）目录与 schema：`group_work` / `group_route` schema 与描述按成员静态角色/能力固定，不随他人工作状态变化抖动，单人自动工作 Step 1→2 保持 `system` 与工具描述稳定；仅在本人真实授权态跃迁（保留 F2 `unlockedTools`、I2 受锁能力披露与 `dispatch::constrain` 纠错约束）或模板/MCP 目录变更时更新 `defs`，并在每轮仍执行实时权限与撤权核验；
  - 在 `sidecar/include/sidecar_api.h`、`sidecar/src/sidecar_api.cpp`、`sidecar/src/model_gateway.{h,cpp}` 与 `rust/core-host/src/gateway.rs`（经既有 `GetProcAddress` 可选解析）新增向后兼容的 `set_gateway_user_id`，按稳定的 `profile + session_id + member_id` 派生 `metadata.user_id`（满足 `[a-zA-Z0-9\-_]` 且 ≤ 512 字节，旧 `sidecar.dll` 或无效输入安全回退 `"aliasagent"`），同步对齐 `model/media.rs::wire_size`。
- **前缀稳定性不变量、缓存计量、协议校准与异常保护**：
  - 在 `usage::Record`（`gateway_attempts`）中持久化 `prefixHash`、`prefixChanged`、`prefixChangeReason` 与 `cacheMetrics`（未上报缓存字段的本地/非缓存模型记 `cacheHitRatio = null`，绝不误判为 `0.0`）；
  - 修复 `usage::confirmed` 对标准 Anthropic `/v1/messages` 互斥计数的可证确认规则 `messages.exclusive_proven.v1`（条件 A 单次数学排他自证 + 条件 B 按 `(provider_id, credential_revision, normalized_base_url, model, protocol)` 键控的同进程已证互斥），恢复 `actualInputTokens` 与影子校准，同时更新 `web/src/components/ContextRing.tsx` 正确显示 `'含缓存分项'`；
  - 在 `group.task.get`（直接聚合 `gateway_attempts` 提供运行中与终态顶层 `metering`，严格遵守 `publicOnly: true` 隐私边界）、`context.usage.list`、`dev-group status|summary` 与 Web 成员诊断区透出缓存命中率、未命中输入、前缀变动次数与 `cacheAnomaly`；
  - 新增**产品内缓存雪崩诊断与可恢复保护**：仅对上报了缓存字段或出现意外 `prefixChanged` 的请求检测雪崩（对无缓存字段的本地模型完全免疫），连续 3 次大上下文低命中即记入 `cacheAnomaly`；单次运行累计未命中输入超过窗口派生上限（`window × 30`）且整体命中率 < 30% 时以 `cache_miss_storm_stopped` 可控中止并在 `userError.ts` 清晰提示，绝不关闭压缩。
- **多成员群聊 L1/L2 压缩并发落盘修复、内置压缩说话人修复与失败可见化**：
  - 修复 `Turn::fold_when_idle`（及 `background == true` 路径）清空陈旧 `visibilitySeq = Value::Null`，并在 `fold::project_inner` 对有界 `visibilitySeq = Some(limit)` 采用「全量 `view.history` 跑 `plan.bands`/`plan.closed` + `&view.history[..settled_end]` 跑 `plan.tree(generate=true)` + 尾部 `settled_end..len` 保持 verbatim」精确拆分，零修改 `compaction_plan.rs`（100% 守住 R1–R4），彻底消除群聊并发 `摘要覆盖范围已变更`；
  - 完整保留 Stage A `summary_inputs` 排他性不变量（不放宽禁重跑），同时避免对既有孤儿预留区间在规划阶段反复排入必拒尝试，并在 `group.view` 暴露最近压缩校验/发布失败诊断；
  - 修复 `fold/summaries.rs`（`matches!(cfg.compaction, Ok(Some(_)))` 漏掉内置默认压缩 `Ok(None)`）与 `fold/speakers.rs::instructions`（当 `"A"` 不在 `authors.names` 时绝不要求 `- <@A>`）及 `first_marker_kind` 诊断精度。

## Capabilities

### New Capabilities

无。

### Modified Capabilities

- `agent-group-chat`：规定群聊成员请求遵守静态前缀/尾部增量分离（覆盖普通多成员、单人自动直接工作、`waking`/`forced` 与外部执行器路径），保障同一稳定授权态下连续工具调用与同群并发变更期间 `system` 与 `tools` 逐字节稳定，并暴露前缀变更与压缩失败诊断。
- `group-task-authorization`：将动态工作清单与外部参与者状态从 `system` 前缀移至尾部增量（严格同步 `proof::remember` 仅在展示/列表/提交时更新），固定 `group_work`/`group_route` 工具 schema 与描述不随他人工作状态抖动，保留认领后 `unlockedTools`、`dispatch::constrain` 纠错与确定性 `admit()`/`transition()` 权限边界。
- `gateway-context-usage`：记录并透出 `prefixHash`/`prefixChanged` 与缓存命中拆分指标（非缓存模型记 `null` 免疫误报），新增 `/v1/messages` 无歧义互斥分拆规则 `messages.exclusive_proven.v1`，并在 `group.task.get` 运行中/终态聚合计量与缓存雪崩可恢复保护。
- `context-compaction`：规定群聊有界 `visibilitySeq` 下的可持久化 L1 切分与后台 `fold_when_idle` 清空 `visibilitySeq`、修复内置压缩无本人发言时的说话人提示 Bug、保留 Stage A `summary_inputs` 排他性与 R1–R4 百分比派生，并在 `group.view` 暴露压缩失败诊断。
- `model-gateway`：支持按会话/成员稳定派生 `metadata.user_id`（可选 ABI 扩展 `set_gateway_user_id`，经 `GetProcAddress` 加载、缺符号或非法值向后兼容回退 `"aliasagent"`，请求后重置）。
- `agent-management-cli`：`dev-group status`、`dev-group summary` 与 `group.task.get` / `context.usage.list` 输出新增运行中与终态缓存命中率、未命中输入、前缀变动次数与 `cacheAnomaly` 诊断字段（纯 CLI，绝不引入 `mcp-server`）。

## Impact

- **Rust 核心**：`rust/core-host/src/native/chat.rs`、`rust/core-host/src/native/chat/{model.rs, model/group_prompts.rs, model/media.rs, work.rs, work/surface.rs, participation.rs, usage.rs, usage/forecast.rs, group.rs, ledger.rs, fold.rs, fold/summaries.rs, fold/checkpoint.rs, fold/speakers.rs}`、`rust/core-host/src/gateway.rs`、`rust/core-host/src/native/store/sessions.rs`、`rust/core-host/src/bin/aliasagent/{dev_group.rs, methods.json}` 及对应单测。
- **C++ Sidecar**：`sidecar/include/sidecar_api.h`、`sidecar/src/{sidecar_api.cpp, model_gateway.h, model_gateway.cpp}`、`sidecar/test/http_client_test.cpp`。
- **Web 与文档**：`web/src/components/ContextRing.tsx`、`web/src/chat/userError.ts`、`web/src/group/GroupView.tsx`（映射 `messages.exclusive_proven.v1`、`cache_miss_storm_stopped` 与压缩/缓存诊断），同步更新 `Docs/user-guide/{external-dev-workflow.md, troubleshooting.md}` 与 `Docs/Regression/`。
- **保护边界**：`compaction_plan.rs` 零修改（严守 R1–R4）；`summary_inputs` 排他性零放宽；不触碰 `native/mcp/*`、`native/chat/external*` 外部协议、`shell/`、`android/`、`openspec/changes/archive/*`；不删除或隐藏任何开发版聊天；绝不引入 `mcp-server`。
- **外部验收前提**：全部工程与确定性回归可在无外部额度下完全独立执行；最终「真实网关同群多步工具 ≥ 90% 缓存命中 + L1 实测落盘」需在 `magpie` 额度恢复或用户指定替代已获准网关后完成。
