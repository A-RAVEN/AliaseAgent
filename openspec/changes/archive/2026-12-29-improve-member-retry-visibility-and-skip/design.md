# Design: 成员交卷与重试循环实时可见性及运行中人工跳过出口（阶段 O2）

## Context

对照当前源码的关键架构事实：
- `rust/core-host/Cargo.toml` 不依赖 `tokio-util`；`chat.rs:94-98, 281-318`（`Slot.active` + `Turn.stop: watch::Receiver<bool>`）**已为每个活跃成员步提供独立取消通道**并贯穿 `model.rs`、`external.rs`、`speech.rs`、`work::cancellation` 与 `group::cancel`。
- 群调度与请求结算位于 `rust/core-host/src/group_execution.rs`；`work::abort`（`work.rs:1388-1402`）仅撤销 `work_grants.live` 及取消 `automatic_work`，**不会**把已认领的正式 `group_work` 从 `state='active'` 退回 `'open'`；`group.rs:847-850` 会在 `launch`（`group.rs:619`）之前先执行 `work::abort(turn, "step_ended")`。
- `rpc.rs:183-184` 允许配对移动端调用 `group.step.end` / `group.step.retry`，而本变更新增的 `group.step.skip` 明确限定为**仅本机管理控制（`device.is_none()`）**；`native/mod.rs:95-107` 的 `terminal_notification` 控制哪些事件走控制队列规避背压。
- `ledger.rs:703-710` 对 `publicOnly: true` 仅放行白名单 `reasonCode`；`web/src/group/activity.ts:127-194` 仅在有 `workEvents`/`activities`/折叠消息/`hasProcess` 时生成 `ProcessRow`；`GroupView.tsx:871` 默认聊天视图仅显示 `failed`/可操作步；`GroupCorrectionNotice.tsx:58` 把 `correctionsUsed !== undefined` 归为错误纠正；`GroupProcessRow.tsx:148` 主行是单个 `<button>`。

## Goals / Non-Goals

**Goals**
- 直接复用既有单步 `watch::Sender<bool>` 通道与 `skipped: Arc<AtomicBool>` 实现无死锁单成员步跳过。
- 在 `group_execution.rs`、`work.rs`、`group.rs` 与 `ledger.rs` 补全全部状态机闭环（正式工作释放、后台 `job_stops`/`job_ready` 清理、三种跳过收敛语义、白名单透传）。
- 统一采用 `runningSteps` 字段名并由核心直接填充 `memberName` 与 `elapsedMs`，打通 `group.step.progress` 控制通道、`group.chain`、`group.task.get`、`dev-group status` 与 Web 过程行/默认聊天视图。

**Non-Goals**
- 不引入 `tokio-util` 或第二套取消令牌体系。
- 不引入任何自动硬重试熔断上限（尊重既有裁定）。
- 不向配对移动端或受限 `participant` 通道开放 `group.step.skip`。
- 不改变暂停态 `group.step.retry` / `group.step.end` 行为。

## Decisions

### 1. 复用既有单步 `watch::Sender<bool>` 取消通道与无死锁 `group.step.skip`
- 在 `group.rs` 为每个活跃成员步（内置网关与外部执行器成员统一覆盖）维护 `RunningStep` 记录（登记于 `step_id` 索引，持有 `member_id`, `member_name`, `attempt_id`, `client_send_id`, `started_at`, `corrections_used`, `gateway_attempts`, `last_correction_reason`, `skipped: Arc<AtomicBool>`, `stop: watch::Sender<bool>`）。
- **入参校验与锁顺序**：
  - `group.step.skip` 仅本机（`device.is_none()`），加入 `rpc.rs` `control` 集合绕过繁忙队列，并在 `group.rs:2139` 加入 `store::require_active(&db, sid)?` 归档群拦截（同步在 `rpc.rs:731` `cross_group_desktop_only` 断言登记）。
  - 参数：`groupId` 必填；`stepId` 与 `memberId` 至少传其一（均缺、仅传 `attemptId` 或同时传入但指向不同步均返回 `-32602`）；可选 `attemptId` 用于防过期点击校验。
  - 若目标步已处于 `chain.pauses`（自动纠正已暂停），返回清晰 `-32602` 提示引导改用 `group.step.end`。
  - 若目标步已结束且 `reasonCode == "user_skipped"`（且 `attemptId` 若传则匹配），幂等返回 `{ ok: true, alreadySkipped: true, stepId, attemptId, memberId }`；若已正常完成或不存在，不篡改已发布原件，返回清晰可操作错误。
  - 命中活跃步时：在短锁内原子置位 `skipped.store(true, Ordering::SeqCst)`、触发 `stop.send(true)` 后**立即释放 `state.chain` 锁**并返回 `{ ok: true, skipped: true, stepId, attemptId, memberId }`（绝不持锁等待异步任务退出，彻底杜绝与 `group.rs:577` 的锁序死锁）。
- **统一退出清理、独占正式工作释放与原件保护**：
  - 若在收到 skip 信号瞬间 `speech::Speech` 已提交公开消息，保留 `ackPublication` 绝不丢弃已发公开原件；
  - 仅在步未完成公开交卷且 `skipped == true` 时：记 `status = "cancelled"`、`reasonCode = "user_skipped"`、`error = None`，写入 `history::event(turn, "step.skipped", ...)` 与 `step.finished`；
  - 合并 `group.rs:850` 与 `group.rs:619` 的退出清理：检测到 `skipped == true` 时先停止并移除该 `(requestId, memberId)` 在 `chain.job_stops` / `chain.job_ready` 中的后台作业监听，再单次执行释放逻辑 `work::skip_release(turn)`（取代双次 `work::abort`）：
    - 撤销该步 `work_grants.live` 并记录原因 `"step_skipped"`；
    - 对本步认领、尚无 `work_reports` 且无活跃 `work_audit` 的独占正式 `group_work`（`state='active', runner=member_id, execution=execution_id`），在单事务内退回 `state='open', runner=NULL, execution=NULL` 并写入 `work-event` 通知，使群主或其他成员可继续认领，同时不阻断该成员后续接手其他工作；
    - 在 `ledger.rs:479`（`WORK_PROJECTION`）补充 `WHEN 'step_skipped' THEN '成员当前步已由用户跳过'` 摘要映射，并在 `ledger.rs:704`（`publicOnly: true` 白名单）放行 `"user_skipped"`。

### 2. `group_execution.rs` 三种跳过收敛语义
扩展 `Chain::complete` 传给 `group_execution.rs` 的参数增加 `userSkipped: bool`（与 `status: "cancelled"` 协同）：
1. **并行多成员中跳过 A、B 继续**：成员 A 记为 `user_skipped`（不置 `stopped = true`、不增加 `failures`），成员 B 与已排队的其他并发成员完全不受影响继续运行直至完成。
2. **跳过群主步（`mode == "owner"`）**：当 `userSkipped == true` 时，将 `request.routing` 标记为跳过而非阻塞型失败（或允许 `Request::candidate()` 在消费已显式存在的 `self.mentions` 后再结束路由），绝不静默丢弃同消息中已 `@` 点名的其他成员；若无其他成员可跑，请求以明确的 `stopReason = "user_skipped"` 收敛而非误报 `"no_members"`。
3. **单成员 / 全部活跃步均被用户跳过（`success == 0, failures == 0, user_skipped > 0`）**：`Request::status()` 返回 `("completed", "user_skipped")`（不再落入 `else` 误报 `"all_passed"`）；若被跳过的成员原持有未认领 `offeredWork` 且群主仍活跃，允许进入下一波通知群主重派或干净收敛。

### 3. 实时进度广播、公有脱敏原因表与统一 `runningSteps` 字段
- 在 `rust/core-host/src/native/chat/model.rs`（或 `group.rs`）建立与 `model.rs` 现行全部纠正提示词严格对齐的公有脱敏函数（覆盖 `missing_group_route`、`missing_group_react`、`members 必须为成员显示名数组`、`成员名「...」不在名单中`、`请单独使用本轮发言工具提交有效答复`、`请先用 group_work 处理当前工作` 等，未命中统一回退 `"成员未按约定提交本轮回复"`，绝不泄露私有名单或提示词）。
- 将 `"group.step.progress"` 加入 `rust/core-host/src/native/mod.rs:95-107` 的 `terminal_notification` 走控制队列；仅在步启动、发起新网关请求或 `correctionsUsed` 递增时发送轻量无正文负载 `{ groupId, clientSendId, stepId, attemptId, memberId, memberName, startedAt, elapsedMs, correctionsUsed, gatewayAttempts, lastCorrectionReason, canSkip }`。
- **移动端边界**：对配对移动端连接（`device.is_some()`），核心在 `group.step.progress`、`group.chain` 与 `group.task.get` 中统一置 `canSkip = false`（与 `native/mod.rs:220-245` 一致），确保移动端绝不展示点击必报 `-32601` 的死按钮。
- **统一字段名 `runningSteps`**：`group.chain`、`group.task.get`（按 `clientSendId` 过滤）与纯 CLI `dev-group status`（顶层 `report.runningSteps`）统一输出 `runningSteps`（核心直接填充 `memberName` 与 `elapsedMs`，同时保留既有 `runningMemberIds` 向后兼容）；`methods.json` 与 `public_extensions_v1.json` 登记 `group.step.skip`（`anchor: "group.step.end", after: true`，`required: ["groupId"]`）。

### 4. Web 无断路挂载、防嵌套按钮与终态渲染
- `web/src/protocol.ts` 与 `web/src/protocol.test.ts`：`GROUP_RPC_METHODS` 同步登记 `'group.step.skip'`；扩展 `GroupSendStep` 与 `RunningStep` 类型。
- `web/src/App.tsx` 与 `web/src/group/GroupView.tsx` / `activity.ts`：
  - 订阅 `group.step.progress` 实时维护当前群的 `runningSteps`（切群/重连/收到 `group.step.changed` 时同步清理）；
  - 参照 `videoSends` 为存在活跃 `runningSteps` 的 `clientSendId` 合成 `hasProcess: true`（确保无工具调用/纯文本重试时 `GroupProcessRow` 必挂载），并为无 `clientSendId` 或未落当前分页的活跃步提供顶部/底部兜底状态条；
  - `GroupView.tsx:871` 默认聊天视图放行 `step.reasonCode === 'user_skipped'`；向 `GroupProcessRow` 透传 `remote?: boolean`；
- `web/src/group/GroupProcessRow.tsx`：
  - 主行改为 `<div className="flex flex-wrap items-center gap-2">` 包裹「展开/收起过程 `<button>`」+ 兄弟级紧凑「跳过该成员 `<button>`」（严禁按钮嵌套，严守 `tokens.test.ts` 标准 `spacingScale`）；
  - 仅在存在活跃 `runningSteps` 时启动 1 秒 `setInterval`，用 `Math.max(0, Date.now() - startedAt)` 计算耗时并在无活跃步或卸载时立即清理；
  - 当 `correctionsUsed > 0` 或 `elapsedSec >= 10` 时在主行展示 `· 自动纠正第 N 次 · 已耗时 Xs`，展开详情按并发成员逐行展示请求数、纠正数、耗时、脱敏 `lastCorrectionReason` 及各自本机专属（`!remote && step.canSkip`）防重入「跳过」按钮；
- `web/src/group/GroupCorrectionNotice.tsx`：
  - 优先判定 `const userSkipped = step.reasonCode === 'user_skipped'`，与 `correction` / `needsDetail` 彻底解耦，呈现简洁中性状态「`<成员名> · 已由用户跳过`」（绝不因携带 `correctionsUsed` 误判为报错/纠正暂停）。

## Risks / Trade-offs

- **并发窗口与 `grace_ms` 边界**：`tasks.md` 3.2 真实路径验收使用并发群（`reactionsEnabled: true, parallelEnabled: true`）通过同条消息显式 `@成员A @成员B` 立即并行起跑，给成员 A 安排真实多步只读查文件/长输出任务（不依赖超 `grace_ms` 的单条后台命令），确保 `runningSteps` 同时存在 A、B 且持续足够时间以完成运行中实窗截图与精准跳过 A 不影响 B 的真实取证。
- **确定性单测与真实网关验收职责清晰分层**：真实网关验收证明并发运行态可见、运行中实窗截图、精准跳过 A 且 B 正常完成真实回复与原件留痕（`group.task.get` + `context.history` + `group.view`）；连续 `correctionsUsed`（1→2）与公有脱敏、正式工作退回 `'open'`、跳过群主步与竞态/移动端拒斥由确定性 Rust/Web 单测全面兜底，不强求真实模型稳定犯协议错。
