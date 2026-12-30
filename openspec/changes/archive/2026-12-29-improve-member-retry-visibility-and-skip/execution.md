# Execution Record: `improve-member-retry-visibility-and-skip`（阶段 O2）

- **Change**: `improve-member-retry-visibility-and-skip`
- **基线提交**: `926d944`（工作区同时包含已归档的阶段 O1 改动与本批阶段 O2 改动；阶段 O2 严守零越界，未修改 `compaction_plan.rs` / `sidecar/` / `shell/` / `android/` / `openspec/changes/archive/`）
- **独立前审**: `cbda1017-84e3-4968-b610-76cc41ef52`（二轮复核 `VERDICT: PASS`）
- **执行日期**: 2026-12-29 至 2026-12-30
- **唯一开发版数据根**: `C:\Users\76956\.aliasagent-dev`（端口 `16706`；日常正式版 `PID 56384 / 12500 / 54124` 端口 `16705` 全程未触碰，唯一开发版 Codex 登录状态 `signedIn` `accountHint: "9***"` 完整保留，所有验收群完整留在开发版未删未隐藏）

---

## 一、AliasAgent 委派核对表（按 `unattended-long-task` 门禁）

| 任务项 | 标注归属 | 群 ID | 委托 / 请求 ID | 工单 ID | 实际执行者 | 跳过原因 / 备注 |
| --- | --- | --- | --- | --- | --- | --- |
| 1.1 实时步进进度追踪、`group.step.progress` 控制通道与公有脱敏 | `[AliasAgent 开发群]` | `00233e33-4bf9-473b-a1f0-323ed5b6ddbc`（初版） / `141ecfb7-6cba-43e1-a21b-854aca9ac27a`（审查返工与终审） | `stage-o2-batch1-rust-20261229` (`2063636c-6aa9-43bf-96fe-5d7f6c6c1413`)；`stage-o2-batch2-resume-20261229` (`1fb8767e-e89f-4f6a-aa00-c834e87cffac`)；`handoff-core-coder-87c9646f` (`userSeq=7507`) | `W8ee5d89a` / `W985baab4`（已撤回交接） / `Wa343adba`（`done`） / `W3c38ab9e`（复审通过 `seq=7966`） | AliasAgent 开发群（Batch 1 编码员 `general` → 联合审查 `Codex·Astra-6.3-High` → 深坑修复 `核心编码员 Codex·Astra-6.3-High`） | 未跳过；Batch 1 审查期间遭遇 `config_guard ↔ db` AB-BA 死锁（主 Agent 根因修复 `config.rs`/`templates.rs` 并补并发回归单测后），统一转入 Codex 混合群联合复审与闭环 |
| 1.2 本机高优控制 RPC `group.step.skip`、并发隔离与清理恢复 | `[AliasAgent 开发群]` | 同上 | 同上 | 同上 | 同上 | 未跳过；Codex 审查员多轮实证捕获清理失败隔离、SQLite `RAISE(ROLLBACK)` 二次回滚、全表故障停链撤销与跨链精确幂等重放，均由 Codex 核心编码员修复并通过复审 `seq=7966` |
| 2.1 `dev-group status` `report.runningSteps` 与 CLI 冻结契约登记 | `[AliasAgent 开发群]` | 同上 | 同上 | 同上 | 同上 | 未跳过；`methods.json`、`public_extensions_v1.json`、`usage.txt`、`dev_group.rs` 全部对齐且零引入 `mcp-server` |
| 2.2 Web 无断路实时进度与兄弟按钮跳过 UI | `[AliasAgent 开发群]` | `141ecfb7-6cba-43e1-a21b-854aca9ac27a` | `stage-o2-batch2-approve-b9f137da`；`stage-o2-batch2-resume-20261229` (`1fb8767e`)；`stage-o2-codex-fix-20261230` (`5b22d67e`)；`handoff-core-coder-87c9646f` | `W985baab4` / `Wa343adba`（`done`） / `W3c38ab9e`（复审通过 `seq=7966`） | AliasAgent 混合开发群（`开发编码员 general` 实现初版与首轮返工 + `核心编码员 Codex·Astra-6.3-High` 闭环混合快照单调合并与单处告警） | 未跳过；严守 `web/src/tokens.test.ts` 零裸色与标准 `spacingScale` |
| 2.3 Rust / CLI / Web 确定性单元测试 | `[AliasAgent 开发群]` | 同上 | 同上 | 同上 | AliasAgent 混合开发群 | 未跳过；补齐 Rust 618 项 + 显式 DLL 2 项 + Web 72 文件 836 项（含 `App.runningSteps.test.tsx`、`GroupProcessRow.test.tsx`、`GroupCorrectionNotice.test.tsx`、`GroupView.test.tsx`） |
| 2.4 用户文档、`known-bugs.md` 与回归手册同步 | `[AliasAgent 开发群]` | 同上 | 同上 | 同上 | AliasAgent 混合开发群 | 未跳过；4 份指南、`Docs/known-bugs.md` 与 `Docs/Regression/{README,core,ui}.md`（29 条 O2 编号一一对应）已同步 |
| 3.1 全仓门禁验证 | `[主 Agent：全仓验证与门禁]` | N/A | N/A | N/A | 主 Agent | 按 `unattended-long-task` 边界由主 Agent 执行全仓门禁 |
| 3.2 唯一开发版原地构建与实窗并发跳过验收 | `[主 Agent：唯一开发版原地构建与实窗验收]` | 实测群 `c33fa823-8d25-412b-b5e9-949c37866823`（`验收·阶段O2 并发进度与人工跳过实测群`） | `stage-o2-accept-dc012eca`（`requestId=0981b795-67d8-4c64-a46d-6cf9e04f143f`，`clientSendId=abfd303b-cb26-40b3-b877-787262282ed0`） | N/A | 主 Agent | 按边界由主 Agent 原地构建并在 `DesktopMonitor` 实时监听下完成实窗验收 |
| 3.3 编写 `execution.md`、独立后审与归档 | `[主 Agent：收口与独立复审]` | N/A | N/A | N/A | 主 Agent + 独立后审子 Agent | 按边界由主 Agent 收口 |

> **附带根因修复说明**：阶段 O2 实施中途调用 `template.delete` 清理 dev 临时模板时暴露了既有 Rust 核心 `config_guard ↔ db` AB-BA 互斥锁死锁（[config.rs](../../../rust/core-host/src/native/store/config.rs) + [templates.rs](../../../rust/core-host/src/native/store/templates.rs)），已由主 Agent 落地根因修复 `lock_config_and_db`（并将 `templates::modify` 参数收紧为 `(&Path, &Connection)`）及并发压测单测 `template_delete_never_deadlocks_against_db_then_config_readers`（[store/tests.rs](../../../rust/core-host/src/native/store/tests.rs)），1.11s 通过。

---

## 二、全仓门禁验证结果（Task 3.1，主 Agent 实跑）

| 检查项 | 命令 | 实际结果 |
| --- | --- | --- |
| Rust 6-crate 全量单测 | `cargo test --locked --manifest-path rust/Cargo.toml --workspace` | **618 passed / 0 failed / 31 ignored / 0 warnings**（CLI `32` 含 `route_contract` ×2 + `offline_discovery_matches_the_frozen_public_contract`；core `571`；`task_cli` `1`；音频/音乐 5 crate `14`） |
| 真实 `sidecar.dll` 回环与零收包单测 | `ALIASAGENT_TEST_GATEWAY_DLL=E:\Projects\AliasAgent\build\dev-native\8554b82db32d0b25952ebc5f72b6b65e1e553d9688a7ac3edb30e19a66980287\sidecar.dll cargo test --locked --manifest-path rust/Cargo.toml -p aliasagent-core --bin aliasagent-core -- --ignored running_step_counts_two_loopback_dispatches running_step_rejected_conversion_sends_nothing` | **2 passed / 0 failed**（0.38s，真实 HTTP 200 SSE 2 次派发计数=2 + 转换失败零收包计数=0） |
| Web 类型检查与生产构建 | `cd web && npx tsc --noEmit && npm run build` | `tsc` **0 errors**；`vite build` ✓ built in 6.42s（`dist/assets/index-BWLo0TZG.js`） |
| Web 全量 Vitest（含 `tokens.test.ts`） | `cd web && npx vitest run --maxWorkers=4` | **72/72 test files, 836/836 passed**（首轮与 `cargo build` 并发时 `MobileAccess.test.tsx:281` 偶发超时 1 项，CPU 空闲后全量重跑 72/72 836/836 全绿，含 `MobileAccess.test.tsx` 31/31、`App.runningSteps.test.tsx` 16/16、`GroupProcessRow.test.tsx` 15/15、`GroupCorrectionNotice.test.tsx` 15/15、`tokens.test.ts` 0 违规） |
| OpenSpec 严格校验 | `openspec validate improve-member-retry-visibility-and-skip --strict` | `Change 'improve-member-retry-visibility-and-skip' is valid`（exit 0） |
| 回归手册同步校验 | `python scripts/sync_regression_cases.py --check` | `2973 + 16 = 2989`（exit 0） |
| 原生源码 / 文档对齐检查 | `python scripts/check_native_sources.py` | `Native source check passed (4797 project files)`（exit 0） |
| 保护路径零越界核查 | `git status --short -- rust/core-host/src/compaction_plan.rs sidecar/ shell/ android/` | **空输出（0 改动）**；`openspec/changes/archive/` 零改动；未引入 `mcp-server` |

---

## 三、唯一开发版原地构建与实窗并发跳过真实验收（Task 3.2）

### 3.1 原地构建与进程身份
- 唯一开发版桌面壳：`E:\Projects\AliasAgent\shell\dist\AliasAgent.Desktop.exe --profile dev`（`PID=63028`，实时 stderr 监听，退出时 **`DEV_O2_WIN_ALERTS=0 EXIT=0`**）
- 配套唯一开发版核心与 CLI：
  - `rust\core-host\target\debug\aliasagent-core.exe`（`SHA256=920F09DDCC0D330D3E09FF999223F324DE49AE32804A2BCAFA00B50C76D47445`）
  - `rust\core-host\target\debug\aliasagent.exe`（`SHA256=D1CCA37C938555BFB9004DEBD71DA2B176DC48C3E259043EA51E27F26FB84017`）
- `core.ping --empty` 核验：`dataRoot="C:\\Users\\76956\\.aliasagent-dev"`, `profile="dev"`, `pid=34232`, `ok=true`
- `codex.auth.status --empty` 核验：`state="signedIn"`, `accountHint="9***"`（既有登录完好保留）
- 礼停收尾：`core.shutdown --empty` 返回 `{"ok":true}`，端口 `16706` 释放，开发版进程清零，日常正式版 `PID 56384 / 12500 / 54124` 全程未触碰。

### 3.2 并发跳过实测与原群原件定位
- **原群**：`验收·阶段O2 并发进度与人工跳过实测群`（`groupId = c33fa823-8d25-412b-b5e9-949c37866823`，`parallelEnabled: true, reactionsEnabled: true`，工作区 `E:\Projects\AliasAgent`，保留在唯一开发版不删除）
- **成员**（均使用已获准真实网关模板 `general` / `deepseek/deepseek-flash`）：
  - `验收群主`：`d92a31b9-b1ba-4b43-b4f0-592456234b21`
  - `成员甲`：`49d06f68-bce9-4f64-87ab-ec659245b391`
  - `成员乙`：`1a4620cd-6cdc-49eb-b989-aad56a067eb2`
- **外部委托定位**：`callerId = 7ae5b9ca-db64-49f6-89a0-4b47f558276f`（`Antigravity`），`clientRequestId = stage-o2-accept-dc012eca`，`requestId = 0981b795-67d8-4c64-a46d-6cf9e04f143f`，`clientSendId = abfd303b-cb26-40b3-b877-787262282ed0`，`triggerSeq = 7972`
- **并发 `dev-group status` `report.runningSteps` 实证**：同条消息显式 `@成员甲 @成员乙` 后首次轮询即返回全部 3 个并行活跃步（均含 `elapsedMs`、`gatewayAttempts`、`canSkip: true`、`memberName`）：
  - `验收群主`：`stepId = e2d93292-911b-4210-8dbf-ce15a034c69b-1`（`elapsedMs=43`）
  - `成员甲`：`stepId = e2d93292-911b-4210-8dbf-ce15a034c69b-2`（`elapsedMs=42`）
  - `成员乙`：`stepId = e2d93292-911b-4210-8dbf-ce15a034c69b-3`（`elapsedMs=42`）
- **运行中实窗截图**：`build/history-review/stage-o2-running-skip.png`（`capture_windows_release_window.ps1 -WindowPid 63028` 只读采集）
  - 肉眼核验：右上角 `回复中 · 验收群主、成员甲、成员乙` + `停止本轮`；左侧栏 `• 3` 与右侧 3 成员均呈运行中蓝点；消息下方在零工具调用前已正常挂载过程行（`> 验收群主 正在处理 · 查看过程`）与兄弟级本机「`跳过该成员`」按钮。
- **精准跳过 `成员甲`**：
  - 请求：`aliasagent --profile dev call group.step.skip`（`groupId=c33fa823-...`, `stepId=e2d93292-...-2`, `attemptId=e2d93292-...-2`）
  - 响应：`{"attemptId":"e2d93292-911b-4210-8dbf-ce15a034c69b-2","memberId":"49d06f68-bce9-4f64-87ab-ec659245b391","ok":true,"skipped":true,"stepId":"e2d93292-911b-4210-8dbf-ce15a034c69b-2"}`
- **原件核对（`group.task.get` + `context.history` + `group.view`）**：
  - `group.task.get`（`evidenceCompleteness: "complete"`, `requests: 7`, `prefix_changes: 0`, `cacheAnomaly: null`）：
    - `成员甲`（`stepId = e2d93292-...-2`）：`status = "cancelled"`, `reasonCode = "user_skipped"`, `error = null`, `publicSeq = null`；
    - `成员乙`（`stepId = e2d93292-...-3`）：`status = "replied"`, `publicSeq = 7976`，真实网关公开回复：`STAGE-O2-MEMBER-B-OK：我已读取 openspec/changes/improve-member-retry-visibility-and-skip/proposal.md 前 20 行，第一行标题为「# Proposal: 成员交卷与重试循环实时可见性及运行中人工跳过出口（阶段 O2）」。`；
    - 整链收敛：`status = "completed"`, `stopReason = "all_passed"`, `error = null`。
  - `context.history`（`成员甲`）：完整留存 `step.skipped`（`seq=793640`, `bytes=392`, `sha256=b7c82e469651674a06dc76dc92291f0607c7fb37d573d2cfb2c640436a2b563a`）与 `step.finished`（`seq=793641`），`gap=null, incomplete=0, unresolved=0`。
  - `group.view`（`成员甲`/`成员乙`）：均完整加载 `6` 层 `promptLayers`。
- **终态实窗截图**：`build/history-review/stage-o2-skipped-done.png`（`capture_windows_release_window.ps1 -WindowPid 63028` 只读采集）
  - 肉眼核验：默认聊天视图在消息下方直接显示中性提示「`成员甲 · 已由用户跳过`」（无故障框、无红字报错），`成员乙` 真实网关公开回复 `STAGE-O2-MEMBER-B-OK` 完整展示。

### 3.3 已知边界与限制
- 配对移动端拒斥 `group.step.skip` 与隐藏跳过按钮（`canSkip = false`、`remote = true`）由 Rust RPC 单测（`cross_group_desktop_only`、`skip_rpc_validates_marks_active_steps_and_is_idempotent`）与 Web Vitest（`GroupProcessRow.test.tsx`）确定性验证；本次无人值守 PC 环境未连接真机手机，移动端真机 GUI 交互按既定限制保持待验。
- 工作区 `git diff --check` 报告的 2 处 EOF 空行（`openspec/specs/scenario-prompt-library/spec.md:61`、`rust/core-host/src/native/chat/tests.rs:3664`）属同工作区尚未提交的已归档阶段 O1 遗留，非阶段 O2 引入。

---

## 四、独立后审记录（Task 3.3）

- **独立后审子 Agent**：`59040b9f-9c2d-41c1-a2be-fad0ab2e26d7`（`Stage O2 Independent Post-Reviewer`，未参与任何实施）
- **结论**：**`VERDICT: PASS`**（零 P0/P1 阻断缺陷）
- **核验要点**：独立实跑保护路径检查（0 改动）、`openspec validate --strict`（valid）、`sync_regression_cases.py --check`（2,989，29 条 O2 编号 100% 一一对应）、`check_native_sources.py`（4,798 文件通过）；逐项抽核 Rust 核心/CLI/Web/文档源码及 AB-BA 死锁修复；核查三道 `unattended-long-task` 委派门禁完整无无故跳过；高分辨率肉眼核验 `stage-o2-running-skip.png` 与 `stage-o2-skipped-done.png` 两张同根开发版实窗截图与原群记录完全吻合；如实留存 PC 环境无实体真机手机移动端 GUI 待验限制。
