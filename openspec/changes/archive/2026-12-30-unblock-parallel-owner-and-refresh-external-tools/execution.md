# Stage P1 执行与验收记录（`unblock-parallel-owner-and-refresh-external-tools`）

> **当前状态**：**全部任务（1.1–5.3）均已实施并通过全仓门禁、唯一开发版真实可见窗口验收（`desktop.alert = 0`）及未参与实施的独立后审（`6a2712f6` `VERDICT: PASS`），保留 Part 1 首败与客户端版本定位原件（第 3.2 节），已完成归档。**

## 1. AliasAgent 委派核对表

| 任务项 | `tasks.md` 预标注归属 | 开发群 ID | 委托 / 请求 ID | 实际执行者与工单 | 结果与核查依据 |
| --- | --- | --- | --- | --- | --- |
| 1.1、1.2、2.1、2.2、3.1（Rust 侧） | `[AliasAgent 开发群]` | `0daed445-8317-401d-88bf-9f9f498db26f` | `e96ebb19-665b-4a72-9776-9c0f46c19bf7`（`triggerSeq=7983`） | `核心编码员`（`Codex·Astra-6.3-High`），工单 `W01922fcc-f126-4327-ba17-3fce4ea2298d`（`done`） | 完成调度屏障拆分、SSE 全链路、桥端 `listChanged` 与外部模板 `recommendedTools` 及单测；首轮审查 `seq=8135` 发现 `resources.rs` 终态未读许可回收竞态后由原负责人补回归并修复 |
| 3.1（Web 侧）、4.1（文档与回归同步） | `[AliasAgent 开发群]` | `0daed445-8317-401d-88bf-9f9f498db26f` | `e96ebb19-665b-4a72-9776-9c0f46c19bf7` | `开发编码员`（`general` / `deepseek/deepseek-flash`），工单 `W40790c95-513d-43f3-a715-a3e0346a6600`（`done`） | 完成 `TemplateToolLibrary.tsx` 文案、`TemplatesPage.test.tsx` 断言、4 份用户文档、`Docs/Regression/` 操作表与脚本同步（`--check` 退出 0） |
| 群内独立只读复核 | `[AliasAgent 开发群]` | `0daed445-8317-401d-88bf-9f9f498db26f` | `e96ebb19-665b-4a72-9776-9c0f46c19bf7` | `代码审查员`（`Codex·Astra-6.3-High`），工单 `Wb04e1dc2-08ae-45a6-aee8-3cdaeee3a4a3`（`done`） | 复审 `seq=8228` 确认首轮 4 项意见全部核销，剩余缺陷 0、证据缺口 0；群主 `seq=8234` 结单 |
| 桥端无令牌诊断日志补齐 | `[主 Agent：故障定位诊断信息补齐]` | — | — | 主 Agent 直接编辑 `bridge.rs`（3 行无令牌 `eprintln!`） | 按 `AGENTS.md`「调试信息缺失时，优先修复信息缺失的原因」为 `/mcp/codex` 补齐 `mcp sse subscribed` / `mcp tools/list` / `mcp tools/list_changed` 日志以定位 Task 5.2 真实断点 |
| 4.2 全仓门禁与边界核查 | `[主 Agent：全仓门禁验证与边界守护]` | — | — | 主 Agent | 全量 Rust/Web/OpenSpec/NativeSources/Regression 校验全绿，保护路径 0 改动 |
| 5.1、5.2 唯一开发版真实验收 | `[主 Agent：唯一开发版原地构建与实窗验收]` | 实测群 `0f86ff8a` / `b6df7576` | 见第 3 节 | 主 Agent | 5.1 通过并采得实窗截图；5.2 未通过/受阻待验（`template.list` API、展开态文案实窗截图与桥端 SSE 线上推送已验，但存在 `templateEditor` 无新建空表单入口之 CLI 缺口，且本机 `codex-cli 0.180.0-alpha.5.1` 客户端不支持轮中消费 `listChanged`） |
| 5.3 Part 1 独立后审 | `[主 Agent：独立后审与收尾]` | — | — | 未参与实施的独立子 Agent（`8d77c88d`） | Part 1 复审结论 `VERDICT: PASS_WITH_OPEN_5_2`；因 5.2 未通过暂不归档 |
| 2.3、3.2（Rust 侧） | `[AliasAgent 开发群]` | `866e4288-8939-4b6e-841d-3de8ab4b0de0` | 外部委托 `a29b041b-ac19-4c4d-a52b-87c5b48f60bc`（`triggerSeq=8929`）+ 本机用户直接授权 `b06f229a-a904-4d42-a267-93b5e527d548`（`triggerSeq=8933`） | `核心编码员`（`Codex·Astra-6.3-High`），工单 `W76868a7e-f566-4751-81ac-f32af7f9ef7f`（`complete`） | 完成方案 A（`work/surface.rs`、`work.rs`、`native/mcp.rs`、`external/bridge.rs`、`bridge/sse_tests.rs`、`acp_tests.rs`，含 MCP 同名重连 generation 校验与单聊撤权）与 `workspace.rs`/`methods.json`/`tests.rs` 纯 CLI `templateEditor` `action="create"`；群内定向 88 项全绿 |
| 3.2（Web 侧）、4.3（文档与回归同步） | `[AliasAgent 开发群]` | `866e4288-8939-4b6e-841d-3de8ab4b0de0` | 同上（`b06f229a-a904-4d42-a267-93b5e527d548`） | `开发编码员`（`general` / `deepseek/deepseek-flash`），工单 `Wa75c6029-8078-43c2-879f-7dc920164dc9`（`complete`） | 完成 `workspaceEditor.ts` + `workspaceEditor.test.ts`、`protocol.ts` + `protocol.test.ts`、`TemplatesPage.tsx` + `TemplatesPage.test.tsx`、`PromptLibrary.tsx` + `PromptLibrary.test.tsx`、`App.workspace.test.tsx`、4 份用户文档与 `Docs/Regression/` 同步（`--check` 退出 0） |
| 群内独立只读审查（方案 A 与 3.2） | `[AliasAgent 开发群]` | `866e4288-8939-4b6e-841d-3de8ab4b0de0` | 同上（`b06f229a-a904-4d42-a267-93b5e527d548`） | `代码审查员`（`Codex·Astra-6.3-High`），工单 `W225f1aac-6498-41f8-8388-5e0e3493b9fc`（`complete`） | 两轮只读审查发现并核销 6 项深度缺陷（含 MCP 同名重连 generation 与素材库标签残留），终审 `seq=9282` 确认未决问题 0 项；群主 `seq=9288` 结单 |
| 4.4 全仓门禁与唯一开发版原地重编 | `[主 Agent：全仓门禁验证与边界守护]` | — | — | 主 Agent | 停退后台开发版（`PORT_16706=FREE`），全量 6-crate Rust `-D warnings` 660/660（0 warnings）、Web 73/73 文件 863/863、OpenSpec/NativeSources/Regression `--check` 全绿，保护路径 0 改动，原地重编 `aliasagent-core.exe`/`aliasagent.exe`/`web/dist` |
| 5.2 唯一开发版方案 A 与新建外部模板实窗验收 | `[主 Agent：唯一开发版实窗验收]` | 实测群 `aecd485a-14a8-4703-888b-95389969be03` | `e1b08340-66e1-41c5-9d5b-1fe49f8bc66a`（`triggerSeq=9289`） | 主 Agent | 通过（见第 3.3 节）：纯 CLI `workspace.show`/`inspect` 打开并核对新建 `@local/codex` 模板 24 项默认工具及文案（3 张同根非交互截图）；真实已登录 Codex 同轮零重连完成 `claim` + `run_command` 返回 `faff177`（`desktop.alert = 0`，`PORT_16706=FREE`） |
| 5.3 最终独立后审与归档 | `[主 Agent：独立后审与收尾]` | — | — | 未参与实施的独立子 Agent（`6a2712f6-db83-4d0b-926b-0e39d2bdf865`） | 终审结论 `VERDICT: PASS`（核实 32 改 + 2 新增文件、保护路径 0 改动、三道可核门禁完整、4 张同根截图、日志与只读原库 `aecd485a` 原件对齐、`PORT_16706=FREE`），准予归档 |

## 2. 全仓门禁验证（Task 4.2）

- `openspec validate unblock-parallel-owner-and-refresh-external-tools --strict`：PASS
- `python scripts/check_native_sources.py`：PASS（`4814 project files`）
- `python scripts/sync_regression_cases.py --check`：PASS（`2979` 主规格 / `50` 在途 / `3013`）
- `RUSTFLAGS=-D warnings cargo test --manifest-path rust/Cargo.toml --workspace -- --test-threads=1`：PASS（**637 passed / 0 failed / 31 ignored / 0 warnings**，含补齐诊断日志后复跑通过）
- `npm --prefix web run build`（`tsc --noEmit` + `vite build`）：PASS
- `npm --prefix web test`（Vitest）：PASS（**72/72 files，837/837 passed**）
- 保护边界检查：`git diff --name-only -- rust/core-host/src/compaction_plan.rs sidecar shell android` 输出为空（0 改动）；未引入或恢复 `aliasagent mcp-server`。

## 3. 唯一开发版真实用户路径验收（Tasks 5.1 & 5.2）

- **唯一开发版制品与数据根**：`E:\Projects\AliasAgent\shell\dist\AliasAgent.Desktop.exe --profile dev`，数据根 `%USERPROFILE%\.aliasagent-dev`，原地构建 `rust\core-host\target\debug\aliasagent-core.exe`（最终带诊断日志版本 `SHA256=567931FC...`）与 `aliasagent.exe`（`SHA256=72D184BA...`）及 `web\dist`，全程实时监听 stderr（`desktop.alert = 0`），验收收尾已关闭本组开发版进程并核实端口 `16706 = FREE`，未触碰日常正式版，未清理聊天。

### 3.1 Task 5.1：并发群空闲群主实时异步响应（PASS）
- **原群**：`验收·阶段P1·并发群空闲群主实时响应`（`groupId = 0f86ff8a-8957-4c1a-886f-14410239b6aa`，`parallelEnabled = true`，`reactionsEnabled = true`，真实网关 `deepseek/deepseek-flash`，成员 `群主甲` / `调查员乙` / `助手丙`）。
- **操作与真实上下文证据**：
  1. 发送请求 1（`triggerSeq = 8235`），`群主甲`（`step-1`，`publicSeq = 8240`）发布工单 `W4973da8f` 并路由 `调查员乙` 分步读取 6 份源码文件。
  2. 10:35:31 核实 `runningSteps = [('调查员乙', 1, 0)]`（`调查员乙` 在途、`群主甲` 空闲），此时通过纯 CLI `group.send` 发送请求 2（`triggerSeq = 8241`，**不含任何 `@群主`**）。
  3. 10:35:32 实时观测双成员并发：`runningSteps = [('调查员乙', 2, 2), ('群主甲', 1, 1)]`；10:35:33 `群主甲`（`step-3`，`triggerSeq = 8241`，`publicSeq = 8246`）在 `调查员乙` 仍在途期间先行公开回复 `1+1 等于 2。 P1-IDLE-OWNER-OK-2`（`selectedMemberIds = []`）；`调查员乙`（`step-2`，`triggerSeq = 8235`）持续执行至 10:35:40 无中断完成全部 6 次 `read_file` 并交付 `publicSeq = 8252`（`P1-WORKER-B-DONE`）；最终 `群主甲`（`step-4`，`publicSeq = 8257`）验收结单 `W4973da8f`（`done`），链以 `status = completed, stopReason = all_passed` 收尾。
- **同根可见窗口非交互截图**：`build/history-review/stage-p1-parallel-owner.png`（`276,695 bytes`，主窗口 `PID 63672`，`desktop.alert = 0`）。

### 3.2 Task 5.2：外部模板推荐工具与已登录真实 Codex 同轮刷新实测（整体判定：未通过 / 受阻待验 → 保留未勾选、暂不归档）
- **① 外部模板 `recommendedTools` API 与展开态文案已验；新建空表单 CLI 入口仍有缺口（未标为通过）**：
  - **已验（API 与组件单测）**：`template.list { includeLocalCodex: true, includeLocalAntigravity: true }` 实测返回 `@local/codex`（`localCodex`）`recommendedTools` 共 24 项，包含 `read_file`、`write_file`、`edit_file`、`run_command`；`fields.tools` 说明已更新；`TemplatesPage.test.tsx` 24/24 组件单测验证了 `TemplateToolLibrary` 更新后文案与切换刷新逻辑。
  - **实窗 GUI 证据范围与缺口**：同根可见窗口非交互截图 `build/history-review/stage-p1-codex-template.png`（`125,307 bytes`）实际打开的是**已有已保存模板** `Codex·Astra-6.3-High` 的「编辑模板」表单（摘要 `工具权限 · 可执行命令 · 可改文件 · 16 项`），且 `<details>` 处于折叠态。存在两处明确缺口：
    1. **CLI 缺口记录**：`web/src/components/TemplatesPage.tsx:330-336` 与 `web/src/workspaceEditor.ts:32` 的 `workspace.show(target="templateEditor")` 强制要求已有模板 `id`，当前纯 CLI 不支持直接打开「新增模板」空表单核对 24 项默认勾选；
    2. **后续补充展开态实窗文案截图**：在随后进行的同根阶段 P2 实窗验收中（`PID 61480`，`desktop.alert = 0`），已通过 `workspace.show { target: "templateEditor", id: "Codex·Astra-6.3-High", focus: "toolSearch" }` 补采展开态实窗截图 `build/history-review/stage-p1-codex-template-expanded.png`（`213,921 bytes`），在真实可见窗口确认了 `TemplateToolLibrary` 更新后的完整中文提示文案；但上述 ①-1 之 `templateEditor` 无新建空表单 CLI 缺口仍存。
- **② 真实已登录 Codex（`codex-cli 0.180.0-alpha.5.1`，`codex.auth.status = signedIn`）群内认领同轮解锁实测（受限于外部客户端版本：失败 / 受阻）**：
  - **原群**：`验收·阶段P1·Codex认领同轮刷新实测`（`groupId = b6df7576-4ed0-4f30-a956-b168640ed103`，`Codex编码员` `memberId = 61f89694-62b0-4d1d-bec7-0a0a3a775d5f`）。
  - **实测结果与定位依据**：
    - 首轮（`triggerSeq = 8262`，`Wcad52ab5`，`seq = 8269`）与带诊断日志复测（`triggerSeq = 8273`，`Wfd8f052f`，`seq = 8280`）均复现相同结果：`Codex编码员` 认领工单成功、回执包含 `unlockedTools: [..., "run_command", ...]`，但当轮调用报错 `TypeError: tools.mcp__aliasagent__run_command is not a function`。
    - 核心日志 `%USERPROFILE%\.aliasagent-dev\logs\desktop-shell.log`（L158434–158438）精确证实服务端桥与传输通路已 100% 正常工作：
      - `10:40:23.876` 与 `10:40:23.956 [core:err] [native] mcp sse subscribed member=61f89694-62b0-4d1d-bec7-0a0a3a775d5f`（Codex 先后两次建立 `GET /mcp/codex` SSE 订阅）
      - `10:40:23.883` 与 `10:40:23.962 [core:err] [native] mcp tools/list member=61f89694-62b0-4d1d-bec7-0a0a3a775d5f count=17`（认领前 17 个工具）
      - `10:40:39.875 [core:err] [native] mcp tools/list_changed member=61f89694-62b0-4d1d-bec7-0a0a3a775d5f before=17 after=22 receivers=1`（认领后桥端立即向在线 Codex SSE 订阅者送达 `notifications/tools/list_changed`，工具数由 17 增至 22）
    - 其后直至 `10:41:06.754 group_completed`，`codex-cli 0.180.0-alpha.5.1` 在当前轮内**未**再次发起 `tools/list` 请求，亦未把新工具热绑定进运行中 turn 的 `tools` 对象。
  - **结论（Part 1 首败保留）**：协议/管道单测（`resources.rs` + `bridge/sse_tests.rs`）与线上日志已证明 AliasAgent 服务端 SSE `listChanged` 能力达标，但本机已安装版本 `codex-cli 0.180.0-alpha.5.1` 客户端自身不支持轮中热刷新工具列表，且 ① 项尚有 `templateEditor` 无新建空表单 CLI 入口缺口；Part 1 按 `AGENTS.md` 如实判定未通过并保留首败，随后经用户批准以方案 A + 纯 CLI `templateEditor` `action="create"` 从根因闭环。

## 4. 方案 A 与纯 CLI 新建模板入口全仓门禁（Task 4.4）

- **切换前置核查**：确认开发群 `866e4288-8939-4b6e-841d-3de8ab4b0de0` 全部 3 张工单（`W76868a7e`、`Wa75c6029`、`W225f1aac`）均已 `complete`、`group.chain` 为 `completed (all_passed)`、`desktop.alert = 0`；正常退出后台开发版并核实 `PORT_16706 = FREE`（未触碰日常正式版）。
- `openspec validate unblock-parallel-owner-and-refresh-external-tools --strict`：PASS
- `python scripts/check_native_sources.py`：PASS（`4818 project files`）
- `python scripts/sync_regression_cases.py --check`：PASS（`2991` 主规格 / `51` 在途 / `3017`）
- `RUSTFLAGS=-D warnings cargo test --manifest-path rust/Cargo.toml --workspace -- --test-threads=1`：PASS（**660 passed / 0 failed / 32 ignored / 0 warnings**；其中 `aliasagent` 33/33、`aliasagent-core` 612/612、`task_cli` 1/1、音频/乐理 5 crate 14/14）
- `cargo build --manifest-path rust/Cargo.toml --bin aliasagent-core --bin aliasagent`：PASS（原地重编唯一开发版核心与 CLI）
- `npm --prefix web run build`（`tsc --noEmit` + `vite build`）：PASS
- `npm --prefix web test`（Vitest）：PASS（**73/73 files，863/863 passed**）
- 保护边界检查：`git diff --stat -- rust/core-host/src/compaction_plan.rs sidecar shell android` 输出为空（0 改动）；未引入或恢复 `aliasagent mcp-server`。

## 5. 唯一开发版 Task 5.2 闭环验收（PASS）

- **唯一开发版制品与数据根**：`E:\Projects\AliasAgent\shell\dist\AliasAgent.Desktop.exe --profile dev`（可见主窗口 `PID 3360`，核心 `PID 18052`，`dataRoot = C:\Users\76956\.aliasagent-dev`），全程实时 stderr 监控（`desktop.alert = 0`），收尾已干净退出并核实 `PORT_16706 = FREE`，日常正式版未触碰、所有测试聊天完整留存。
- **① 外部模板推荐工具与纯 CLI 新建外部模板表单（PASS）**：
  - `template.list { "includeLocalCodex": true }` 返回 `@local/codex`（`localCodex`）`recommendedTools` 共 **24 项**（含 `read_file`、`write_file`、`edit_file`、`run_command`）。
  - 纯 CLI 调用 `workspace.show { "target": "templateEditor", "action": "create", "provider": "@local/codex", "focus": "toolSearch" }` 返回 `{"requested": true}`；`workspace.inspect { "target": "templateEditor", "action": "create" }` 返回 `{"matched": true, "dirty": false, "focused": "toolSearch", "fieldVisible": true, "saveVisible": true, "cancelVisible": true, "pending": false}`。
  - 同根可见窗口非交互只读截图（`scripts/capture_windows_release_window.ps1`，`PID 3360`）：
    - `build/history-review/stage-p1-codex-new-template-top.png`：清晰展示「新增模板」「执行方式 = 本地 Codex」「本地 Codex 已登录 9***」「工具权限 · 可执行命令 · 可改文件 · 24 项」；
    - `build/history-review/stage-p1-codex-new-template.png`：清晰展示展开态「提供给 Codex 的 AliasAgent 工具」、更新后的群聊只读沙箱说明文案、聚焦于 `搜索工具名称或用途`、`查找与读取文件 (5/5)` 与 `写入与编辑文件 (2/2)` 全选；
    - `build/history-review/stage-p1-codex-new-template-bottom.png`：清晰展示 `执行命令 (4/4)`（含 `run_command`/`job_output`/`job_list`/`job_kill`）、`MCP 服务管理 (3/3)` 与 `辅助工具 (3/5)` 默认勾选。
- **② 真实已登录 Codex（方案 A）同轮认领并零重连直接执行 `run_command`（PASS）**：
  - **前置核对**：`codex.auth.status` 返回 `state = "signedIn"`（未触发任何登录弹窗）；`Codex·Astra-6.3-High` 模板已勾选 `run_command`；目标群 `Stage P1 方案 A 同轮解锁实测`（`groupId = aecd485a-14a8-4703-888b-95389969be03`，`核心验证员` `memberId = c306fbbc-a379-4829-8d39-6c68051bf660`）的 `group.work.policy` 仅豁免只读工具（`["get_current_time","glob_file","grep_file","list_dir","read_file","visible_attachments"]`），**未豁免 `run_command`**；发消息前无活跃工单。
  - **原群真实上下文与私有工具原件（`group.task.get` + `message.query(privateMemberId=c306fbbc-a379-4829-8d39-6c68051bf660)` + `desktop-shell.log` L159935–159939）**：
    - `triggerSeq = 9289`（`clientSendId = e1b08340-66e1-41c5-9d5b-1fe49f8bc66a`），`群主`（`stepId = 6bb0ad37-bd2e-466e-8143-425a16f0c366-1`，`publicSeq = 9293`）发布并指派工单 `Wfbe84126-4c8f-4858-9946-8db212578e88`；
    - `核心验证员` 在单一轮次（`stepId = 6bb0ad37-bd2e-466e-8143-425a16f0c366-2`，`runId = 31b02fce-da17-4ff0-a76c-83524b28d7d4`）内：
      1. 轮初（`15:07:55.083`）`mcp tools/list count=15`（方案 A 静态宣告全部配置允许工具）；
      2. `startOrder = 24796`（`startedAfterSeq = 9293`，`seq = 9296`）调用 `mcp:aliasagent/group_work { action: "claim", id: "Wfbe84126-4c8f-4858-9946-8db212578e88" }` 成功（`workEvents seq = 9294`，`executionId = 2e33f4c9-a5e5-4934-b21a-ff2634b96c0c`；日志 `15:08:03.087 mcp tools/list_changed before=10 after=15 receivers=1`）；
      3. `startOrder = 24798`（`startedAfterSeq = 9294`，`seq = 9295`，**同 `runId`/`stepId`、零重连、零重拉 `tools/list`**）立即调用 `run_command { command: "git rev-parse --short HEAD", workdir: "E:/Projects/AliasAgent" }` 返回 `status = "done"`、真实输出 `faff177`；
      4. `publicSeq = 9298` 通过 `group_react` 汇报真实短提交哈希 `faff177`，`群主`（`publicSeq = 9301`）核对 `.git/refs/heads/master` 一致，链 `status = completed, stopReason = all_passed`；同根实窗聊天截图见 `build/history-review/stage-p1-codex-same-turn-unlock.png`。
