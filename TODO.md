# TODO

> **这是本项目的唯一待办文档。** 所有待办事项统一记录在本文件（项目根目录 `TODO.md`）。
> 位置已在 `CLAUDE.md` 中登记，请勿在其它路径另建 TODO / TODOList / 待办 等文档；
> 新增、更新、勾选待办一律改这一份。与 `Docs/known-bugs.md`（已确认的缺陷）区分：
> 本文件装“尚未开始 / 已立项待做”的事项。
>
> **状态标记**：`[ ]` 待办（未开始） · `[~]` 进行中 · `[x]` 已完成

---

## 当前主线执行队列（阶段 A → P，含阶段 G 探索）

- [x] **阶段 A**：[对话无损保存与 WIP 止血](openspec/changes/archive/2026-12-26-preserve-lossless-agent-history/tasks.md)（已通过开发版核心真实验收与独立后审并归档；全产品大回归解耦至阶段 D）。
- [x] **阶段 B**：清理僵尸变更（`verify-group-work-before-completion`、`fix-member-mcp-registration` 已按 `--skip-specs` 归档），原题复测 `simplify-group-tools-from-chat-evidence` 6.2（B 通过，A/C1 仍失败故保留活跃），其余未放行变更如实保留开放。
- [x] **阶段 C1**：[C++ Sidecar FFI 与运行时安全加固](openspec/changes/archive/2026-12-26-harden-sidecar-ffi-and-runtime-safety/tasks.md)（Catch2 56/56、Rust DLL 7/7、开发版 GBK `grep_file` 崩→修真实验证与独立后审 PASS，已归档）。
- [x] **阶段 C2**：[桌面壳、Web 与移动端契约加固](openspec/changes/archive/2026-12-26-harden-desktop-shell-web-and-mobile-contracts/tasks.md)（Shell xUnit 37/37、Rust/CLI 13/13、Web 742/742、Android JVM 4/4、开发版原地构建 GUI/CLI 真实验证与独立后审 PASS，已归档；Android 移动端交互待阶段 D 有人值守模拟器配对补验）。
- [x] **阶段 C3（已全部归档：C3-2 已于阶段 C3 归档，C3-1 已于阶段 I1 归档）**：[fix-proxy-summary-max-tokens](openspec/changes/archive/2026-12-27-fix-proxy-summary-max-tokens/tasks.md) 与 [simplify-group-tools-from-chat-evidence](openspec/changes/archive/2026-12-27-simplify-group-tools-from-chat-evidence/tasks.md) 均已通过独立后审并归档。
- [x] **阶段 E（已完成、独立后审 PASS 并归档）**：[拆除一次性脚手架与仓库/规则治理](openspec/changes/archive/2026-12-27-retire-legacy-maintenance-and-repo-hygiene/tasks.md)（移除 `legacy-maintenance` 三端代码、开发版库 `boundary_*` 死触发器 199→0、6-crate Cargo workspace、`vswhere`/`pwsh` 兼容、独立后审 `a5ea787b` PASS）。
- [ ] **阶段 D（干净基线 5 栈工程全绿 + 桌面/模拟器首启已实证；全量手册与配对移动端 WebView 仍待续测）**：已完成 C++ 443 用例、Rust 6-crate + 真 DLL、Shell 209/209、Web 741/741、Android JVM 10/10、桌面开发版干净基线实测（`cd1685c2`）及本地模拟器 `rustmobile` 冷启动截屏（0 崩溃）；完整 [常设全量手册](Docs/Regression/README.md) 2,913 项明细（阶段 I 同步后）与有人值守配对后的移动端 WebView 音视频上传交互保持开放。
- [x] **阶段 F1（已完成、独立后审 PASS 并归档）**：[编码工具链与群聊 Markdown 表格/换行加固](openspec/changes/archive/2026-12-27-harden-coding-tools-and-group-markdown/tasks.md)（Catch2 446 用例/5,830 断言、Web 743 用例、开发版原群 `229fa823` 实证与独立后审 `247746d2` PASS）。
- [x] **阶段 F2（已完成、独立后审 PASS 并归档）**：[开发群角色预设与认领后工具解锁交接](openspec/changes/archive/2026-12-27-improve-dev-group-roles-and-tool-grants/tasks.md)（Rust 496 单测、开发版 `template.list` `rolePresets` 与原群 `07af6374` `unlockedTools` 实证与独立后审 `9b3059be` PASS）。
- [x] **阶段 F3（已完成、独立后审 PASS 并归档）**：[外部编程 Agent 协作流与本机 MCP 封装](openspec/changes/archive/2026-12-27-streamline-external-agent-dev-workflow/tasks.md)（Rust 499 单测含 CLI 13/13、`mcp-server` 9/6 工具实测、开发版原群 `369cd25b` 狗粮实证与独立后审 `caa7b7de` PASS；已构建并安装 Windows 正式版 `1.8.0`）。
- [x] **阶段 F 增量（已完成、独立后审 PASS 并归档）**：[dev-group open 直接套用 rolePresets](openspec/changes/archive/2026-12-27-apply-role-presets-in-dev-group-open/tasks.md)（首个实战开发群 `e2476d2c` 自举完成编码 `W251c1b32` 与只读审查 `W20e30334`，Rust 6-crate 503 单测 0 警告含 CLI 17/17，唯一开发版负例/正例 `6227a31b` + MCP 9/6 + 截图 `stage-f-delta-role-presets-accept.png` `ALERTS=0` 验收通过，独立后审 `7d984d84` PASS）。
- [x] **阶段 H1（组合一 · 已完成、独立后审 PASS 并归档）**：[外部 Agent 协作流体验打磨](openspec/changes/archive/2026-12-27-polish-dev-group-workflow/tasks.md)（Rust 6-crate 506 单测含 CLI 20/20、唯一开发版 `dev-group list` / 短超时续等 `STDERR_LINES=1` / MCP 11&6 工具 `STDERR_LINES=0` / 实窗截图 `stage-h1-dev-accept.png` `ALERTS=0`，独立后审 `71748270` PASS）。
- [x] **阶段 H2（组合一 · 已完成、独立后审 PASS 并归档）**：[移除 SearXNG 死代码与补全 FFI 环形缓冲回绕测试](openspec/changes/archive/2026-12-27-remove-dead-searxng-and-harden-tracing-tests/tasks.md)（删废弃 SearXNG 源码/脚本/文档、`SEARXNG_RESIDUAL_COUNT=0`、补 `ffi_tracing_test.cpp` 300+ 事件回绕测试、Catch2 442/442（6,586 断言）+ Rust 真 DLL 5/5 + 开发版 `sidecar.dll` `6111E20C...` 与截图 `stage-h2-dev-accept.png` `ALERTS=0`，独立后审 `d6d1be5f` PASS）。
- [x] **阶段 H3（组合一 · 已完成、独立后审 PASS 并归档）**：[外部执行器轮次实时阶段外露与模板页 Provider 指引](openspec/changes/archive/2026-12-27-improve-external-turn-progress-and-template-guidance/tasks.md)（`external.phase` 瞬态阶段推送与单/群聊成员隔离渲染 + 模板页 5 态内联指引；Rust 6-crate 507 单测 0 警告，Web 68 文件/749 用例全绿，开发版模板列表/编辑器实窗截图 `ALERTS=0`，`codex.auth.status=signedOut` 真实外部轮次待登录后补验，独立后审 `4534c95d` PASS）。
- [x] **阶段 I（组合二 · 全部完成、独立后审 PASS 并归档：I1 + I2 + I3）**：[simplify-group-tools-from-chat-evidence](openspec/changes/archive/2026-12-27-simplify-group-tools-from-chat-evidence/execution.md)（独立后审 `bc9c8885` PASS）、[fix-mcp-and-template-tool-selection](openspec/changes/archive/2026-12-27-fix-mcp-and-template-tool-selection/execution.md)（修复单人自领与 `work/surface.rs` MCP 受锁能力披露，网关 `deepseek/deepseek-flash` `parcel27g2` 全 5 项判据通过、独立后审 `e0e74853` PASS）与 [reliable-group-work-dispatch](openspec/changes/archive/2026-12-27-reliable-group-work-dispatch/execution.md)（独立后审 `588397f7` PASS）均已归档，并已发布 Windows `1.8.2` 正式版。
- [x] **阶段 J1（已完成、独立后审 PASS 并归档）**：[解耦 `web_fetch` 与明确搜索后端不可用诊断](openspec/changes/archive/2026-12-27-decouple-web-fetch-and-clarify-search-availability/execution.md)（AliasAgent 开发群 `1c2702ae` 实施，修复 `work/automatic.rs`/`work/surface.rs` 遗漏 `web_fetch`/`web_search`，Catch2 444/6,600、唯一开发版 `cfdf41f9` 公网正例 + `127.0.0.1` SSRF 负例与截图 `stage-j1-dev-accept.png` `ALERTS=0`，独立后审 `a5d896f8` PASS）。
- [x] **阶段 J2（已完成、独立后审 PASS 并归档）**：[长会话上下文投影与摘要来源回查有界载入](openspec/changes/archive/2026-12-27-bound-long-session-projection-history-load/execution.md)（AliasAgent 开发群 `ad53128d` 实施 + 外审加固 3 处边界，`compaction_plan.rs` 零修改严守 R1–R4，1,050 消息 L1+L2 差分与全失效测试，Rust 6-crate 515/515 0 警告，唯一开发版含真实 L2+L1 摘要群 `a517eb00` 两轮网关实测与截图 `stage-j2-dev-accept.png` `ALERTS=0`，独立后审 `be891aeb` PASS）。
- [x] **阶段 J3（已完成、独立后审 PASS 并归档；整批终审 `9ac62618` PASS 并已发布 Windows `1.8.3` 正式版）**：[标准化 Windows 发布包 ZIP 归档与手动触发 GitHub Releases 工作流](openspec/changes/archive/2026-12-27-add-github-releases-workflow/execution.md)（AliasAgent 开发群 `5a664ab8` 起草 + 外审修补并补齐测试与文档，只读 `AliasAgent-1.8.2-win-x64` 实测 7 项 `[PASS]` 含 573 条正斜杠 ZIP + 无 BOM 双哈希 + 往返 `test_windows_release.ps1` + 源目录指纹零变化，云端 `windows-latest` runner 待推送后手动触发，独立后审 `b711bcc8` PASS；并已安装 `AliasAgent-1.8.3-win-x64` 及产出往返校验通过的 `1.8.3` ZIP 归档）。
- [x] **阶段 K1（已完成、独立后审 PASS 并归档）**：[开发群长任务委托稳健化与只读进度诊断](openspec/changes/archive/2026-12-28-harden-dev-group-long-task-workflow/execution.md)（AliasAgent 开发群 `df46b329` 实施，`--text-file`/`--text -`、双 ID 兼容、只读 `dev-group status` 与 MCP 12/6 工具、Rust 6-crate 523/523、唯一开发版 `9a1aa91b` + 实测既有 `core_restarted` `Wdee99df1` 与截图 `stage-k1-dev-accept.png` `ALERTS=0`，独立后审 `6a930e88` PASS）。
- [x] **阶段 K2（已完成、独立后审 PASS 并归档）**：[侧车搜索确定性、命令工具卡后端标注与脚本/竞态清债](openspec/changes/archive/2026-12-28-fix-sidecar-determinism-and-tooling-gaps/execution.md)（AliasAgent 开发群 `3ae498af` 实施 2.1–2.3，`grep_file --sort path` Catch2 445/6,619、`AddMemberDialog` 刷新竞态与命令工具卡后端/目录标注、PS 5.1 截图脚本与 CI `-CargoTargetDirectory`、顺手根因修复 `ShellApplication.cs` 启动期 `MainForm` `ObjectDisposedException` 竞态 xUnit 210/210，唯一开发版 `32ca3ff6` + PS 5.1 截图 `stage-k2-dev-accept.png` `ALERTS=0`，独立后审 `4c0d1085` PASS）。
- [x] **阶段 K3（已完成、独立后审 PASS 并归档；整批终审 `da1940f5` PASS 并已发布 Windows `1.8.4` 正式版）**：[聊天错误清晰化与外部执行器失效重建恢复体验](openspec/changes/archive/2026-12-28-improve-chat-error-clarity-and-external-resume/execution.md)（AliasAgent 开发群 `49fbb09a` 实施 Rust 2.1+3.1a，`web/src/chat/userError.ts` 归口 + 严守 3 处原始串守卫与 `<details>` + `'群主路由同步'`、Codex/ACP `recovered` 首轮不被 `"sending"` 覆写 + 16 KiB 权限内公开片段补喂、`compaction_plan.rs` / `protocol.ts` 零修改，Rust 6-crate 530/530 + Web 69 文件 770/770，唯一开发版 `9a892b20` + PS 5.1 截图 `stage-k3-dev-accept.png` `ALERTS=0`、`codex.auth.status=signedOut` 如实留边界，独立后审 `b8ee2d78` PASS；并已安装 `AliasAgent-1.8.4-win-x64` 及产出往返校验通过的 `1.8.4` ZIP 归档）。
- [x] **阶段 L1（已完成、独立后审 PASS 并归档）**：[后台托盘模式、外部委托右下角提示与 CLI 显式后台拉起](openspec/changes/archive/2026-12-28-add-background-tray-and-delegation-notifications/execution.md)（`AliasAgent.Desktop.exe --background` 零弹窗延迟开窗、无正文瞬态 `delegation.notice` 与右下角气泡点击直达目标群、`dev-group`/MCP 显式 opt-in `--auto-start-background` + Windows `CreateProcessW` 零管道继承、唯一开发版 Phase A/B + 截图 `stage-l1-dev-accept.png` `ALERTS=0`，独立后审 `6a6dad20` PASS）。
- [x] **阶段 L2（已完成、独立后审 PASS 并归档；整批终审 `0002a799` PASS 并已发布 Windows `1.8.5` 正式版）**：[左侧会话/群聊列表状态辨识度与群对话/任务完成右下角提示](openspec/changes/archive/2026-12-28-add-sidebar-group-status-and-completion-notices/execution.md)（`session.list` 批量聚合状态 + 顶级会话瞬态 `session.activity`、侧栏 `working > attention > unread > idle` 与首升基线/`attentionKey` 重亮/折叠子群上卷、通用群对话/任务完成右下角提示与 L1 严格去重；Rust 6-crate 544/544 0 警告、Desktop Shell xUnit 223/223、Web Vitest 70 文件 776/776、唯一开发版双实窗截图 `stage-l2-unread.png` → `stage-l2-cleared.png` `ALERTS=0`，独立后审 `bd62c293` PASS；并已安装 `AliasAgent-1.8.5-win-x64` 及产出往返校验通过的 `1.8.5` ZIP 归档）。
- [x] **阶段 M（已完成、独立后审 `9e7cd930` PASS 并归档）**：[彻底移除 `aliasagent mcp-server` 并落地纯 CLI 无人值守长任务 Skill](openspec/changes/archive/2026-12-28-remove-cli-mcp-server-and-add-unattended-cli-skill/execution.md)（全部 5/5 改动类任务由 AliasAgent 开发群 `40ffb576` 完成编码与群内审查，彻底删除 `mcp_server.rs` 与子命令，不动 MCP 客户端与 `/mcp/codex` 桥；双端 `unattended-long-task/SKILL.md` 与 `openspec-apply-change/SKILL.md` 逐字节同步；Rust 6-crate 542/542 0 警告，主规格 106/106，回归手册 2,949 条，唯一开发版新二进制 `42A6B4F6...` Phase A/B 与截图 `stage-m-dev-accept.png` `ALERTS=0` 全通过；详见 `Docs/RoadMap.md`）。
- [x] **阶段 N（已完成、独立后审 `cb96c218` PASS 并归档；已解除暂停派发 AliasAgent 限制）**：[彻底修复群聊 KV Cache 前缀击穿、用量校准与多成员并发压缩落盘](openspec/changes/archive/2026-12-29-fix-group-kv-cache-and-compaction-reliability/execution.md)（静态前缀/尾部增量架构彻底清掉 `work::configure` `operations` 等前缀抖动 + Sidecar 可选 `set_gateway_user_id` 成员级缓存隔离 + `prefixHash`/`cacheHitRatio` 持久化与 `messages.exclusive_proven.v1` 校准恢复 + 窗口派生缓存雪崩告警与可恢复保护 + `fold.rs` 有界 `visibilitySeq` L1 切分与内置零自发说话人校验修复，严守 `compaction_plan.rs` 零修改 R1–R4 与禁重跑；全部由主 Agent 直接实施与验收：C++ Catch2 446/6,625、Rust 6-crate 全绿 + 真 DLL 2/2、Web 70 文件 785/785、唯一开发版同群多成员真实验收 `9a5b5f2f` 实证 `开发编码员` 认领后连续 8 轮工具调用 `prefixChanged=false`、真实缓存命中率 **96.01%–99.25%**（对比修复前 2.8%）、`messages.exclusive_proven.v1` 52/53 确认、真实 L1 `summary_nodes.id=16` `#5814–5852` 落盘令网关输入 `23,606→8,578 (-63.7%)` 且次轮命中 **96.89%**，实窗截图 `stage-n-cache-compaction-accept.png`、`DEV_ALERTS=0`；并已在 `AGENTS.md` 与双端 `unattended-long-task/SKILL.md` 固化 Agent 侧防卡死三条铁律；详见 `Docs/RoadMap.md`）。
- [x] **阶段 L3（已完成、独立后审 `4938b1ba` PASS 并归档；已发布 Windows `1.8.6` 正式版）**：[多外部 Agent 独立建群与自建群软归档生命周期隔离](openspec/changes/archive/2026-12-29-add-isolated-caller-group-lifecycle/execution.md)（Rust 554 / Web 784 全绿，双调用者隔离、越界拒绝与纯 CLI 软归档/恢复双实窗截图 `stage-l3-archived.png` / `stage-l3-restored.png` 已通过；原 `HTTP 402` 首败留存，阶段 N `f716ed1` 归档且 `magpie` 恢复后在原群 `6a2dc51a` 补验 Caller A `participant delegate` 真实网关回复通过：`requestId=615b3096`、`publicSeqs=[5880, 5882]`、`deepseek/deepseek-flash` 末轮缓存命中 **96.20%**、`DEV_ALERTS=0`；独立后审 `4938b1ba` 核对原件 `VERDICT: PASS` 并归档；已安装 `AliasAgent-1.8.6-win-x64` 及产出往返校验通过的 `1.8.6` ZIP 归档）。
- [x] **阶段 O1（已完成、独立后审 `50c6cdab` PASS 并归档）**：[统一五层系统提示词加载、群级数据库片段组装与卡片/气泡框 UI](openspec/changes/archive/2026-12-29-add-layered-prompts-and-card-assembly/execution.md)（AliasAgent 开发群 `f82c8c75` 实施全部 8 项任务并群内审查，Batch 1/2b 真实缓存命中 **95.89% / 96.64%**；Rust 579/579、Web 70 文件 795/795、唯一开发版实测群 `b33eadd0` 单轮工具 `prefixChanged=false` 命中 97.56% + 跨轮 `prompt_layers_changed` + 三实窗截图 `stage-o1-prompt-library-v3.png` / `stage-o1-group-settings-v2.png` / `stage-o1-member-layers-v3.png` `DEV_ALERTS=0`；独立后审 `50c6cdab` 修复 P0 移动端 L4 路径脱敏及 P1 卡片网格首开选场景后复核 `VERDICT: PASS` 并归档）。
- [x] **阶段 O2（已完成、独立后审 `59040b9f` PASS 并归档）**：[成员交卷与重试循环实时可见性及运行中人工跳过出口](openspec/changes/archive/2026-12-29-improve-member-retry-visibility-and-skip/execution.md)（AliasAgent 开发群 `00233e33` + Codex 混合群 `141ecfb7` 交付全部 1.1–2.4 并经 Codex 联合复审通过 `seq=7966`，顺手根因修复 `config_guard ↔ db` AB-BA 死锁；Rust 6-crate 618/618 + 真 DLL 2/2、Web 72 文件 836/836、唯一开发版并发跳过实测群 `c33fa823` 双实窗截图 `stage-o2-running-skip.png` / `stage-o2-skipped-done.png` `DEV_O2_WIN_ALERTS=0 EXIT=0` 核验通过，独立后审 `59040b9f` PASS 并归档；详见 `Docs/RoadMap.md`）。
- [x] **阶段 P1（已完成、独立后审 `6a2712f6` `PASS` 并归档）**：[并发群真异步调度与外部工具桥同轮解锁](openspec/changes/archive/2026-12-30-unblock-parallel-owner-and-refresh-external-tools/execution.md)（混合开发群 `0daed445` 完成 Part 1 `wave_pending()`/`blocks_later_owner()` 拆分与 `/mcp/codex` SSE 推送及外部模板 24 项推荐工具；混合开发群 `866e4288` 实施方案 A 外部桥 `tools/list` 静态宣告 + 服务端硬鉴权、MCP 同名重连 generation 校验与纯 CLI `workspace.show`/`inspect` `templateEditor` `action="create"`，群内两轮审查清零 6 项深坑；全仓 Rust 6-crate `-D warnings` 660/660 0 警告、Web 73 文件 863/863、主规格 106/106、回归手册 3,000/10/3,010；唯一开发版实证 Task 5.1 并发群无 `@群主` 唤醒空闲群主 `0f86ff8a` + Task 5.2 纯 CLI 打开新建 `@local/codex` 模板 24 项默认工具（3 张同根截图）+ 真实已登录 Codex 群 `aecd485a` 同 `stepId`/`runId` 零重连 `claim`→`run_command` 返回 `faff177`，`desktop.alert=0`，端口 `16706` 释放；详见 `Docs/RoadMap.md`）。
- [x] **阶段 P2（已完成、独立后审 `4a8864d0` `PASS` 并归档；已发布 Windows `1.8.7` 正式版）**：[模板级自盲同伴协作画像与工作回合防早退增强](openspec/changes/archive/2026-12-30-add-peer-profiles-and-work-continuation-guidance/execution.md)（混合开发群 `8d3460b6` 交付全部 1.1–4.1 并经 `代码审查员` `seq=8909` 清零；全仓 Rust 6-crate 653/653 0 警告、Web 72 文件 844/844、主规格 106/106、回归手册 2,991/38/3,013；唯一开发版实证 `template.peerNotes.draft` 零写盘、真实网关群 `135035f3` 双向自盲 + 认领 `executionGuidance` + 活跃工作内 4/4 `prefixChanged=false` 命中 90.4%–94.1% + 主表单实窗截图 `stage-p2-template-peer-notes.png` `desktop.alert=0`；并已基于 `171a389` 全量构建、安装 `AliasAgent-1.8.7-win-x64`（含 O1+O2+P1+P2）及产出往返校验通过的 `1.8.7` ZIP 归档；详见 `Docs/RoadMap.md`）。
- [x] **阶段 Q1（已完成、独立后审 `dcd627f9` `PASS` 并归档）**：[已授权外部委托免二次确认、活跃步骤实时工具进度与工单收尾清晰化](openspec/changes/archive/2026-12-30-streamline-delegated-work-and-live-tool-progress/execution.md)（混合开发群 `d72018f1` 交付全部 1.1–4.1 并经 `代码审查员` 两轮 `seq=9627` 清零；全仓 Rust 6-crate `-D warnings` 670/670 0 警告、Web 73 文件 871/871、主规格 106/106、回归手册 3,004/10/3,014、`check_native_sources.py` 4,827 文件全绿，保护路径零改动；唯一可见开发版原群 `a0fe5c8f` 实证单条 `dev-group delegate-wait` 零二次确认直发与 `complete` 结单、`participant post` 在 `group.view` 严格隔离、真实已登录 Codex `progressSeq` 1→34 / `starting`→`sending`→`tool(grep_file)` / `toolCallsCompleted` 0→15 / 交卷后重调清晰指引不虚增计数，同根实窗截图 `stage-q1-codex-live-progress.png` / `stage-q1-codex-after-done.png`、`desktop.alert = 0`，端口 `16706` 释放；`Docs/known-bugs.md` H3 如实更新为群聊实窗已验通过、单聊待补验；详见 `Docs/RoadMap.md`）。
- [x] **阶段 Q2（已完成、独立后审 `cfcc82b7` `PASS` 并归档；已发布 Windows `1.8.8` 正式版）**：[Codex 投递前瞬时重试、多人群群主自领续轮、后台作业可见性与精准终止](openspec/changes/archive/2026-12-30-harden-external-retries-owner-self-claim-and-background-jobs/execution.md)（混合开发群 `121ec9cd` 交付全部 1.1–4.1 并经 `代码审查员` 三轮审查 `seq=10152` P1/P2/P3 全清零，缓存命中 96.59%；全仓 Rust 6-crate `-D warnings` 默认 681/681 0 警告 + 真实 `sidecar.dll` 定向 4/4、Web 73 文件 889/889、主规格 106/106、回归手册 3,012/10/3,022、`check_native_sources.py` 4,835 文件全绿，保护路径零改动；唯一可见开发版实证路径 A 多人群 `30420b63` `Codex` 群主无邀发布→自动新 `stepId` 自领执行 `git rev-parse --short HEAD` 汇报 `1c257a8` 结单，路径 B 并发双成员群 `cb5323d9` `backgroundJobs` 三入口与默认折叠实窗并行展示（截图 `stage-q2-background-job-live.png` / `stage-q2-background-job-killed-done.png`）、`group.job.kill` 单点精准终止 `成员甲`（`operator_killed` 唤醒汇报 + 审计保留）且 `成员乙` 正常交付 `DONE_B`，`desktop.alert = 0`，端口 `16706` 释放；`Docs/known-bugs.md` H3 独立单聊客观限制如实保留；并已基于 `82528e2` 全量构建、安装 `AliasAgent-1.8.8-win-x64`（含 Q1+Q2）及产出往返校验通过的 `1.8.8` ZIP 归档；详见 `Docs/RoadMap.md`）。
- [x] **阶段 R（已完成、独立后审 PASS 并归档；已发布 Windows `1.8.9` 正式版）**：[Windows 固定单目录原地发布体系](openspec/changes/archive/2026-12-31-standardize-windows-in-place-release-install/tasks.md)（独立后审 `f96fb2ac` `PASS`）、[畸形工具 JSON 步内自纠与多成员并行续做修复](openspec/changes/archive/2026-12-31-fix-malformed-tool-json-and-parallel-work-continuation/tasks.md)（独立后审 `95c0e905` `PASS`）与 [外部 Agent 提示词导出与统一脱敏反馈设施](openspec/changes/archive/2026-12-31-add-external-agent-prompt-and-feedback/tasks.md)（独立后审 `adf20203` `PASS`）均已归档，Windows `1.8.9` 正式版已干净原地安装至 `%LOCALAPPDATA%\Programs\AliasAgent\app`（`572` 文件校验通过，详见 `Docs/RoadMap.md`）。
- [x] **阶段 S（已完成、独立后审 `b41de19c` PASS 并归档）**：[轻量代码符号定位工具 `find_symbol` 与纯 CLI 一键续跑 `dev-group resume`](openspec/changes/archive/2026-12-31-add-code-symbol-lookup-and-dev-group-resume/execution.md)（纯 Rust 只读 `find_symbol` 双模式 + 7 语言 + 缓存 + 并行/预设接入 + `aliasagent dev-group resume` 三道安全守门与 `--dry-run` 预览；Rust 6-crate 0 警告全绿 CLI 38/38 + Core 642/642，唯一开发版原群 `cd179266` 实证真模型并行 `find_symbol` 与 `dev-group resume` 闭环及双实窗截图，`desktop.alert=0`，端口 `16706` 释放）。
- [x] **阶段 G（全部完成、独立后审 PASS 并归档；`1.9.1` 已上线）**：群级工作区隔离、多职能统筹群并行协作、工作流接入指南与日常版防误关保护——已完成并归档 G1a（[add-group-workspace-isolation](openspec/changes/archive/2026-12-31-add-group-workspace-isolation/execution.md)）、G1b（[add-coordinator-group-workspace-workflow](openspec/changes/archive/2026-12-31-add-coordinator-group-workspace-workflow/execution.md)）、[fix-coordinator-handoff-and-daily-shutdown-guard](openspec/changes/archive/2027-01-01-fix-coordinator-handoff-and-daily-shutdown-guard/execution.md)（修复 Issue #2/#3 + 日常版 CLI 关停保护 + `workflow-onboarding.md`，已发布 `1.9.1`），并由 `1.9.1` 日常统筹群三路真并行交付、双端实测（含 `rustmobile` 模拟器）与独立后审 PASS 归档 [fix-coordinator-child-survival-and-owner-recovery](openspec/changes/archive/2027-01-01-fix-coordinator-child-survival-and-owner-recovery/execution.md)、[add-github-device-flow-auth](openspec/changes/archive/2027-01-01-add-github-device-flow-auth/execution.md) 与 [add-coordinator-worktree-status-badges](openspec/changes/archive/2027-01-01-add-coordinator-worktree-status-badges/execution.md)。

---

## 仍开放的历史活跃变更与遗留核查

> 对应 `openspec/changes/` 中尚未归档的 2 个外部受阻历史变更及 2026-12-25 审计待收口项；已归档历史记录请直接查阅 `openspec/changes/archive/` 与 `Docs/RoadMap.md`。

- [ ] [上下文计量与阈值回退](openspec/changes/correct-context-calibration-and-threshold-fallback/tasks.md)（26–27）。核对准入、回退和存量异常配置（受上游计量身份证明限制），不改变下方锁定的比例规则。
- [ ] [用原声片段参考创作](openspec/changes/generate-music-from-references/tasks.md)（独立挂起：尚无确认可用的外部参考创作后端）。
- [ ] 逐项收口[项目审计报告](Docs/audit-2026-12-25.md)剩余未放行项（1–25、28–34 已随对应归档闭环，余 26–27 及历史样本复核）。
- [ ] 历史已归档但未整体放行的专项遗留复核：[可定制的压缩模板](openspec/changes/archive/2026-12-17-configure-compaction-templates/implementation.md)、[摘要原文追溯与选择性保留](openspec/changes/archive/2026-12-17-add-context-source-recall/tasks.md)、[模板编辑和建群交互](openspec/changes/archive/2026-12-17-simplify-session-and-template-creation/tasks.md)。

---

## 长期候选与清债项（未立项，按需排期）

- [ ] **长期群聊记忆真实对照实验**：实验准备已归档（[evaluate-long-term-group-memory](openspec/changes/archive/2026-12-24-evaluate-long-term-group-memory/tasks.md)），真实分组对照尚未执行。
- [ ] **重复对话下 L1 摘要冗余（设计商榷）**：高度重复对话按阈值切出多条内容重叠的 L1 摘要；任何调整必须先过下方「🔒 钉死的原始要求」自检五问，严禁引入条数门槛。
- [x] **符号索引（定义/大纲/所在文件）**：已于阶段 S [add-code-symbol-lookup-and-dev-group-resume](openspec/changes/archive/2026-12-31-add-code-symbol-lookup-and-dev-group-resume/execution.md) 落地轻量只读 `find_symbol` 并归档。
- [ ] **进程即 agent（每 agent 一个 exe，长期）**：崩溃隔离（将 sidecar 从同进程 DLL 演进为进程隔离帧协议）。

### 明确不做（见 `Docs/rejected-approaches.md` 第 24、25 条）

快照回退、命令审批/沙箱、向量检索 —— 已由用户否掉，不再提。

---

## 🔒 钉死的原始要求：上下文压缩的阈值 —— **这是用户的原始要求、终极要求，任何设计不得偏离**

> **本节不是待办，是判据。** 用户 2026-09-13 明令把这条钉死在 `TODO.md`：**之后所有关于上下文压缩的设计**（摘要层级、阈值、预算、触发条件、分批大小、什么时候合并、什么时候停止），**动手前必须先逐条对照本节自检**。自检不通过 ⇒ **是设计错了，回去改设计** —— 不是"取舍"，不是"待商榷"，不是"已知限制"。

**用户原话（不得改写、不得用转述代替）**：

1. 「不设条数阈值，只设 tokens 数阈值，token 数阈值本身通过模型的上下文总数乘以一个百分比来定，比如 25%x1m 作为阈值。这是我一直以来要求的设计，如果你的设计偏离了这个要求，说明你有问题」
2. 「不应该定死一个数，始终应该按照模型总上下文的比例来算」

**拆成四条硬约束**：

| # | 硬约束（可核） |
| --- | --- |
| R1 | **阈值只按 token 数定。** 禁止任何形式的**条数**阈值 / 门槛（"至少 N 条摘要才合并""连续 N 条""攒够 N 段"一律不行）。 |
| R2 | **阈值不是常数**，必须由「**模型总上下文 token 数 × 百分比**」实时算出（例：25% × 1M = 250k）。 |
| R3 | **换模型自动跟着变**：窗口变大变小，阈值跟着变。**任何写死的绝对 token 数都是偏离。** |
| R4 | **百分比是唯一的旋钮。** 要调就调百分比；如果现状"达不到这个阈值"，那是**实现有问题，去改实现**，不许反过来把要求改成"不合理"。 |

**用户补充裁定（2026-09-13，关于"什么时候合成 L2 摘要"）**：**阈值到了就做。** 已生成的 L1 摘要（从最旧开始累加）实测 token 超过阈值，就**立刻**把它们合成一条更粗的 L2 摘要，**不看当前上下文还有没有空余**。我问过一次"是只在快装不下时做、还是到阈值就做"，用户答复：**到阈值就做，这问题的答案很明显**。→ 不要再把它当成待议的取舍，也不要再问第二遍。

**用户补充裁定（2026-09-13，关于"什么时候压原文"）**：**两层是同一条规则，原文那一层同样是"攒够阈值就压"。** 原文从最旧开始累加估算 token，**超过阈值就把这一批整体压成一条 L1 摘要 —— 不等窗口装满**。这是用户 **2026-08-29 就定下的统一规则**（原文原话：「从最旧累计对话片段，累计 > 阈值就把这整批统一压成一份上级摘要；同规则累计一批 L1 > T → 统一压成一条 L2」，记在 `openspec/changes/archive/2026-09-01-add-auto-context-compaction/tasks.md`）。

**每次涉及压缩设计，必须回答的自检五问**（答不上来 = 没自检）：

1. 这次设计里**每一个**"什么时候触发 / 什么时候合并 / 什么时候停止"的判据，是不是**全都是 token 数**？有没有偷偷夹带条数、轮次、层级数？
2. 阈值是**算出来的**还是**写死的**？百分比是多少、在**哪个函数**里算？（写函数名，不写行号）
3. 换成一个 1M 窗口的模型，这个阈值会不会**自动翻倍**？拿什么证明？
4. 我有没有为了让某个机制"能跑起来"而**额外加一条计数门槛**？——**有 ⇒ 直接判偏离。**
5. 这个设计**真的够得着**这个百分比阈值吗？算一下：够着它最多需要多少条摘要同时存在？**够不着 ⇒ 是实现缺陷，必须修**，不许写成"已知限制/病理情况"收口。

**已对齐现状与保留说明**：
- R1–R4 与"攒够阈值即压（L1/L2 同规则、L1 跨轮累加不冻结、无条数门槛、无写死绝对 token/条数上限）"已在 `align-compaction-thresholds` 与 Rust 核心迁移（`rust/core-host/src/compaction_plan.rs`、`rust/core-host/src/native/chat/fold/`）落实，并在阶段 A / C3-2 通过真实开发版 L1→L2 与动态 `max_tokens` 回退验证。
- 摘要费用护栏当前仍按 2026-09-13 裁定不设硬停摆上限；将来若补护栏必须同时满足：度量单位为 token/花费本身、阈值由模型容量派生、触发后降级而非停摆且可恢复（见 `Docs/rejected-approaches.md` 第 22 条）。
- 「改用条数门槛」已被用户否决（`Docs/rejected-approaches.md` 第 21 条），任何后续设计不得重提。
