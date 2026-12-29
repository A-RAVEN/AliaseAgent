# Proposal: 成员交卷与重试循环实时可见性及运行中人工跳过出口（阶段 O2）

## Why

AliasAgent 群聊目前已在 `group.rs` 与 `GroupCorrectionNotice.tsx` 支持「自动纠正满 4 次暂停后的重试/结束」（`group.step.retry` / `group.step.end`）。但在多成员长任务实战中，当某个成员**正在运行中**陷入连续自动纠正、反复工具纠错或长时间网关请求时，仍存在两处关键体验缺口（对应 [known-bugs.md](file:///e:/Projects/AliasAgent/Docs/known-bugs.md#L35-L36)）：

1. **运行中状态不透明**：当前 `GroupProcessRow` 仅在已有非控制工具或工作事件时挂载，成员卡在网关流或纯文本交卷纠正循环中时界面与 CLI 都看不到当前已自动纠正第几次、请求了几次、已耗时多久以及最近一次脱敏原因。
2. **缺少单成员运行中人工跳过出口**：现有 `group.step.end` 只能结束**已暂停（`pauses` 内）**的步骤；若某成员正在运行中卡死或反复重试，用户目前只能取消整条群请求（连带中断同群其他并发成员），缺少「只跳过当前这个卡住的成员步、释放在途未交卷独占工作并让群主或其余成员继续推进」的精确出口。

## What Changes

- **活跃成员步实时进度外露（Rust 核心 + CLI）**：
  - 复用既有 `chat.rs` 的单步独立 `watch::Sender<bool>` 取消通道，为每个活跃成员步（含内置网关与外部执行器成员）追踪实时指标：`startedAt`、`elapsedMs`、`memberName`、`correctionsUsed`、`gatewayAttempts`、经对齐 `model.rs` 现行文案的公有白名单脱敏 `lastCorrectionReason` 与 `canSkip`（配对移动端一律置 `canSkip = false`）。
  - 将 `group.step.progress` 纳入 `native/mod.rs::terminal_notification` 控制通道规避正文背压，在步启动、每次发起请求与每次 `attempt.correct` 时广播轻量无正文事件；并在 `group.chain`、`group.task.get`（含 `publicOnly: true` 白名单放行 `user_skipped`）与纯 CLI `dev-group status`（`report.runningSteps`）统一以 `runningSteps` 字段返回。
  - 严守既有裁定：**不增设任何自动硬重试熔断上限**，把跳过决定权交给用户或外层调用者。
- **运行中单成员人工跳过出口 `group.step.skip`（仅本机管理面，UI 与 CLI 等价）**：
  - 新增本机高优控制 RPC `group.step.skip`（仅 `device.is_none()`，加入 `rpc.rs` `control` 控制通道绕过繁忙队列，并在 `group.rs` 纳入 `store::require_active` 已归档群拦截），接受 `{ groupId, stepId, attemptId? }` 或 `{ groupId, memberId }`。
  - 仅向目标活跃成员步的独立 `watch::Sender<bool>` 发送取消信号（绝不持 `state.chain` 锁等待退出，不取消同群其他并发成员与外层群请求），合并退出清理路径单次以 `"step_skipped"` 处理：停止该 `(requestId, memberId)` 后台 `job_stops` / 清 `job_ready`，对本步认领且尚无 `work_reports` / 活跃 `work_audit` 的独占正式工作执行等价释放退回 `state='open', runner=NULL, execution=NULL`（并记 `work-event` 与 `ledger.rs` `WHEN 'step_skipped'` 摘要），保留已提交公开发言的 `ackPublication` 不丢原件，并在 `group_execution.rs` 精确收敛三种场景（并发双成员、跳过群主步不丢并发 `@mention`、唯一步被跳过不误报 `all_passed`）。
  - 同步登记至 `methods.json`、`public_extensions_v1.json`（锚定 `group.step.end`, `after: true`）、`usage.txt`、`web/src/protocol.ts`（含 `protocol.test.ts`）与 `Docs/user-guide/web-core-shim.md`（纯 CLI，零 `mcp-server`）。
- **Web 过程行实时可见与紧凑「跳过该成员」入口**：
  - 在 `App.tsx` / `GroupView.tsx` 订阅 `group.step.progress` 并为存在活跃 `runningSteps` 的发送合成 `hasProcess: true`（无工具调用时亦正常挂载 `GroupProcessRow`，且为无 `clientSendId`/跨页活跃步提供兜底可见条），并在默认聊天视图放行 `reasonCode === 'user_skipped'`；
  - `GroupProcessRow.tsx` 采用外层容器 + 兄弟按钮（严禁嵌套 `<button>`），在活跃步期间使用防时钟回拨的 1 秒计时器展示纠正次数与耗时，本机视图（`!remote` 且 `canSkip`）提供防重入「跳过该成员」按钮，配对移动端隐藏该按钮；
  - `GroupCorrectionNotice.tsx` 优先判定 `userSkipped = step.reasonCode === 'user_skipped'`，与 `correction`/`needsDetail` 解耦，清晰渲染「已由用户跳过」而不展示故障红框或协议码。

## Capabilities

### Modified Capabilities
- `agent-group-chat`: 定义活跃成员步实时重试进度广播、`group.step.progress` 控制通道、`group.step.skip` 单步跳过与独占正式工作释放语义，以及 `group_execution.rs` 对并行/群主/唯一步跳过的准确收敛。
- `agent-management-cli`: 登记 `group.step.skip` 控制方法，并在 `dev-group status`（`report.runningSteps`）与 `group.task.get` 中统一输出运行中成员步进度。
- `web-chat-screen`: 解决无工具运行中挂载断路与默认聊天过滤断路，实时展示活跃成员纠正次数/耗时、提供本机紧凑跳过按钮（移动端隐藏）及清晰的「已由用户跳过」终态。
- `user-documentation`: 同步 `Docs/user-guide/{group-chat.md,external-dev-workflow.md,agent-management-cli.md,web-core-shim.md}` 与 `Docs/known-bugs.md`。

## Impact

- **Rust 核心与 CLI**：`rust/core-host/src/group_execution.rs`、`rust/core-host/src/native/{mod.rs,rpc.rs,chat.rs}`、`rust/core-host/src/native/chat/{group.rs,model.rs,external.rs,work.rs,ledger.rs}`、`rust/core-host/src/bin/aliasagent/{dev_group.rs,methods.json,usage.txt,tests.rs}`、`rust/core-host/tests/fixtures/public_extensions_v1.json`。
- **Web 前端**：`web/src/{protocol.ts,protocol.test.ts,App.tsx}`、`web/src/group/{activity.ts,GroupProcessRow.tsx,GroupCorrectionNotice.tsx,GroupView.tsx}` 及对应 Vitest 单测。
- **文档与测试**：`Docs/user-guide/{group-chat.md,external-dev-workflow.md,agent-management-cli.md,web-core-shim.md}`、`Docs/known-bugs.md`、`Docs/Regression/README.md` 与全量回归手册同步。
- **保护边界**：不改动 `rust/core-host/src/compaction_plan.rs`、不改动 `sidecar/` / `shell/` / `android/`、不引入 `tokio-util`、不设硬重试熔断上限、不破坏既有 `group.step.retry` / `group.step.end` 暂停态恢复契约。
