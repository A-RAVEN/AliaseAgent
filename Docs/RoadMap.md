# RoadMap

> 这份文件只讲**顺序与理由**：先做什么、为什么是这个顺序、哪一步是哪一步的前提。
> **可以勾选的待办条目只有一份，在根目录 `TODO.md`** —— 这里不复制清单，避免两处真相打架。
> 每个阶段做完，回来改本节的状态行，并在 `TODO.md` 里勾掉对应条目。

## 2026-12-26 全仓审计后的统一执行顺序（阶段 A → O，含阶段 G 探索）

> 基线 `d6a2430` 及当前未提交的 `preserve-lossless-agent-history` WIP。本次为全仓只读静态审计，均核实生产可达路径，未运行产品或改动既有聊天与归档证据；可勾选待办另按需落入 `TODO.md`，确认缺陷详目落入 `Docs/known-bugs.md`。2026-12-26 用户明确同意按下列 A → B → C → D → E 顺序推进，并将「无损历史核心能力收口」与「整仓 3,552 项全产品大回归」解耦（不降低全产品回归判据，改为在修完跨端 P0 崩溃/死锁后的阶段 D 独立执行）。下方「对话无损保存…」「2026-12-26 群聊工作简化」「2026-12-25 活跃变更」三节分别对应本节的**阶段 A / 阶段 D**、**阶段 B**、**阶段 B / 阶段 D 收尾**。

### 阶段 A · 已完成并归档（2026-12-26）：`preserve-lossless-agent-history` WIP 止血与核心验证

> **状态**：**已完成、独立复审 PASS 并归档**（`openspec/changes/archive/2026-12-26-preserve-lossless-agent-history`）。全部 WIP 审计缺陷已修复并通过开发版真实路径验证（原件与已移除成员历史回看、真实 L1→L2 二级摘要及重启复用；独立后审 `3648ea8c` PASS）；整仓 3,552 项全产品回归按既定安排解耦至**阶段 D**。

**为什么排第一**：开发版库 `%USERPROFILE%\.aliasagent-dev\aliasagent.db` 已升级到 SQLite v37（不可回退到 `master` 的 v36），且工作区挂着 68+ 未提交文件。若不先修当前 WIP 的触发器双倍写、ACP 凭据明文、spill 漏存与未开 WAL 逐块刷盘，后续在开发版每跑一次验证都会持续写入脏数据并被刷盘拖慢。

- **仓库与门禁止血**：还原已归档文件 [execution.md](../openspec/changes/archive/2026-12-21-add-async-video-generation/execution.md) 工作区中的误触乱码；在 [web-core-shim.md](user-guide/web-core-shim.md) 补齐 `group.reading` 文档行，使 `python scripts/check_native_sources.py` 恢复通过。
- **触发器与 v37 原地升级正确性**：为 [history.sql](../rust/core-host/src/native/store/history.sql) 的 `history_before_edit` 增加 `WHEN OLD.seq IS NOT NULL`，在 [ledger.rs](../rust/core-host/src/native/chat/ledger.rs)（`accept`）将外部/独立参与者的 `author` 直接随初始 `INSERT INTO messages` 写入（消除 `assign_inserted_seq` 之后二次 `UPDATE author` 导致的幽灵修订，同时让 `history_external_label` 自然生效），并在初始化时显式 `DROP TRIGGER IF EXISTS` 后重建且在 `version >= 36` 路径下无条件补齐新索引（避免对已升级到 v37 的 dev 库静默空转）。
- **ACP 凭据防明文落库**：修复 [external.rs](../rust/core-host/src/native/chat/external.rs)（`ExchangeHistory::inbound`）与 [acp.rs](../rust/core-host/src/native/chat/external/acp.rs)，识别 ACP `session/update` 中的 `mcp_register_*` 调用（含 `mcp__aliasagent__` 等前缀），防止 `headers`/`env` 凭据未经 DPAPI 加密直接存入 `history_bytes`。
- **原件完整性与并行批边界**：让 [model.rs](../rust/core-host/src/native/chat/model.rs)（`deliver` 及并行只读工具批次）与 [history.rs](../rust/core-host/src/native/chat/history.rs)（`command`）覆盖 `web_fetch`（`*-content.txt`）与 `load_skill`（`*-skill.txt`）的 spill 原件，同步补齐当时一次性清理模块 `legacy/review.rs`（已于阶段 E 退役拆除）的 `recognized` 防止误报 `unverifiedFiles` 阻塞清理；修复并行只读批遇前项出错提前 `?` 返回导致后续已完成调用永久停在 `unresolved`，并在 `deliver_stored` 重读非附件图片时校验元数据。
- **失效摘要死循环拒压**：对齐 [fold/checkpoint.rs](../rust/core-host/src/native/chat/fold/checkpoint.rs)（`reserve`）与 [fold.rs](../rust/core-host/src/native/chat/fold.rs) / [compaction_plan.rs](../rust/core-host/src/compaction_plan.rs)，禁止每轮将已失效但永久不可重压的节点（`source_proof IS NULL`）重复排入 `stale`/`rebuild` 产生无限 `rejected` 尝试与报错。
- **已移除成员历史权限与前端边界**：对齐 [history.rs](../rust/core-host/src/native/chat/history.rs)（`read`）、[ledger.rs](../rust/core-host/src/native/chat/ledger.rs)（`detail`）、[usage.rs](../rust/core-host/src/native/chat/usage.rs)（`list`）的 `removed_at IS NULL` 校验与 [GroupView.tsx](../web/src/group/GroupView.tsx) 的 `<History>`（及 `message.query`、`methods.json`），消除查看已移除成员历史、快照详情与用量必报 `-32602` 的矛盾；为 [History.tsx](../web/src/group/History.tsx)（`Original.load`）补卸载/折叠取消与大二进制载荷分页防卡死。
- **SQLite 事务、索引与存储成本**：在 [database.rs](../rust/core-host/src/native/store/database.rs)（`open`）配置 `PRAGMA journal_mode = WAL`、`synchronous = NORMAL`、`busy_timeout`，消除 `Origin::writer` 在 SSE `write_callback` 中逐块抢全局 `core.db` 锁单独事务刷盘（及含 `mcp_register` 时锁内同步 DPAPI 加密）的阻塞；补齐 `work_audit(work)` 索引、消除 [files.rs](../rust/core-host/src/native/resources/files.rs)（`allow_attachment`）对 `messages` 的 `instr` 全表扫描、为 `fold/checkpoint.rs` 查询补分区键、优化 `snapshot_at` 逐条全量解压且遇单条损坏即阻断读旧快照的问题、移出 [video_jobs.rs](../rust/core-host/src/native/video_jobs.rs)（`conn`）的每次查库 DDL，并将大 spill/附件读写移出 Tokio 工作线程与 `turn.state.chain` 锁；评估控制 `dispatch`/`request`/`snapshot` 与未压缩 `history_materials` 的二次方存储增长。
- **网关写入回调、确认边界与核心验收**：修复 [model_gateway.cpp](../sidecar/src/model_gateway.cpp) 新 `writer` 回调的 0 字节 veto 不中止传输、`writer(1)` 否决后仍调 `writer(2)`、`writer(2)` 失败漏调 `on_done`、超 48 MiB 预算前先落库等问题，并补全 [MainForm.cs](../shell/AliasAgent.Desktop/MainForm.cs)（`BindReview`）中 `WaitForPipeDrain` 不可取消及窗体销毁异常边界；完成本 change 自身的工程回归、写入成本核对与核心真实路径验收（含 `8.3` 真实 L1→L2 二级摘要与重启验证），达到待归档状态。

### 阶段 B · 已收口（2026-12-26，保留未通过活跃变更）：消除规格冲突与旧队列收口

> **状态**：**已完成本轮收口**。已被替代的 12/12 僵尸变更 `verify-group-work-before-completion` 与 `fix-member-mcp-registration` 已按 `--skip-specs` 归档移出活跃目录（保留历史证据）；`simplify-group-tools-from-chat-evidence` 原题复测 `6.2` 仅 B 项通过、A 与 C1 仍失败，故如实保留未通过与活跃态；`reliable-group-work-dispatch`、`fix-mcp-and-template-tool-selection`、`correct-context-calibration-and-threshold-fallback` 与 `generate-music-from-references` 均如实保持开放；`preserve-lossless-agent-history` 已合并 7 份增量并安全归档。

**为什么排在阶段 A 之后、阶段 C 之前**：`preserve-lossless-agent-history` 包含 1 份新规格（`agent-conversation-history`）与 6 份修改主规格，其中 3 份（`agent-group-chat` 四重、`agent-management-cli` 二重、`context-compaction` 二重）与其他活跃 change 重叠；全部 8 个活跃 change 合计在 6 份主规格上存在重叠（另含 `group-task-authorization`、`mcp-client`、`tool-call-guidance`）。必须在同步主 spec 归档前先把旧队列理清，否则会造成规格互相覆盖；而把工作区 68+ 文件和旧队列安全收口后，主线才具备干净基线继续立项。

- **按事实收口僵尸与停滞 change**：对已被 12 月 25 日审计撤回且被 `simplify-group-tools-from-chat-evidence` 推翻的 `verify-group-work-before-completion`（12/12）与 `fix-member-mcp-registration`（12/12）标明被替代并收口移出活跃目录（保留历史证据不删）；明确无外部后端的 `generate-music-from-references`（0/9）保持挂起不阻塞主线；统一 `.agent/` 与 `.claude/skills/` 重复副本。
- **收尾 `simplify-group-tools-from-chat-evidence` 并对齐重叠项**：完成其剩余的 `6.2`（A/B/C1 补验）与 `6.3`（独立后审），优先归档并同步 10 份主 spec，同时按 [overlap.md](../openspec/changes/archive/2026-12-27-simplify-group-tools-from-chat-evidence/overlap.md) 收敛 `reliable-group-work-dispatch`（8–9）与 `fix-mcp-and-template-tool-selection`（14–17）中被替换的旧契约并闭环剩余有效需求（该组三项已于下方阶段 I 全部归档闭环）。
- **归档 `preserve-lossless-agent-history`**：基于最新主 spec 逐段合并 7 份增量，完成独立后审与归档，让 68+ 核心代码文件落入干净主线。

### 阶段 C · 已完成并归档（2026-12-26，C1 + C2）：独立小 change 修复 C++ Sidecar / 桌面壳 / Web / Android P0 硬 Bug

> **状态**：**C1 与 C2 均已完成、通过独立前审与独立后审并归档**（`openspec/changes/archive/2026-12-26-harden-sidecar-ffi-and-runtime-safety` 与 `openspec/changes/archive/2026-12-26-harden-desktop-shell-web-and-mobile-contracts`；全量 106 份主规格校验通过、`sync_regression_cases.py --check` 同步 2,946 条用例、`check_native_sources.py` 通过）。
> - **C1 实证**：Catch2 56/56（3,764 assertions）、Rust `gateway::tests` 2/2 + 5/5 `--ignored` 真实 DLL；开发版原地更新 Release `sidecar.dll`（`49c29a2f...`）并完成 GBK `grep_file` 崩→修前后真实验证（`ALERTS=0`，截图 `build/history-review/stage-c1-gbk-accept.png`）；独立后审 `b3ad618c` PASS。
> - **C2 实证**：Desktop Shell xUnit 37/37（含 STA 托盘点击延迟释放、后台线程告警 UI 编组、64 KiB 上限、多线程 `SafeJobHandle` 并发释放、核心退出句柄清理）、Rust 移动端 `group.task.get(publicOnly:true)`/`videoAnalysis.setDefault` 与 CLI 目录 13/13、Web Vitest 68/68（742/742 用例）+ `vite build`、Android JVM `ImageSelectionTest` 4/4；开发版原地构建 `shell/dist/AliasAgent.Desktop.exe` 并验证真实 GUI 截图（`build/history-review/stage-c2-dev-accept.png`）、实时 `workspace.inspect`（`firstSeq/lastSeq/loadedCount`）、实时 `group.task.get(publicOnly:true)` 与礼停 `core.shutdown`（`exit=0, ALERTS=0`, 16706 释放）；独立后审 `9361d4ac` PASS。
> - **明确限制**：本次无人值守 PC-only 环境未提供真机 Android 手机，Android 端媒体选择器与 WebView 崩溃恢复仅覆盖本地 JVM 单测，真机 GUI 仍为待验。

**为什么排在阶段 D 全产品大回归之前**：当前存在跨 FFI 直接崩进程、浏览器超时永久死锁、桌面壳忙时误判失联强杀、移动端必报 `-32601` 与 Android 音视频静默拦截等确定性故障。必须先按模块开聚焦的独立 change 把这些硬 Bug 修掉，避免带着已知崩溃和死锁去跑大批量全测。

- **C++ Sidecar 崩溃、死锁、安全与路径**：
  - 跨 FFI 异常安全（Critical）：为 [context_api.cpp](../sidecar/src/context_api.cpp) 缺失的 `glob_file`、`grep_file`、`read_image`、`read_clipboard_image`、`list_dir` 统一套用 `guarded(...)`；在 [tools.cpp](../sidecar/src/tools.cpp) 捕获 `nlohmann::json::exception`（不再只抓 `parse_error`），并在 `grep_file`/`glob_file` 等处 `dump()` 传入 `error_handler_t::replace`，根治模型传 `null` 可选参或搜索命中 GBK/非 UTF-8 文件时触发 `std::terminate` 崩溃。
  - 浏览器 worker 死锁与句柄安全（High）：修正 [browser.cpp](../sidecar/src/browser.cpp) 的 `stop_worker()`，先终止后代进程树与 worker 再 `g_stderr_thread.join()`；为 `start_worker()` 的 `CreateProcessW` 补充 `PROC_THREAD_ATTRIBUTE_HANDLE_LIST` 避免跨线程继承子进程管道；为 `shutdown_worker_atexit()` 与 `browser_available()` 探针全局状态补同步保护。
  - 联网工具崩溃、SSRF 与泄漏（High/Medium）：修复 [openai_transport.cpp](../sidecar/src/openai_transport.cpp) 的 `parse_openai_event` 捕获 `json::exception` 与类型校验（避免异常逃逸进 libcurl）、兼容无空格 `"data:"`、修复 `create_openai_curl_handle` 每次请求泄漏 `curl_slist`；修复 [web_fetch.cpp](../sidecar/src/web_fetch.cpp) 的 URL 主机解析（阻断 `user@host` 绕过 SSRF 预检、修复 IPv6 `[...]` 被 `:` 截断与 `is_blocked_ipv6` 漏判 `::/128`）、限制 curl 回退解压后体积、修复 `strip_html_tags` 漏删带属性 `<script>`/`<style>` 及 `_popen` 选 Python 逻辑；修复 [search_provider.cpp](../sidecar/src/search_provider.cpp) 的 `dispatch_web_search`（消除 `std::future` 析构持全局锁阻塞 60s、补 `error_handler_t::replace` 及 ZhipuAI/SearXNG 字段类型校验）；确保 `web_search`/`web_fetch` 路径初始化 `curl_global_init`，避免 [gateway.rs](../rust/core-host/src/gateway.rs) 频繁 `FreeLibrary`。
  - Spill、工作区判定与宽字符路径（Medium/Low）：移除 [spill.cpp](../sidecar/src/spill.cpp)（`shape_stream`）256 字节定长缓冲以防群聊长路径截断 `read_spill` 提示，修复 `read_request` 有符号 64 位溢出 UB 与整文件读入内存；修复 [tools.cpp](../sidecar/src/tools.cpp)（`is_within_workspace`）在 Windows 上的大小写敏感与盘符根（如 `E:/`）误拒；替换 [command_tool.cpp](../sidecar/src/command_tool.cpp)、`browser.cpp`、`web_fetch.cpp` 的 `*A` Win32 API 为宽字符实现；修补 `model_gateway.cpp` 无尾换行末帧未刷出与崩溃转储持锁、`subprocess.cpp` 部分建管失败泄漏与无超时 `Sleep(1)`、`context_api.cpp` 裸 C API `resolve_handle` TOCTOU 及 `ModelGateway` 回调清理。
- **Windows 桌面壳、Web 与 Android 稳定性、协议对齐与性能**：
  - 桌面壳稳定性：修复 [CoreReadinessProbe.cs](../shell/AliasAgent.Desktop/CoreReadinessProbe.cs)（`AttemptOnceAsync`）与 [CoreShutdownSender.cs](../shell/AliasAgent.Desktop/CoreShutdownSender.cs)（`RequestAsync`，并加响应上限），按 JSON-RPC `id` 匹配响应并跳过服务端推送的 `agent.event`；将 [CoreOutputDrain.cs](../shell/AliasAgent.Desktop/CoreOutputDrain.cs) 的 `ReportDropsIfDueLocked` 写盘移出 `_gate` 锁外；将 [ShellApplication.cs](../shell/AliasAgent.Desktop/ShellApplication.cs) 的 `onConnectionOutage` 托盘提示切回 UI 线程，修复 `RefreshTrayMenu` 每次泄漏旧 `ContextMenuStrip` 及 `CoreLauncher` 保留 `Process` 句柄；改造 [IncidentRecorder.cs](../shell/AliasAgent.Desktop/IncidentRecorder.cs)（`RunNetstat`）异步排水防阻塞恢复；为 [JobObject.cs](../shell/AliasAgent.Desktop/JobObject.cs) 句柄增加 `SafeHandle`/同步保护。
  - 移动端与跨端协议对齐：对齐 [rpc.rs](../rust/core-host/src/native/rpc.rs)（`check_mobile`）与 [GroupProcessRow.tsx](../web/src/group/GroupProcessRow.tsx) / [ProvidersPage.tsx](../web/src/components/ProvidersPage.tsx) 对 `group.task.get` 和 `videoAnalysis.setDefault` 的支持或门控；放开 Android [ImageSelection.kt](../android/app/src/main/java/com/aliasagent/mobile/ImageSelection.kt)（`acceptsRequest`）对音视频上传的支持，修复 [MainActivity.kt](../android/app/src/main/java/com/aliasagent/mobile/MainActivity.kt) 的 `onRenderProcessGone` 漏处理 `previousPage` 与 `imageRequestActive` 重建卡死边界；同步 [protocol.ts](../web/src/protocol.ts) 遗漏的 16 个 `GROUP_RPC_METHODS` 并评估为 `RpcClient.request` 增加超时。
  - Web 渲染性能与泄漏：修复 [ReferenceHtmlPreview.tsx](../web/src/components/ReferenceHtmlPreview.tsx) 在 `<StrictMode>` 下 `{ once: true }` 失效并泄漏 Worker；将 [GroupView.tsx](../web/src/group/GroupView.tsx) 的草稿输入订阅与时间线隔离、引入列表虚拟化并稳定 [ChatMarkdown.tsx](../web/src/components/ChatMarkdown.tsx) 的 `remarkPlugins` 引用，消除每次按键全量重绘与重解析；为 [App.tsx](../web/src/App.tsx) 的 `attachmentDataUrls` 与 [sendTracker.ts](../web/src/chat/sendTracker.ts) 增加清理/淘汰策略，补齐桌面端 `initialize()` 失败重试与请求代际守卫；修复 [usePrivateHistory.ts](../web/src/group/usePrivateHistory.ts) 被新群消息中断翻页的问题。

> **2026-12-27 用户拍板新顺序（基于已提交基线 `f595423`）**：阶段 A / B / C1 / C2 已完成并归档提交；接下来按 **阶段 C3（修 `simplify-group-tools` C1/A 与 Kimi 代理摘要 `max_tokens` HTTP 400）→ 阶段 E（提前执行：拆除 `legacy-maintenance` 脚手架、清理 199 个死触发器、已获授权统一 `AGENTS.md`/`CLAUDE.md`/`.claude/hooks/` 与构建/仓库卫生）→ 阶段 D（最终压轴：最干净基线上的全产品回归，Android 端采用本地 Android 模拟器 AVD 测试）** 顺序推进。

### 阶段 C3 · 已全部归档（C3-2 于阶段 C3 归档，C3-1 后续于阶段 I1 闭环归档，2026-12-27）

> **状态**：**阶段 C3 当轮仅放行并归档 C3-2，C3-1 遗留 A/C1 已于下方阶段 I1（`bc9c8885` PASS）补强 `dispatch.rs` 并通过开发版原题实测归档**。
> - **C3-2 已归档**：`openspec/changes/archive/2026-12-27-fix-proxy-summary-max-tokens`（独立后审 `57553f43` 二轮复核 PASS）。Rust `model::tests` 12/12、`brief` 零窗口保护测试 1/1、真 `sidecar.dll` 代理测试 `proxied_summary_retries_once_with_dynamic_max_tokens_and_caches -- --ignored` 1/1；唯一开发版原群 `f3765619-e220-4326-90b4-8d981a6488b7` 真实 `magpie` / `kimi/kimi-for-coding-highspeed` 实测确认无损成对记录 `5b70f5df`（`failed`, `reqMax=null`）→ `9de2943e`（`completed`, `reqMax=32768`, `accepted=true`, `lo=3466..3467`, `actualOutputTokens=298`），截图 `build/history-review/stage-c3-kimi-summary.png`（`ALERTS=0`），并已更新 `Docs/known-bugs.md`。
> - **C3-1 历史首败记录（已于阶段 I1 闭环归档）**：阶段 C3 当轮完成 `6.1c`（`dispatch.rs` 标点/空白归一化与 `dispatch_` 25/25 协议测试），原题复验 A（`a5d1c65b-cf5c-49c5-a8a7-ba71ff3d208f`，截图 `stage-c3-simplify-a.png`）与 C1（`2987f002-a022-4daa-97e9-2e91615b3d31`，截图 `stage-c3-simplify-c1.png`）未通过，当轮未放行；后续在**阶段 I1** 补强 `6.1d` 并通过 A（`d922ce38`）与 C1（`9c866903`）开发版实测及独立后审 `bc9c8885` PASS，已归档至 `openspec/changes/archive/2026-12-27-simplify-group-tools-from-chat-evidence`。

**为什么排在阶段 E 与阶段 D 之前**：阶段 A 与阶段 B 在真实开发版实测中暴露出两个明确可复现的真实缺陷——`simplify-group-tools-from-chat-evidence` `6.2` 的 C1 混批纠正对标点微调仍死锁拒绝（即使携带显式 `correction` 键），以及自定义多模型代理（如 `magpie` 上 `kimi/kimi-for-coding-highspeed`）摘要请求省略 `max_tokens` 返回 HTTP 400。先用小步改动闭环这两处真实缺陷，才能让后续阶段 E 清理和阶段 D 全测建立在零已知阻塞缺陷的基础上。

- **[simplify-group-tools-from-chat-evidence](../openspec/changes/archive/2026-12-27-simplify-group-tools-from-chat-evidence/tasks.md) 收尾（`6.1c` → `6.1d` → `6.2` → `6.3`，已于阶段 I1 归档）**：修复 `rust/core-host/src/native/chat/work/dispatch.rs` 中 `Rejected::matches` 与混批纠正诊断回显，补充协议回归测试，于阶段 I1 完成 A 与 C1 开发版实测并经独立后审归档，同步收口 `reliable-group-work-dispatch` / `fix-mcp-and-template-tool-selection` 重叠项。
- **[fix-proxy-summary-max-tokens](../openspec/changes/archive/2026-12-27-fix-proxy-summary-max-tokens/proposal.md)**：修复自定义/本地多模型代理访问严格 Anthropic `/v1/messages` 上游模型时摘要（`seam` / `l1` / `l2` / `brief`）因省略 `max_tokens` 触发 HTTP 400 的缺陷；严格遵守 `TODO.md` 顶部零压缩魔数硬约束，通过首次 HTTP 400 回退到模型目录 `max_output_tokens` / 剩余窗口动态上限并按 `(base_url, model)` 缓存，在开发版用真实 `kimi/kimi-for-coding-highspeed` 验证恢复并无损保留首次 400 与成功重试原件。

### 阶段 E · 已完成、独立后审 PASS 并归档（2026-12-27）：拆除一次性脚手架与规则/仓库卫生治理

> **状态**：**已完成、独立后审 PASS（`a5ea787b`）并归档**（`openspec/changes/archive/2026-12-27-retire-legacy-maintenance-and-repo-hygiene`）。
> - **实证**：Rust 统一 6-crate workspace（`rust/Cargo.toml` + `.cargo/config.toml` + 统一 `rust/Cargo.lock`）`cargo build --locked --bins` 0 警告，`cargo test` 468+11+1 全绿（`acp_host_pipes_cancel_and_reap` 与 `retired_boundary_triggers_dropped_only_when_completed_preserving_chats` 通过）；桌面壳 xUnit **209/209** 全绿（全部 6 项 `ReleaseLaunchLayoutTests` 无 `pwsh.exe` 恢复通过、全部 3 项 `ShutdownTimeoutEvidenceTests` 通过）；Web 构建 + Vitest **68/68 文件 741/741** 全绿；唯一开发版实测确认 `%USERPROFILE%\.aliasagent-dev\aliasagent.db` 中 `boundary_*` 死触发器由 `199` 降至 `0`（20 个有效触发器与 21 会话 / 414 消息完好），截图 `build/history-review/stage-e-dev-accept.png` 确认侧栏已移除退役按钮，`ALERTS=0` 正常退出并释放端口 `16706`。

**为什么提至阶段 D 之前**：`legacy-maintenance` 一次性历史清理已在开发版完成（`legacy_boundary.completed` 已置位），但跨三端常驻脚手架（~1,600 行）与开发版库中 199 个 `boundary_*` 死触发器仍在每次写入时持续空转；同时本机缺少 `pwsh.exe` 导致 7 条工程测试被排除。在进入最终全量回归前先完成 [retire-legacy-maintenance-and-repo-hygiene](../openspec/changes/archive/2026-12-27-retire-legacy-maintenance-and-repo-hygiene/proposal.md)，既能给全测减负、提升 dev 库性能，也能把 `pwsh`/测试基线一次拉齐。

- **拆除一次性清理脚手架与死触发器**：移除 `rust/core-host/src/native/chat/legacy*`、`web/src/components/LegacyReview.tsx`、`shell/AliasAgent.Desktop/MainForm.cs` `BindReview` 及配套测试/RPC/CLI 入口；数据库启动时在确认 `legacy_boundary.completed IS NOT NULL` 后自动无损清理残留的 `boundary_*` 触发器（不动任何用户聊天、消息与历史表）。
- **消除规则矛盾与历史残留（已获用户授权）**：删除 [CLAUDE.md](../CLAUDE.md) 与 [AGENTS.md](../AGENTS.md)/[TESTING.md](TESTING.md) 冲突的 `--profile daily` 规则及 `AGENTS.md` 过期的 Rust 阶段 1 条目；修正 [.claude/hooks/ensure-adversarial-verify.sh](../.claude/hooks/ensure-adversarial-verify.sh) 中与 `CLAUDE.md` 直接相反的 `refuted=true` 注入；清理 `CLAUDE.md`、`TODO.md`、[known-bugs.md](known-bugs.md) 与 11 份主 spec 中残留的已删 Flutter/Dart 路径，修剪 `known-bugs.md` 已解决项（不改动任何历史归档目录）。
- **构建与仓库卫生**：将 `rust/` 下 6 个独立 crate 合并为单一 Cargo workspace（`rust/Cargo.toml`）；将 [build_windows_release.ps1](../scripts/build_windows_release.ps1) 与 [rebuild_sidecar.ps1](../scripts/rebuild_sidecar.ps1) 硬编码的 `'Visual Studio 18 2026'` 改为 `vswhere.exe` 自动探测；将 `pwsh` 调用点兼容回退到 `powershell.exe`（恢复本机 `ReleaseLaunchLayoutTests` 6 项与 `acp_host_pipes_cancel_and_reap`）；提取 `web/e2e/*.mjs` 重复的 `msedge.exe` 查找公共 helper、移除 `scripts/capture_group_cli_readback.ps1` 硬编码随机目录 `aliasagent-advanced-preview-n6Bk4l`、修复当时尚存的 `scripts/setup_searxng.bat` 路径转义（该脚本后续已于阶段 H2 随停用的 SearXNG 一起删除）并补 `.gitattributes` 统一换行符；清理根目录残留的临时测试日志（`tmp_*.log`、`final-openspec-validate.log` 等）。

### 阶段 D · 干净基线 5 栈工程全绿 + 桌面/模拟器冒烟实证完成；2,955 项完整全测手册与配对移动端 WebView 仍待续测（2026-12-27）

> **状态**：**未宣称全量手册通过（工程 5 栈全绿 + 干净基线桌面/模拟器首启已实证；完整 2,955 项手册与配对移动端交互保持开放）**。
> - **干净基线 5 栈工程实证**：C++ Sidecar Catch2（`~[live]`）**443 用例 / 5,780 断言全绿**；Rust 6-crate workspace 全部单测（core 468 + CLI 11 + `task_cli` 1 + 音频/音乐 5 crate）+ 真实 `sidecar.dll` 网关测试 6/6 全绿；Desktop Shell xUnit **209/209**；Web `vite build` + Vitest **68 文件 / 741 用例全绿**；Android JVM **10/10**（`ImageSelectionTest` 4/4 + `PairingAddressTest` 6/6）+ 全新 `app-debug.apk`；静态校验 `openspec validate --specs` **106/106**、`check_native_sources.py` **4,633 文件**、`sync_regression_cases.py --check` **2,955 用例**通过。
> - **唯一开发版桌面端干净基线实证**：原群 `阶段D·干净基线全量回归`（`cd1685c2-e92c-487e-ac39-4f91de95fee8`）执行真实模型与 `get_current_time` / `read_file` / `glob_file`，`completeness=complete`，`ALERTS=0`，截图 `build/history-review/stage-d-desktop-regression.png`，礼停后端口 `16706` 释放。
> - **本机 Android 模拟器 `rustmobile`（Android 15 / API 35 / x86_64）实证**：安装并冷启动全新 `app-debug.apk`（含阶段 C2 `MainActivity.kt` / `ImageSelection.kt` 加固），`TotalTime=801ms`，`ANDROID_CRASHES=0`，只读截屏 `build/history-review/stage-d-android-launch.png` 验证配对引导界面正常渲染，随后干净关闭模拟器。
> - **如实留存缺口**：① 本次未逐项跑完 `Docs/Regression/README.md` 全部 2,955 条 `$aliasagent-full-test` 明细；② Android 仅在本地模拟器 `rustmobile` 验证冷启动界面（无实体真机手机），且依无人值守禁令未生成新限时配对码、未动开发版既有 `https://cardinal1995.cpolar.cn` 配对设备，配对后的移动端 WebView 实时聊天与音视频媒体选择上传仍待有人值守交互补验；③ `simplify-group-tools-from-chat-evidence` A/C1 与 `correct-context-calibration-and-threshold-fallback` 保持开放。

**为什么放在阶段 C3 与阶段 E 之后**：在修完已知真实缺陷、拆除一次性清理脚手架并统一规则/测试基线之后，再按 [常设全量手册](Regression/README.md) 推进全产品回归，所有结论都能直接落在最终干净版本上；同步跟进 `correct-context-calibration-and-threshold-fallback`（26–27）在上游身份可证实后的闭环。
- **Android 验收范围（2026-12-27 用户明确裁定）**：使用本机已就绪的本地 Android 模拟器虚拟设备 `rustmobile`（Android 15，API 35，x86_64，见 [AGENTS.md](../AGENTS.md#本机-android-模拟器)：`E:/Projects/AliasAgent/build/rust-android-emulator-37.3.10/emulator/emulator.exe`、`ANDROID_AVD_HOME=E:/Projects/AliasAgent/build/mobile-transport-avd-546fa393/`、`rustmobile.avd/` 及 `stock-image/x86_64/system.img`，均已实测核对存在且 `-list-avds` 返回 `rustmobile`）覆盖 Android 客户端 GUI 验收（包括阶段 C2 音视频媒体选择与 WebView 恢复及全量手册 Android 项）；验收记录须如实标明来源为本地 Android 模拟器 `rustmobile`（无实体真机手机）。

### 阶段 F · 已完成、独立后审 PASS 并归档（2026-12-27，F1 + F2 + F3）：日常代码开发生产力闭环

> **状态**：**F1、F2、F3 均已完成、通过独立前审与独立后审（`VERDICT: PASS` × 3）并归档**（基于基线提交 `8caeb95`；全量 106 份主规格校验通过、`sync_regression_cases.py --check` 同步 2,970 条用例、`check_native_sources.py` 通过）。
> - **F1 实证（[归档目录](../openspec/changes/archive/2026-12-27-harden-coding-tools-and-group-markdown/execution.md)）**：C++ Catch2 `~[live]` **446 用例 / 5,830 断言全绿**，同步开发版 `sidecar.dll`（`fbdb67b2...`）；Web `tsc --noEmit && vite build` + Vitest **68 文件 / 743 用例全绿**；唯一开发版原群 `阶段F1·编码工具与表格验收`（`229fa823-0d7f-450c-82c8-8ced43512cda`、`seq=3678`/`3681`）实证 `run_command` 省略 0 字节 `stderr` spill、GFM 表格与单元格内可点击文件引用正常渲染，截图 `build/history-review/stage-f1-dev-accept.png`（`ALERTS=0`）；独立后审 `247746d2` PASS。
> - **F2 实证（[归档目录](../openspec/changes/archive/2026-12-27-improve-dev-group-roles-and-tool-grants/execution.md)）**：Rust 6-crate workspace **496 单测全绿 / 0 警告**；唯一开发版实测 `template.list` 返回 `rolePresets`（`dev-owner(10)`、`dev-coder(12)`、`dev-reviewer(10)` 且审查员不含 `write_file`/`edit_file`）；原群 `阶段F2·开发角色与认领解锁验收`（`07af6374-81ea-4bec-bbb5-5342d1a4c37a`、`seq=3688`→`3689`→`3694`）实证编码员认领后收到 `"unlockedTools":["edit_file","load_skill","read_spill","run_command","write_file"]`（与 `history_events` 请求工具差集 `49867 \ 49793` 1:1 精确一致），立即解除预认领误判并执行 `run_command` 交付 `F2-CLAIM-OK` 由群主结项 `done`，截图 `build/history-review/stage-f2-dev-accept.png`（`ALERTS=0`）；独立后审 `9b3059be` PASS。
> - **F3 实证（[归档目录](../openspec/changes/archive/2026-12-27-streamline-external-agent-dev-workflow/execution.md)）**：Rust 6-crate workspace **499 单测全绿 / 0 警告**（含 `aliasagent` CLI 13/13 与 `route_contract` 2/2）；本机 stdio `aliasagent mcp-server` 实测 9 工具、`--participant-only` 严控 6 工具（含 Windows UTF-8 BOM 兼容与真实 `tools/call aliasagent_participant_whoami`）；唯一开发版端到端狗粮实测外部调用者 `Antigravity·F3验收`（`dcac17d0-fa47-4d83-bae8-346b767cbf23`）经 `dev-group open` 建群 `阶段F3·外部Agent狗粮开发验收`（`369cd25b-e399-430f-8793-0cf4d6711ff9`）、`dev-group delegate-wait` 派工 `W44014a99`（编码员 `read_file` + `run_command`、审查员只读复核、群主结项 `done`）、显式 `participant receipt` 返回 `delivery.{publicSeqs, works}` 与 `dev-group summary` 读回，截图 `build/history-review/stage-f3-dev-accept.png`（`ALERTS=0`）；独立后审 `caa7b7de` PASS。

**已交付能力**：
- **F1 · [编码工具链与群聊 Markdown 表格/换行加固](../openspec/changes/archive/2026-12-27-harden-coding-tools-and-group-markdown/proposal.md)**：已完成空流省略 0 字节 `spill`、起进程失败保持中文 `error` 并透传结构化 `os_error`/`os_error_message`、`read_spill` 返回 `next_offset`/`nearest_valid_offset`、批量 `edit_file` 重叠返回 `pairs`、`ChatMarkdown` 仅表格 GFM 扩展（不破坏中文标点裸 URL）与群聊单行换行保留。
- **F2 · [开发群角色预设与认领后工具解锁交接](../openspec/changes/archive/2026-12-27-improve-dev-group-roles-and-tool-grants/proposal.md)**：已完成 `group_work(claim)` 复用 `work::surface` 同源动态授权计算并返回排序后的 `unlockedTools`（兼容幂等重放、不放宽空闲限制），以及 `template.list` 只读 `rolePresets`（`dev-owner`、`dev-coder`、`dev-reviewer`）。
- **F3 · [外部编程 Agent 协作流与本机 MCP 封装](../openspec/changes/archive/2026-12-27-streamline-external-agent-dev-workflow/proposal.md)**：已完成显式 `participant receipt` 在持有 `can_read` 时附带只读公开 `delivery.{publicSeqs, works}`（保持 `?chat=participant` 非管理边界、`participant events` 无正文与 `post`/`delegate` 重放稳定）、`aliasagent dev-group {open, delegate-wait, summary}` 及本机 stdio `aliasagent mcp-server [--participant-only]`。

### 阶段 F 增量 · 已完成、独立后审 PASS 并归档（2026-12-27，首个实战开发群自举小 change）：`dev-group open` 直接套用 `rolePresets`

> **状态**：**已完成、独立后审 PASS（`7d984d84`）并归档**（`openspec/changes/archive/2026-12-27-apply-role-presets-in-dev-group-open`）。本变更由外部调用者（`dcac17d0`）在唯一开发版实战开发群 `实战·dev-group open 角色预设`（`e2476d2c-b407-4c6d-8121-e1024973ccc7`）内派发，由群成员完成编码（`W251c1b32` `done`）与只读代码审查（`W20e30334` `done`），随后完成全量 Rust 6-crate 单测（**503 passed / 0 warnings**，含 CLI **17/17**）与唯一开发版真实验收（负例未知预设退出码 `2` 不建群；正例一键新建群 `6227a31b-7410-4171-9d04-6ab2197f2fe9`，`group.list` 持久化读回核实群主/审查员不含 `write_file`/`edit_file` 且如实报告 `omittedTools=["job_output","job_list","job_kill"]`；本机 stdio MCP 9/6 工具实测；实窗截图 `build/history-review/stage-f-delta-role-presets-accept.png`，`ALERTS=0`）。

- **[apply-role-presets-in-dev-group-open](../openspec/changes/archive/2026-12-27-apply-role-presets-in-dev-group-open/execution.md)**：
  - `aliasagent dev-group open` 支持向后兼容的 `<名称>:<模板>[:<角色预设>]`，MCP `aliasagent_dev_group_open` 增加可选 `rolePreset` 字段（`--participant-only` 严守 6 工具边界不变）；
  - 仅在指定预设时先查 `template.list`，在建群前拦截未知预设/缺失模板/非数组 `tools`，将 `preset.tools ∩ template.tools`（只收紧不越权）与 `preset.systemPrompt` 作为 `overrides` 原子随 `group.create` 提交，并返回结构化 `appliedPresets`（含 `omittedTools`）。

### 阶段 H（组合一 · 已完成、整批独立复审 PASS、已归档并发布 Windows `1.8.1` 正式版）：生产力体验打磨、Sidecar 清债与发布 `1.8.1` 正式版

> **状态**：**H1、H2、H3 全部完成、通过独立后审（`71748270` / `d6d1be5f` / `4534c95d` `VERDICT: PASS` × 3）与整批收尾复审（`55c05faf` `VERDICT: PASS`）并归档；Windows `1.8.1` 正式版已构建、校验并安装就绪**。2026-12-27 用户拍板按「先组合一（阶段 H）→ 后组合二（阶段 I）」顺序推进，并授权有益于日常开发的能力可直接发布正式版用上。
> **为什么排在阶段 I 之前**：三项改动均为确定性工程与交互收益（不赌本地模型在历史刁钻题面上的随机发挥），可全程由 AliasAgent 开发群配合实现/复核并快速闭环；完成后顺手打包安装 `1.8.1` 正式版，把 `rolePresets` 一键建群与这批打磨立即用于后续阶段 I 及日常开发。

- **H1 · [外部 Agent 协作流体验打磨（CLI + MCP）](../openspec/changes/archive/2026-12-27-polish-dev-group-workflow/execution.md)**（**已完成、独立后审 `71748270` PASS 并归档**）：消除 `dev-group delegate-wait` / `wait` / `mcp-server` 轮询 stderr 刷屏（CLI ≤ 1 行、MCP 0 行）；新增只读 `dev-group list`（`{groups, totalMatched}`）与 `dev-group wait`（回填 `requestId`、防误匹配历史结果、拒 `published`）及对应 MCP 工具（11/6 目录）；Rust 6-crate 506 单测（含 CLI 20/20）0 警告，唯一开发版实测 `dev-group list`、短超时 `exit=5 → dev-group wait exit=0`、MCP 1500ms 等待 `STDERR=0` 与实窗截图 `stage-h1-dev-accept.png`（`ALERTS=0`）全通过。
- **H2 · [彻底移除停用的 SearXNG 死代码与补全 FFI 环形缓冲回绕测试](../openspec/changes/archive/2026-12-27-remove-dead-searxng-and-harden-tracing-tests/execution.md)**（**已完成、独立后审 `d6d1be5f` PASS 并归档**）：彻底删除 `searxng_search.{cpp,h}`、`searxng_harness.h`、`setup_searxng.*`、`start_searxng.bat`、`tools/searxng/` 并清理 `.gitignore`、`DEBUGGING.md`、`Docs/Regression/tools.md` 与用户指南残留（限定范围 `SEARXNG_RESIDUAL_COUNT=0`，旧 `"searxng"` 配置键静默兼容）；补齐 `crash_set_log_dir_for_tests` 与 `ffi_tracing_test.cpp` 300+ SSE 事件回绕及 `dump_ffi_ring_buffer()` 断言；Catch2 `~[live]` **442 用例 / 6,586 断言全绿**，Rust 真 DLL 网关 **5/5**，同步开发版 Release `sidecar.dll`（`SHA256=6111E20C...`）并在唯一开发版核实加载与实窗截图 `stage-h2-dev-accept.png`（`ALERTS=0`）。
- **H3 · [外部执行器轮次实时阶段外露与模板页 Provider 指引](../openspec/changes/archive/2026-12-27-improve-external-turn-progress-and-template-guidance/execution.md)**（**已完成、独立后审 `4534c95d` PASS 并归档**）：Rust `core-host` 新增瞬态 `emit_phase`（`external.phase` 不落 `messages` 表，覆盖 Codex/Antigravity `starting`/`thread`/`sending`）；Web 单聊与群聊按成员隔离渲染并在 `displayPart` / 文本 / 思考 / 工具 / 失败 / 结束 / 重连清除；模板页新增无 Provider 提示与执行方式无外部执行器内联指引；Rust 6-crate **507 单测 0 警告**，Web `tsc` + `vite build` + Vitest **68 文件 / 749 用例全绿**，唯一开发版核验模板列表与编辑器实窗截图（`stage-h3-templates-list.png`、`stage-h3-template-editor.png`，`ALERTS=0`）；如实标注无人值守下 `codex.auth.status=signedOut` 故真实外部模型轮次待登录后补验。
- **阶段 H 收尾与 Windows `1.8.1` 正式版（已完成）**：整批独立复审 `55c05faf` PASS（`openspec validate --specs` 106/106、`sync_regression_cases.py --check` 2,980、`check_native_sources.py` 4,682 文件全通过）；已备份日常库至 `%USERPROFILE%\.aliasagent\backups\pre-1.8.1-20261227`，独立构建并安装至 `%LOCALAPPDATA%\Programs\AliasAgent\AliasAgent-1.8.1-win-x64`（保留 `1.8.0` 可回滚，开始菜单快捷方式 `AliasAgent.Desktop.lnk` 已指向 `1.8.1`），通过 `test_windows_release.ps1` 逐字节清单校验（572 文件，`manifest SHA256=C31E3160...`、`cli SHA256=410260A8...`）、无窗口 `AliasAgent.Desktop.exe --selftest`（`exit=0`）与 `aliasagent.exe --help`（`AliasAgent CLI 1.8.1`）；遵循规则未自动启动日常正式版 GUI。

### 阶段 I（组合二 · 已全部完成、整批独立复审 PASS、已归档并发布 Windows `1.8.2` 正式版）：历史活跃 OpenSpec 规格清仓

> **状态**：**I1、I2、I3 全部完成、通过各自独立后审（`bc9c8885` / `e0e74853` / `588397f7` `VERDICT: PASS` × 3）与整批收尾复审（`9213228c` `VERDICT: PASS`）并归档；Windows `1.8.2` 正式版已构建、校验并安装就绪**；主规格 106/106 校验通过、回归手册 2,913 用例同步通过、Rust 6-crate 全量 510 单测 0 警告。全部历史失败记录与原群聊天均保留在开发版不删除。

1. **I1 · [simplify-group-tools-from-chat-evidence](../openspec/changes/archive/2026-12-27-simplify-group-tools-from-chat-evidence/execution.md)**（**已完成、独立后审 `bc9c8885` PASS 并归档**）：补强 `dispatch.rs` 混批与批次纠正诊断回显并保护 `p.issue="mixed"`（`6.1d`），同步 `specs/agent-group-chat/spec.md` 与阶段 A 主规格对齐；唯一开发版实测 **A**（`d922ce38`，27.795s 真并行交集、无重复摘要、双项 `done`，截图 `stage-i1-simplify-a.png`）与 **C1**（`9c866903`，周字节数→显式 `release`→许接手同 `W2a94831e` 测哈希→林 `done`，截图 `stage-i1-simplify-c1.png`）双双通过，叠加既有 **B**（`60fbfc13`）与 **C2**（`a4434393`，阶段 A 清理后无补截窗口图已如实说明）全部闭环，归档并同步 10 份主 spec。
2. **I2 · [fix-mcp-and-template-tool-selection](../openspec/changes/archive/2026-12-27-fix-mcp-and-template-tool-selection/execution.md)**（**已完成、独立后审 `e0e74853` PASS 并归档**）：前审 `3479c173` 对齐 `4.3` 后 I1 口径并验证 `mcp` 36/36 + `TemplatesPage` 22/22 全绿；首轮 `parcel27`（`c4089ca6`）暴露并修复了 `f8eb0f2` 引入的单人群「显式发布后群主自领」调度回归（`handoff.rs`/`group_handoff.rs`/`group_execution.rs`/`surface.rs`）；按用户 2026-12-27 明确裁定改用已获准网关模型（`magpie` / `deepseek/deepseek-flash`，新建隔离模板 `验收·接入小周·网关`）并通过双独立实验审查（盲审 `0337ad79` PASS + 判据 `89a3513c` PASS）；首轮网关实测 `parcel27g`（`42ce7353`，保留首败）暴露并修复了 `work/surface.rs` 未认领前遗漏 MCP 受锁能力与单人先 `publish` 后 `claim` 披露及 `turn_key` 对齐缺陷（新增确定性单测、Rust 6-crate **510/510** 全绿 0 警告）；修复后同条件复验 `parcel27g2`（`3a1e0e62`，单工单 `W55a85bf1`，单执行 `2a9811a2`，同代 `ec3b0531`，`work_read_receipts` 仅计 `read_text_file`、4/4 `work_proofs.source` SHA-256 绑定重算吻合、9 份上传快照零泄漏、因果序 `3975<3976<3981`、`取件凭证 0091-P27G2-F118DA6A-042` 公开原样交付、实窗截图 `stage-i2-mcp-parcel27g2.png`、仅注销 `parcel27g2`、`ALERTS=0`）一次通过全部 5 项判据，归档并同步 2 份主 spec。
3. **I3 · [reliable-group-work-dispatch](../openspec/changes/archive/2026-12-27-reliable-group-work-dispatch/execution.md)**（**已完成、独立后审 `588397f7` PASS 并归档**）：前审 `efa9e0fb` 核实 3 份增量规格与后 I1/F2 零冲突；追加 `live.md` F 组并通过双独立实验审查（盲审题面 `20738abd` + 评判标准 `1585d1de` 双 `PASS`）；唯一开发版本地 Qwen3 4B 实测 F 组（`bd45b52b`，`post27f`）一次通过全部 5 项判据：小林单项发布 `Waf9f8dc4`（`inviteMember="小周"`）、小周单次认领获 `unlockedTools`、同执行同代 `generation=76639aa2` 连接 `post27f` 并实读 `0047-F27-1A629FD2-091`（含前导零、零泄漏、小林零注册零代读）、小周公开交付后小林上下文确认并 `complete` 至 `done`、同窗截图 `stage-i3-dispatch-post27f.png`、仅注销 `post27f` 且释放进程/监听，归档并同步 3 份主 spec。
4. **阶段 I 收尾与 Windows `1.8.2` 正式版（已完成）**：已备份日常数据根至 `%USERPROFILE%\.aliasagent\backups\pre-1.8.2-20261227`，复用已校验 `1.8.1` 的 `native/` 与 `web/dist/` 并编译最新 Release Rust 核心与桌面壳，安装至 `%LOCALAPPDATA%\Programs\AliasAgent\AliasAgent-1.8.2-win-x64`（保留 `1.8.1` 等历史版本可回滚，开始菜单快捷方式 `AliasAgent.Desktop.lnk` 已指向 `1.8.2`），通过 `test_windows_release.ps1` 逐字节清单校验（572 文件，`manifest SHA256=8C6E6809...`、`core SHA256=80A10DD0...`、`cli SHA256=6F4D9B49...`、`desktop SHA256=4EB9C651...`）、无窗口 `AliasAgent.Desktop.exe --selftest`（`exit=0`）与 `aliasagent.exe --help`（`AliasAgent CLI 1.8.2`）；遵循规则未自动启动日常正式版 GUI。

### 阶段 J · 已全部完成、整批独立复审 PASS、已归档并发布 Windows `1.8.3` 正式版（2026-12-27–28，J1 + J2 + J3）：联网解耦、长会话有界载入与 GitHub Releases 归档流

> **状态**：**J1、J2、J3 全部完成、通过各自独立前审（`af338d97` / `1b73303a` / `b42891cc`）、独立后审（`a5d896f8` / `be891aeb` / `b711bcc8`）与整批收尾复审（`9ac62618` `VERDICT: PASS`）并归档；Windows `1.8.3` 正式版已构建、往返归档校验并安装就绪**；三项变更均优先由 AliasAgent 开发群（`1c2702ae` / `ad53128d` / `5a664ab8`，套用 `dev-owner` / `dev-coder` / `dev-reviewer` 预设与网关模型）完成主体实现，再由外部主 Agent 补齐边界审计、回归单测、唯一开发版实窗真实验收与独立终审；主规格 106/106 校验通过、回归手册 2,922 条用例同步通过。

1. **J1 · [解耦 `web_fetch` 与明确搜索后端不可用诊断](../openspec/changes/archive/2026-12-27-decouple-web-fetch-and-clarify-search-availability/execution.md)**（**已完成、独立后审 `a5d896f8` PASS 并归档**）：`catalog.rs` 在无搜索密钥时保留 `web_fetch`、隐藏 `web_search`，`video_tools.rs` 产出 5 字段 `toolStates.web_search`，`search_provider.cpp` 报错列明可配/可用后端名且零密钥回显，并顺手修复首轮实测（`84d40d6b`，保留首败）暴露的 `work/automatic.rs`/`work/surface.rs` 遗漏内置 `web_fetch`/`web_search` 缺陷；C++ Catch2 444 用例 / 6,600 断言、Release `sidecar.dll` 同步（`A9DA81D9...`），唯一开发版复验（`cfdf41f9`）实证公网 `https://example.com/` `done` 与 `http://127.0.0.1/` SSRF 拦截 `error`（截图 `stage-j1-dev-accept.png`，`ALERTS=0`），同步更新 [联网工具指南](user-guide/tools-web.md) 与 [排障指南](user-guide/troubleshooting.md)。
2. **J2 · [长会话上下文投影与摘要来源回查有界载入](../openspec/changes/archive/2026-12-27-bound-long-session-projection-history-load/execution.md)**（**已完成、独立后审 `be891aeb` PASS 并归档**）：`projection.rs`/`model.rs` 分离 `visibility_limit` 与硬区间 `min_seq`/`max_seq`；`recall/sources.rs` 4 处全部有界化（`bounds()` 限 `L2 -> L1` 下钻、`revalidate` 递归有界复核跨摘要引用）；`fold.rs` 在 `chat::Slot` 生命周期挂接含 `summary_originals` 必查与 9 类失效指纹的前缀规划缓存（`selected_prefix_len` + `digest_through`，`compaction_plan.rs` 零修改严守 R1–R4）；新增 1,050 消息 L1+L2 差分等价与全部失效回退测试，Rust 6-crate 全量 **515 通过 / 0 失败 / 0 警告**；唯一开发版在含真实 L2+L1 摘要的 `a517eb00` 群完成连续两轮网关实测（`seq=4156..4159`、`J2-CACHE-OK`、`group.view`/`context.history`/`context.retention.list`/`context.source.read` 全部核实、LZ4 `request` 原件 SHA-256 吻合、截图 `stage-j2-dev-accept.png`，`ALERTS=0`）。
3. **J3 · [标准化 Windows 发布包 ZIP 归档与手动触发 GitHub Releases 工作流](../openspec/changes/archive/2026-12-27-add-github-releases-workflow/execution.md)**（**已完成、独立后审 `b711bcc8` PASS 并归档**）：交付兼容 PS 5.1/`pwsh` 的 `scripts/package_windows_release_zip.ps1`（过 `test_windows_release.ps1` 门禁、源/输出目录隔离、`-Force` 防覆盖、573 条全正斜杠原子 ZIP、UTF-8 无 BOM `.sha256` 与 `-hashes.json`、`-VerifyRoundTrip` 往返双哈希校验）、仅 `workflow_dispatch` 且默认草稿防注入（`run:` 零 `${{ ... }}` 插值、钉死 ripgrep 14.1.1 真实 SHA-256、同步 `--selftest`）的 `.github/workflows/windows-release.yml`、本机验证脚本 `scripts/test_windows_release_packaging.ps1` 及 [桌面壳指南](user-guide/desktop-shell.md#构建完整版本目录) / [README](../README.md) 更新；在只读 `AliasAgent-1.8.2-win-x64`（572 文件）实测全部 7 项 `[PASS]` 且源目录指纹零变化（如实标注云端 `windows-latest` runner 实跑待推送远端后手动触发 `workflow_dispatch`）。
4. **阶段 J 收尾与 Windows `1.8.3` 正式版（已完成）**：基于提交 `efdc932` 备份日常数据根至 `%USERPROFILE%\.aliasagent\backups\pre-1.8.3-20261228`，复用已校验 `1.8.2` 的 `web/dist/` 与原生运行时、注入 J1 新编 Release `sidecar.dll`（`SHA256=A9DA81D9...`）并编译最新 Release Rust 核心/CLI/桌面壳，安装至 `%LOCALAPPDATA%\Programs\AliasAgent\AliasAgent-1.8.3-win-x64`（保留 `1.8.2` 等历史版本可回滚，开始菜单快捷方式 `AliasAgent.Desktop.lnk` 已指向 `1.8.3`），通过 `test_windows_release.ps1` 双哈希逐文件清单校验（572 文件，`manifest SHA256=5b4977fa...`、`core SHA256=E921FE3A...`、`cli SHA256=4a3d586e...`、`desktop SHA256=15AC0635...`）、无窗口 `AliasAgent.Desktop.exe --selftest`（`exit=0`）、`aliasagent.exe --help`（`AliasAgent CLI 1.8.3`）及新脚本 `package_windows_release_zip.ps1 -VerifyRoundTrip` 归档校验（`build/release-packages/AliasAgent-1.8.3-win-x64.zip`，`zipSha256=484f53a1...`）；遵循规则未自动启动日常正式版 GUI。

### 阶段 K · 已全部完成、整批独立复审 PASS、已归档并发布 Windows `1.8.4` 正式版（2026-12-28，K1 + K2 + K3）：开发群长任务稳健化、侧车与工具链清债、聊天错误清晰化与外部会话恢复

> **状态**：**K1、K2、K3 全部完成、通过各自独立前审（`b92f188d` / `bdfb4ab6` / `bd94b68a`）、独立后审（`6a930e88` / `4c0d1085` / `b8ee2d78`）与整批收尾复审（`da1940f5` `VERDICT: PASS`）并归档；Windows `1.8.4` 正式版已完整构建、往返归档校验并安装就绪**；主规格 106/106 校验通过、回归手册 2,932 条用例同步通过、`check_native_sources.py`（4,729 文件）通过；三项变更均优先由 AliasAgent 开发群（`df46b329` / `3ae498af` / `49fbb09a`，套用 `dev-owner` / `dev-coder` / `dev-reviewer` 预设与网关模型，其中 K2 与 K3 直接实战启用 K1 新增的 `--text-file` 与 `dev-group status`）完成主体实现，再由外部主 Agent 补齐边界审计、全量回归、唯一开发版实窗真实验收与独立终审；过程中捕获并从根因修复桌面壳启动期 `core.shutdown` 触发 `MainForm` `ObjectDisposedException` 竞态告警（`ShellApplication.cs` + `CoreCrashHandlingTests.cs`，桌面壳 xUnit 210/210）。

1. **K1 · [开发群长任务委托稳健化与只读进度诊断](../openspec/changes/archive/2026-12-28-harden-dev-group-long-task-workflow/execution.md)**（**已完成、独立后审 `6a930e88` PASS 并归档**）：`dev-group delegate-wait` 支持 `--text-file <路径>`（去 UTF-8 BOM 后判非空）与 `--text -`（stdin）；`participant receipt`（严守 `r.participant` 隔离）与 `dev-group wait`/MCP `aliasagent_dev_group_wait`/`aliasagent_participant_receipt` 全面兼容 `clientRequestId` 与服务端 `requestId`；新增纯只读 `dev-group status` 与 MCP `aliasagent_dev_group_status`（6 子命令 / 12 工具、`--participant-only` 严守 6 工具），同行精确识别 `core_restarted` 阻塞工单并给出标准 `group.work.resolve` 核销模板（零改动 `database.rs` 重启安全不变量）；Rust 6-crate 523 单测（含 CLI 26/26、真实 SQLite 重启 RPC 集成测试 `work_restart_` 3/3）0 警告，唯一开发版原群 `9a1aa91b` 实测 `--text-file`/`--text -`/`wait(requestId)`/`status`（含命中既有真实 `core_restarted` 工单 `Wdee99df1`）与 stdio MCP 12/6 工具（`stderrLen=0`）及截图 `stage-k1-dev-accept.png`（`ALERTS=0`）。
2. **K2 · [侧车搜索确定性、命令工具卡后端标注与脚本/竞态清债](../openspec/changes/archive/2026-12-28-fix-sidecar-determinism-and-tooling-gaps/execution.md)**（**已完成、独立后审 `4c0d1085` PASS 并归档**）：`sidecar/src/tools.cpp` `grep_file` 追加 `--sort path` 与多文件确定性单测（Catch2 `~[live]` 445 用例 / 6,619 断言全绿，Release `sidecar.dll` `164e032d...` 原地同步）；修复 `AddMemberDialog` 连续添加成员刷新竞态（`submitted` 防闪烁、`initial.current.name` 防 `dirty` 误判、`GroupView` 捕获重拉异常走组级横幅不诱导重提）；Web 命令工具卡（`toolResult.ts` / `ToolCard.tsx`）区分内置 `run_command`（`workdir`）、应用桥 `mcp:aliasagent/run_command`（`arguments.workdir`）与 Codex 原生 `command`（`cwd`）后端归属与执行目录；修复 `scripts/capture_windows_release_window.ps1` PS 5.1 兼容（`FindMain` + C# 5 显式 `out` 声明）并为 `.github/workflows/windows-release.yml` 补传 `-CargoTargetDirectory`（`test_windows_release_packaging.ps1` 含新契约全绿、`1.8.3` 源目录零变化）；同步修复验收中捕获的 `ShellApplication.cs` 启动期 `core.shutdown` 触发 `MainForm` `ObjectDisposedException` 竞态并补 `CoreCrashHandlingTests.cs`（xUnit 210/210，原触发条件 2 轮复验 `ALERTS=0`）；唯一开发版双成员群 `32ca3ff6` 实测多文件 `grep_file` 确定性序与显式 `workdir="web"` 的 `run_command`，Windows PowerShell 5.1 直接运行修好的截图脚本截存 `stage-k2-dev-accept.png`（`ALERTS=0`）。
3. **K3 · [聊天错误清晰化与外部执行器失效重建恢复体验](../openspec/changes/archive/2026-12-28-improve-chat-error-clarity-and-external-resume/execution.md)**（**已完成、独立后审 `b8ee2d78` PASS 并归档**）：新增 `web/src/chat/userError.ts` 归口用户可见 RPC/16 类内部错误码与 Codex/Antigravity 协议报错并将 `'group_route 工具同步'` 改为 `'群主路由同步'`（`protocol.ts` 零修改，严守 3 处原始错误串判断与折叠 `<details>` 原文诊断）；Codex/ACP `thread/resume`/`session/resume` 缺失重建时经 `ThreadOpen::merge` 在 catalog 重试保留 `recovered` 标记并在 `turns()` 首轮发出不被 `"sending"` 覆写的瞬态 `external.phase="recovered"` 恢复提示，在 `deliver()` 按需以 16 KiB UTF-8 `floor_char_boundary` 预算分单聊/群聊分支补喂权限内近期公开对话片段（严守 `visibility='public'`/`history_after_seq`/`visibilitySeq`/外部参与者防伪造标注/`format_public` 零本地路径，保留「更早的 native 历史不在本 thread 里且不可恢复」声明，零触碰 `compaction_plan.rs`）；Rust 6-crate **530 通过 / 0 失败 / 0 警告**、Web Vitest **69 文件 / 770 用例全绿**，唯一开发版群 `9a892b20` 实测无副作用错误探测与真实网关对话并用 PS 5.1 截存 `stage-k3-dev-accept.png`（`ALERTS=0`，如实记录本机 `codex.auth.status=signedOut` 未发起登录）。
4. **阶段 K 收尾与 Windows `1.8.4` 正式版（已完成）**：基于提交 `22121ac` 完整编译桌面壳、Rust Release 核心/CLI、Release `sidecar.dll` 与 `web/dist`；备份日常数据根至 `%USERPROFILE%\.aliasagent\backups\pre-1.8.4-20261228`，安装至 `%LOCALAPPDATA%\Programs\AliasAgent\AliasAgent-1.8.4-win-x64`（保留 `1.8.3` 等历史版本可回滚，开始菜单快捷方式 `AliasAgent.Desktop.lnk` 已指向 `1.8.4`），通过 `test_windows_release.ps1` 逐文件清单校验（572 文件，`manifest SHA256=E6081819...`、`core SHA256=6E7ED966...`、`cli SHA256=9EB27492...`、`desktop SHA256=57C0E7EE...`、`sidecar SHA256=04F72C44...`）、无窗口 `AliasAgent.Desktop.exe --selftest`（`exit=0`）、`aliasagent.exe --help`（`AliasAgent CLI 1.8.4`）及 `package_windows_release_zip.ps1 -VerifyRoundTrip` 归档校验（`build/release-packages/AliasAgent-1.8.4-win-x64.zip`，`zipSha256=ba5af231...`）；遵循规则未自动启动日常正式版 GUI。

### 阶段 L · L1 与 L2 已归档并发布 `1.8.5` / L3 代码与非网关实窗验收已过独立后审（受 HTTP 402 阻塞排在阶段 N 后，2026-12-28–29）：后台托盘静默执行、状态辨识度与多外部 Agent 建群隔离

> **状态**：**L1（`2026-12-28-add-background-tray-and-delegation-notifications`，独立后审 `6a6dad20` `VERDICT: PASS`）与 L2（`2026-12-28-add-sidebar-group-status-and-completion-notices`，独立后审 `bd62c293` `VERDICT: PASS`）均已严格按 L1 → L2 串行实施、完成唯一开发版真实路径与实窗截图验收、通过整批终审（`0002a799` `VERDICT: PASS`）并归档；Windows `1.8.5` 正式版已完整构建、往返归档校验并安装就绪**（主规格 `106/106` 严格校验通过、回归手册 `2,949` 条用例同步通过、`check_native_sources.py` `4,749` 文件通过；Rust 6-crate `544/544` 0 警告、Desktop Shell xUnit `223/223`、Web Vitest `70 文件 / 776 用例` 全绿；`compaction_plan.rs` 与 `database.rs` 零修改）；**L3 已完成全部代码/单测/文档与非网关实窗双截屏验收并通过独立后审（`4938b1ba` `VERDICT: PASS_EXCEPT_EXTERNAL_BLOCKER`），因上游 `magpie` `HTTP 402` 阻塞真实网关回复，暂不归档并排在阶段 N 之后补验归档**。
> - **Windows `1.8.5` 正式版收尾（2026-12-28，已完成）**：基于提交 `bc439b2` 完整编译桌面壳、Rust Release 核心/CLI、Release `sidecar.dll` 与 `web/dist`；已备份日常数据根至 `%USERPROFILE%\.aliasagent\backups\pre-1.8.5-20261228`，安装至 `%LOCALAPPDATA%\Programs\AliasAgent\AliasAgent-1.8.5-win-x64`（保留 `1.8.4` 等历史版本可回滚，开始菜单快捷方式 `AliasAgent.Desktop.lnk` 已指向 `1.8.5`），通过 `test_windows_release.ps1` 逐文件清单校验（572 文件，`manifest SHA256=9D1E6C82...`、`desktop SHA256=E489FB95...`、`cli SHA256=E4A233E1...`、`core SHA256=63157CD2...`、`sidecar SHA256=E664D326...`）、无窗口 `AliasAgent.Desktop.exe --selftest`（`exit=0`）、`aliasagent.exe --help`（`AliasAgent CLI 1.8.5`）及 `package_windows_release_zip.ps1 -VerifyRoundTrip` 归档校验（`build/release-packages/AliasAgent-1.8.5-win-x64.zip`，`zipSha256=1787fddd...`）；遵循规则未自动启动日常正式版 GUI。
> **为什么排在阶段 K 之后**：阶段 K 与 `1.8.4` 正式版已把 `dev-group` 长任务委托链路（`--text-file` / `status` / 双 ID）彻底跑通，下一步日常最大摩擦点集中在「外部委托频弹全屏窗」与「切回界面后在左侧群列表看不清哪个群在跑、哪个群刚出新结果或需要关注」；L1 先解决不打扰，L2 再补齐多群并行时的全局状态一眼可辨。

1. **L1 · [后台托盘模式、外部委托右下角提示与 CLI 显式后台拉起](../openspec/changes/archive/2026-12-28-add-background-tray-and-delegation-notifications/execution.md)**（**已完成、独立后审 `6a6dad20` PASS 并归档**）：
   - **桌面壳 `--background` 后台托盘模式**：支持 `AliasAgent.Desktop.exe --background`（禁与 `--selftest` 同用、失败不弹阻塞模态 `MessageBox`、带 `--background` 第二实例不唤起已有窗口、启动期提前检测 `PendingOpen`、首次启动与无窗重启均直入 `HiddenToTray` 延迟初始化 WebView2、仅发一次 `Info` 就绪气泡、经单点 `CreateMainForm` 按需开窗并防重入）；
   - **外部委托右下角气泡与点击直达目标群**：Rust 核心（由 AliasAgent 开发群 `af9da45b` 实施 Work A）对 `@caller` 独立委托在 `admit` 后 `advance` 前及 `settle` 后向本机非配对连接广播不受背压丢弃的无正文瞬态 `delegation.notice`；桌面壳 `CoreDelegationWatcher` + `DelegationBalloonPolicy` 实现有界去重、前台获焦抑制、零误触 `desktop.alert`、非委托气泡清空防误跳，点击气泡直达对应群（热窗优先 `workspace.show { target: "group", id }` 回退 `groupComposer`，冷窗走 `?openGroup=<groupId>` 挂载 ref + `loadSessions` 消费清理）；
   - **CLI / MCP 显式 `--auto-start-background`**：`aliasagent dev-group` 全 6 个子命令与完整模式 MCP `aliasagent_dev_group_*` 新增显式 opt-in 后台拉起开关（默认关闭、`--participant-only` 不暴露、拒绝 `test`、`Endpoint` 透传显式 `--port`/`--config`、仅在 TCP 不可达时按严格同源定位并经 Windows `CreateProcessW(..., bInheritHandles=FALSE, ...)` 分离拉起不继承父管道句柄，端口已占用或身份不符立即退出 `3`）；唯一开发版 Phase A/B 实证 `VISIBLE_WINDOW_COUNT=0`、`started → completed` 严格保序、原群 `35b62b01` 真实网关回复与唤醒实窗截图 `build/history-review/stage-l1-dev-accept.png`（`ALERTS=0`）。
2. **L2 · [左侧会话/群聊列表状态辨识度与群对话/任务完成右下角提示](../openspec/changes/archive/2026-12-28-add-sidebar-group-status-and-completion-notices/execution.md)**（**已完成、独立后审 `bd62c293` PASS 并归档**）：
   - **核心轻量聚合与实时事件**：`session.list` 单次聚合返回向后兼容的 `busy` / `runningCount` / `latestPublicSeq` / `needsAttention` / `attentionKey`（按 `group_tasks` `MAX(rowid)` 判定，零 schema 迁移、零 N+1）；仅针对顶级会话广播不受背压丢弃的无正文瞬态 `session.activity`（配对手机按连接剥离 `completionNotice`，`delegationRequestId` 严限 `@caller` 委托，`workspace.attach` 空 `{}` 兼容旧核心并支持可选 `activeSessionId` 算 `viewedInActiveDesktop`）；
   - **左侧 `SessionList` 四态辨识与折叠子群上卷**：新增 `web/src/components/sidebarStatus.ts`（按数据根持久化 `readSeq` 与 `dismissedAttention`、首次升级基线化历史未读与历史 `attentionKey` 防刷屏、新失败凭新 `attentionKey` 重亮、`working > attention > unread > idle` 优先级与折叠子群上卷聚合）；`App.tsx` 对非选中群 O(1) 更新零整群重拉，`SessionList.tsx` 严守 36px 行高与 `tokens.test.ts` 间距白名单且不与 `.session-action` 重叠；
   - **通用群对话完成/失败与正式任务完成右下角提示**：复用 L1 `CoreDelegationWatcher`（`compactEvents:true` + 安全排空 >64 KiB 超大非通知帧不断连）与点击气泡直达目标群链路，无条件跳过非空 `delegationRequestId`（与 L1 零竞态去重），主窗口前台同群自动抑制、后台/失焦/前台异群照常提醒，同群 `work_completed` 3 秒短冷却（终态不抑制）且零误触 `desktop.alert`；唯一开发版实证 Group A（`35b62b01`）前台驻留期间向 Group B（`deb0e56d`）发真实网关提问，壳日志记录 `group_completed ... viewed=False`（`ALERTS=0`），双实窗截图 `build/history-review/stage-l2-unread.png`（B 群亮未读点、历史群零假未读）→ `build/history-review/stage-l2-cleared.png`（切到 B 群未读点消退）。
3. **L3 · [多外部 Agent 独立建群与自建群软归档生命周期隔离](../openspec/changes/archive/2026-12-29-add-isolated-caller-group-lifecycle/execution.md)**（**已完成、独立后审 `4938b1ba` `VERDICT: PASS` 并归档**）：
   - **已拍板策略（2026-12-28 方案 A）**：采用**软归档/收起**，无损保留完整消息、工作、摘要与历史原件，绝不向外部 Agent 开放物理删群，用户随时可在 Web 底部「已归档（N）」折叠区（支持 `workspace.show` 自动展开）回看原件并一键「恢复到列表」（`group.restore`）。
   - **已交付实证**：全部 8 项核心/CLI/Web/单测/文档改动由 AliasAgent 开发群 `b8f33007` 实施并审查；Rust 6-crate 全量 **554 passed / 0 warnings**、Web **70 文件 / 784 passed**、双调用者隔离/越界拒绝/纯 CLI 软归档与恢复实窗双截屏（`stage-l3-archived.png` / `stage-l3-restored.png`，`DEV_ALERTS=0`）全通过；原 `magpie` `HTTP 402` 首败（`d8737d94`）完整留存，阶段 N `f716ed1` 归档且网关恢复后在唯一开发版原实测群 `6a2dc51a` 补验 Caller A `participant delegate` 真实网关回复通过（`requestId=615b3096`，`status=completed`，`publicSeqs=[5880, 5882]`，`deepseek/deepseek-flash` 7 次请求 / 11 次只读工具调用 / 末轮缓存命中 **96.20%**，`DEV_ALERTS=0`、`EXIT=0`），经独立后审 `4938b1ba` 核对数据库原件复核 `VERDICT: PASS` 并归档。

### 阶段 N · 已完成、独立后审 `cb96c218` PASS 并归档（2026-12-29，由主 Agent 直接实施与验收；已解除暂停派发 AliasAgent 限制）：彻底修复群聊 KV Cache 前缀击穿、用量校准与多成员并发压缩落盘

> **状态**：**已完成、独立后审 `cb96c218` `VERDICT: PASS` 并归档**（[2026-12-29-fix-group-kv-cache-and-compaction-reliability](../openspec/changes/archive/2026-12-29-fix-group-kv-cache-and-compaction-reliability/execution.md)，独立前审 `d0bc9a03` `PASS`）。全部编码、三栈回归与唯一开发版真实验收均由主 Agent 直接完成（零 AliasAgent 开发群委派）；C++ Catch2 **446 用例 / 6,625 断言**、Rust 6-crate 全绿 + 真实 `sidecar.dll` 2/2、Web **70 文件 / 785 用例**、`compaction_plan.rs` **零修改**严守 R1–R4；唯一开发版同群多成员真实验收群 `验收·阶段N·缓存命中与L1压缩`（`9a5b5f2f-fb6b-4b7c-8cd9-80336380635b`）实证：`开发编码员` 认领后连续 8 轮工具调用与纠偏（`ord=4825, 4827..4833`）**8/8 `prefixChanged=false`**、真实网关缓存命中率 **96.01%–99.25%**（对比修复前 2.8%），`messages.exclusive_proven.v1` 52/53 确认真实输入（首轮零缓存保守 `unverified_split`，次轮 Cond A 数学证成后 51/51 全确认），真实内置 L1 压缩 `ord=4844` 稳定落盘 `summary_nodes.id=16`（`#5814–5852`，`publishError=null`）令网关输入由 **23,606 → 8,578（-63.7%）** 且次轮立刻命中 **96.89%**，实窗截图 `build/history-review/stage-n-cache-compaction-accept.png`（`摘要来源 · 1`、`含缓存分项`、`缓存命中 96.9%`），`DEV_ALERTS=0`、`EXIT=0`；**暂停向 AliasAgent 派发任务的限制现已解除**。同时已在 `AGENTS.md` 与双端 `unattended-long-task/SKILL.md` 固化 Agent 侧防卡死三条铁律（绝不阉割应用 CLI 自身合理的阻塞/stdin 行为）。
> - **Windows `1.8.6` 正式版收尾（2026-12-29，已完成）**：基于提交 `fe5d65c`（完整包含阶段 M 纯 CLI 去 `mcp-server`、阶段 N KV Cache 前缀稳定/用量校准/多成员并发 L1 压缩、阶段 L3 多外部 Agent 独立建群与软归档隔离）完整编译桌面壳、Rust Release 核心/CLI、C++ Release `sidecar.dll` 与全新 `web/dist`；已备份日常数据根至 `%USERPROFILE%\.aliasagent\backups\pre-1.8.6-20261229`，安装至 `%LOCALAPPDATA%\Programs\AliasAgent\AliasAgent-1.8.6-win-x64`（保留 `1.8.5` 等历史版本可回滚，开始菜单快捷方式 `AliasAgent.Desktop.lnk` 已指向 `1.8.6`），通过 `test_windows_release.ps1` 逐文件清单校验（572 文件，`manifest SHA256=4F8EC364...`、`desktop SHA256=9E4F9CE6...`、`cli SHA256=23367DB3...`、`core SHA256=5E526E58...`、`sidecar SHA256=A815170E...`）、无窗口 `AliasAgent.Desktop.exe --selftest`（`exit=0`）、`aliasagent.exe --help`（`AliasAgent CLI 1.8.6`，无 `mcp-server`）及 `package_windows_release_zip.ps1 -VerifyRoundTrip` 归档校验（`build/release-packages/AliasAgent-1.8.6-win-x64.zip`，`zipSha256=ad636e50...`）；遵循规则未自动启动日常正式版 GUI。
> **原背景**：2026-12-29 阶段 L3 实战开发群 `b8f33007` 一小时消耗了 **1.523 亿全价未命中输入 tokens（约 ¥140）**。经逐字节核对原群真实上下文与日志，确认三条必须合并根治的系统缺陷：① `work::configure` / `work::surface` / `participation::roster` / `model.rs` 每步工具调用改写 `system`（含自增 `"operations":{"finished":62→63}`）与 `tools` schema，将 `开发编码员` KV Cache 命中率打穿至 **2.8%**（放大成本 10–15 倍）；② `usage::confirmed` 将标准 Anthropic `/v1/messages` 三元组全数判为 `unverified_split`（604/604 请求 `actualInputTokens=null`），估算持续低估 30–44% 且 CLI 零缓存可见度/零雪崩保护；③ `fold::publish` 清空 `visibilitySeq` 重查区间，与并发其他成员公开消息碰撞必报 `摘要覆盖范围已变更`，令已验证的 `270k→15k` 与 `506k→263k` 两份 L1 摘要全部落盘失败（叠加 `代码审查员` `ord=4774` `unsafe_tag`/`invalid_summary_speaker`）。

- **静态前缀 / 尾部增量架构**：彻底将动态工作清单（清除 `operations` 计数器）、外部参与者名单与瞬态后台提示移出 `system` 改走尾部增量；`group_work` / `group_route` schema 按静态角色固定（服务端确定性校验兜底），保留认领后 `unlockedTools` 与受锁披露，保证同一活跃工作内连续工具调用及同群他人并发期间 `(tools, system, messages[0..k])` 100% 逐字节不变；Sidecar 新增向后兼容的可选 `set_gateway_user_id` 按 `(profile, session, member)` 隔离 `metadata.user_id`。
- **前缀不变量、`/v1/messages` 无歧义校准与雪崩保护**：每笔 `gateway_attempts` 持久化 `prefixHash` / `prefixChanged` / `cacheMetrics`；`usage::confirmed` 新增数学排他规则 `messages.exclusive_proven.v1` 恢复真实输入确认与影子校准；`group.task.get`、`context.usage.list`、`dev-group status|summary` 与成员诊断视图透出缓存命中率与前缀变动；实现基于模型窗口比例派生的缓存雪崩告警与可恢复保护（严守 R1–R4 与 `Docs/rejected-approaches.md` #22，绝不关闭压缩）。
- **多成员群聊 L1/L2 压缩并发落盘与诊断**：有界 `visibilitySeq` 租约下仅对 `seq <= visibilitySeq` 的已全局落定前缀切分可持久化 L1 批次，消除 `摘要覆盖范围已变更`；守住 `compaction_plan.rs` R1–R4 百分比派生与“严禁重复摘要”铁律，修复内置默认压缩零自发成员说话人校验问题（移除 `Ok(Some(_))` 守卫）并在 `group.view` 与 Web `GroupView.tsx` 暴露 `compactionLastError` / `publishError` 诊断。

### 阶段 O · 已全部完成、独立后审 PASS 并归档（2026-12-29–30，O1 + O2；全部实现/单测/文档均由 AliasAgent 开发群实战交付）：提示词分层加载与气泡卡片组装 + 成员重试可见性与人工跳过出口

> **状态**：**O1 与 O2 均已完成、通过各自独立前审（`da4dda80` / `cbda1017`）与独立后审（`50c6cdab` / `59040b9f` `VERDICT: PASS` × 2）并归档**（主规格 `106/106` 校验通过、回归手册 `2,989` 条同步通过、`check_native_sources.py` `4,798` 文件通过；中途额外顺手根因修复 `config_guard ↔ db` AB-BA 死锁并补齐并发回归单测）。
> **为什么排在阶段 N 与 `1.8.6` 之后**：阶段 N 与 `1.8.6` 已将群聊 KV Cache 命中率稳定到 96%+、L1 压缩稳定落盘并解除派工限制。接下来直接把 AliasAgent 投入多仓库日常代码开发时，最先撞上的两大效率痛点正是「同一套开发群模板切换仓库时如何自动吃到对应项目的 `AGENTS.md` 并以卡片/气泡框复用数据库提示词片段」以及「多成员并行长任务中单个成员卡顿/反复纠正时如何一眼看清状态并精准跳过该成员而不打断其他并发成员」。两项均边界清晰，适合直接作为解除限制后的首批 AliasAgent 开发群实战任务。

1. **O1 · [统一五层系统提示词加载、群级数据库片段组装与卡片/气泡框 UI](../openspec/changes/archive/2026-12-29-add-layered-prompts-and-card-assembly/execution.md)**（**已完成、独立后审 `50c6cdab` `VERDICT: PASS` 并归档**；前审 `da4dda80` `PASS`）：
   - **全部改动类任务由 AliasAgent 开发群 `f82c8c75` 实施与群内审查**（Batch 1 404 次请求缓存命中 **95.89%**、Batch 2b 236 次请求缓存命中 **96.64%**，`DEV_BG_ALERTS=0`）；Rust 6-crate **579/579**（0 警告）、Web **70 文件 / 795/795**（`tokens.test.ts` 0 违规）、保护边界零改动；唯一开发版实测群 `b33eadd0` 实证单轮工具调用 `prefixChanged=false`（命中 **97.56%**）、修改群片段后跨轮 `prefixChangeReason="prompt_layers_changed"`（`cacheAnomaly=null`），三实窗截图 `stage-o1-prompt-library-v3.png` / `stage-o1-group-settings-v2.png` / `stage-o1-member-layers-v3.png` 核验通过（`DEV_O1_R2_ALERTS=0`）。
2. **O2 · [成员交卷与重试循环实时可见性及运行中人工跳过出口](../openspec/changes/archive/2026-12-29-improve-member-retry-visibility-and-skip/execution.md)**（**已完成、独立后审 `59040b9f` `VERDICT: PASS` 并归档**；前审 `cbda1017` `PASS`）：
   - **全部 1.1–2.4 改动由 AliasAgent 开发群实战交付与 Codex 联合审查闭环**（`00233e33` 完成 Batch 1 Rust/CLI 初版，混合群 `141ecfb7` 以 `Codex·Astra-6.3-High` 担任 `开发群主` / `代码审查员` / `核心编码员` + `general` 完成 Batch 2 Web/单测/文档与全量深坑修复，复审 `seq=7966` 全部通过、`Wa343adba` 结单 `done`，`DEV_BG_ALERTS=0`）；顺手根因修复 `config.rs`/`templates.rs` `config_guard ↔ db` AB-BA 死锁并增并发压测单测；
   - **全仓门禁与唯一开发版实窗验收**：Rust 6-crate **618/618**（0 警告）+ 真 `sidecar.dll` 回环/零收包 **2/2**、Web `tsc`/`vite build`/Vitest **72 文件 / 836/836**（`tokens.test.ts` 0 违规）、保护路径零改动；唯一开发版实测群 `c33fa823`（`验收·阶段O2 并发进度与人工跳过实测群`）实证 `@成员甲 @成员乙` 并行起跑、`dev-group status` `report.runningSteps` 实时返回、纯 CLI `group.step.skip` 精准跳过 `成员甲`（`status=cancelled`、`reasonCode=user_skipped`、`step.skipped` 原件留存）且不影响 `成员乙` 完成真实网关公开回复 `STAGE-O2-MEMBER-B-OK`，双实窗截图 `stage-o2-running-skip.png` / `stage-o2-skipped-done.png` 核验通过（`DEV_O2_WIN_ALERTS=0 EXIT=0`，端口 `16706` 释放）。

### 阶段 P · 已全部完成、独立后审 PASS 并归档（2026-12-30，P1 + P2；全部实现/单测/文档由 AliasAgent 混合开发群交付）：并发群真异步调度与异构多 Agent 协作增强

> **状态**：**P1 与 P2 均已完成全部实现、全仓门禁、唯一开发版真实网关/实窗验收及独立后审（P1 `6a2712f6` `VERDICT: PASS` / P2 `4a8864d0` `VERDICT: PASS`）并全部归档；Windows `1.8.7` 正式版已构建、往返归档校验并安装就绪**（主规格 `106/106`、回归手册 `3,000 / 10 / 3,010`、`check_native_sources.py` `4,818` 文件全绿，受保护路径 0 改动）。
> - **Windows `1.8.7` 正式版收尾（2026-12-30，已完成）**：基于提交 `171a389`（完整包含阶段 O1 五层提示词与气泡卡片 UI、阶段 O2 成员重试可见性/人工跳过与死锁修复、阶段 P1 并发群真异步群主 + `/mcp/codex` SSE + 方案 A 静态宣告与服务端硬鉴权 + 纯 CLI 新建模板入口、阶段 P2 模板自盲同伴画像与工作防早退引导）全量编译桌面壳、Rust Release 核心/CLI、C++ Release `sidecar.dll` 与全新 `web/dist`；已只读热备日常数据根至 `%USERPROFILE%\.aliasagent\backups\pre-1.8.7-20261230`（`aliasagent.db` + `config.json`），安装至 `%LOCALAPPDATA%\Programs\AliasAgent\AliasAgent-1.8.7-win-x64`（保留 `1.8.6` 等历史版本可回滚，开始菜单快捷方式 `AliasAgent.Desktop.lnk` 已指向 `1.8.7`），通过 `test_windows_release.ps1` 逐文件清单校验（572 文件，`manifest SHA256=A796D5A1...`、`desktop SHA256=024222FB...`、`cli SHA256=5F80685B...`、`core SHA256=83552AB8...`、`sidecar SHA256=7CC33916...`）、无窗口 `AliasAgent.Desktop.exe --selftest`（`exit=0`）、`aliasagent.exe --help`（`AliasAgent CLI 1.8.7`，无 `mcp-server`）及 `package_windows_release_zip.ps1 -VerifyRoundTrip` 归档校验（`build/release-packages/AliasAgent-1.8.7-win-x64.zip`，`zipSha256=4428110e...`）；遵循规则未自动开关日常正式版 GUI。
> **为什么排最高优先级**：2026-12-30 在唯一开发版 `parallelEnabled: true, reactionsEnabled: true` 并发群（`141ecfb7-6cba-43e1-a21b-854aca9ac27a`）实测暴露出严重调度退化——成员接下长耗时任务正在后台执行时，用户发入新消息 `userSeq=7507` 即使群主完全空闲，也被 [group_execution.rs](../rust/core-host/src/group_execution.rs#L614-L628) 的 `blocks_owner` / `owner_barrier` 死死拦住（因未显式 `@开发群主` 导致 `forced = false`，必须硬等前一条请求的在途成员整步跑完才能放行群主），导致所谓“并发群”在成员异步干活期间**实际上完全退化成串行阻塞**。

1. **P1 · [并发群真异步调度与外部工具桥同轮解锁](../openspec/changes/archive/2026-12-30-unblock-parallel-owner-and-refresh-external-tools/execution.md)**（**已完成、独立后审 `6a2712f6` `VERDICT: PASS` 并归档**；Part 1 前审 `c05317da` + 方案 A 前审 `d3b06b3e` 均 `PASS`）：
   - **Part 1（调度拆分 + SSE 推送 + 外部模板默认工具）**：混合开发群 `0daed445`（`W01922fcc`/`W40790c95`/`Wb04e1dc2`，`seq=8228` 清零）完成 `wave_pending()`/`blocks_later_owner()` 拆分、`/mcp/codex` 真 SSE 推送（`CONTROL_QUEUE=192`、`Download::next_sse()` 无 15s 误杀、独立 `SSE_STREAMS` 槽、非敏感 `mcp-session-id`、`RecvError::Lagged` 合并、`Guard::drop` 关闭通道）与外部模板 24 项 `recommendedTools` / `TemplateToolLibrary.tsx` 文案对齐；唯一开发版 Task 5.1 真实网关群 `0f86ff8a` 实证 `调查员乙` 在途期间无 `@群主` 新消息立即唤醒空闲 `群主甲` 并先于在途成员回复 `P1-IDLE-OWNER-OK-2`（实窗截图 `stage-p1-parallel-owner.png`）。同时留存 Part 1 Task 5.2 首败原件（`b6df7576` 证实 `codex-cli 0.180.0-alpha.5.1` 收到 `tools/list_changed before=17 after=22 receivers=1` 后不于轮中重拉 `tools/list`）。
   - **Part 2（方案 A 静态工具宣告与服务端硬鉴权 + 纯 CLI `templateEditor` `action="create"`）**：混合开发群 `866e4288`（`核心编码员` `W76868a7e` + `开发编码员` `Wa75c6029` + `代码审查员` `W225f1aac` 两轮清零 6 项深坑含 MCP 同名重连 generation 与素材库标签残留，`seq=9282` 0 未决）完成 `Binding::advertised()`/`Binding::offered()` 职责分离（轮初按实时模板 + `toolsSubset` + 实时 MCP 绑定静态宣告配置允许工具并标单一 `【需先通过 group_work(claim) 认领工单授权】` 前缀，未勾选/撤销/失效绑定/同名重连/非群主 `group_route`/`closing`/`dispatch::pending`/`outcome_unknown` 绝不泄露；`invoke()` 100% 服务端硬鉴权并保留 SSE `listChanged`），并补齐桌面纯 CLI `workspace.show`/`workspace.inspect` `templateEditor` `action="create"`（`provider` 与 `templates::list` 同源校验、无静默回退、派生隔离与草稿保护）；全仓 Rust 6-crate `-D warnings` **660/660（0 警告）**、Web **73 文件 / 863/863**。
   - **唯一开发版 Task 5.2 实窗与真实 Codex 实证**：纯 CLI `workspace.show`/`inspect` 打开新建 `@local/codex` 模板表单返回 `matched: true, dirty: false, focused: "toolSearch"`，三张同根实窗截图（`stage-p1-codex-new-template-top.png` / `stage-p1-codex-new-template.png` / `stage-p1-codex-new-template-bottom.png`）确认「执行方式 = 本地 Codex」「24 项默认工具含 `read_file`/`write_file`/`edit_file`/`run_command`」与更新后只读沙箱文案；真实已登录 Codex 群 `aecd485a`（未豁免 `run_command`）经原群私有工具原件与 `desktop-shell.log` L159935–159939 实证：同 `stepId`/`runId` 内 `group_work(claim)`（`startOrder=24796`）后零重连、零重拉 `tools/list` 紧接着执行 `run_command`（`startOrder=24798`）返回真实短哈希 `faff177`（`stage-p1-codex-same-turn-unlock.png`，`desktop.alert = 0`，端口 `16706` 释放）。
2. **P2 · [模板级自盲同伴协作画像与工作回合防早退增强](../openspec/changes/archive/2026-12-30-add-peer-profiles-and-work-continuation-guidance/execution.md)**（**已完成、独立后审 `4a8864d0` `VERDICT: PASS` 并归档**；前审 `4f527127` `PASS`）：
   - **开发群交付**：由混合开发群 `8d3460b6`（`开发编码员` + `核心编码员` `W1676557d` + `代码审查员` `W598be284` 终审 `seq=8909` 关闭首轮 3 条与二轮 8 条）完成全部 1.1–4.1，严守 `Member.revision` 与 `roster` 锁序不变、保护路径 0 改动；最终全仓 Rust 6-crate **653/653（0 警告）**、Web **72 文件 / 844/844**、主规格 **106/106**、回归手册 **2,991 / 38 / 3,013**、`check_native_sources.py` **4,816 文件**全绿。
   - **唯一开发版实证**：`template.peerNotes.draft` 对 `general` 返回真实统计草稿且 `config.json` SHA256 逐字节零写入；真实网关群 `135035f3` 通过 `prompt.layers.inspect` 与 `group.view(attemptId=...)` 实证 `成员甲`/`成员乙` 双向自盲隔离、`group_work(claim)`（`seq=8920`）回执含固定静态 `executionGuidance`、认领首次 `auth_state_transition` 后连续 4 步 `prefixChanged = false`（缓存命中 **90.4%–94.1%**，`成员甲` 最高 **97.4%**）；同根可见窗口非交互截图 `stage-p2-template-peer-notes.png` 核验主表单区同伴备注框与草稿按钮首屏可见（`desktop.alert = 0`，端口 `16706` 已释放）。

### 阶段 Q1 · 已完成、独立后审 `dcd627f9` PASS 并归档（2026-12-30，全部实现/单测/文档由 AliasAgent 混合开发群交付）：已授权外部委托免二次确认、外部执行器实时阶段/工具进度与工单收尾清晰化

> **状态**：**已完成全部实现、全仓门禁、唯一开发版真实用户路径/实窗截图验收与独立后审（`dcd627f9` `VERDICT: PASS`，0 BLOCKING / 0 HIGH / 0 MEDIUM）并归档**（[2026-12-30-streamline-delegated-work-and-live-tool-progress](../openspec/changes/archive/2026-12-30-streamline-delegated-work-and-live-tool-progress/execution.md)，前审 `a4af6a16` `PASS`）。混合开发群 `d72018f1-e0a4-41ec-96f6-d7b2e069c902`（`Codex·Astra-6.3-High` 群主/核心编码员/代码审查员 + `general` 开发编码员）完成全部 5 张交付工单（`W15abb683`/`W56857016`/`W240ce431`/`Wbbf85d5a`/`W791ab064`，`seq=9627` 两轮审查清零）；全仓 Rust 6-crate `-D warnings` **670/670（0 警告）**、Web **73 文件 / 871/871**、主规格 **106/106**、回归手册 **3,004 / 10 / 3,014**、`check_native_sources.py` **4,827 文件**全绿，保护路径零改动。唯一可见开发版原群 `a0fe5c8f-883f-438a-8c26-61dc9110c2f4` 实证：① 路径 A 单条无暗示 `dev-group delegate-wait`（零本机 `group.send`）经 `Codex` 群主免二次确认直发工单 `W0ed671b6`、`编码员` 只读回报未误调 `complete`、`开发群主` 亲自 `complete` 结单交付，同调用者补发 `participant post` 后在 `group.view` 同快照实证 `delegate`（`应用外委托方（已获本群委托权限）`）与 `post`（`应用外参与者（非用户授权）`）严格隔离；② 路径 B 真实已登录 `Codex·Astra-6.3-High` 多工具轮次（`triggerSeq=9655`）实测 `dev-group status` `progressSeq` 1→34、`starting`→`sending`→`tool(grep_file)`→`sending`、`toolCallsCompleted` 0→15（且第 16 次交卷后重调 `group_work` 返回 D3 清晰指引且未虚增计数），同根非交互实窗截图 `stage-q1-codex-live-progress.png` / `stage-q1-codex-after-done.png`、`desktop.alert = 0`，端口 `16706` 释放；`Docs/known-bugs.md` H3 已如实更新为「群聊实窗已验通过，单聊待补验」。
> **为什么排在 `1.8.7` 之后第一顺位**：在 O1/O2/P1/P2 的 4 次 Codex 混合开发群实战中，每次都被同一批协作摩擦拖慢：① `dev-group delegate-wait` 虽已由用户显式授 `can_delegate = 1` 并发起正式委托，核心仍把作者标为 `应用外参与者（非用户授权）`（且 `external/delivery.rs:98` 漏读 `history_labels`），导致 Codex 群主反复停工追问二次确认；② Codex 单轮 3–5 分钟多工具执行期间 `RunningStep` 仅有 `gatewayAttempts = 1`，Web 与 `dev-group status` 看不清当前阶段与工具进展（同时 `Docs/known-bugs.md` H3 `external.phase` 实窗待验可顺手推进）；③ `group_work` `complete`/`withdraw` 仅群主可操作的角色边界在描述与拒绝文案中不够明确，导致群主错派成员自行 `complete` 与交卷后无效重调。

- **Q1 · [已授权外部委托免二次确认、活跃步骤实时工具进度与工单收尾清晰化](../openspec/changes/archive/2026-12-30-streamline-delegated-work-and-live-tool-progress/execution.md)**：
  - 同事务区分正式 `participant delegate`（`can_delegate = 1` → `应用外委托方（已获本群委托权限） <name> [<id>]`）与普通 `participant post`（继续严格保持 `应用外参与者（非用户授权）`），并统一 `external/delivery.rs:98` 优先读取 `history_labels`；
  - 扩展 `RunningStep` / `group.step.progress` / `dev-group status` / Web `GroupProcessRow` & `GroupRunningStepsBar` 暴露无正文 `progressSeq`、`phase`、`phaseLabel`、`activeTool`、`toolCallsCompleted`、`lastActivityAt`（RAII 守卫防取消残留与虚增，单调合并修复 `gatewayAttempts = 1` 停滞），并在唯一开发版用已登录 Codex 实窗验收更新 `Docs/known-bugs.md` H3（群聊实窗已验通过，单聊待补验）；
  - 静态明确 `group_work` `complete`/`withdraw` 仅群主可操作的角色边界及 `work_role_denied` / `本轮已提交` 清晰指引（不触动 KV Cache 静态前缀与保护路径）。

### 阶段 Q2 · 已完成、独立后审 `cfcc82b7` PASS 并归档（2026-12-30，全部实现/单测/文档由 AliasAgent 混合开发群交付）：Codex 投递前瞬时重试、多人群群主自领续轮、后台作业可见性与精准终止

> **状态**：**已完成全部实现、全仓门禁、唯一开发版真实路径/实窗截图验收与独立后审（`cfcc82b7` `VERDICT: PASS`，0 BLOCKING / 0 HIGH / 0 MEDIUM）并归档；Windows `1.8.8` 正式版已构建、往返归档校验并安装就绪**（[2026-12-30-harden-external-retries-owner-self-claim-and-background-jobs](../openspec/changes/archive/2026-12-30-harden-external-retries-owner-self-claim-and-background-jobs/execution.md)，前期经本地 Codex `gpt-6.3-astra` 首轮 `REVISE_REQUIRED` 逐项修订提交 `1c257a8` 后由用户授权开工）。混合开发群 `121ec9cd-6ca2-46ab-816e-1aaabee753f4`（`Codex·Astra-6.3-High` 群主/核心编码员/代码审查员 + `general` 开发编码员）完成全部 3 张交付工单（`W270eb776`/`Wa019b8bd`/`W4acf8a0a` 均 `done`，经三轮群内只读审查 `seq=10152` P1/P2/P3 全清零，内置成员缓存命中 **96.59%**，`desktop.alert = 0`）；全仓 Rust 6-crate `-D warnings` 默认单测 **681/681（0 警告）**、真实 `sidecar.dll` 定向 `group::commands` 集成测试 **4/4**、Web `tsc` + `vite build` + Vitest **73 文件 / 889/889**、主规格 **106/106**、回归手册 **3,012 / 10 / 3,022**、`check_native_sources.py` **4,835 文件**全绿，保护路径零改动。唯一可见开发版（`PID 66548`，`codex.auth.status = signedIn`，默认 `grace_ms = 5000ms`）实证：① 路径 A 多人群 `30420b63` 中 `开发群主`（`Codex·Astra-6.3-High`）步骤 1 无邀发布 `We2d7002e` 并选空交棒，调度器自动安排全新 `stepId` 步骤 2，`开发群主` 认领并执行 `git rev-parse --short HEAD` 公开汇报 `1c257a8` 后结单（`rounds = 2`，`编码员` 0 调用，0 孤儿工单）；② 路径 B 并发双成员群 `cb5323d9` 中 `成员甲` 与 `成员乙` 的后台长命令同时出现在 `dev-group status`/`group.chain`/`group.task.get` 与默认折叠实窗（截图 `stage-q2-background-job-live.png`），纯 CLI `group.job.kill` 精准终止 `成员甲`（`seq=10185` 记 `reason=operator_killed`、`tool_error` 审计保留并唤醒汇报），`成员乙` 未受影响完成交付 `DONE_B`（清除态截图 `stage-q2-background-job-killed-done.png`），`desktop.alert = 0`，端口 `16706` 释放；`Docs/known-bugs.md` H3 独立单聊客观限制如实保留。
> - **Windows `1.8.8` 正式版收尾（2026-12-30，已完成）**：基于提交 `82528e2`（完整包含阶段 Q1 已授权外部委托免二次确认 + 活跃步骤实时阶段/工具进度 + 工单收尾边界清晰化，以及阶段 Q2 外部 Codex 投递前瞬时错误受控重试与清理门禁 + 多人群群主自领续轮 + 并发后台作业实时可见与本机 `group.job.kill` 定向终止）全量编译桌面壳、Rust Release 核心/CLI、C++ Release `sidecar.dll` 与全新 `web/dist`；已只读热备日常数据根至 `%USERPROFILE%\.aliasagent\backups\pre-1.8.8-20261230`（`aliasagent.db` + `config.json`），安装至 `%LOCALAPPDATA%\Programs\AliasAgent\AliasAgent-1.8.8-win-x64`（保留 `1.8.7` 等历史版本可回滚，开始菜单快捷方式 `AliasAgent.Desktop.lnk` 已指向 `1.8.8`），通过 `test_windows_release.ps1` 逐文件清单校验（572 文件，`manifest SHA256=8B5E99D8...`、`desktop SHA256=82AED7DC...`、`cli SHA256=080A31F8...`、`core SHA256=30A1A6D0...`、`sidecar SHA256=A187E609...`）、无窗口 `AliasAgent.Desktop.exe --selftest`（`exit=0`）、`aliasagent.exe --help`（`AliasAgent CLI 1.8.8`，无 `mcp-server`）及 `package_windows_release_zip.ps1 -VerifyRoundTrip` 归档校验（`build/release-packages/AliasAgent-1.8.8-win-x64.zip`，`zipSha256=2313933b...`）；遵循规则未自动开关日常正式版 GUI。
> **为什么紧接阶段 Q1**：阶段 Q1 实战（`d72018f1` 与 `a0fe5c8f`）暴露出三处直接打断无人值守多 Agent 协作的确定性摩擦：① 并发拉起 Codex 偶发投递前 `-32603` 瞬时内部错导致整链失败；② 多人群群主按 `work_turn_conflict` 规矩分轮亲自执行时被 `group_execution.rs` `members.len() == 1` 截断导致遗留孤儿 `open` 工单；③ 编码员长静默后台命令在 `dev-group status` 与 Web 不可见、无单作业本机终止口，且外部成员未接线接收自身 `job-settled` 私有通知。现已随 Windows `1.8.8` 正式版一并发布。

- **Q2 · [Codex 投递前瞬时重试、多人群群主自领续轮、后台作业可见性与精准终止](../openspec/changes/archive/2026-12-30-harden-external-retries-owner-self-claim-and-background-jobs/execution.md)**：
  - 统一优先识别全部投递前 RPC 的鉴权失败（含 `thread/start`/`thread/resume` `-32603 + unauthorized`），仅在 `turn/start` 投递前对非鉴权瞬时错误（`-32603`、投递前 EOF）做最多 2 次可取消退避重试并校验进程回收；
  - 保持 `work_turn_conflict` 不变，经 `MODIFIED Requirements` 对齐主规格将 `self_claim` 扩展到多人群无邀发布且未路由他人场景，并复用开放工作判定对齐内外群主 `step_notices`；
  - 暴露无正文 `backgroundJobs`（`group.chain`/按 `clientSendId` 过滤的 `group.task.get`/`dev-group status`/单作业 `group.job.progress`/Web 折叠与展开过程条）、仅本机 `group.job.kill`（四态 `JobStop` 仲裁、自然退出保护、移动端完整/紧凑通知均 `canKill = false` 且拒绝调用），并补齐外部成员本人 `job-settled` 私有通知的安全投递与确认路径。

### 阶段 R · 已全部完成、独立后审 PASS 并归档，已发布 Windows `1.8.9` 正式版（2026-12-31）：Windows 固定单目录原地发布体系、坏工具 JSON 容错/多成员并行续做修复与外部 Agent 引导/统一反馈设施

> **状态**：**R1、R2、R3 全部完成、通过各自独立后审（`f96fb2ac` / `95c0e905` / `adf20203` `VERDICT: PASS` × 3）并归档；Windows `1.8.9` 正式版已构建、往返归档校验并干净原地安装至唯一目录 `C:\Users\76956\AppData\Local\Programs\AliasAgent\app`**（`572` 文件，`manifestSha256=2bc71ba8...`、`cliSha256=dd3096c7...`、`zipSha256=3fa77663...`，已同步 `origin/master`）。
> - **R1 · [Windows 固定单目录原地发布安装与清理](../openspec/changes/archive/2026-12-31-standardize-windows-in-place-release-install/proposal.md)**（独立后审 `f96fb2ac` `PASS` 并归档）：落地 `scripts/install_windows_release.ps1` 与隔离沙箱回归 `scripts/test_windows_release_install.ps1`（覆盖 `-WhatIf`、首次安装、原地升级、损坏源包回滚、PS 5.1 安全的中文快捷方式维护、`HKCU\Environment\Path` `REG_EXPAND_SZ` 保护及 `-PruneBuildOutputs` / `-PruneBackupsKeep`），修复 `test_windows_release_packaging.ps1` 去掉 C 盘回退，并经 `1.8.8` 与 `1.8.9` 两次实机原地升级核验通过。
> - **R2 · [畸形工具 JSON 步内自纠与多成员并行续做修复](../openspec/changes/archive/2026-12-31-fix-malformed-tool-json-and-parallel-work-continuation/proposal.md)**（独立后审 `95c0e905` `PASS` 并归档）：基于 `1.8.8` 实战 `CascadedEngine ASSET-06` 真实上下文定位并根治两处故障——C++ Sidecar 对闭合有效头 `tool_use` 畸形 JSON 改为返回软错误供模型步内纠偏（Catch2 `~[live]` 447/447、6,635 断言），Rust 核心将跨轮 `continueWork` 升级为 `continueWorks: string[]` 并支持多成员并行续做与明确拒单提示（Rust CLI 33/33 + Core 636/636）。
> - **R3 · [外部 Agent 提示词一键复制与统一脱敏 GitHub 反馈设施](../openspec/changes/archive/2026-12-31-add-external-agent-prompt-and-feedback/proposal.md)**（独立后审 `adf20203` `PASS` 并归档）：新增同源 `external.guide` RPC 与离线 `aliasagent guide external-agent [--json]`、系统凭据管理器单仓 GitHub PAT 与脱敏反馈 `feedback prepare|submit`（含预填 Issue 链接回退与 `.github/ISSUE_TEMPLATE/`），桌面端提供「复制 Agent 提示词」与「反馈问题」入口（Rust CLI 35/35、Web 74 文件 891/891 全绿）。

### 阶段 S · 已完成、独立后审 `b41de19c` PASS 并归档（2026-12-31）：轻量代码符号定位工具 `find_symbol` 与纯 CLI 一键续跑 `dev-group resume`

> **状态**：**已完成全部实现、全仓 Rust 6-crate `-D warnings` 0 警告单测（CLI 38/38、Core 642/642、音频/音乐 14/14）、唯一开发版真实路径/双实窗截图验收与独立后审（`b41de19c` `VERDICT: PASS`）并归档**（[2026-12-31-add-code-symbol-lookup-and-dev-group-resume](../openspec/changes/archive/2026-12-31-add-code-symbol-lookup-and-dev-group-resume/execution.md)，前审 `86f59d2e`）。唯一开发版原群 `阶段S·符号定位与续跑实测`（`cd179266-bb1f-43fb-89f1-556a4e8233f2`）实证真实 `deepseek/deepseek-flash` 同轮并行调用 `find_symbol` 查 `resolve_output` 定义（`model.rs:228`）与 `symbols.rs` 单文件大纲（`seq=10196..10197`），以及 `dev-group resume` 空闲幂等零写入、`--dry-run` 零写入与真实续跑交付（`requestId=f8e78541`，`seq=10200`），双实窗截图 `stage-s-find-symbol-accept.png` / `stage-s-resume-accept.png`，`desktop.alert = 0`，端口 `16706` 释放。

### 阶段 S 增量 · 已完成、独立后审 PASS 并归档（2026-12-31）：修复 Issue #1（未结单工单退出码 `7`、外部预设沙箱提示与 Windows Job Object 脱管）与外部 Agent 实时在线态 + 零内部成员 1 对 1 直聊房

> **状态**：**两项 OpenSpec change 均已完成实施、通过独立前审与独立后审（`VERDICT: PASS` × 2）、全量离线单测与唯一开发版实路径/实窗截图验收并归档**。
> - **Issue #1 修复（[2026-12-31-fix-dev-group-open-work-and-job-breakaway](../openspec/changes/archive/2026-12-31-fix-dev-group-open-work-and-job-breakaway/execution.md)，前审 `9d68b83a` PASS，后审 `0dd8737a` PASS，提交 `14b98f7`）**：`dev-group delegate-wait`/`wait`/`resume`（含跨轮 `group.work.list` 复核）在存在未结单工单时返回退出码 `7` 与 `incompleteWorks: true` / `unfinishedWorks`；`dev-group open` 保留真实 `omittedTools` 并对外部执行器补充只读沙箱工具桥修复 `hint`；Windows `--auto-start-background` 优先 `CREATE_BREAKAWAY_FROM_JOB` 并在 `ERROR_ACCESS_DENIED` 时自动回退提示；已通过 Rust 全仓单测（CLI 41/41、Core 642/642）与唯一开发版真实 Job Object 脱管/未结单退出码 `7` 实测。
> - **外部 Agent 实时在线态与零成员 1 对 1 直聊房（[2026-12-31-add-external-agent-presence-and-direct-chat](../openspec/changes/archive/2026-12-31-add-external-agent-presence-and-direct-chat/execution.md)，前审 `920ac879` PASS，后审 `f09fdd62` PASS）**：新增 `external_direct_rooms` 增量表、`bridge.rs` 15s Ping/Pong 保活、内存引用计数 `CallerPresence`、`participant listen`（流式 NDJSON + `--once`/`--wait-ms`、零 stdin、`notify_waiters()` 多连接广播唤醒）、`caller.direct.open` 幂等建房与固定边界守卫、直聊房文本/图片/通用文件零模型直传与 `participant read` 附件隔离、普通群仅 `@外部Agent` 短路唤醒与混合 `@` 双生效、桌面壳 `external_message` 无正文气泡，以及 Web 侧栏/顶栏实时绿灰在线点、一键直聊入口与 `@外部` 候选弹层；通过全量 Rust（CLI 42/42、Core 648/648，`-D warnings`）、Shell（224/224）、Web（75 文件 / 897 用例、`tokens.test.ts` 0 违规）及唯一开发版实路径验收 A/B 与三张实窗只读截图（`direct-chat-online-accept.png` / `direct-chat-reply-accept.png` / `direct-chat-offline-accept.png`，`gatewayAttempts` 增量 0、`desktop.alert = 0`）。

### 候选方向 · 免 PAT 浏览器一键授权与本地外部服务连接器（未立项，2026-12-31 用户拍板记入 RoadMap）

> **状态**：**候选方向（未立项，不阻塞当前 Issue #1 修复与外部 Agent 零成员直聊房）**。
> **为什么记入**：当前统一反馈设施采用 Fine-grained PAT 写入 Windows 凭据管理器，虽然安全无明文，但用户仍需手动去 GitHub 创建与粘贴令牌。借鉴插件式 OAuth 一键登录体验，可在不自建服务端的前提下显著降低接入摩擦：
> - **第一阶段（GitHub 免 PAT 授权）**：基于公开 **GitHub App + OAuth Device Flow**（与 `gh auth login` / VS Code 同机制，零 Client Secret、支持单仓 `Issues` 细粒度最小权限），在 AliasAgent 桌面设置提供「连接 GitHub」一键流程（复制短码打开浏览器授权，令牌自动入系统凭据管理器并支持刷新与撤销），并在本机已登录 `gh` CLI 时支持优先复用。
> - **第二阶段（通用本地 Connector 连接器）**：抽象本地 **OAuth Device Flow / Loopback PKCE** 授权层 + 系统凭据托管 + 核心受控代理调用，让模型和外部 Agent 在**完全不接触明文 token** 的前提下按授权调用 GitHub、Notion、Linear 等外部服务；各平台 Client ID 随公开配置或用户自定义提供。

### 阶段 M · 已完成、独立后审 PASS 并归档（2026-12-28，全部 5/5 改动类任务由 AliasAgent 开发群执行）：彻底移除 `aliasagent mcp-server`，回归纯 CLI 外部协作与无人值守委派规范

> **状态**：**已完成、独立后审 `9e7cd930` `VERDICT: PASS` 并归档**（[2026-12-28-remove-cli-mcp-server-and-add-unattended-cli-skill](../openspec/changes/archive/2026-12-28-remove-cli-mcp-server-and-add-unattended-cli-skill/execution.md)，独立前审 `f7d881e9` `PASS`）。全部 5/5 改动类任务（Tasks `1.1–1.3` 与 `2.1–2.2`）均经纯 CLI 委派至唯一开发版 AliasAgent 开发群 `40ffb576-89a6-4145-88ef-7a9ea3e5c880`（`dev-owner`/`dev-coder`/`dev-reviewer` + 网关模型 `deepseek/deepseek-flash`，工单 `W10d34fd7`/`W6675aa23`、`Wbdf2d147`/`W29284cc9` 均 `done`）完成编码与群内只读审查；全量 Rust 6-crate `cargo test --workspace` **542 passed / 0 failed / 0 warnings**（含 CLI 28/28、MCP 客户端与 `/mcp/codex` 内部桥零改动全绿）、双端 Skill 逐字节一致（`unattended-long-task` `SHA256=C378327F...`、`openspec-apply-change` `SHA256=FCBB57AD...`）、归档前后巡检严格归零、主规格 `106/106` 校验通过、回归手册 `2,949` 条同步通过、`check_native_sources.py` `4,757` 文件通过；唯一开发版原地重编新 `aliasagent.exe`（`SHA256=42A6B4F6...`）完成 `--help` 与 `mcp-server` / `mcp-server --participant-only` 退出码 `2` 实测、Phase A 冷端口 `--auto-start-background`（`1141ms`、`VISIBLE_WINDOWS=0`、`PORT_16706=0`）与 Phase B 实时 stderr 监听实窗验收（`ALERTS=0`、`call mcp.status --empty` 正常、新二进制纯 CLI 建群 `dd0bcbdf` 并委派真实网关回复 `STAGE-M-PURE-CLI-OK`、`group.view` 核对、截图 `build/history-review/stage-m-dev-accept.png`）。
> **为什么排最高优先级**：`aliasagent mcp-server` 是阶段 F3 额外封装的一层本机 stdio MCP 入口，与 `aliasagent dev-group` / `aliasagent participant` CLI 能力 100% 重叠；在编程 Agent 驱动分钟级开发群任务的场景下没有实质速度优势，反而持续占用宿主上下文 token、在 Windows 重编替换二进制时存在进程锁文件与旧版滞留风险，并且过去 4 次 CLI 迭代每次都被迫同步双写 schema、实现与单测。尽早清掉这层冗余协议面，再叠加纯 CLI 版无人值守委派 skill，能立刻降低后续所有迭代的维护成本并固化「优先委派给 AliasAgent 开发群」的执行习惯。

- **M1 · 彻底移除 `aliasagent mcp-server`（保留 AliasAgent 作为 MCP 客户端的能力不变）**：
  - 删除 `rust/core-host/src/bin/aliasagent/mcp_server.rs`、`aliasagent.rs` 中的 `mcp-server` 子命令分发、`usage.txt` 对应帮助段与 `tests.rs` 中的 MCP server 单测；
  - 清理 `openspec/specs/agent-management-cli/spec.md`、`AGENTS.md`、`Docs/user-guide/{external-dev-workflow.md,agent-management-cli.md}`、`README.md` 与 `Docs/Regression/` 中对 `aliasagent mcp-server` 的条目（历史 `openspec/changes/archive/` 原件保持只读不篡改）；
  - **严格边界**：仅移除对外暴露的 `aliasagent mcp-server` CLI 子命令，**不得影响** AliasAgent 核心与群成员作为 **MCP 客户端**连接外部 MCP 工具的能力（`mcp-client` / `mcp_register_*`）。
- **M2 · 落地纯 CLI 版无人值守长任务委派规范（`unattended-long-task` skill）**：
  - 新建 `.agent/skills/unattended-long-task/SKILL.md`（同步镜像至 `.claude/skills/unattended-long-task/SKILL.md`，并在 `openspec-apply-change` 补充引用），彻底标准化纯 CLI 协作入口（`aliasagent --profile <daily|dev> dev-group ... --auto-start-background` + UTF-8 `--text-file`），明确禁止再引入或推荐 `mcp-server`；
  - 把「实施前在 `tasks.md` 逐项标注归属（委派 AliasAgent 开发群 vs 主 Agent 直做及理由）、实施中在 `execution.md` 留存委派核对表、独立后审检查是否跳过合理委派」落成固定检查门禁。

### 阶段 G · 已立项推进：群级工作区隔离（不与 Git 强绑定）× 统筹群多职能协作 × 工作流接入指南

> **状态（2027-01-01 更新）**：已完成独立仓库双 Worktree 并发实战摸底实验，并已**交付归档 G1a 与 G1b**（含独立前后审、全量离线门禁与唯一开发版真实多角色端到端闭环验收）：
> - **G1a（已完成并归档）**：[2026-12-31-add-group-workspace-isolation](../openspec/changes/archive/2026-12-31-add-group-workspace-isolation/proposal.md) — 后端中性 `group_workspaces` 元数据、同级 Git Worktree 生命周期（创建/只读状态/安全回收、永久不删聊天）、修复 `prompt.layers.inspect`/`group.view` 回收后优雅降级、纯 CLI 与极简 Web 入口；
> - **G1b（已完成并归档）**：[2026-12-31-add-coordinator-group-workspace-workflow](../openspec/changes/archive/2026-12-31-add-coordinator-group-workspace-workflow/proposal.md) — 多职能「统筹群」显式开关（默认关闭）、`group_create_child` 扩展 `git_worktree` 与同父群只读参与授权、成员 `writablePaths` 物理写白名单（防 `..` 与符号链接/Junction 逃逸）、受控 `group_workspace_status`/`merge`/`reclaim` 工具（冲突自动 `merge --abort`、Agent 禁 `force`）与全员无 `run_command` 统筹群预设（`coordinator-owner`/`coordinator-planner`/`coordinator-reviewer`）；
> - **G1c（下一项，待定稿）**：**工作流接入指南 / 建群 Skill（`workflow-onboarding`）**——内核保持对具体 Spec 框架中立，沉淀一份教 Agent 如何把 OpenSpec、Spec Kit、团队 RFC 或非代码审校流程改编并一键装配为「AliasAgent 统筹群 + L2 共享片段（`sharedFragments`）+ `writablePaths` 硬边界 + 隔离子群并行切片」的指南与技能包。
> - **独立安全护栏（待立项，G1 后顺手补齐）**：**仅人类用户有权主动关闭 AliasAgent**——在 `native/rpc.rs` 对 `profile == "daily"` 或桌面壳托管实例（`core.desktop.upgrade().is_some()`）硬拒绝外部 RPC `core.shutdown`（仅保留给 `-Headless` / `--profile test` 测试夹具），并在 `aliasagent guide external-agent` 明确禁止任何外部 Agent 关闭或重启用户运行中的 AliasAgent。

- **核心抽象（群级工作区隔离，底层不与 Git 强绑定）**：
  - 隔离粒度绑定到**群**而非单个成员：一个父群或子群拥有一个独立工作空间（目录/基线/交付回传接口），同群内的群主、执行者与审查员共享该群的同一工作空间，避免按成员隔离带来的二次合并摩擦；
  - **后端按资产类型解耦与可插拔**（核心不假设所有工作区都是 Git 仓库）：
    - **代码仓库群**：可选 **Git Worktree 后端**（一群一分支/一 worktree，审查员直接在同分支审 diff 与跑测，通过标准 Git 流程回合主线）；
    - **美术 / 音视频 / 非代码大资产群**：不强绑 Git，优先采用**隔离工作目录 + 版本化交付/选版推广（promote）**（子群以主资产目录为只读参考或局部工作副本，产出落在子群独立目录或群交付版本，审查定稿后再推广汇入正式资产目录，必要时再对接外部大文件/资产管理系统如 Perforce / LFS / 对象存储）；
    - **普通单线 / 调研群**：共享默认工作区，零隔离开销。
- **父子群（`group.child.create`）与规格驱动（Spec-Driven）协同模式探索**：
  - **父群（规划与集成层）**：负责整体需求拆解、RoadMap/里程碑排序、识别跨子群的规格或资产冲突与依赖顺序，以及子群交付后的主线集成/定稿推广决策；
  - **子群（单工作单元交付层）**：每个子群承接一个独立工作单元（代码侧对应 OpenSpec change，美术/多媒体侧对应一份任务规格与参考标准），在绑定的隔离工作空间内闭环“规格与预审 → 制作/实现与自检 → 独立复核 → 向父群汇报交付物与验证摘要”；
  - **规格状态只读感知与轻量门控**：探索群聊流程如何只读感知绑定的规格进度（如 OpenSpec 的 `proposal` / `design` / `specs` / `tasks`、`openspec validate --strict` 与主规格冲突，或非代码任务的验收标准清单），把关键流转规则沉淀为程序能力而非反复靠长提示词约束模型。
- **立项前需通过日常使用回答的关键探索问题**：
  - **粒度边界**：哪些任务适合留在父群共享工作区直推，哪些任务值得拆子群并开启独立隔离工作区？
  - **存储与缓存成本**：代码侧 Rust `target/`、`node_modules/`、`build/` 如何共享或复用避免每次冷编译；非代码侧大体积参考素材（视频、多轨音频、贴图、模型）如何用只读引用/硬链/按需拷贝避免成倍占盘？
  - **集成与清理边界**：子群交付后由谁、在什么条件下执行代码 `merge`/`rebase` 或资产定稿推广并回收子群工作区；回收隔离目录时严格保证**只清工作副本、绝不删除或隐藏子群聊天与历史原件**，并延续零审批弹窗、零私有快照与 CLI 等价能力原则。

## 对话无损保存、禁止重复摘要与全量重测（阶段 A 已归档 / 阶段 D 待执行）

[同一 change](../openspec/changes/archive/2026-12-26-preserve-lossless-agent-history/proposal.md) 在**阶段 A** 已完成逐事件原件、摘要永久保留、禁止重复生成、跨重启回看、WIP 审计缺陷修复及本变更核心真实验收（含真实二级摘要），已通过独立后审并归档，只有确证系统故障导致摘要未完成才可续缺段。开发版冻结的 50 个旧群已按用户单次授权一次性清理完成；整仓 3,552 项全产品大回归按用户 2026-12-26 拍板解耦至**阶段 D**（待在干净基线上按[常设全量手册](Regression/README.md)执行）。新增规格用例随变更同步，后续全测不再重搜项目。此次清理不作为日常全测步骤。

## 2026-12-26 群聊工作简化（阶段 B 历史背景，已于阶段 I1 归档闭环）

[简化群聊工具与任务](../openspec/changes/archive/2026-12-27-simplify-group-tools-from-chat-evidence/proposal.md)早期开发版实测复验并行采样、换人和在途撤回成立，但 12 月 26 日当轮复测与换人后交付仍有问题（[历史与最终复核记录](../openspec/changes/archive/2026-12-27-simplify-group-tools-from-chat-evidence/execution.md)）。新派工用一句话说明工作，认领跨轮保留，负责人可放弃，群主决定完成或撤回。执行授权按本次安排核发。旧验收记录继续可查。与下方旧派工、验收及 MCP 增量的衔接见[冲突表](../openspec/changes/archive/2026-12-27-simplify-group-tools-from-chat-evidence/overlap.md)。**该变更已于阶段 I1（2026-12-27）通过 A/C1 开发版实测与独立后审 `bc9c8885` PASS 并归档。**

## 2026-12-25 活跃变更（历史背景；项 1–5 已归档，仅项 6–7 保持外部受阻开放）

> [12 月 25 日项目专项审查](audit-2026-12-25.md)撤回受影响范围的通用放行结论，历史样本与未验项保留原样。涉及群聊验收、工具接入、媒体、计量、发布和验收脚本。下文各阶段的历史完成标记不能替代这些范围的复审。

1. **先修[群任务验收](../openspec/changes/archive/2026-12-25-distinguish-work-results-from-auxiliary-attempts/proposal.md)**。十人审计留下十份报告，七项因辅助操作失败被拒收。沿用[原验收规则](../openspec/changes/archive/2026-12-26-verify-group-work-before-completion/proposal.md)对关键失败的拦截，按必要结果、实际交付和未决影响逐项判断。既允许换法完成，也防止仅添加文字要求就让全部操作失败的工作通过。 原群新增任务已正式确认，修复已归档，保留原审计失败记录。
2. **稳定[群成员列表刷新](../openspec/changes/archive/2026-12-25-stabilize-group-member-list-refresh/proposal.md)**。这项可以独立实施。同群后台更新不再把全员切回加载状态，名单不跳动。仍及时显示运行、错误和重试，避免旧状态误启用取消。与上一项同版时共用一次真实群协作取证。 已归档，最终四人并行原群实测 277 帧位置稳定。
3. **修复[发布与验收检查](../openspec/changes/archive/2026-12-25-repair-release-and-acceptance-checks/proposal.md)**。先保证解码器清单一致、群聊测试不漏报失败、CLI 扩展不阻断后续检查，区分历史夹具与真实开发版证据。后续变更需要这些检查提供可信结果。 已完成离线候选库存、检查器范围及开发版 CLI 验收。未运行或发布候选，旧夹具不计产品验收。
4. **统一[MCP 与模板工具选择](../openspec/changes/archive/2026-12-27-fix-mcp-and-template-tool-selection/proposal.md)**（**已于阶段 I2 归档**）。保留[原接入实测](../openspec/changes/archive/2026-12-26-fix-member-mcp-registration/execution.md)与 12 月 26 日/27 日历次失败原件。已在[执行记录](../openspec/changes/archive/2026-12-27-fix-mcp-and-template-tool-selection/execution.md)修复单人自领与 `work/surface.rs` MCP 受锁能力披露，并通过网关模型 `parcel27g2` 全 5 项判据与独立后审 `e0e74853` PASS 归档。
   - **同阶段收尾[群主派工与失败恢复](../openspec/changes/archive/2026-12-27-reliable-group-work-dispatch/tasks.md)**（**已于阶段 I3 归档**）。保留[实测 1971 与 E 组 2991 历史失败记录](../openspec/changes/archive/2026-12-27-reliable-group-work-dispatch/execution.md)，已于阶段 I3 在唯一开发版通过 F 组（`post27f` / `bd45b52b`）全部 5 项判据与独立后审 `588397f7` PASS 归档。
5. **修复[音视频和音乐分析](../openspec/changes/archive/2026-12-25-preserve-media-analysis-ranges-and-channels/proposal.md)**。按实际轨道、声道和采样时间核实分析与回听，覆盖长段、跨页、不同起点和首帧前无画面的情况。先让参考素材的范围可信，再推进创作。 已验证 28 秒完整回听、跨段对位、起音尾差、延迟轨与首帧缺失，目录和按拍翻页补丁另经回归。
6. **修复[上下文计量与阈值回退](../openspec/changes/correct-context-calibration-and-threshold-fallback/proposal.md)**。用可证实的计量语义替代本地别名判断，修复旧配置读取。保持按模型窗口百分比触发，未知用量不参与校准。 [12 月 26 日实测](../openspec/changes/correct-context-calibration-and-threshold-fallback/execution.md)验证阈值与实际出站。两次网关回报均未确认总量，上游身份未绑定，预测只作对照，本项未放行。
7. **[原声片段参考创作](../openspec/changes/generate-music-from-references/tasks.md)**。保留独立探索。尚未确认能接收原声片段并区分风格、节奏控制与改编的服务，不作为本轮修复的验收条件。

## 近期归档

### [简化音频附件与成果交付](../openspec/changes/archive/2026-12-24-simplify-audio-attachments-and-deliveries/execution.md)（2026-12-24 已归档）

开发版已验证默认播放器、片段回听、混音选版和用户分享 WAV 与 MIDI。现有模板未授权制作工具，未实测成员自主制作与交付。

### [工具出错后仍能答复](../openspec/changes/archive/2026-12-23-decouple-tool-errors-from-reply-failures/proposal.md)（已实施，开发版原群已验，已归档）

原群制片员连续两次因调用未开放的工具中断，连问候也没能回答。先让成员收到拒绝原因并继续处理，分开发言纠正与工具错误，避免无进展的重复调用。再统一新旧模板的媒体读取默认值，让用户无需重新配置就能询问视频里的声音。保留显式关闭、工作授权和外发限制。

这项修复排在参考音乐创作之前，音频附件简化已完成本机验收。源码和定向回归已覆盖工具拒绝后的答复、无进展时停止重复调用，以及旧模板继承本地音轨分析。原地更新后，原制片员在模板不变的情况下实际读取两段纸船音轨，原问题和问候各公开答复一次。实测未触发工具拒绝，该分支为协议回归覆盖。模型对局部峰值的解释存在偏差，详见[验收记录](../openspec/changes/archive/2026-12-23-decouple-tool-errors-from-reply-failures/execution.md)、[故障证据与设计](../openspec/changes/archive/2026-12-23-decouple-tool-errors-from-reply-failures/design.md)和[实施任务](../openspec/changes/archive/2026-12-23-decouple-tool-errors-from-reply-failures/tasks.md)。

### 按现状归档的三项工作（2026-12-24）

[日常交互](../openspec/changes/archive/2026-12-24-simplify-everyday-agent-interactions/tasks.md)的实际回答仍有过程播报，[MCP 注册](../openspec/changes/archive/2026-12-24-add-agent-mcp-registration/execution.md)的真实操作未注册成功，[长期记忆](../openspec/changes/archive/2026-12-24-evaluate-long-term-group-memory/execution.md)的样本核对还不能支持分组结论。

### [精简群提示词，让程序管理协作流程](../openspec/changes/archive/2026-12-22-simplify-group-prompts-and-orchestration/proposal.md)（已实施并归档）

群规精简后，由核心按身份和当前工作提供工具，接管后台等待、投递回执和符合条件的单人直接工作。外部请求与多人派工仍需正式授权。保留用户模板、公告、完整历史及执行审计。

开发版的单人问答未建工作，后台命令仅执行一次。原开发群两位成员分别认领，两项均经验收，主聊天只显示一次汇总。[执行记录](../openspec/changes/archive/2026-12-22-simplify-group-prompts-and-orchestration/execution.md)列明了真实模型、失败重试、协议回归及范围。未重新付费生成视频。

### 群聊任务交接（已在原开发群验证并归档）

[第七批原群记录](../openspec/changes/archive/2026-12-21-evaluate-autonomous-group-development/execution.md)显示，群主两次点名，原执行者最后收到的上下文却停在自己上次发言。群主在成员回应前已用掉一次待领提醒，最后无人接手。

[修复后的原群实测](../openspec/changes/archive/2026-12-21-fix-group-work-handoffs/execution.md)中，账号跳过后群主改派给设备。退回时新增的要求进入设备下一次真实模型请求，重新认领后完成交付。7 条协作发言收在过程里，默认显示一条最终通知。空名单退回、预算耗尽和并行成员的等待顺序由受控回归覆盖。后续开发群可继续使用现有流程。

### 日常交互优化（已归档，视频回复体验和整体验收未通过）

遵守[项目第一原则](../AGENTS.md)，按[全量修复方案](../openspec/changes/archive/2026-12-24-simplify-everyday-agent-interactions/design.md)处理[20 项审计发现](../openspec/changes/archive/2026-12-24-simplify-everyday-agent-interactions/audit.md)。先把退出账号和撤销配对移出容易误触的位置。随后分开任务记录与公开回答，合并同一问题的进度及失败提示，再完成群附件读取与视频路径识别。最后简化建群、模型、记忆及服务设置，调整桌面恢复通知。

日常交互沿用下方视频读取和群聊诊断已有实现，合并同名规格时保留附件能力、历史归属和诊断证据。第七批的原群交付失败，视频生成已在群外补完。

### 群聊阅读方式（第二阶段已归档，实测默认阅读和未授权回退，真实摘要未验）

[第三批实测](../openspec/changes/archive/2026-12-24-simplify-everyday-agent-interactions/batch-3.md)中，系统已将工作事件移入「查看过程」，两名成员仍各自通过提交附言和独立回复汇报了两遍。[第四批日常设置](../openspec/changes/archive/2026-12-24-simplify-everyday-agent-interactions/batch-4.md)已在开发版接入。同次真实协作验证了[群聊发言折叠](../openspec/changes/archive/2026-12-22-fold-group-collaboration-messages/execution.md)，7 条发言中 4 条进入过程。仍有成员把长篇派工和重复交付标成面向用户。[第五批实测](../openspec/changes/archive/2026-12-24-simplify-everyday-agent-interactions/batch-5.md)已完成桌面恢复提示的代码与组件检查。原群收到新版提示后仍向用户复述分工、交付和编号。单人群也出现不实的任务限制说明。

[第六批实测](../openspec/changes/archive/2026-12-24-simplify-everyday-agent-interactions/batch-6.md)中，Codex 以外部身份在原群派工。普通成员「设备」获授权后按要求创建子群、分配并验收两项布局修复。原群折叠了五条协作发言，最终答复仍偏长且改动总数有误。

[第二阶段实测](../openspec/changes/archive/2026-12-22-fold-group-collaboration-messages/execution.md)在原开发群新增一次真实协作，6 条公开发言中 5 条进入过程，默认只展示 1 条交付。核心根据原提问、工作步骤、验收与投递记录区分过程和结果。成员自报用途不决定展示位置。保留普通讨论、点名回答、风险、失败和用户需要处理的事情，成员协作及权限不变。

- **默认**直接看结果，一次展开「查看过程」。不增加模型调用。
- **全部消息**按原顺序查看获准公开原文。
- **精简**经用户确认服务、发送范围和费用后，由独立摘要 Agent 整理交付。短版可追到原文，生成失败仍能读结果。与成员上下文压缩分开。

第五批视频的派工已经收起，原交付中的工具说明仍在。本次原群新答复也偏长。摘要外发尚未获单独授权，已验证拒发和原文保留，真实生成与用量未验。日常交互的原始回复质量单独判定。

默认直接显示回答、普通讨论、风险和需要用户决定的问题。认领说明、提交附言和有明确依据的成员交接收进原问题的「查看过程」，一次展开可读原文，也可切回「全部消息」。保留全部历史和成员上下文，继续按原规则交棒、并行执行、排队发言、验收及跨群交付。缺少可靠依据时保留原文，成员唯一的交付不能随过程一起收起。

### [子群里的外部参与者](../openspec/changes/archive/2026-12-20-improve-cross-group-participation/proposal.md)（已归档）

「日常设置验收 · 同名子群」已在开发版验证。成员区分列本群的 general2 和来自父群的 general。点名可私下唤醒 general，原父群可发出委托并读回结果。

- **跨群工具默认可用**。新模板和未配置跨群工具的旧模板默认提供建子群、跨群读取、发言、委托和处理验收的工具，无需逐个手动开启。保留用户明确禁用的设置和成员工具限制。实际操作仍须满足工作授权、目标群权限和群主身份要求。
- **成员列表直接显示外部参与者**。在子群成员列表中分列本群成员和外部参与者，默认显示姓名、归属群和群主标记。点一次可查看权限和可用的管理操作，无需展开「群协作」找人。外部参与者仍在归属群运行，不计入子群的本地回复人数。
- **子群事件回调**。沿用现有跨群请求，子群需要验收时通知外部群主，委托完成或失败时通知原委托人。子群成员也可主动点名有权接收消息的外部参与者。普通讨论不触发回调，用户无需配置地址或手动查进度。

  回调由应用内部投递到接收者的归属群，仅该成员可见。空闲时唤醒，忙时排到下一次可处理的时机。通知只带来源、事件和关联引用，正文按权限读取，由接收者决定是否向原群汇报。投递前复核权限，同一事件只处理一次，避免互相唤醒。回调本身不授予执行权限，也不恢复已结束的任务。

### [让应用外的 Agent 以自己的身份参与根群](../openspec/changes/archive/2026-12-20-add-independent-agent-participants/proposal.md)（已归档）

基于[子群外部参与者](../openspec/changes/archive/2026-12-20-improve-cross-group-participation/proposal.md)的共用机制。成员区、发言和原话引用都有外部作者头像。用户在根群里能直接看到「Codex · 外部参与者」发出的请求，成员回复、引用和历史记录都保留真实署名。调用者无需先建一个父群，AliasAgent 也无需另启动一个 Codex 实例。

- **共用群内体验和协作规则**。沿用外部参与者列表、按群授权与撤销、公开消息可见范围、委托回执、点名和通知去重。点名按来源投递到归属群或应用外调用者。两项共用现有委托和工作状态。
- **单独处理调用者身份和通知送达**。现有跨群调用依赖来源群、在册成员和有效工作，应用外的调用者没有这些前提。Windows 本机 CLI 通过可撤销的独立绑定读写获准的根群。由核心确定作者，不能靠填写昵称冒充他人。已绑定的 Agent 身份失效时明确拒绝，禁止退回用户署名。保留用户本人通过 CLI 操作的入口。
- **委托与回调**。按权限关联原请求和接收者，支持外部调用者监听事件、断线后补读。是否能主动唤醒外部 Agent 取决于调用方能力。首版由群主处理委托，独立调用者不担任群主。见[身份、权限和事件设计](../openspec/changes/archive/2026-12-20-add-independent-agent-participants/design.md)。

### 既有工作

管理 CLI、Android 客户端和隧道恢复已按开发状态归档。旧自由发言实验已终止，现行群主与授权规则保持不变。[归档依据与覆盖缺口](../TODO.md#2026-12-19-活跃变更清理)分项记录。视频能力按下列顺序推进，独立于长期记忆对照研究。

### 工具调用与回报

[运行限制复审](../openspec/changes/archive/2026-12-21-remove-arbitrary-runtime-limits/limits-audit.md)已清理委托总期限、逐层扣时、群队列条数和短版阅读总超时。[其余八类运行限制](../openspec/changes/archive/2026-12-21-remove-remaining-runtime-bottlenecks/execution.md)已在开发版更新。重新进群先看最近问答，上滚自动加载历史。长结果可续读，慢连接、核心排队、生图、MCP 和目录发现按实际进展处理。视频按在用资源计量，大文件可从目标行双向翻页。保留内存、授权、取消和防重复计费保护。

- [本机文件](../openspec/changes/archive/2026-12-22-allow-local-files-beyond-workspace/tasks.md)以工作区解析相对路径。其他目录可直接读写，工作授权及过期编辑检查保留。
- [群聊诊断](../openspec/changes/archive/2026-12-22-distinguish-group-tool-and-notice-failures/tasks.md)区分回复、工具尝试和后台通知。公开成员图片只回放引用，按需读取。
- [调用前提与纠正提示](../openspec/changes/archive/2026-12-20-improve-tool-call-guidance/execution.md)根据群授权和 MCP 绑定标记工具说明，搜索错误给出正确的目录参数。实测范围见各变更执行记录。

### 群聊视频能力（PC 文生视频已实测，原生视频理解仍待验证）

1. **[视频附件、原生理解、概览与连续帧读取](../openspec/changes/archive/2026-12-22-add-native-video-and-frame-reading/proposal.md)**。先让群消息可以保存、播放和定位视频。按每位成员的网关目录声明和接口能力判断，能原生读视频时默认直接发送视频，无需维护型号表。能看图的成员都可按需查看带时间戳的概览、逐帧复查或放大局部，包括原生模型可能漏看的短暂事件。纯文本成员可使用用户明确配置的视觉模型。
   - [本轮补充](../openspec/changes/archive/2026-12-22-add-native-video-and-frame-reading/tasks.md)让旧模板继承视频读取能力。桌面粘贴本机 MP4 后可随消息发送可播放的卡片，成员也可按权限主动查看本地视频。工作区只用于解析相对路径。用户附加文件和成员自行读取分别授权。
2. **[异步视频生成](../openspec/changes/archive/2026-12-21-add-async-video-generation/execution.md)** 已接入开发版。归档后在「视频生成实测 · 红纸船」通过 HappyHorse 1.1 文生视频实测生成、取回、公开分享和桌面播放。重复的是群内发言，远端只有一次提交。后续由上面的群聊流程变更处理重复交付。该记录不覆盖真实中断恢复或原生视频输入。
   - [第七批开发协作](../openspec/changes/archive/2026-12-21-evaluate-autonomous-group-development/execution.md)已完成评估。原群自主分工，两名成员交付，后端三次退回后无人继续认领。原代码编译失败，后续由主审补完。保留原始委托、观察范围和修正归属。
3. **[把视频生成进度放回原消息](../openspec/changes/archive/2026-12-22-move-video-generation-status-into-chat/execution.md)（已更新开发版）**。输入区上方不再常驻「生成的视频」。原问题旁显示进度、可用的取消操作和失败原因。分享后在原回复播放。群设置可查历史，恢复只处理原作业。PC 实窗已核对红、蓝纸船的历史记录与详情定位，取消及异常恢复由组件和协议回归覆盖。
   - 完整提示词和历史作业按原权限在「查看过程」中查阅，保留作业管理和 CLI 接口。计费提示放在需要确认费用的操作之前。后续异步生成工具沿用这一方式。

[视频使用说明](user-guide/video.md)和[本轮执行记录](../openspec/changes/archive/2026-12-22-add-native-video-and-frame-reading/execution.md)区分 PC 本地结果和真实模型覆盖。首期概览按时间均匀采样。镜头检测、长视频语义检索、字幕索引和自动语音转写留作后续方向，复用同一视频引用、时间定位与权限检查。

### 群聊音频与音乐分析（四项已完成，附件与成果交付已归档）

**[简化音频附件与成果交付](../openspec/changes/archive/2026-12-24-simplify-audio-attachments-and-deliveries/proposal.md)已完成用户侧验收**。在原群复核了历史混音、回听、对比和本人分享的 WAV 与 MIDI。现有成员未获制作权限，未验证成员自主制作与交付。按[产品第一原则](../AGENTS.md#第一原则先让人看懂用得顺手)，用户在群里说需求，Agent 使用工具分析和制作。移除播放器下四个常驻入口，不移进菜单。原件默认保留播放、文件名和时长。用户从回复回听片段，按需对比、选择版本和下载 WAV 或 MIDI。保留历史成果、权限和 CLI。详见[实施任务](../openspec/changes/archive/2026-12-24-simplify-audio-attachments-and-deliveries/tasks.md)。

下列编号沿用原五项计划。参考创作仍待实施，独立内置模块为将来插件化保留空间。详见[模块边界](audio-modules.md)、[RealVoice 调研](realvoice-reference.md)与[音乐分析设计](music-analysis.md)。

1. **[已完成 · 音频模块、群附件与时间轴](../openspec/changes/archive/2026-12-22-add-group-audio-timeline/proposal.md)**。先抽出独立契约和可替换的本地解码与测量模块。群聊负责授权、引用和交付。原声与视频音轨按采样点定位，声音事件能跳回原片。
2. **[已完成 · 本地音乐分析与逐段比较](../openspec/changes/archive/2026-12-22-analyze-and-compare-music/proposal.md)**。让纯文本成员也能看节奏、重复段、动态、音色和循环接缝，支持两段对照回听。基础链路无需音频大模型或语音转写。
3. **[已完成 · 和声、旋律、分轨与 MIDI](../openspec/changes/archive/2026-12-22-deepen-music-transcription/proposal.md)**。从实测拍点和选段深入声部与乐器，按需接入独立引擎。缺少分轨模型时仍可读清晰旋律。
4. **[用原声片段参考创作](../openspec/changes/generate-music-from-references/proposal.md)**。依赖前两项，按需使用第三项的声部。仅调用已配置的外部音乐生成服务，不在 AliasAgent 内部署或管理生成模型。区分风格参考、节奏控制与改编，成品回原消息比较。真实服务能力尚未核实。
5. **[已完成 · 音频剪辑、循环与混音](../openspec/changes/archive/2026-12-22-edit-and-mix-group-audio/proposal.md)**。仅依赖第一项，按需复用节拍或分轨。生成后端不可用时仍可直接处理本地素材。

## 2026-12-17 归档复审后的优先工作

[统一修复与验收](../openspec/changes/archive/2026-12-19-resolve-archive-review-findings/tasks.md)覆盖五项原归档，已按用户指示归档，未整体放行。12 月 19 日已核对桌面告警、Codex 双成员真实交付与重启续聊、手机短断后的重新签发、建群与加人、原文回查、压缩收益和风格双端读回。仍缺账号取消时的未保存草稿与个人登录对照、个人存储基线、旧线程迁移以及手机换机与系统返回。保留当前登录和配对，不安排重新登录。失败邀请的既有结论保留。[复审依据](../openspec/changes/archive/2026-12-19-resolve-archive-review-findings/review.md) · [放行条件](../openspec/changes/archive/2026-12-19-resolve-archive-review-findings/acceptance.md)

## 一、判断依据（为什么是这个顺序）

1. **先修"看得见内容不全会丢"的问题**。工具输出只留尾部会丢掉构建的第一条错误 —— 这是每天都会踩的痛，而且修法明确、不牵动架构。
2. **再修"状态是全局的"问题**。今天 sidecar 的工作区根、结果缓冲、浏览器 worker 都是进程级单例，因此**任何并发都不可能安全**。不先把它们变成"每 agent 一份上下文"，后面谈并行、谈子 agent、谈多 agent 都是空话。
3. **先完善 Agent 概念与基础配置**。上下文句柄只隔离执行状态，不等于 Agent 实体；先让每个 Agent 可指定模型、推理强度、系统提示词、工具集合与工作区，并拥有独立消息历史、模型—工具循环和生命周期，再谈子 agent。
4. **子 agent 只是 Agent 的创建接口**。主 Agent 与子 Agent 共用创建、配置校验、注册、取消与销毁设施；`spawn_subagent` 只是父 Agent 创建另一个 Agent、分配任务并取回结论。只读工具并行是独立的效率优化，可按需提前单独立项。
5. **Rust 迁移后，先统一群模型，再做跨群协作**。阶段 4 记录的是早期实现。今后单聊按单成员群处理，子 Agent 按子群成员处理。先明确实例归属和消息可见范围，才能决定跨群回复交给谁、何时唤醒。见[统一群模型](unified-groups.md)。
6. **进程隔离是"等崩怕了再做"**。它真正的收益是崩溃隔离（今天 C++ 一崩整个 App 跟着死），代价是流式回调要改成跨进程帧协议。前提是第 2 步的句柄化 API 先落地。
7. **模型元数据要有实测来源，不能手填**。Agent 已可按配置"用哪个模型"运行（阶段 3），但模型的上下文窗口与输入模态仍是每个模板手打的字符串，没有校验出处：本机实测手填窗口 1000000，网关目录真实值 1048576（差 48576 token，直接决定压缩阈值 250000 还是 262144）。用户已明确今后使用 magpie 网关（`yetone/magpie`，本机 127.0.0.1:3425 实测一个网关下 10 个模型、3 个上游），所以 **Provider 登记与模型探测插在效率优化（只读工具并行）之前**——窗口填错影响的是压缩正确性，并行快慢影响的只是等待。

## 二、阶段

### 阶段 1 —— 工具输出的交付契约（已完成，2026-10-25 归档）

- **change**：`openspec/changes/archive/2026-10-25-spill-large-tool-output`（36/36 任务；已归档，主规范 53 → 54 份）
- **状态**：已实现、已同步规范、已归档、已提交（`fbc4cef`）
- **做完的标志（实测，两条都成立）**：① 一条**真的失败**的 C++ 构建里，头部第 2 行的 `error C2065: "undeclared_symbol_at_line_1"` 出现在结果里；② `read_spill(offset=1018, limit=2000)` 读回的 2000 字节与 spill 文件对应区间逐字节相同（`integration_test/live_spill_output_test`）
- **为什么第一个**：修法明确、不牵动架构，且它先把"输出怎么交付"这套契约定下来，后面子 agent 回传结果时可以直接复用
- **本期没做**：`web_fetch` / `grep_file` / `read_file` 的迁移（design D7 明确划到本期外）——~~`web_fetch` 的 2000 字硬切仍是缺陷，作为一条待办记在 `TODO.md`~~ **已完成**：`web_fetch` 于 2026-11-08 迁入 spill 通道（提交 `91e7512`），`grep_file`/`read_file` 本就只留必要摘要，不再迁。

### 阶段 2 —— 上下文句柄化（已完成，2026-11-01 归档）

- **change**：`openspec/changes/archive/2026-11-01-add-context-handles`（28/28 任务；已归档，主规范 54 → 55 份）
- **状态**：已实现、已同步规范、已归档、已提交（`778b933`）
- **做什么**：`sidecar` 增加 `create_context` / `dispose_context`；`g_workspace`、结果缓冲、浏览器 worker 全部变成"每上下文一份"；其余导出函数首参改成句柄。**业务进程侧要按会话/agent 建销句柄**，`sendMessage` 的串行化也按上下文分（现在是一条全局 `_chain`，只包模型请求，不包工具）。
- **本阶段必须覆盖的全局状态（2026-10-25 补全）**：
  - `sidecar/src/tools.cpp` 的 `static std::string g_workspace`；
  - `sidecar/src/sidecar_api.cpp` 的 `static std::string g_*_result`（含 `g_last_tool_result` 与 `g_read_spill_result` —— 后者是 spill 这次新引入的）；
  - `sidecar/src/browser.cpp` 的唯一 worker：要变成"每上下文一个 worker"或"每上下文一个浏览器会话"，不是只挪缓冲；
  - `sidecar/src/spill.cpp` 的 `static unsigned g_call_seq`（`++g_call_seq` 非原子：**同一会话内**并发调用会撞序号写同一文件；跨会话因目录不同不撞）。
- **做完的标志**：① 两个上下文同时存在且互不干扰（一个设工作区、另一个调工具，结果不串）；② 同一会话内并发跑 `run_command` / `read_spill` 时结果与 spill 文件都不串、序号不撞；③ 两个会话能各自发模型请求，不再被一条全局 `_chain` 排队。
- **为什么第二个**：它是并发、子 agent、进程隔离三件事共同的前置。跳过它，后面每一步都要先绕开全局状态。
- **一个常见误解**：这一步**不是**给"开两个 session"做内容隔离 —— 消息本来就按 `session_id` 存在 SQLite 里（`queryBySession` 用 `where: 'session_id = ?'`），模型上下文在 业务进程侧按会话拼装。它要解决的是**工具执行时的全局状态在并发下被覆盖**。

### 阶段 3 —— Agent 对象与基础配置（已完成，2026-11-01 归档）

- **change**：`openspec/changes/archive/2026-11-01-agent-object-and-templates`（Agent 对象与模板；提交 `92f7569` 起）
- **状态**：已实现、已归档、已提交。当前聊天由主 Agent 实例运行，模板可配模型/推理强度/系统提示词/工具/工作区，实例间配置互不覆盖。

### 阶段 4 —— 子 agent 当工具（已完成，2026-11-01 归档）

- **change**：`openspec/changes/archive/2026-11-01-add-spawn-subagent-tool`（提交 `e2543f6`）
- **状态**：已实现、已归档。子 Agent 共用阶段 3 的创建设施，独立消息历史/取消/计量，只回传结论；live 实测通过。

### 阶段 5 —— Provider 登记与模型探测（已完成，2026-11-04 立项；事实标准收归，2026-11-10 归档）

- **change**：Provider 探测登记（`c4fa102`）→ **模型事实源收归网关目录** `openspec/changes/archive/2026-11-10-model-truth-from-gateway`（提交 `57e2cdb`）：上下文窗口与缺省思考强度以 magpie 目录为唯一事实源（目录为准/覆盖兜底/双缺显式失败）、首启向导探测门+目录写回、脏模型名可见、推理强度每轮重解析（改完下一条消息生效）、首启删硬编码模型串。
- **状态**：已实现、已同步规范（60→61 份含 slash-commands）、已归档、已提交。原阶段描述（手填窗口无校验的担忧）已被本阶段的机制化落地彻底解决。

### 阶段 6 —— 只读工具并行（已完成，2026-11-01 归档）

- **change**：`openspec/changes/archive/2026-11-01-parallelize-readonly-tool-calls`（提交 `d2b2abf`）
- **状态**：已实现。只读工具按组并行、写类串行，正确性由阶段 2 的句柄化保证。

### 阶段 7 —— 统一群模型与跨群协作（显式委托已实现，长期记忆分四步推进）

- **顺序**：接在 Windows Rust 迁移之后，排在进程隔离之前。迁移期继续按原有单聊、群聊行为验收，阶段 7 不改变迁移编号、change 范围或回退基线。
- [统一会话与强制群主](../openspec/changes/archive/2026-12-14-unify-owner-led-group-sessions/proposal.md)已实现并完成首轮桌面与配对 Android 验收，详见[实施记录](../openspec/changes/archive/2026-12-14-unify-owner-led-group-sessions/implementation.md)。单聊统一为单成员群，唯一成员自动担任群主，只有群主可以发布工作。用旧单聊续聊、原地邀请第二名成员和转让群主验证原会话、上下文、历史隔离和任务归属。
- [父子群和跨群协作](../openspec/changes/archive/2026-12-15-add-parent-child-group-collaboration/proposal.md)已实现。父群成员可建子群，以外部群主身份派工验收，或委托子群内部群主主持。真实网关已跑通双群交错回复、追问、主动汇报和单笔撤单。见[实施与验收](../openspec/changes/archive/2026-12-15-add-parent-child-group-collaboration/implementation.md)。

#### 普通网关成员的长期记忆（2026-12-15 已立项，按以下顺序实施）

1. **[上下文计量与压缩预算校准](../openspec/changes/archive/2026-12-16-calibrate-gateway-context-usage/implementation.md)** 已实现。逐次核对实际输入和缓存，完成父子群两级压缩与双端读数核对。仅已验证的无图工具续轮启用保守校准，普通主请求继续本地估算。[对照结果](../openspec/changes/archive/2026-12-16-calibrate-gateway-context-usage/evidence/comparison.md)同时记录了尚未覆盖的模型与缓存状态。
2. **[压缩结果复用与身份协议](../openspec/changes/archive/2026-12-16-reuse-compaction-results/implementation.md)** 已实现并验证。按私有可见输入保存和复用成功分段，前后台共享生成，程序验证 Markdown 成员标记。保留原有两级阈值和可信摘要。
3. **[可定制的压缩模板](../openspec/changes/archive/2026-12-17-configure-compaction-templates/implementation.md)** 已实现。普通网关成员可沿用工作模型或引用另一份模板，共享可编辑、可删除的记忆风格，或分别定制 L1 现场和 L2 决定。已核对 Flash 与 V4 Pro 的实际写回和重开，[风格改名后、删除前的桌面与手机状态已核对](../openspec/changes/archive/2026-12-19-resolve-archive-review-findings/execution.md#paired-audit)。工作窗口决定阈值，整理窗口只影响摘要请求。署名不可靠时保留原料。
4. **[摘要原文追溯与选择性保留](../openspec/changes/archive/2026-12-17-add-context-source-recall/verification.md)** 已实现。可按成员保留或解除公开消息正文，展开摘要来源分页查证。工具受成员权限和工作授权限制，保留和回查产生的输入均纳入预算。已核对两层摘要、重启读回、跨群拒绝及配对 Android 模拟器的保留状态。[补验](../openspec/changes/archive/2026-12-19-resolve-archive-review-findings/execution.md#dec18-check)已覆盖长页实际回查、压缩净收益和双端解除。失权与超限写入由定向回归覆盖。
5. **[长期群聊记忆质量实验](../openspec/changes/archive/2026-12-24-evaluate-long-term-group-memory/tasks.md)**。已归档历史核查和题面更正。[五组对照](../openspec/changes/archive/2026-12-24-evaluate-long-term-group-memory/protocol.md)保留为研究设计，尚无真实分组结论。

#### 后续调度

完成上述验证后，再确定异步投递、唤醒与停止规则。用交错委托、断线恢复和重复通知验证不会串单或重复执行。详见[设计与验收场景](unified-groups.md)。

### 阶段 8 —— 进程即 agent（未立项，长期）

- **做什么**：把上下文塞进独立进程，句柄改成"进程 + 会话 id"，用仓库里 `browser.cpp` 已有的 stdin/stdout JSON 帧协议
- **做完的标志**：故意让 sidecar 段错误，App 只报"这个 agent 挂了"，界面与其它会话不受影响
- **为什么不急**：它的主要收益是崩溃隔离；流式回调改成跨进程协议是整块工作量

### 阶段 9 —— 符号索引（未立项，看需要）

- **做什么**：给"找代码"提供定义/调用/所在文件的结构化查询，替代纯文本 grep 试错
- **为什么最后**：只在大仓库里才痛；而且有了阶段 4 的子 agent 之后，"翻代码"的 token 压力已经小很多

## 三、独立能力候选（不阻塞上述主线）

**[Codex 会话独立存储](../openspec/changes/archive/2026-12-17-isolate-codex-session-storage/verification.md)（2026-12-17）。** 已实现按环境隔离 CODEX_HOME。原协议验证已补[真实账号、目标模型、双成员续聊、桌面列表和 v21 数据库回退](../openspec/changes/archive/2026-12-19-resolve-archive-review-findings/execution.md#dec19-check)。旧样本没有原生线程绑定，尚未验证旧线程续聊和归档。完整交付结论仍保留待验。

**群成员压缩摘要的固定视角（2026-12-11 已实现）。** 普通网关群成员的私有摘要按稳定成员 ID 确定归属。一级摘要记录本人的行为时写成 `你[成员名]`；二级合并继续读取并保存带名正文。其他成员沿用各自署名，用户称“用户”，直接引语保留原话。[OpenSpec 提案](../openspec/changes/archive/2026-12-11-anchor-group-summary-perspective/proposal.md) · [群聊读回验收](../openspec/changes/archive/2026-12-11-anchor-group-summary-perspective/acceptance.md) · [真实摘要生成验收](../openspec/changes/archive/2026-12-11-anchor-group-summary-perspective/generation-acceptance.md)

组装该成员的行动请求时，只把摘要叙述中明确指向本人的标记读成“你”。例如小林的库存摘要“你[小林]答应阿岚修改文件”，发给小林时显示为“你答应阿岚修改文件”。转换仅作用于本次请求里的摘要副本，引语、他人署名和历史原文保持原样；成员改名后仍按原成员 ID 识别归属。

验收使用生产格式的摘要，从同一群聊快照对照两种读法，分别核对成员是否被叫起、谁实际写了哪个文件、结果是否符合要求。“继续吧”和明确要求执行原分工分别统计。DeepSeek 复测中，明确执行时两种读法均有 9/9 按分工准确写入，足以支持方案可行，尚不足以认定剥离名字能提高交付率。[实验与夹具复核](experiments/2026-12-11-compaction-readback-audit/README.md)

**移动端 Web 聊天与弱网恢复（2026-12-07 已实现，USB 安卓真机待验）。** 手机使用 PC 核心的现有会话，小屏单页导航覆盖群聊、成员、群资料和文件预览。已用隔离核心与 Edge 验证阅读返回、限速加载、发送回执丢失及工具执行期间断线。后续在安卓真机确认输入法、系统返回与锁屏恢复；公网接入服务选型与 APK 封装另行评估。[本地验收与截图](../openspec/changes/archive/2026-12-07-add-mobile-web-chat/acceptance.md) · [手机访问指南](user-guide/mobile-web.md)

**聊天面板与群信息（2026-12-07 已在 Windows 开发版实现、验收并归档）。** 接续文件预览，分别记住会话栏、群信息栏和文件预览的拖动宽度，统一深色滚动条。群信息按「群工作路径、群公告、成员」排列，加号打开成员配置窗口。建群共用说明作为初始公告，保存后的下一次网关请求或 Codex turn 使用当前值，覆盖在册成员、新成员和群主路由。保留创建时的实例快照，当前公告在每轮调用时生效。[开发版截图与验收](../openspec/changes/archive/2026-12-07-refine-chat-panels-and-group-announcements/acceptance.md) · [OpenSpec 提案](../openspec/changes/archive/2026-12-07-refine-chat-panels-and-group-announcements/proposal.md)

**聊天引用与文件预览（2026-12-07 开发版已验收、已归档）。** 优先改善群聊简报和工件交付的阅读体验。单聊与群聊共用短引用样式，有标题时显示标题，裸网址显示域名，本地文件显示文件名。点击网页来源打开浏览器，点击本地文本、代码、Markdown 或 HTML 时在聊天右侧预览。自包含 HTML 报告可运行内嵌 JavaScript，直接操作图表和筛选条件。验收覆盖含长网址和中文路径的无图群消息、文中插图及交互报告。[OpenSpec 提案](../openspec/changes/archive/2026-12-07-add-chat-reference-preview/proposal.md)

**混合群换任群主与成员工具动态（2026-12-06 已在 Windows 开发版验收）。** 网关和 Codex 共用群聊工具摘要，结果返回时更新原行，成员页可展开命令和结果。同一三人群已验证网关派工、已发言的 Codex 升任后首次派工，以及换回后 Codex 接续原题。一般漏交卷的进度提示与线程丢失后的恢复体验留待后续评估。[验收记录与截图](../openspec/changes/archive/2026-12-06-show-group-member-tool-activity/acceptance.md)

系统提示词分层、技能、斜杠命令与 MCP 是彼此独立的能力候选，不是句柄化、子 agent 或多 agent 消息的前置。具体待办见 `TODO.md`；确定要做时分别单独立项。群聊已实现并归档（见下文 GUI web 化节）；管理 CLI 已交付，见下条。

- **Agent 友好 CLI（2026-11-28 explore 定方向，用户拍板记录）**：暂不做应用内自持管家，改为给应用全部操作补一套 agent 友好 CLI，让外部 agent（如 DSH）当管家——接 provider、建模板、开对话、派任务拿结论都走它。形态是**薄 JSON-RPC 客户端**（WebSocket `/ws`），复用无头核心已有的 34 个管理 RPC（`kCoreRpcMethodNames`）：generic `call` + `methods` 发现，不写逐方法子命令（JSON 是模型的母语，flag 翻译层是幻觉面，且新增 RPC 自动可用）；JSON 进出 + 退出码、长参数走 stdin、端口解析复用 `resolveCorePort`、核心不在报可归因错误（v1 不自动拉起，生命周期归桌面壳）。关键事实（已核代码）：`agent.send` 的响应本来就阻塞到整轮结束、返回 `{status, finalText, error, metering}`，「任务 → 结论」形状协议层已在，CLI 不需要事件订阅（`--follow` 观察通道留后续）；`config.save` 是全量替换语义（缺省的现存 provider 视为删除），外部管家必须 get→合并→save。**为什么独立且便宜**：前置 `web-core-shim` 已归档，操作层零新增；核心 旧核心→TS 迁移（④）时 WS 协议不变，薄客户端不受影响；MCP 管理形状等 `add-mcp-client` 落定后 generic call 自动暴露、CLI 零改动。**与既有决策的关系**：不推翻「子 agent 不需要 CLI」（那条指进程内子 agent；本 CLI 的消费者是外部 agent），但反转「CLI 不列待办」——现在有了具体消费者。应用内管家是暂缓不是否决：操作层同一份，将来想要随时可加。待办见 `TODO.md` 对应条目。

  **2026-12-06 已交付。** 管理 CLI 已在开发版完成独立模板创建、修改、派生、读稿试跑和混合群派工验收。Windows 仓库入口为 `scripts/aliasagent.cmd`。[命令和可执行示例](user-guide/agent-management-cli.md)

  **模板工具库（2026-12-06 已在开发版验收）。** 桌面模板页和管理 CLI 共用按职能分组的工具目录，新建 Codex 模板默认略去重叠的应用工具。网关与本地 Codex 已分别完成中文样稿读取。后续可推进 agent 自助注册 MCP，扩充可用工具来源。[验收记录与截图](../openspec/changes/archive/2026-12-06-add-template-tool-library/acceptance.md)

- **角色卡、提示词库与按需组群（第一阶段于 2026-12-11 归档）。** 接续模板工具库，让用户、应用内 Agent 和外部管理 CLI 能按场景查找角色卡与提示词片段，为单聊或某位群成员组装并预览指令。开发协作与桌面跑团作为两条验收路径。模板编辑与建群的重连写入保护、默认界面和告警接收仍待修复或验证，详见[原始归档](../openspec/changes/archive/2026-12-17-simplify-session-and-template-creation/verification.md)。[第一阶段归档提案](../openspec/changes/archive/2026-12-11-add-scenario-prompt-library/proposal.md)

  **第一阶段，按场景复用，按接收者组装。** 角色卡记录长期职责、典型交付和所需能力，提示词片段记录可复用的工作方法或规则。各运行环境用自己的 SQLite 保存 Markdown 正文与版本，按名称、用途和标签查摘要，按需取全文。默认只查当前场景，跨场景复用须显式选择共享条目。具体项目或战役再限定本次会话的共用说明与成员专属资料。单聊和每位群成员保存实际采用的版本、顺序与正文。待真实检索出现明显漏项时，再评估向量索引。

  **第二阶段候选，用群组模板描述协作并按需建群。** 群组模板记录共用约定、必需与可选身份、各自需要的能力及默认群主。建群草案列明每个位置可复用的模板、交付物及能力缺口。缺合适的可执行模板时可派生或新建，缺角色卡时可一并起草。应用草案时绑定共享工作目录、创建成员实例，并用实际成员 ID 任命群主。创建中断后应可继续，避免重复群或模板。

  **验收看每位成员收到什么。** 开发群中，群主与用户讨论并修订工件，执行者收到分工和交付规则，群主身份由运行时任命。跑团群中，城主收到剧情底稿，玩家收到公开设定和自己的角色背景，NPC 收到自己的行动动机。两场战役可使用同一张城主卡，各自的剧情留在本场。第二阶段再验收按需补建执行者或验收员并一次建群。全局及项目提示词文件的自动加载另有待办。[相关待办](../TODO.md)

- **浏览器工具 headless 化** 已于 2026-11-30 [归档](../openspec/changes/archive/2026-11-30-browser-headless-panel/proposal.md)。

- **旧桌面窗口退役**　界面已统一到 Web，Windows 由 WebView2 壳承载，Android 使用移动端布局。

- **旧聊天工具卡归属修复** 已于 2026-11-30 [归档](../openspec/changes/archive/2026-11-30-fix-history-tool-card-attribution/proposal.md)。

- **[后台命令与完成通知](../openspec/changes/archive/2026-12-19-add-background-command-jobs/design.md)** 已归档。用户可以通过设置与 CLI 调整等待时间。[本机实测](../openspec/changes/archive/2026-12-19-add-background-command-jobs/execution.md)确认原成员无需用户追问即可公开回报，群主未在提交后正式验收，群工作最终失败。

- **群聊并行反应·事件驱动（2026-11-28 explore 定方向，用户拍板记录）**：群聊反应链从「轮内串行」改为**无屏障独立反应**——成员空闲即起跑、并行干活，想写文件的成员不用等轮到，慢成员（如 30 分钟长任务）只占用自己、不挡别人。**投递用 queue**（DSH subagent delivery 语义：轮初快照装配，同伴回复在下次装配 / catch-up 时看到，不做轮中重投影）；**收敛靠 quiescent**（无成员运行 + 无未反应新消息）而非凑齐一轮；**预算闸新不闸旧**（反应预算耗尽只停新反应启动，在途成员跑完——长任务绝不被自动收敛取消，只有用户主动 cancel 才停在途）；**react-to-latest**（lastReactedSeq 对最新未反应公开 seq 反应，不逐条起轮，无触发风暴）。**为什么无屏障**：屏障的真实用途是收敛记账（轮数 / all_passed / round_cap / 轮末 trigger），不是可见性；DSH workflow 原语明写 pipeline「NO barrier（prefer）」、parallel 屏障「only when a stage genuinely needs every prior result together」——群成员独立反应不需凑齐同轮结果，故无屏障（曾提的「轮末屏障」作废，它会令慢成员挡住所有人下一轮）。**执行器改造**：从中央轮调度改为事件驱动（启动空闲成员 → 完成即重规划 → 预算闸新 → quiescent 收尾）；每成员轮机制（assembleMemberView / send / group_react）不变。**硬不变量**：自动收敛只 drain 在途、绝不取消；group.send 仍永不 busy、每组仍单吸收式执行器（台账 #27/#28 不推翻）。**spec delta**：SHALL NOT 并行 → 反转；串行可见性 → 跨轮 / catch-up；轮末 trigger / round_cap / all_passed → 最新刺激 / 反应预算 / quiescent；runningMemberId → 复数；失败 / 取消口径。**待敲定（倾向）**：失败隔离 vs 中止整链、强制成员（@mention/speaker）是否保序、共享工作区写锁（读并行写排队）、并发上限默认、每组 parallel 开关（沿用 reactionsEnabled 迁移先例）。**位置**：独立候选，不阻塞主线；正是本文件 GUI web 化节里留待后续的「并行反应 / token 预算治理 / 自动编排」；前置（上下文句柄、Agent 对象、逐成员投影、lastReactedSeq、吸收式执行器）均已归档。待办见 `TODO.md` 对应条目。

- **技能（已定方向，2026-11-06 用户拍板）**：加载技能全文由一个专门工具承担——不给 `read_file` 开工作区边界例外，也不把技能文件放进工作区来绕开工具；首版只做全局安装的技能目录，不做工作区一级的技能。目录注入与按需加载在 `TODO.md` 对应条目。
- **落地状态（2026-11-11）**：技能机制、每轮热刷新、创建简则、斜杠触发均已归档（`add-skill-mechanism` / `refresh-skill-catalog-each-turn` / `add-slash-commands`）；技能名 Tab 补全已实现并归档（`slash-command-completion`，2026-11-12，提交 `3e5ec1c`）。

- **MCP 客户端接入（已从候选转为已实现并归档，2026-11-28）**：产品自身作为 MCP 客户端接入外部服务端——原核心侧实现 stdio / Streamable HTTP 两种传输、modern（`2026-07-28`）/ legacy 双时代判定、`tools/list` 发现与 `mcp__<服务器>__<工具>` 翻译、`tools/call` 路由与结果映射、按需重连与进程树回收；`config.json` 新增可选 `mcp` 块（缺席时行为逐字不变），MCP 工具无条件追加且不进 `ToolCatalog` / 模板清单，新增 `mcp.status` RPC。change `add-mcp-client` 已归档（`openspec/changes/archive/2026-11-28-add-mcp-client`，37/37）；主 spec `mcp-client` 新建（带 `## Purpose`），`agent-runtime` / `startup-tool-readiness` / `web-core-shim` / `user-documentation` 四份 delta 已同步，`openspec validate --specs` 67 → 68 passed；用户文档 `Docs/user-guide/mcp.md`，协议事实源 `Docs/MCPDoc.md`。

- **外部 harness agent 种类（2026-11-30 explore 定方向，用户拍板记录；同日泛化；2026-12-02 用户修订决策①为 native-thread 增量特例）**：走各家官方支持路径，把外部 agent harness 包成 AliasAgent 内的一个特殊 agent 种类——能正常单聊、能参与群聊。**首接 Codex**（App Server JSON-RPC / `codex exec --json` 无头事件流 / config.toml `[mcp_servers]`）；**后续考虑接入 Gemini CLI**（`gemini -p --output-format json` 无头 / ACP 开放协议 / `mcpServers`，个人 Google 账号免费额度对群聊反应成本最友好）；**Claude Code 暂不考虑**（2026-11-30 用户明确）。设计按通用「外部 harness agent 种类」做：一个执行路径（无头 CLI / App Server + JSON 事件流 + MCP 桥 + 取消杀进程，支持 full-view / native-thread 两种上下文模式）+ 每家一个薄适配器声明用哪种模式，不做成 Codex 专用。先例已验证：magpie 驱动真 claude 二进制 + MCP 桥工具；DSH subagent 有 external 执行模式。**三个关键决策**（②③ 各家通用；① 于 2026-12-02 用户修订）：① **Codex 走 native-thread 增量特例**——用它自己的持久 thread（2026-12-02 核官方文档：`codex exec` 默认把 rollout 落盘 `~/.codex/sessions`、`--json` 首事件 `thread.started` 带 thread_id、`codex exec resume <SESSION_ID>` 续跑复用工作目录/沙箱、SDK `resumeThread` 可从磁盘重建），AliasAgent 每轮只发增量（单聊=新消息；群=成员 lastReactedSeq 以来的新公共行+@我），逐成员投影照常过滤（隐私不失守），压缩主权让渡给 Codex 自己的 auto-compact（我们的层级摘要/占用环不适用，`turn.completed` 带 usage 可显示每轮用量）——「包成特殊 agent 的特殊之处」正在于此（2026-12-02 用户原话要旨）；**人格注入**走官方 `developer_instructions` 配置键（"Additional developer instructions injected into the session"，每次调用经 `-c` / SDK `config:{}` 现传，指令信封非会话历史、推断 compact 压不掉——resume 时是否需每轮重传待实测），`model_instructions_file` 可整体替换内置指令，AGENTS.md 为工作区级持久指令；② **group_react 走 MCP 桥**——内置小 MCP server 暴露 `group_react` 给外部 harness 配上，结构化 PASS 原样保留（台账 #29 不违反），MCP 能力反向用一次（这次我们当 server）；③ **工具用它自带的**（shell/文件/编辑是官方 harness 本职），工作目录对齐会话/群工作区，事件流翻译成 private-to-author 行，取消 = 杀进程。配置形态（2026-12-02 用户拍板，推翻 11-30 的「新 agent 种类（非 provider）」）：**Codex 抽象成一种特殊 provider**——provider 条目加判别 kind（无 base_url/api_key，带 command/超时），用户用它创建 agent 模板；模板侧零新字段，模型选项走 `model/list` RPC（回退 `~/.codex/models_cache.json`）、推理强度档位按所选模型的 `supportedReasoningEfforts`（均已从本机 0.171.0-alpha.13.2 生成的 v2 schema 核实）；多个 Codex 条目结构不拒绝、v1 按单个 provider 走（多条目无设计用途：账号隔离在成员 CODEX_HOME 不在 provider，2026-12-02 用户确认）；群聊成员/@mention/工作区/头像等既有机制照常工作。命令定位走自动发现链（PATH→MSIX→npm→shim，逐个 `--version` 验证；本机 MSIX 版 CLI 实测可用：`OpenAI.Codex_2p2nqsd0c76g0` 包内 `app\resources\codex.exe`）。**集成路径倾向 App Server**（2026-12-02 核官方 app-server 文档）：长驻 JSON-RPC、thread 一等对象——`thread/resume` / `thread/fork` / `thread/revert`（可收回已发出的轮，exec 路径无此能力）/ `thread/inject_items`（不开轮直接向模型可见历史注入条目）/ 分页历史，正合「每成员一条 thread、增量投喂、人格注入、出错可回退」的编排方角色；exec+resume 优势只剩无长驻进程、崩了好恢复。**代价（2026-12-02 修订）**：每轮仍是一次外部进程/调用启动（延迟高于原生成员），但增量投喂 + 前缀稳定吃 prompt caching 后 token 成本接近原生 agent，不再是「每轮全量视图」；可观察性改道 rollout JSONL（落盘可读、格式是 Codex 的）；缓解 = 外部成员默认 mention-only、接受「慢半拍但活儿好」定位、或优先用免费额度高的（Gemini）。**待解设计问题**：thread_id 持久化（单聊 sessions / 群成员各一份 `external_thread_id`）；thread 丢失恢复（开新 thread + bootstrap 消息带近期上下文/摘要）；杀进程留半个 turn 在 rollout 里的 resume 行为待实测；同成员 resume 不可并发（现有执行器串行天然满足）。**开放问题**：exec vs App Server 最终选型（天平倾向 App Server）、Gemini 走哪种上下文模式（它也有 resume/checkpoint）、事件翻译保真、各家速率限制。**协同**：`add-background-command-jobs`（进程管理）、`add-agent-mcp-registration`（MCP 桥）。独立候选，不阻塞主线。**已立项（2026-12-02）**：change `add-external-harness-agent` 完整工件已出（proposal/design/specs delta×9/tasks，`openspec validate --strict` 通过）；实现待用户发话 apply。**排队（2026-12-02 用户拍板）**：`persistent-group-owner`（持久群主：路由改走群主自己的成员实例 + `group_route` 工具，无状态路由器退役）优先级高于本项、先做——它落地后「外部成员不能当群主」的前提消失（外部群主用自己的 harness thread 跑路由轮，`group_route` 经本项的 MCP 桥暴露），本项工件中的群主限制条款届时顺势解除。待办见 `TODO.md` 对应条目。

- **[成员自助注册 MCP](../openspec/changes/archive/2026-12-24-add-agent-mcp-registration/design.md)**。工具与管理 CLI 已实现并归档。本机服务的注册与发现有实际记录，成员自主注册未通过。

- **GUI 改造（2026-11-16 用户拍板：直接 web 化，路线 A 取消）**：背景——同类项目（DSH=纯 web、Magpie=Wails v3+WebView2、Cherry Studio/Chatbox/Jan/Claude Desktop=Electron/Tauri）几乎清一色 web 技术栈，图的是 Markdown/流式渲染生态与现成设计组件；AliasAgent 的 旧界面框架 自绘路线缺少可抄作业，观感债在累积（反馈台账 F-002 卡片折叠、F-003/004 滚动，均记于 `Docs/feedback.md`）。**路线 C（唯一路线）：UI 层 web 化**——旧核心 业务层（Agent/压缩/技能/spill/配置/DB，全部 live 实测资产）抽成无头进程加 WebSocket/JSON-RPC shim，C++ sidecar 仍由该进程 FFI 加载，界面用 web 技术栈重写（Tauri 壳或直接内嵌浏览器窗口）；周级战略工程、独立多 change 项目、逐屏灰度迁移；架构先例=DSH（核心+web GUI）。**F-002~F-004 并入 C 的新界面需求，不在旧 旧桌面界面修**（2026-11-16 用户选定）。历史：2026-11-11 explore 曾定「A（旧界面框架 内立设计系统）先、C 后」，2026-11-16 用户反转——原话「既然web化是目标，就没有A的必要吧」，A 不再单独立项。
- **阶段顺序（2026-11-18 登记，2026-11-22 更新，条目在 `TODO.md` 的 GUI web 化节）**：① `web-ui-core-shim`（无头核心 + RPC + 静态服务 + 最小验证页）——先做，因为它把「无头核心能否复用全部业务 / RPC 通道 / web 渲染」这条架构先验证掉，后续屏才敢往上堆；② 完整聊天屏 change（F-002~F-004、虚拟滚动、分页落地）——必须在 ① 之后，屏幕要复用已验证的通道与事件契约；③ `agent-group-chat`（群聊/聊天组：单一共享原文 + 逐成员视图投影 + 逐视图压缩 + 成员定制覆盖层）——排在聊天屏与管理界面之后，复用已验证的通道/事件契约/管理屏；**规模优化（`Agent.restore`/`_history` 内存边界）并入 ③ 当前置任务**——N 成员视图才是内存压力的真实触发器，用真实群跑测出压力再定边界（原「排在完整屏之后」的理由在此落地）；④ 核心 旧核心→TS 迁移 change（终态 C++ + TS）——最后，等界面与 RPC 契约稳定后再迁；C++ sidecar 恒留。**进度（2026-11-22）**：① 已归档（`fd9f340`）；② 已归档（`2f57b43`）；② 与 ③ 之间插入的管理界面 change `web-management-ui`（会话管理/图片+占用环/provider/模板/首启向导，2026-11-22 用户拍板三阶段合一）已归档（`f396feb`）——web 端可独立完成首启与全部管理；③ `agent-group-chat` 已归档（2026-11-22，66/66 + 主循环复核：全量 +1039、四变异红证据、真核心视觉 design_audit 0/86、live 真模型隐私隔离；用户拍板群聊方向：共享对话记录作公开上下文、各成员工具/思考仅自己与用户可见、单一原文 + 可见性剔除 + 主客体解析的视图口径、逐成员视图为压缩对象）——自动编排（@mention/主持人/并行）留待后续；③ 的延伸 `group-reactive-mode`（群聊自发反应）已归档（2026-11-23，34/34 + 主循环复核：全量 +1171、七变异红证据、live 真模型沉默率 80%/57% + all_passed 自然收敛 + @乙 重试后 replied）——用户实测推动四处根本修订：用户发送永不拒绝（吸收式执行器，台账#28）、结构化 group_react PASS 取代文本哨兵（台账#29）、缺调用纠正重试、默认沉默提示词；每组轮数上限可配置；③ 的口吻精修 `group-member-identity` 已归档（2026-11-23，15/15 + 主循环复核：全量 +1177、live 丙先讲甲乙评真笑话无编造）——用户实测推动六处提示词定制：身份锚第一人称视角、群成员名单每轮现读、不替别人发言、名点识别、禁自我署名、评价对象未出现等待不编造；自动编排（任务先后依赖）留后续；③ 的界面微信化 `group-chat-layout` 已归档（2026-11-24，43/43 + 主循环复核：web 115+20+39、旧界面框架 1192、真核心老群重启后反应正常、隔离核心 reactions 脚本 exit 0 + 成员视图视觉验收；提交 `0132c5f`）——会话列表常驻 + 群聊会话化 + 成员右置 + `[群聊 | 成员视图]` 双标签 + 窄屏抽屉；返工修复单聊加载错误出口 / 群加载代次入口 / 重载保留已加载内容 / 抽屉跨断点 / main 地标 / 群上下文跨核心重启存活 / `group.chain` 失败可归因。③ 的观感精修 `chat-bubbles-avatars` 已立项（2026-11-24，用户确认 SVG 样式稿「看起来还行」）——头像（模板 + 用户，默认 GitHub 式 identicon 哈希图案 + 可选上传覆盖）+ 聊天气泡（用户靠右 / 成员靠左带头像名字，单聊群聊一致）+ 右侧成员卡片重设计（头像 + 工作状态徽标 + 占用环只画环悬停看详情 + 齿轮 ⚙ 收纳模板/工具/提示词/思考/移除，隐藏工具长列表）；**插在 `group-chat-layout` 之后、④ 之前**——复用已稳定的群聊界面与 RPC 契约，纯界面 + 少量头像数据字段，不动投影/压缩/调度。③ 的桌面交付 `windows-desktop-shell` 已归档（2026-11-24 用户拍板方向 B 立项，2026-11-25 归档，43/43 任务含 6.1a–e 返工，`openspec/changes/archive/2026-11-25-windows-desktop-shell`）——Windows 桌面壳：WebView2 独立窗口 + 系统托盘后台运行（关窗隐藏到托盘、托盘菜单重开/退出停核心）+ 固定端口 + 核心子进程管理 + 单实例 + 就绪探测，解决「每次开界面都要助手手动开网页」的痛点；壳技术选型（C# WinForms+WebView2+NotifyIcon / Node+TS / PowerShell+.NET 程序集）由 propose 权衡项目 C+++TS 终态与工具链成本后定；**插在 `chat-bubbles-avatars` 之后、④ 之前**——复用已稳定的 web 界面与核心 RPC，是路线 C「Tauri 壳或内嵌浏览器窗口」里先落地的轻量原生壳（Tauri 正式壳留后续；主 spec `desktop-shell` 新建，`web-core-shim` / `desktop-build` delta 已同步，`openspec validate --specs` 66 → 67）。④ 未开始。 spawn_subagent 保持一次性委托形态不变，群聊是其持久化对等泛化，两形态并存。
- **进度（2026-11-28，两个 web 界面 / 核心契约 change 归档，条目在 `TODO.md` 的 GUI web 化节）**：① `global-settings-menu` 已归档（2026-11-25 立项，15/15，`openspec/changes/archive/2026-11-28-global-settings-menu`）——把 web 管理入口从单聊头部两个小按钮收归**左栏底部全局设置菜单**（恰好两项：Provider 配置 / 模板配置，复用既有 `ProvidersPage` / `TemplatesPage` 与 `App.panel`），群视图与空选中都可达；**插在 `web-management-ui` 之后、`windows-desktop-shell` 之前**——它只改管理入口的宿主位置与形态，前置是管理页已存在（没有 `ProvidersPage` / `TemplatesPage` 就没有可复用的两项），而入口搬家牵动 e2e 与两份文档守卫锚点，先在壳之前收口可避免壳侧文档再跟着改一遍。② `custom-workspace` 已归档（2026-11-27 立项，47/47 含 12.1~12.13 返工，`openspec/changes/archive/2026-11-28-custom-workspace`）——工作路径变成单聊 / 群可见可切：`sessions.workspace`（v11→v12 只加列）+ `session.setWorkspace` / `group.setWorkspace` / `workspace.listDirs` + 每轮系统提示注入当前工作区 + 群切换传播到成员 + web 单聊头部 / 群右栏顶部两处入口（应用内文件夹选择框、可编辑地址栏、固定 70dvh 高、「此电脑」可跨盘）；**插在桌面壳之后、④ 旧核心→TS 迁移之前**——它复用已稳定的 web 界面与核心 RPC，不引入新的界面范式；而 `sessions.workspace` 与三个工作路径 RPC 是核心契约的一部分，必须在 ④ 把核心迁到 TS 前定稿，否则迁移要连带改一遍契约。两者都只动 web / 旧核心 层，C++ sidecar 未改；主 spec 已同步（`web-management-ui` / `web-chat-screen` / `session-persistence` / `web-core-shim` / `agent-group-chat` / `agent-runtime` / `user-documentation`），`openspec validate --specs` 67 → 67 passed；④ 仍未开始。
- **进度（2026-11-29，`gui-polish-batch` 归档，条目在 `TODO.md` 的 GUI web 化节）**：两条攒批的观感待办一次收口 —— ① 单聊模板选择器从会话侧栏页脚移到单聊输入区（label + `h-7` 小下拉，与群聊「发言人」下拉同形态），会话侧栏页脚只剩全局设置菜单 + 用户头像块，切换失败「阶段 + 候选名」提示跟着进输入区；② 品牌程序图标 = `identicon('Alias Agent')`（哈希 `0x4411BCF6`、colorIndex 0、网格 `.###./.###./##.##/.###./##.##`、深色底 `#0F172A`），由零依赖脚本产出 SVG + 16/32/48/256 PNG + 32bpp BMP 帧 ICO，壳 exe `ApplicationIcon` / 窗口 / 托盘、旧界面框架 `app_icon.ico`、web favicon 全部换成产品图案。归档于 `openspec/changes/archive/2026-11-29-gui-polish-batch`（27/27）。**不是新阶段**：纯观感 + 静态资产，复用既有 web 界面与壳结构，不动 RPC / 投影 / 调度，不新增 npm / NuGet / 旧核心 依赖；四份 delta 已同步（`web-chat-screen` / `web-management-ui` / `agent-group-chat` / `desktop-shell`），`openspec validate --specs` 68 → 68 passed；④ 旧核心→TS 迁移仍未开始。

### Windows 核心分阶段迁往 Rust

**2026-12-13 已在本机发布 [Windows 1.6.0](releases/1.6.0.md)**。阶段 0 至 5 均已归档。旧核心大编辑失败原样保留，独立净机与生产 cpolar 原设备跨版续期仍待验。以下保留迁移过程和各阶段当时的状态。

2026-12-11 确定在 `codex/rust-migration` 分支按顺序执行阶段 0 至 5。首个发布里程碑覆盖阶段 0、1。正式版的 旧运行时 3.11.5 在 Windows 上出现过新连接无法接入，因此先迁连接入口，再迁单聊、群聊与上下文压缩。每次变更独立审查，测试通过后归档、更新进度并提交，再提下一项。

**变更粒度（2026-12-12 确定）**　本表每个编号阶段只允许一个 OpenSpec change。阶段 1 的剩余工作全部归入现有 `ship-rust-transport-in-windows-shell`。阶段 2 单聊与工具、阶段 3 群聊调度、阶段 4 上下文压缩、阶段 5 移除 旧核心 各建一个 change。阶段内的实现、修复和验收作为同一份 `tasks.md` 中的任务。

#### 六小时开发与验收窗口

2026-12-12 香港时间（UTC+8）13:56:44 起，19:56:44 截止。阶段 0 已交付。每个阶段提前达到验收条件即进入下一阶段。到下表截止时刻必须收尾，记录实际切换时刻、提交、通过项、失败项及待验项，并立即开始下一阶段；未通过的 change 保持开放。每个阶段最后 5 分钟预留给记录与交接。单实例产品验收串行，组件实现、代码审查和无界面单测可并行。同一制品或可验证为相同的组件复用已有验收记录。

| 阶段 | 硬截止（香港时间） | 本阶段开发和合并验收 |
|---|---|---|
| 1．发布壳收尾 | 14:10:00 | 同包启动、正常关停和退出超时取证；旧版与候选同根读写、长连接和手机续期。保留现有证据，剩余截图按实际完成情况登记。 |
| 2．单聊与工具 | 15:49:00 | 迁移网关流、工具循环、取消和恢复、Codex 子进程。用一次含工具和图片引用的对话串起顺序与重启读回，另验取消及大编辑时另一会话的响应。 |
| 3．群聊调度 | 17:04:00 | 迁移群主路由、并行成员、可见范围和重试。用同一群两次交错派工，结合断线重连、按发送 ID 读回、单成员失败重试验证交付归属。 |
| 4．上下文压缩 | 18:07:00 | 迁移预算、切点、身份锚定、摘要和写回。固定历史与模型输出，对照多轮压缩后的身份、未办事项、可见范围及持久化读回。 |
| 5．移除 旧核心 与总验收 | 19:56:44 | 迁移剩余配置、模板、后台任务、CLI 和持久化；19:31:00 起集中验证最终独立发布目录、运行进程与依赖、旧数据升级、PC/Android 同根读回及 CLI 管理。无 SDK 净机一项沿用已约定的验收条件。 |

实际记录：13:56:44 开始限时执行。阶段 1 的受控超时已取得宿主和 worker 的可解析 dump，单进程采集失败与宿主先退出两种情况也已验证。

14:08 香港时间完成阶段 1 交接并开始阶段 2。阶段 1 提交 `96b3bcf`；Windows 候选正常启动、关停及旧版→候选→旧版同根读写通过。长时壳夹具与 Android 夹具在进入目标断言前失败，正式包旧设备续期、净机等项目仍待验，change 保持开放。[阶段 1 证据与欠项](../openspec/changes/archive/2026-12-13-ship-rust-transport-in-windows-shell/phase1-handoff.md) · [阶段 2 的单聊与工具任务](../openspec/changes/archive/2026-12-12-migrate-single-chat-execution-to-rust/tasks.md)

**早期基线**　阶段 0 已完成。原核心源码核心与已安装的 Windows 1.1.0 发布核心通过同一套隔离验收。阶段 1 接管连接入口。[基线验收](../openspec/changes/archive/2026-12-11-baseline-rust-core-compatibility/verification.md) · [阶段清单](../TODO.md#rust-核心迁移)

15:30 香港时间完成阶段二开发交接（提交 `f826c06`），提前进入阶段三。阶段二 9/10 项通过，包括正式包的 Rust 工具派工与提交确认、本机 Magpie 实际模型读文件、已安装 Codex 原线程续接、大编辑期间的独立会话，以及桌面截屏与跨版本同根回退。Android 旧授权在服务端可见，解锁并处于前台的客户端未向测试代理建立连接，任务 3.3 保留待验，change 未归档。[阶段二交付和证据](../openspec/changes/archive/2026-12-12-migrate-single-chat-execution-to-rust/verification.md)

16:28 香港时间完成阶段三开发交接（提交 `0ef0b43`），提前进入阶段四。阶段三 4/5 项通过，Windows 候选已验证群主交错派工、原发送 ID 重连续查、竞争重试及旧尝试失效。Android 未建立连接，2.2 保持待验，未归档。[阶段三记录与桌面截图](../openspec/changes/archive/2026-12-12-migrate-group-orchestration-to-rust/verification.md)

17:05 香港时间完成阶段四开发交接，提前进入阶段五。阶段四 4/5 项通过，8 轮固定输入下的 18 条摘要逐条一致，旧包回退及 PC 同根读回通过。Android 显示暂时连不上电脑，未验到原授权连接后的群聊，2.2 保留待验。[阶段四对照与截图](../openspec/changes/archive/2026-12-12-migrate-context-compaction-to-rust/verification.md)

**12 月 12 日 18:51 补验**　阶段二至四已归档，以上各阶段转交时的待验状态保留作时间记录。修复模拟器启动时机后，在 1.5.0-rc.1 用一次原配对 Android 会话列表读回覆盖带图单聊、指定群主的群和压缩后历史。桌面按原发送 ID 读回两个会话。手机正文没有 CLI 导航，未计入列表截图的覆盖。[三张截图及原始标识](../openspec/changes/archive/2026-12-12-migrate-context-compaction-to-rust/evidence/paired/README.md)

**12 月 12 日 19:23:33 阶段五结束开发，转入总验收**　阶段二至四归档提交 `eb3e820`。阶段五主体 `56186b5`、兼容修正 `e2f6e5b`。1.6.0-rc.5 原生目录独立提供 Rust 宿主、业务进程和 CLI，发布清单 531 项，无 旧运行时。通过阶段零的聊天和压缩协议对照，原群升级后已在桌面读回。多版累计 58 个公开方法有 CLI 记录。阶段一补齐原包 dev、端口与锁冲突、假死恢复及双进程 dump。阶段一、五保持开放，仍用显式 `-NativeRust` 构建候选，未替换日常版。

**12 月 12 日晚补验**　RC5 手机单聊图文、群消息、公开工具摘要、成员私有过程及已有浏览器会话截图已核对。原 1D 补齐同根双端、181 秒长连接与断线交付、隔离设备续期、进程异常退出和自检超时转储。验收脚本直接停核心触发的错误页已改走壳礼停并验证。旧核心 批量替换 24,000 处时假死，重启恢复，文件未改；原生 Rust 同负载已有成功记录。无 SDK 净机、生产 cpolar 原设备跨包续期仍待验，未切换默认发布。[阶段五报告与原图](../openspec/changes/archive/2026-12-13-finish-native-core-migration/verification.md) · [阶段一补验](../openspec/changes/archive/2026-12-13-ship-rust-transport-in-windows-shell/phase1-handoff.md)

**12 月 12 日 22:14 阶段五运行时切换完成**　仓库已删除旧核心源码、旧桌面工程及 SDK 构建链。开发、管理 CLI、默认发布均走 Rust。RC6 默认构建 534 个文件，聊天与压缩协议、同根升级后 Windows 单群聊、故障转储和礼停通过。Android 同根证据为 RC5。仍需在独立净机及生产 cpolar 原设备上验收，未替换日常版。[退役清单及本轮证据](../openspec/changes/archive/2026-12-13-finish-native-core-migration/retirement.md)

**12 月 12 日阶段五返工**　按当前项目文件名与内容零残留复核，清理旧平台副本、工具脚本、文档及变更路径。RC7 已离线重建并校验 534 个文件。历史记录、第三方依赖与本地构建目录误删的恢复情况见[返工记录](../openspec/changes/archive/2026-12-13-finish-native-core-migration/cleanup.md)。

阶段 1A–1C 已归档。Rust 在 Windows x64 test profile 接受本机 WebSocket，提供 Web 静态文件、生成图与外部 MCP 服务，并承载配对手机 HTTPS/WebSocket 入口。旧核心 经私有进程管道执行业务。已验证同根恢复、闲置后新连接、32 MiB 图片上传与读回、长工具和慢下载并行时的心跳与关停，以及真实 TLS 配对、撤销和同根重启。代表性 CLI 验收保存了原生桌面的群交付与移动设置读回，以及 Android 客户端读取同根会话改名的前后截图。原 164 行操作表保留历史证据，未覆盖断言单独记录。[剩余证据与对应编号](../openspec/changes/archive/2026-12-12-host-paired-mobile-transport-in-rust/remaining-checks.md)。阶段 1D 接入可发布的桌面壳，并验证长时运行、打包和回退。[本机监听验收](../openspec/changes/archive/2026-12-11-introduce-rust-local-listener/verification.md) · [本机资源验收与截图](../openspec/changes/archive/2026-12-11-serve-local-core-resources-in-rust/verification.md)

| 阶段 | 迁移范围与先后理由 | 进入下一阶段的依据 |
|---|---|---|
| 0．固定行为基线 | 复用现有测试、隔离数据库副本和协议样例，记录单聊、群主派工、工具事件顺序、任务续查和压缩后成员身份。 | 同一套检查可以指向两种核心；模型回复按成员、工具、顺序和交付归属比对。 |
| 1．Rust 接管连接，单独发布 | C# 桌面壳启动 Rust，Rust 经本机进程管道与 旧核心 业务进程通信。Rust 接管本机 HTTP/WebSocket 和 cpolar 使用的移动入口，分别执行原有权限规则；兼容现有 RPC、MCP 地址、网页、图片与文件预览，以及手机配对和撤销。沿用现有 Web 界面和安卓客户端，旧核心 继续负责业务与数据库写入。 | 长时运行中，已有连接持续收消息，新客户端仍能接入。手机断线重连期间群任务能够完成，CLI 按原 ID 查回同一份交付。健康检查能区分入口可用与 旧核心 业务进程失去响应。 |
| 2．单聊与工具执行 | 先迁普通网关的模型流、工具调用、取消与历史恢复，复用 C++ 工具接口；随后接入 Codex 等外部 Agent 的子进程。 | 在正式版用网关和 Codex 分别完成含真实工具的单聊，核对文字与工具的先后顺序、图片引用、取消结果及重启读回。 |
| 3．群聊调度 | 单聊稳定后独立迁移群主路由、并行成员、消息可见范围、按发送 ID 归因和显式重试。 | 两次交错派工的工具与交付各归其主；手机重连后可续查，重试失败成员时成功成员的回复只出现一次。 |
| 4．原创上下文压缩 | 先迁预算、切点和身份锚定，再迁摘要生成与写回。用同一段历史和同一份模型摘要输出比对新旧实现。 | 多轮压缩后群主与成员的身份、任务归属及未完成事项仍正确，私有内容保持原有可见范围。 |
| 5．退役 旧实现和工具链 | 配置、模板、后台任务及管理 CLI 迁入 Rust，移除旧核心源码、旧测试入口、旧界面工程及随包运行时。 | 在未装 原开发工具链 SDK 的 Windows 机器上，以发布目录完成启动、旧数据升级、单聊、群聊、手机重连和 CLI 管理。 |

**大型文件编辑。** 阶段 1 的桌面壳验收分别计时新 WebSocket 握手与同一连接上的业务心跳，并检查恢复后会清除过期错误。阶段 2 将耗时的文件编辑移出业务事件循环，保留同一工作目录的写入互斥与版本校验，并用 6,000 处替换同时验证文件内容、心跳与另一会话的可用性。

**Windows 子进程退出。** 阶段 1C 完整回归曾测得 MCP 关闭耗时 7,136 ms。改用 Windows Tool Help 读取进程表后，同一用例实测 2,299 ms，低于原有的 4,500 ms 上限。定向测试也确认 MCP 与 Codex 的后代进程均退出。阶段 2 迁移外部工具时沿用相同断言，包括读取进程表失败时的兜底清理。

**移动入口关停。** 阶段 1C 已验证核心关停期间收到开启请求时会释放旧监听和隧道，保留用户先前的启用设置。修复后的候选通过兼容、资源、生命周期、配对与同根重启五套进程回归。

移动 HTTP 的空闲回收已在独立 Windows Release 实测。等待首个请求的连接在 120.022 秒释放，等待下个请求的连接在 120.012 秒释放，期间已配对的 WebSocket 连续完成 11 次心跳。阶段 1D 的桌面壳接入验收沿用这项检查。[移动入口实测](../openspec/changes/archive/2026-12-12-host-paired-mobile-transport-in-rust/evidence/final-transport-regression.json)

**成员追加说明。** 阶段 1C 已修复有角色卡快照的成员一直沿用旧追加说明的问题。电脑修改、手机清空后均已点名同一成员，核对下一轮的实际输入，并读回原始快照。普通网关及 Codex 新建和恢复线程的回归也已通过。阶段 3 迁移成员上下文时复用这些用例。

**数据与回退。** 每类数据在任一时刻只有一个写入方。过渡期 Rust 可以经管道调用现有 旧核心 存储层；事务、回执和重试通过对照后，才移交写入权。每个里程碑在隔离副本上验证旧版读回或备份恢复，再切换日常版。

阶段 5 迁移配置存储时，单独检查“读取旧配置时补齐 Provider ID”和“保存被拒绝”这两种行为。旧 旧实现对未知 Provider 类型会返回 -32602，但在校验前读取旧配置，可能把已有 HTTP Provider 缺少的稳定 ID 先写入磁盘。用同一份缺少 ID 的旧配置比较迁移前后字节，并核对无效 Provider 是否真正落盘。

> **禁止另行采集对话数据。** 通过现有 CLI 直接核对原群相关成员的真实上下文和已有记录。禁止另设监听、轮询抓取、导出正文、复制数据库或另存快照。截图只核对界面，不能只凭前端消息判定对话过程。

**双端验收。** 涉及界面的里程碑使用 AliasAgent CLI 发起操作，按同一数据根与对象标识，在桌面和 Android 实际 GUI 读回并保存截图。共用操作与截图覆盖多个断言，已验证的场景引用原证据。

## 四、明确不做

| 不做 | 原因 |
|---|---|
| 文件快照 + 一键回退 | 用户否决：只是 git 的补充、用得少、静默回退会让模型上下文变成假的（台账第 24 条） |
| 命令审批 / 沙箱 / 危险命令拦截 | 用户否决：明确要零审批的全权限运行（台账第 25 条，`CLAUDE.md` 已写成立场） |
| 向量检索 / RAG | 这个项目里"找代码"靠名字与结构就够，语义相似度是次要的；符号索引更划算 |

## 五、维护规则

- 阶段推进时，先改 `TODO.md` 里对应条目的勾选，再回来更新本节的"状态"行；
- 新阶段插入时说明它**插在谁之前、为什么**；
- 本文件不写具体任务（那些在 change 的 `tasks.md` 里）。
