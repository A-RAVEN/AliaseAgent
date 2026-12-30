# Stage Q2 Execution Record (`harden-external-retries-owner-self-claim-and-background-jobs`)

- **Change**: `harden-external-retries-owner-self-claim-and-background-jobs`
- **Base Commit**: `1c257a8` (`Propose Stage Q2 (revised per Codex review): external retries, owner self-claim, and background jobs`)
- **Pre-Review History**:
  - 历史子 Agent 只读前审 `12dbb243` 首轮发现 9 项意见，修订后给出 `PASS`。
  - 随后应用户要求调用本地 Codex CLI（`gpt-6.3-astra` / `--effort high` / `read-only` 沙箱）独立审查，给出 `REVISE_REQUIRED`（5 Blocking + 6 Major + 8 Minor，捕获 `thread/start`/`thread/resume` 鉴权漏判、主规格须 `MODIFIED`、外部成员漏收 `private-to-author` `job-settled` 通知、公开 `session.create` 实际为单成员群不可借以关闭 H3 及验收前置缺口）。
  - 主 Agent 逐项采纳修订全部 6 份 OpenSpec 工件并提交 `1c257a8`；用户明确指示「直接交 git 后开工」跳过二轮 Codex 复核直接进入实施。

---

## 1. AliasAgent 混合开发群委派与交付核对表（Tasks `1.1`, `2.1`, `3.1`, `3.2`, `4.1` + 群内三轮只读审查）

| 任务项 | 标注归属 | 群 ID | 委托 `requestId` / `clientRequestId` | 实际执行者 | 工单 ID 与终态 | 跳过原因 |
|---|---|---|---|---|---|---|
| `1.1` D1 Codex 投递前瞬时重试 | `[AliasAgent 开发群]` | `121ec9cd-6ca2-46ab-816e-1aaabee753f4` | `5ff3fca8-9a21-42e9-a28e-4d5e090acbb6` / `51d75b79-a1b3-4413-a664-c54de463df55` | `核心编码员`（`Codex·Astra-6.3-High`） | `W270eb776-10d1-4285-ab01-221397cfaf16`（`done`） | 未跳过 |
| `2.1` D2 多人群群主无邀发布自领续轮 | `[AliasAgent 开发群]` | `121ec9cd-6ca2-46ab-816e-1aaabee753f4` | 同上 | `核心编码员`（`Codex·Astra-6.3-High`） | `W270eb776-10d1-4285-ab01-221397cfaf16`（`done`） | 未跳过 |
| `3.1` D3 Rust 后台作业可见性、`group.job.kill` 与外部通知投递 | `[AliasAgent 开发群]` | `121ec9cd-6ca2-46ab-816e-1aaabee753f4` | 同上 | `核心编码员`（`Codex·Astra-6.3-High`） | `W270eb776-10d1-4285-ab01-221397cfaf16`（`done`） | 未跳过 |
| `3.2` D3 纯 CLI 与 Web 前端 | `[AliasAgent 开发群]` | `121ec9cd-6ca2-46ab-816e-1aaabee753f4` | 同上 | Rust/CLI：`核心编码员`；Web：`开发编码员`（`general`） | `W270eb776` / `Wa019b8bd-8ab8-4b4e-bba0-9a8f8765210e`（均 `done`） | 未跳过 |
| `4.1` 5 份用户指南与回归手册同步 | `[AliasAgent 开发群]` | `121ec9cd-6ca2-46ab-816e-1aaabee753f4` | 同上 | `开发编码员`（`general`） | `Wa019b8bd-8ab8-4b4e-bba0-9a8f8765210e`（`done`） | 未跳过 |
| 群内独立只读代码审查 | `[AliasAgent 开发群]` | `121ec9cd-6ca2-46ab-816e-1aaabee753f4` | 同上 | `代码审查员`（`Codex·Astra-6.3-High`） | `W4acf8a0a-5dbe-44b2-afce-4645e26ff98e`（`done`） | 未跳过 |
| `4.2` / `5.1` / `5.2` 全仓门禁、唯一开发版重编与实窗验收、独立后审与归档 | `[主 Agent]` | — | — | 主 Agent + 独立后审子 Agent | — | 按 `unattended-long-task` 主 Agent 把关边界 |

- **原群与监控记录**：
  - 唯一开发版后台实例（`PID 33880`，核心 `PID 10704`，端口 `16706`，数据根 `%USERPROFILE%\.aliasagent-dev`），`run-dev-monitor.ps1 -Background` 实时 stderr 监听全程 **`alerts=0`**。
  - 单条 `dev-group delegate-wait` 零二次确认直发；群内完成三轮独立只读代码审查，最终复审见 `seq=10152`（P1/P2/P3 全清零），`开发群主` 于 `seq=10159` 核实并结单全部 3 张工单（均 `state='done'`）；内置成员累计 179 次请求缓存命中率 **96.59%**（`prefix_changes=1`，`cacheAnomaly=null`）。
  - 如实记录：委托回执 `receipt.status` 终态记为 `failed`（`error="tool_recovery_blocked"`，源于早先编码员默认目录 `cargo build` 因运行中开发版占锁退出 101 后切换至独立目录 `--target-dir rust/core-host/target/q2-build` 验证）；全部 3 张正式交付工单均经三轮审查后由群主 `complete` 至 `done`，临时目录 `q2-build` 已在任务 4.2 清理。

---

## 2. 全仓门禁验证与唯一开发版原地重编（Task `4.2`）

后台开发版退出并核实 `DEV_PROCS_REMAINING=0`、`PORT_16706=FREE` 后，主 Agent 在工作区独立执行全量门禁（严格区分默认全测与定向真实 DLL `#[ignore]` 测试）：

1. **规范、源码与文档/保护路径检查**：
   - `openspec validate harden-external-retries-owner-self-claim-and-background-jobs --strict` → `is valid`（0 警告）
   - `python scripts/check_native_sources.py` → `Native source check passed (4834 project files).`
   - `python scripts/sync_regression_cases.py --check` → 通过（`| **合计** | 3004 | 35 | 3023 |`）
   - 人工核对 `Docs/user-guide/web-core-shim.md` 已新增 `group.job.kill` 表格行与 `backgroundJobs` 说明；`Docs/`、`README.md` 零引入 `mcp-server`（仅 2 处为 `Docs/Regression/` 的禁止条款正文）
   - `git diff --stat 1c257a8 -- rust/core-host/src/compaction_plan.rs sidecar shell android Docs/known-bugs.md openspec/changes/` → **空（0 改动）**
2. **Rust 全工作区 `-D warnings` 6-crate 默认单测**（`task-10111`）：
   - `RUSTFLAGS="-D warnings" cargo test --manifest-path rust/Cargo.toml --workspace -- --test-threads=1` → **681 passed, 0 failed, 34 ignored, 0 warnings**（`aliasagent` 33 + `aliasagent-core` 633 + `task_cli` 1 + `audio-contract` 2 + `audio-edit` 2 + `audio-local` 2 + `music-analysis` 3 + `music-transcription` 5）
3. **真实 `sidecar.dll` 后台命令定向集成测试（`#[ignore]`）与原地重编**（`task-10138`）：
   - 使用真实 Release DLL `E:\Projects\AliasAgent\build\windows-release\AliasAgent-1.8.7-win-x64\native\sidecar.dll`（`ALIASAGENT_TEST_COMMAND_DLL`）：
   - `cargo test --manifest-path rust/Cargo.toml -p aliasagent-core --bin aliasagent-core native::chat::group::commands::tests -- --ignored --test-threads=1` → **4 passed, 0 failed**（`command_cancel_after_dispatch_reaps_and_settles`、`command_external_cancel_and_delegated_completion`、`command_member_kill_cancel_and_natural_races`、`command_operator_kill_isolated_and_audited`）
   - `cargo build --manifest-path rust/Cargo.toml --bin aliasagent-core --bin aliasagent` → 原地重编成功（`aliasagent-core.exe` 2026-12-30 22:11:41、`aliasagent.exe` 2026-12-30 22:11:13）
4. **Web 构建与全量 Vitest**（`task-10112`）：
   - `npm --prefix web run build`（`tsc --noEmit && vite build`）→ 0 错误通过（`web/dist/index.html` 2026-12-30 22:06:07）
   - `npm --prefix web test` → **73 files / 889 tests passed, 0 failed**（含 `tokens.test.ts`、`protocol.test.ts` 34 方法精确断言、`GroupView.test.tsx` 104 项、`GroupProcessRow.test.tsx`、`App.runningSteps.test.tsx`）

---

## 3. 唯一开发版真实用户路径验收（Task `5.1`）

### 3.1 前置环境与客观限制核对
- **日常正式版（全程未触碰）**：`PID 56384`（`C:\Users\76956\AppData\Local\Programs\AliasAgent\AliasAgent-1.7.0-win-x64\AliasAgent.Desktop.exe`），子核心 `PID 12500`，监听 `127.0.0.1:16705`。
- **唯一可见开发版**：`PID 66548`（`E:\Projects\AliasAgent\shell\dist\AliasAgent.Desktop.exe --profile dev`），核心 `PID 53576` + worker `PID 60240`，监听 `127.0.0.1:16706`，数据根 `C:\Users\76956\.aliasagent-dev`，加载本轮刚重编的 `aliasagent-core.exe`（22:11:41）与 `web/dist`（22:06:07），由 `run-dev-monitor.ps1` 实时读取 stderr（全程 **`alerts=0`**）。
- **已获准登录与宽限期核实**：`codex.auth.status` 实测 `{"state":"signedIn","accountRef":"b871dcef-6912-48f5-ac54-d808c2d9d160"}`（未触发任何登录弹窗）；只读核查 `%USERPROFILE%\.aliasagent-dev\config.json` 确认 `command.grace_ms` 未覆盖、生效为默认值 **5000ms**。
- **H3 独立单聊客观限制**：经源码（`sessions.rs:142–150`、`chat.rs:694–704`）与开发版只读 SQLite 核实，公开 `session.create` 创建的是 `kind='group'` 单成员群，开发版库中 `kind='single'` 仅存 1 条历史 `general` 子 Agent 会话、无 Codex 独立单聊会话；本变更按规则如实保留 `Docs/known-bugs.md` H3 单聊待补验，未借单成员群关闭 H3。

### 3.2 路径 A：多人群群主无邀发布 → 自动下一自领步执行 `run_command` 闭环
- **验收原群**：`30420b63-ab05-45dd-b7ed-d86c28dd10df`（`验收·阶段Q2·多人群群主自领`，留存唯一开发版未删未归档；`开发群主`: `128b87e8` `Codex·Astra-6.3-High:dev-owner`，`编码员`: `0698a0cb` `general:dev-coder`）。
- **触发**：`group.send`（`clientSendId = q2-path-a-e9ec63db`，`userSeq = 10160`）要求开发群主亲自用 `run_command` 执行 `git rev-parse --short HEAD` 并公开汇报，不派工给编码员。
- **分层原件核对（`group.chain`、`group.task.get`、`group.work.list`、`group.view`、`message.query`）**：
  1. **触发与步骤 1**：`stepId = bf7b3cc4-e545-4dfa-afc1-cea338cda36f-1`（`runId = d6e4b8cb`），`开发群主` 调用 `group_work(publish)` 发布无邀工作 `We2d7002e-70b8-4c93-a673-a8b6a19aa277`（`seq=10161`、`state=open`），随后以 `selectedMemberIds = []`、`status = passed` 结束步骤 1。
  2. **调度器自动续轮**：在无新公开触发且 `triggerSeq = 10160` 不变的前提下，调度器自动为 `开发群主` 安排全新 `stepId = bf7b3cc4-e545-4dfa-afc1-cea338cda36f-2`（`runId = 446b9eb6`），`编码员` 0 调用。
  3. **自领执行与干净收敛**：`开发群主` 在步骤 2 依次完成 `group_work(claim, id=We2d7002e)`（`seq=10164`）、`run_command("git rev-parse --short HEAD")`（`seq=10165`, `done`）、`group_work(complete, id=We2d7002e)`（`seq=10166`, `state=done`），于 `seq=10169` 公开交付 `1c257a8`；随后未再发布新工作，链以 `rounds=2`、`status=completed`、`stopReason=all_passed` 收敛，**0 孤儿 `open` 工单、0 死循环**。

### 3.3 路径 B：并发双成员后台长命令 `backgroundJobs` 实时可见 + `group.job.kill` 单点精准终止与实窗截图
- **验收原群**：`cb5323d9-e8a2-4be3-be42-a16f8707a4be`（`验收·阶段Q2·并发后台命令精准终止`，`parallelEnabled=true`，`群主:general:dev-owner`、`成员甲` `1a965d00:general:dev-coder`、`成员乙` `d87d82e8:general:dev-coder`，留存唯一开发版未删未归档）。
- **触发**：`group.send`（`clientSendId = q2-path-b-4cc12ebc`，`userSeq = 10170`）同时派发两项独立工单：`Wcfd9301f` 派给 `成员甲` 运行 `Start-Sleep -Seconds 60; Write-Output DONE_A`，`W0696cdd9` 派给 `成员乙` 并行运行 `Start-Sleep -Seconds 20; Write-Output DONE_B`（均远大于 5000ms 默认宽限期）。
- **活跃态原件与同根实窗核对**：
  1. **真实并发重叠与三入口一致**：在 `LIVE_JOBS[14]` 时刻，`dev-group status`、`group.chain` 及按 `clientSendId = q2-path-b-4cc12ebc` 查询的 `group.task.get` 同步返回两项活跃 `backgroundJobs`：
     - `成员甲`：`jobId = f5042a77-e9b5-4448-b64f-73007e1d20bc`、`kind = "command"`、`elapsedMs = 8791..8908`、`silentMs = 8791..8908`、`stdoutBytes = 0`、`stderrBytes = 0`、`canKill = true`；
     - `成员乙`：`jobId = 34f15be8-f7c1-4e1f-8e66-1a532e8f5949`、`kind = "command"`、`elapsedMs = 5850..5967`、`silentMs = 5850..5967`、`stdoutBytes = 0`、`stderrBytes = 0`、`canKill = true`；
     - 全程**零命令文本、零参数、零路径、零输出正文泄露**。
  2. **同根非交互实窗截图（活跃态）**：`build/history-review/stage-q2-background-job-live.png`（来源：`PID 66548`，`AliasAgent.Desktop.exe --profile dev`，数据根 `%USERPROFILE%\.aliasagent-dev`）：默认折叠视图清晰呈现 `> 成员甲 正在处理 · 查看过程 · 2 条协作消息` 及下方两项并行后台作业条 **`成员甲 · 后台命令 · 已耗时 8s · 已静默 8s [停止命令]`** 与 **`成员乙 · 后台命令 · 已耗时 5s · 已静默 5s [停止命令]`**。
  3. **纯 CLI `group.job.kill` 单点终止与隔离唤醒**：调用 `group.job.kill { groupId: cb5323d9, jobId: f5042a77, memberId: 1a965d00 }` 立即返回 `{"ok":true,"killing":true,"jobId":"f5042a77-...","memberId":"1a965d00-..."}`。
  4. **逐成员原件与终态核对（`group.view` + `message.query` + `group.task.get` + `group.work.list`）**：
     - `成员甲` 私有消息 `seq=10185` 原件精确记录 `[运行时通知 job-settled] {"duration_ms":10158,"exit_code":1,"job_id":"f5042a77-...","kind":"job-settled","reason":"operator_killed","status":"killed",...}`，`Wcfd9301f` 保留 `operations: {"tool_error": 1}` 审计；`成员甲` 被唤醒后于 `seq=10186` 如实公开汇报已中止且未重跑。
     - `成员乙` 未受连坐取消，私有消息 `seq=10190` 原件记录 `job_id = 34f15be8-...`、`status = "done"`、`exit_code = 0`、`duration_ms = 20715`、`stdout = "DONE_B\n"`，于 `seq=10191` 公开交付 `DONE_B`，`W0696cdd9` 保留 `operations: {"finished": 1}`。
     - 群主核实并结单两项工作（均 `state = "done"`），终态 `FINAL_BG_COUNT = 0`，链以 `completed / all_passed` 收尾。
  5. **同根非交互实窗截图（清除态）**：`build/history-review/stage-q2-background-job-killed-done.png` 清晰显示后台作业条已清空、`成员甲` 中止回报与 `成员乙` `DONE_B` 交付及群主最终结单汇总完整可见。
- **资源回收与告警核对**：`DEV_MONITOR_EXITED alerts=0`；验收后仅回收本组 dev 进程（`PID 66548`/`53576`/`60240`），核实 `DEV_PROCS_REMAINING=0`、`PORT_16706=FREE`、`DAILY_STILL_RUNNING=True`。

---

## 4. 独立后审与归档（Task `5.2`）

- **独立后审子 Agent**：`Stage Q2 Independent Post-Reviewer`（`cfcc82b7-c31d-4fb4-be9e-43589a03c22f`），未参与本变更任何实施。
- **复审范围**：只读核验全部 6 份 OpenSpec 工件 + `execution.md`、`git diff 1c257a8` 全部 Rust/CLI/Web/文档改动、保护路径零改动、`web-core-shim.md` 人工核对、独立复跑规范/源码/回归三项快速门禁、核对默认 681/681 与真实 DLL 4/4 及 Web 73/889 日志、只读直查开发群 `121ec9cd` 与验收群 `30420b63`/`cb5323d9` SQLite 原件、直审两张同根实窗截图、`PORT_16706` 释放、`alerts=0` 及 `Docs/known-bugs.md` H3 未被误删。
- **后审结论**：**`VERDICT: PASS`**（0 BLOCKING / 0 HIGH / 0 MEDIUM；2 项文档细节 LOW 建议已在归档前顺手修齐）。
- **客观未验边界留存**：① H3 独立单聊入口限制（`session.create` 实际创建 `kind='group'`，dev 库无 Codex 历史 `kind='single'` 会话，保留在 `Docs/known-bugs.md`）；② 外部 Codex 成员真实 `operator_killed` 实窗路径（由协议 + fake app-server + 真实 `sidecar.dll` 集成测试覆盖，路径 B 实窗为内置 `general` 双成员）；③ 真机配对移动端 UI 与真实 OS 级无法回收进程故障、以及线上不可控瞬时 `-32603` 均由协议/单测与真实 DLL/fake app-server 覆盖。
