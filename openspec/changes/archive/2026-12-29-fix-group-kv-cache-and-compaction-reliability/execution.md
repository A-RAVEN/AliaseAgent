# Execution Report — `fix-group-kv-cache-and-compaction-reliability` (Stage N)

> **执行纪律（用户 2026-12-29 裁定）**：本 change 全部任务（`1.1`–`5.2`）均由主 Agent 直接实施与验收，**全程零外派给 AliasAgent 开发群**（0 次 `dev-group open / delegate-wait` 委派）。

## 1. 变更范围与关键实现

| 任务 | 核心改动文件 | 达成目标 |
|---|---|---|
| `1.1` 静态前缀 / 尾部增量 | `rust/core-host/src/native/chat/{work.rs, work/surface.rs, participation.rs, model.rs, model/group_prompts.rs, fold.rs}` | `work::configure` 不再向 `system` 写含 `operations` 计数器的动态 `jobs` JSON；`participation::roster`（含 `waking`）、`group_prompts::round` 跨轮 `forced`、`work/surface.rs` 的单人 `auto`/`published_here`/`running` 动态句全部迁出 `system` 前缀改由回合尾部 `user` 引导或 `tool_result` 承载；`group_work`/`group_route` schema 按角色静态化；单人自动工作 Step 1→2 前缀一致；保留 F2 `unlockedTools`、I1/I3 `dispatch::constrain`、`proof::remember` 乐观并发检查与 `cfg.external()` 工作快照/参与者名单；MCP 刷新按绑定摘要守卫。 |
| `1.2` Sidecar `user_id` 隔离 | `sidecar/{include/sidecar_api.h, src/sidecar_api.cpp, src/model_gateway.h, src/model_gateway.cpp, test/http_client_test.cpp}`, `rust/core-host/src/{gateway.rs, native/chat/model.rs, native/chat/model/media.rs, native/chat/brief.rs}` | 新增向后兼容可选 C ABI `set_gateway_user_id`（`[a-zA-Z0-9\-_]` 且 ≤ 512B 校验，非法/空回退 `"aliasagent"`，`ExecuteCleanup` 重置）；Rust 通过 `GetProcAddress` 可选解析并按 `(profile, sid, member)` 派生 `aliasagent-<24hex>`；更新 `media.rs::wire_size`。 |
| `2.1` 前缀指纹、`/v1/messages` 校准与缓存拆分 | `rust/core-host/src/native/chat/{usage.rs, usage/forecast.rs, model.rs, history.rs}` | `gateway_attempts` 持久化 `prefixHash`、`prefixChanged`、`prefixChangeReason` 与 `cacheMetrics`（未上报缓存字段的本地模型记 `cacheReadInputTokens = null`、`cacheHitRatio = null`）；`usage::confirmed_for` 新增 `messages.exclusive_proven.v1`（条件 A `cache_read > 0 && input < cache_read` 单次数学自证互斥；条件 B 按 `(provider_id, credential_revision, normalized_base_url, model, protocol)` 键控且 `0.25x..4.0x` 本地估算护栏；冷启动首笔零缓存保留 `unverified_split`）。 |
| `2.2` 实时缓存观测、雪崩保护与 Web 诊断 | `rust/core-host/src/native/chat/{ledger.rs, group.rs, model.rs}`, `rust/core-host/src/bin/aliasagent/dev_group.rs`, `web/src/{protocol.ts, components/ContextRing.tsx, chat/userError.ts, group/model.ts, group/GroupView.tsx}` | `group.task.get` 直接聚合 `gateway_attempts` 提供运行中与终态顶层 `metering`（`publicOnly: true` 剥离内部诊断）；`dev-group status|summary` 透出 `metering` 与 `cacheAnomaly`；`model.rs::CacheGuard` 连续 3 次大上下文低命中或意外前缀变动记 `cacheAnomaly`，累计未命中 > `window × 30` 且整体命中率 < 30% 可控中止 `cache_miss_storm_stopped`（非缓存本地模型完全免疫，绝不关闭压缩）；`ContextRing.tsx` 将 `messages.exclusive_proven.v1` 映射为「含缓存分项」并展示缓存命中与异常；`GroupView.tsx` 成员上下文区展示 `compactionLastError`。 |
| `3.1` 并发 L1 切分与后台压缩修复 | `rust/core-host/src/native/chat.rs`, `rust/core-host/src/native/chat/{fold.rs, fold/checkpoint.rs}`, `rust/core-host/src/native/store/sessions.rs` | `Turn::fold_when_idle` 与 `fold::project(..., background = true)` 清空陈旧 `visibilitySeq = Value::Null`；`fold::project_inner` 在全量 `view.history` 跑 `plan.bands`/`plan.closed`，仅把 `seq <= visibilitySeq`（经 `view.items.partition_point` 计算 `settled_end`）传给 `plan.tree(generate = true)` 并拼回 verbatim 尾部（`compaction_plan.rs` **零修改**，100% 守住 R1–R4）；保留 Stage A `summary_inputs` 排他性不变量并经 `can_publish_reserved` 跳过永久不可发布遗留预留避免必拒空转；记录 `publishError` 并在 `group.view` 暴露 `compactionLastError`。 |
| `3.2` 内置压缩零本人说话人修复与诊断 | `rust/core-host/src/native/chat/fold/{summaries.rs, speakers.rs}`, `rust/core-host/src/native/chat/fold.rs` | 移除 `summaries.rs` 中 `matches!(cfg.compaction, Ok(Some(_)))` 限制并加固 `Speakers::instructions()`，内置默认压缩在无本人发言批次同样禁止作者标记；修正 `first_marker_kind` 区分合法 `<@A>` 与真正失败的 `empty_action`/`other`/`member`/`unterminated`。 |

## 2. 确定性测试与全仓工程门禁（Task `4.1` & `4.2`）

| 门禁项 | 命令 / 范围 | 结果 |
|---|---|---|
| C++ Release `sidecar.dll` + Catch2 | `scripts/rebuild_sidecar.ps1 -BuildType Release` + `sidecar_tests.exe '~[live]'` | **PASS**（446 test cases / 6,625 assertions 全绿，含 `set_gateway_user_id` 合法/非法回退与 `ExecuteCleanup` 重置；同步至 `build/dev-native/8554b82db32d0b25952ebc5f72b6b65e1e553d9688a7ac3edb30e19a66980287`） |
| Rust 6-crate 全量单测 | `cargo test --manifest-path rust/Cargo.toml --workspace` | **PASS**（`aliasagent-core` 516 passed / 0 failed；`aliasagent` CLI 31 passed / 0 failed；含全部新增 `stage_n_*` 与 `dev_group_status_surfaces_live_metering_and_cache_anomaly`） |
| Rust 真 `sidecar.dll` 网关测试 | `ALIASAGENT_TEST_GATEWAY_DLL=<dev-native>/sidecar.dll cargo test -- --ignored` | **PASS**（`proxied_summary_retries_once_with_dynamic_max_tokens_and_caches` + `native_gateway_streams_tools_thinking_and_usage_and_cancels_independently` 均绿） |
| Web 类型检查、构建与 Vitest | `npx tsc --noEmit` + `npm run build` + `npx vitest run --maxWorkers=4` | **PASS**（70 test files / 785 tests passed / 0 failed，含 `ContextRing.test.tsx` `messages.exclusive_proven.v1` 与 `userError.test.tsx` `cache_miss_storm_stopped`） |
| OpenSpec / 回归同步 / 原生源码 / R1–R4 | `openspec validate --strict`、`sync_regression_cases.py --check`、`check_native_sources.py`、`git diff -- rust/core-host/src/compaction_plan.rs` | **PASS**（valid；2,974 条用例同步一致；4,775 项目文件通过；`compaction_plan.rs` 零改动；无 `mcp-server`） |
| 用户指南同步 | `Docs/user-guide/{external-dev-workflow.md, troubleshooting.md}` | 已同步 `task.metering`、`cacheAnomaly`、`cache_miss_storm_stopped` 与 `compactionLastError` 说明 |

## 3. 唯一开发版真实同群闭环验收（Task `5.1`）

- **唯一开发版实例与数据根核验**：
  - 桌面壳：`E:\Projects\AliasAgent\shell\dist\AliasAgent.Desktop.exe --profile dev`（PID 52800，由 `DesktopMonitor` 全程实时监测 stderr，退出时 **`DEV_ALERTS=0 EXIT=0`**）
  - 核心与侧车：`E:\Projects\AliasAgent\rust\core-host\target\debug\aliasagent-core.exe`（PID 56636 / 60756），实际加载 `E:\Projects\AliasAgent\build\dev-native\8554b82db32d0b25952ebc5f72b6b65e1e553d9688a7ac3edb30e19a66980287\sidecar.dll`
  - 数据根：`C:\Users\76956\.aliasagent-dev`（日常正式版未动，历史开发版聊天全部保留）
- **原群与成员定位**（保留在唯一开发版，未删除/未归档）：
  - 群名：`验收·阶段N·缓存命中与L1压缩`（`groupId = 9a5b5f2f-fb6b-4b7c-8cd9-80336380635b`）
  - 群主：`470243cc-65b0-4a24-bc67-b10b2c22f847`（`general` / `magpie` / `deepseek/deepseek-flash`）
  - 编码员：`252d272f-985b-4210-972a-c78e4236fe5f`（首轮 `general`，第 2/3 轮 `验收·阶段N·32k压缩`，第 4 轮 `验收·阶段N·L1触发` 设 `compactionThresholdPercent=1, compactionWaitThresholdPercent=1` 以在 1M 窗口目录上受控触发真实 L1）
  - 审查员：`7f9669d3-fb39-4d4d-88df-2eb9b77f5151`
- **真实原件核对结论**（经 `context.usage.list`、`group.task.get`、`dev-group status`、`group.view`、`context.history(view="summaries")` 逐条核对）：
  1. **运行中实时 `metering`**：`stage-n-send-1-7c6daf4e` 运行中经 `dev-group status` 直接返回 `task.metering`（`status="running"`, `requests=11`, `cache_read_input_tokens=41088`, `prefix_changes=2`, `cacheAnomaly=null`）。
  2. **认领后连续工具调用 `prefixChanged == false` 且真实缓存命中率 ≥ 90%**：
     - `stage-n-send-2-766dc24f` 中，编码员认领 `Wd8c7df7c` 后（同时审查员并发认领并执行 `W555cd6d0`）连续 8 步工具/修正请求 `ord=4825..4833` **全部 `prefixChanged == false`**，实测 `cache_read_input_tokens` 命中率分别为：**99.25% (`ord=4825`)、97.53% (`4827`)、97.44% (`4828`)、96.90% (`4829`)、96.01% (`4830`)、98.99% (`4831`)、98.05% (`4832`)、99.16% (`4833`)**（修复前事故群 `b8f33007` 编码员为 **2.8%**）；
     - 群主连续工具/修正步 `ord=4811..4814`（95.79%–98.04%）、`ord=4816..4817`（95.50%–98.25%）、`ord=4835..4838`（96.79%–97.88%）；审查员 `ord=4826`（98.55%）、`ord=4847`（90.51%）。
  3. **`messages.exclusive_proven.v1` 无歧义确认**：
     - 进程冷启动首笔 `ord=4797`（`cache_read=0`）保守保留 `actualInputTokens=null, reason="unverified_split"`；
     - 第 2 笔 `ord=4798`（`uncached=366, read=4992`）命中条件 A 自证互斥并确认 `actualInputTokens=5358`；后续全部 51 笔请求（`ord=4799..4849`，合计 52/53 确认，含 `ord=4799`/`4801` 等条件 B 零缓存样本与 L1 `ord=4844`）**100% 确认 `actualInputTokens`**。
  4. **同群多成员并发下 L1 压缩一次落盘并真实缩减上下文**：
     - `stage-n-send-4-ec5ca8bd` 中编码员触发内置默认 L1 压缩 `ord=4844`（`attemptId=401d332a-cdca-4a72-9178-190c727a57e6`），`compaction.outcome="validated"`、`publishError=null`、`compactionLastError=null`，成功写入 `summary_nodes`（`id=16`，`summariesCount=1`，覆盖 `#5814–5852`，`version="builtin"`）；
     - 下一轮投影估算从 **`20,722 → 5,789`（-72.1%）**，网关实测 `actualInputTokens` 从 **`23,606` (`ord=4840`) → `8,578` (`ord=4845`)（-63.7%）**，随后 `ord=4846` 立即恢复 **96.89%** 缓存命中（`prefixChanged=false`）。
  5. **实窗非交互只读截屏与收尾**：
     - 经 CLI `workspace.show` 切至原群编码员成员视图，非交互截屏保存至 `build/history-review/stage-n-cache-compaction-accept.png`（清晰显示 `验收·阶段N·缓存命中与L1压缩`、`摘要来源 · 1` `#5814–5852`、`一级摘要（估算） 907`、`网关输入 8587（含缓存分项）`、`缓存命中 96.9%（读 8320 / 未命中 267）`）；
     - 经 `core.shutdown --empty` 优雅退出，`DEV_ALERTS=0 EXIT=0`，端口 `16706` 已释放（`PORT_16706_LISTEN=False`）。

## 4. 独立后审记录（Task `5.2`）

- 独立后审子 Agent：`cb96c218-f9db-4899-a9b3-03d25a6a25c2`（未参与实施，只读核查代码、`git diff`、单测、唯一开发版 SQLite 原件与实窗截图）。
- **第 1 轮复审（`VERDICT: FAIL`）**：指出 3 项 MAJOR（Web `compactionLastError` 在 `outcome="validated"` 时吞掉 `publishError`；单人自动工作含 MCP/子群等非自动受限工具时 Step 1→2 `group_work.description` 仍会翻转；`fold.rs::plan_bounded_tree` 跨界已发布 `closed` 节点尾部边界）与 4 项 MINOR（双端 `SKILL.md` 同步、`execution.md` 计数 `51/53` 与 `summary_nodes.id=16`、Step 1 `step_notices`、`can_publish_reserved` 独立单测、`protocol.ts` `status?: string`）。
- **修复与重验**：7 项发现全部落实修复并补齐对应单测，重跑 Rust `native::chat::` 269/269、原地重建唯一开发版二进制、Web `tsc --noEmit` + `npm run build` + Vitest 70/70（785/785）全绿。
- **第 2 轮增量复核（`VERDICT: PASS`）**：7 项逐一确认通过，同意归档并解除「暂停派发 AliasAgent 开发群」限制。
