## 1. Rust 核心：复用单步取消通道、实时进度控制通道、`group.step.skip` 与调度收敛

- [x] 1.1 `[AliasAgent 开发群]` 在 `rust/core-host/src/native/chat/{group.rs,model.rs,external.rs,ledger.rs}` 与 `rust/core-host/src/native/mod.rs` 实现实时步进进度追踪：
  - 复用既有 `chat.rs` 的单步 `watch::Sender<bool>` 通道，在 `group.rs` 为每个活跃成员步（含内置网关与外部执行器成员）登记 `RunningStep`（`stepId`、`attemptId`、`clientSendId`、`memberId`、`memberName`、`startedAt`、`correctionsUsed`、`gatewayAttempts`、`lastCorrectionReason`、`skipped: Arc<AtomicBool>`、`stop`）；
  - 建立覆盖 `model.rs` 现行全部纠正错误文案（如 `members 必须为成员显示名数组`、`成员名「...」不在名单中`、`请单独使用本轮发言工具提交有效答复`、`请先用 group_work 处理当前工作` 等）的公有白名单脱敏函数；
  - 将 `"group.step.progress"` 加入 `native/mod.rs` `terminal_notification` 控制通道，在步启动、发起新请求与 `attempt.correct` 触发时广播轻量无正文事件，并在 `group.chain` 与 `group.task.get`（按 `clientSendId` 过滤，且 `ledger.rs:704` `publicOnly: true` 白名单放行 `"user_skipped"`）统一以 `runningSteps` 返回（核心直接填充 `memberName` 与 `elapsedMs`，配对移动端连接一律置 `canSkip = false`，严守不设硬重试上限）。
- [x] 1.2 `[AliasAgent 开发群]` 在 `rust/core-host/src/group_execution.rs`、`rust/core-host/src/native/chat/{group.rs,chat.rs,work.rs,ledger.rs}` 与 `rust/core-host/src/native/rpc.rs` 实现本机高优控制 RPC `group.step.skip`：
  - 仅本机（`device.is_none()`），加入 `rpc.rs` `control` 集合绕过繁忙队列，纳入 `group.rs:2139` `store::require_active` 已归档群拦截，并在 `rpc.rs:731` `cross_group_desktop_only` 补齐断言；校验 `groupId` 必填与 `stepId`/`memberId`/`attemptId` 组合规则，已暂停步（`pauses` 内）返回引导改用 `group.step.end` 的明确错误，重复跳过幂等返回 `{ ok: true, alreadySkipped: true, ... }`，已完成步不被篡改；
  - 命中活跃步时置位 `skipped` 并发取消信号后**立即释放 `state.chain` 锁**返回 `{ ok: true, skipped: true, stepId, attemptId, memberId }`（绝不持锁等待退出）；
  - 合并退出清理路径单次按 `"step_skipped"` 执行：保留瞬间已提交公开消息的 `ackPublication`，停止该 `(requestId, memberId)` 的 `job_stops` / 清 `job_ready`，经 `work::skip_release` 撤销授权并将本步认领且尚无 `work_reports` / 活跃 `work_audit` 的独占正式工作退回 `state = 'open', runner = NULL, execution = NULL`（写 `work-event` 并在 `ledger.rs:479` 补 `WHEN 'step_skipped'` 摘要），落库 `step.skipped`/`step.finished`（`status = "cancelled"`, `reasonCode = "user_skipped"`）；
  - 更新 `group_execution.rs` 接收 `userSkipped` 标记，确保并发跳过 A 时 B 正常完成、跳过群主步不静默丢弃同请求已点名 `@` 成员、唯一步被跳过时以 `stopReason = "user_skipped"` 收敛而非误报 `all_passed`。

## 2. 纯 CLI、Web 无断路实时进度与跳过 UI、单测与文档

- [x] 2.1 `[AliasAgent 开发群]` 扩展 `rust/core-host/src/bin/aliasagent/dev_group.rs`（`dev-group status` 顶层 `report.runningSteps` 直接输出活跃步的 `stepId`/`attemptId`/`memberId`/`memberName`/`correctionsUsed`/`gatewayAttempts`/`startedAt`/`elapsedMs`/`lastCorrectionReason`），同步登记 `group.step.skip` 至 `methods.json` 与 `public_extensions_v1.json`（`anchor: "group.step.end", after: true`，`required: ["groupId"]`）并更新 `usage.txt`，确保 `route_contract` 与 `offline_discovery_matches_the_frozen_public_contract` 全绿且零引入 `mcp-server`。
- [x] 2.2 `[AliasAgent 开发群]` 更新 Web 前端（严守 `web/src/tokens.test.ts` 标准 `spacingScale` 与零裸色）：
  - `web/src/protocol.ts` 与 `web/src/protocol.test.ts`：`GROUP_RPC_METHODS` 同步登记 `'group.step.skip'`，扩展步骤与 `RunningStep` 类型；
  - `web/src/App.tsx` 与 `web/src/group/{activity.ts,GroupView.tsx}`：订阅 `group.step.progress` 与 `chain.runningSteps` 同步（切群/重连/终态清理），为存在活跃 `runningSteps` 的 `clientSendId` 合成 `hasProcess: true`（无工具调用时亦挂载 `GroupProcessRow`，无 `clientSendId`/跨页步提供可见状态条），在 `GroupView.tsx:871` 默认聊天视图放行 `reasonCode === 'user_skipped'`，并向 `GroupProcessRow` 透传 `remote`；
  - `web/src/group/{GroupProcessRow.tsx,GroupCorrectionNotice.tsx}`：`GroupProcessRow` 改用外层容器 + 兄弟按钮（禁嵌套 `<button>`），活跃步期间用防时钟回拨的 1 秒计时器展示纠正次数与耗时，本机视图（`!remote && step.canSkip`）提供防重入「跳过该成员」按钮（移动端隐藏），展开详情按并发成员逐行展示指标与各自跳过按钮；`GroupCorrectionNotice` 优先判定 `userSkipped = step.reasonCode === 'user_skipped'`（独立于 `correction`/`needsDetail`），清晰渲染「已由用户跳过」。
- [x] 2.3 `[AliasAgent 开发群]` 补充 Rust 核心/CLI 与 Web Vitest 确定性单元测试：覆盖 `group.step.progress` 递增（1→2）与现行文案公有脱敏、并发双成员下 `group.step.skip` 只取消 A 保留 B 完成、独占未汇报正式工作退回 `'open'` 与 `job_stops` 清理、跳过群主步保留同请求 `@mention`、唯一步跳过收敛 `stopReason = "user_skipped"`、已暂停/已完成/归档群/移动端拒斥（含 `canSkip = false`）与重复跳过幂等、`dev-group status` `report.runningSteps` 解析，以及 `GroupProcessRow`（含无工具调用时挂载与兄弟按钮防重入、移动端隐藏跳过按钮）/ `GroupCorrectionNotice`（带 `correctionsUsed` 的 `user_skipped` 不误报故障）/ `GroupView` / `protocol.test.ts` / `tokens.test.ts`。
- [x] 2.4 `[AliasAgent 开发群]` 同步更新 `Docs/user-guide/{group-chat.md,external-dev-workflow.md,agent-management-cli.md,web-core-shim.md}`（补齐 `group.step.skip` 表格行与 `runningSteps` 说明）并清理 `Docs/known-bugs.md` 对应条目，在 `Docs/Regression/README.md` 登记新场景并运行 `python scripts/sync_regression_cases.py`。

## 3. 全仓门禁、唯一开发版真实验收与独立后审归档

- [x] 3.1 `[主 Agent：全仓验证与门禁]` 运行全量 Rust 6-crate `cargo test --workspace`（0 失败 0 警告）、Web `tsc --noEmit && npm run build && npx vitest run --maxWorkers=4`、`openspec validate improve-member-retry-visibility-and-skip --strict`、`python scripts/sync_regression_cases.py --check`、`python scripts/check_native_sources.py`，核对 `compaction_plan.rs` / `sidecar/` / `shell/` / `android/` 零越界改动。
- [x] 3.2 `[主 Agent：唯一开发版原地构建与实窗验收]` 原地更新唯一开发版二进制与 `web/dist`，在 `DesktopMonitor` 实时 stderr 监听（`DEV_ALERTS=0`）下可见启动 `AliasAgent.Desktop.exe --profile dev`：
  - 在唯一开发版并发群（`reactionsEnabled: true, parallelEnabled: true`）中经同条消息显式 `@成员A @成员B` 立即并行起跑（给成员 A 安排真实多步文件读取/长输出任务，避免依赖超过 `grace_ms` 的单条后台命令）；
  - 经 `workspace.show` 切至该群，轮询 `dev-group status` 确认 `report.runningSteps` 同时含成员 A、B 且可见 `elapsedMs`/`gatewayAttempts`，先保存运行中实窗截图（核验过程行实时进度与本机「跳过该成员」按钮）；
  - 经 `aliasagent --profile dev call group.step.skip` 精准跳过成员 A 的活跃步，核验成员 B 不受影响继续完成真实网关公开回复；
  - 经 `group.task.get` + `context.history` + `group.view` 核对原群真实记录（成员 A `status = "cancelled"`, `reasonCode = "user_skipped"`, `step.skipped` 原件留痕，成员 B 正常 `replied` 真实网关回复），保存终态实窗截图（核验默认聊天视图可见「已由用户跳过」且无故障框）；优雅 `core.shutdown` 确认端口 `16706` 释放且测试群保留在开发版。
- [x] 3.3 `[主 Agent：收口与独立复审]` 编写 `execution.md`（含完整「AliasAgent 委派核对表」、原群定位、真实验收证据与双态截图），启动未参与实施的独立后审子 Agent 逐项核对，待返回 `VERDICT: PASS` 后归档并同步 `Docs/RoadMap.md`、`TODO.md` 与回归手册。
