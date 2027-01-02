## Context

源码核查定位了外部执行器收尾与统筹调度器之间 4 处相互放大的真实缺陷：
1. `codex_execution.rs:304-308`：`emit()` 用 `IO_TIMEOUT`（3s）限制 `sink.emit(event)`，而外层 `codex_execution.rs:441` 与 `antigravity_execution.rs:193` 均使用 `OUTPUT_DEADLINE`（30s），SQLite `busy_timeout` 为 10s（`database.rs:17`）。多子群并发写库 >3s 即击穿 `STREAM_WINDOW = 8` 触发 `codex_event_backpressure` 强杀进程。
2. `external.rs:139-169, 181-187, 756-766` 与 `app_server.rs:607-625`、`acp.rs:449-455`：
   - 现有调用链 `deliver → Runner::close → Server::close → Server::finish → finish_output(run, history, shutdown, clean)` 中，第 4 个参数 `clean` 在 Antigravity 表示 `session/close` 是否成功、在 Codex 固定为 `true`；
   - 运行器因主错误提前结束（`run.ended` 为 `AtomicBool(true)`）后，`finish_output` 仍调 `run.send("closeInput")` 得到 `Err("Execution ended")`，置 `clean = false` → `tail_failed = true` 并打印零诊断上下文的 `[native] external shutdown incomplete`；随后 `deliver()` 先检查 `tail_failed` 再检查 `outcome?`，把主错误掩盖为 `"外部执行器尾帧未完整保存，停止后续操作"`。
3. `codex_execution.rs:452-480` 与 `app_server.rs:607-625, 880-893`：
   - 正常 `turn/completed` 后 `closeInput` 若超 5s 触发 `codex_close_timeout`，`codex_execution.rs:452-480` 会先排空 stdout（外层超时码 `codex_stdout_drain_timeout`）、确认回收进程树（失败码为 `codex_job_terminate_failed` / `codex_job_reap_timeout` / `codex_reap_timeout` / `codex_wait_failed`），全部成功后才传播 `Err("codex_close_timeout")`；
   - 但 `finish_output()` 将该 `codex_close_timeout` 也视为 `tail_failed = true`，导致 `deliver()` 丢弃已成功的 `outcome = Ok(reply)`。
4. `group_execution.rs:66-71, 590-653, 689-726` 与 `group.rs:805-862, 5790-5815`：
   - 实际委托唤醒路径为 `notify_parent_chain` / `wake_member` → `advance` → `next_batch` → `pending_work` → `Group::next_with_work`；
   - 现有 `next_with_work` 在 `:593, 595` 要求 `!request.serial_failed && !matches!(request.routing, Routing::Failed)` 才进入 `delegations_ready` 定向派发分支，且在 `:699-705` 要求 `!request.serial_failed && !matches!(request.routing, Routing::Failed)` 才允许 `delegation_sleep`；
   - 因此单步失败后不仅立刻退出休眠导致 `cross::supervise()` 级联取消兄弟子群，而且若只改休眠公式不改 `:593, 595` 的委托派发入口，最后一个子群完成时（`delegationsRunning` 为空、`delegationsReady` 非空）也会被失败标志拦截跳过派发而直接结算！

## Goals / Non-Goals

**Goals:**
- 根除并发 SQLite 锁竞争超过 3 秒即触发 `codex_event_backpressure` 误杀 Codex 的问题。
- 根除 `finish_output()` 掩盖主错误，以及已完成轮次（`outcome.is_ok()`）仅因 `codex_close_timeout`（且已完整排空并确认回收）被误作废的问题，同时保留全部真实回收/排空失败的严格拦截。
- 根除父群单步异常在仍有活跃子群时立刻级联取消兄弟子群的问题，并在子群（含最后一个子群）结算时按原委托人定向恢复派发，同时完整保留用户主动取消/超限时立即终止子群的安全边界。

**Non-Goals:**
- 不改造 SQLite 全局连接架构或引入连接池。
- 不对 `turn/start` 之后的失败做自动重放，不消除已落库的历史步骤失败记录（`group.rs:541-551, 1314-1318` 契约保持不变）。
- 不改动 `cross.rs:749-828` `delegation_still_authorized` 授权存活守卫。

## Decisions

### D1: `codex_execution::emit` 背压超时对齐 `OUTPUT_DEADLINE`（30s）
- 修改 `rust/core-host/src/codex_execution.rs:304-308`：将 `timeout(IO_TIMEOUT, sink.emit(event))` 改为 `timeout(OUTPUT_DEADLINE, sink.emit(event))`（与外层 `codex_execution.rs:441` 及 `antigravity_execution.rs:193` 一致）。
- `IO_TIMEOUT`（3s）继续仅保留给向 Codex stdin 写入 JSON-RPC 行（`codex_execution.rs:424`）。

### D2: 独立透传 `allow_close_timeout`，修正 `finish_output()` 与 `deliver()` 顺序及错误码判定
- 在 `rust/core-host/src/native/mod.rs` 为 `Run` 新增只读检查：
  - `pub(crate) fn has_ended(&self) -> bool { self.ended.load(Ordering::Acquire) || self.host_terminal.is_some() }`（仅用于决定是否跳过发送 `closeInput`，不替代宿主终态完整性检查）；
  - `pub(crate) fn host_terminal_error_code(&self) -> Option<&str>`（从 `self.host_terminal` 中提取实际宿主终态错误码，供日志与 `codex_close_timeout` 精确匹配，不依赖 `RpcError` 字符串匹配）。
- 贯穿关闭调用链新增独立布尔参数 `allow_close_timeout: bool`（完整保留既有 `clean: bool` 语义，不破坏 Antigravity `acp.rs:449-455`）：
  - `deliver()`（`external.rs:756-766`）在执行完毕后调用 `runner.close(outcome.is_ok()).await`（仅 Codex 轮次 `outcome.is_ok()` 传入 `true`；setup、模型目录、认证、迁移、Antigravity 与非轮次测试调用均传 `false`）；
  - `finish_output(run, history, shutdown, mut clean, allow_close_timeout)`:
    1. 若 `!run.has_ended()`，发送 `closeInput` 并合并 `clean &= run.send("closeInput", json!({})).is_ok()`；若 `run.has_ended()` 已为 `true`，跳过 `closeInput` 不因 `Execution ended` 将 `clean` 置 `false`；
    2. 排空剩余帧至结束；
    3. 精确判定干净强制收尾：`clean && allow_close_timeout && run.host_terminal_error_code() == Some("codex_close_timeout") && 尾帧处理无写库/解码失败`（此时底层 `codex_execution.rs:452-480` 已先确认 `codex_stdout_drain_timeout` 未发生且进程树回收未返回 `codex_job_terminate_failed`/`codex_job_reap_timeout`/`codex_reap_timeout`/`codex_wait_failed`）。命中时仅记诊断日志 `[native] external forced close after completed turn (codex_close_timeout, stdout drained)`，**不置 `tail_failed = true`**；
    4. 其余任何异常（含 `clean == false`、真实回收失败码、`codex_stdout_drain_timeout`、`host_drain_timeout`、或 `Run::cancel()` 导致宿主终态缺失）仍严格置 `tail_failed = true`，并输出统一结构化日志：`[native] external shutdown incomplete: clean={clean} drained={drained:?} host_terminal={:?} allow_close_timeout={allow_close_timeout}`。
- `deliver()`（`external.rs:756-766`）先完成 `runner.close(outcome.is_ok()).await` 清理，再按 **`turn.check()?` → `let reply = outcome?;` → `if tail_failed { return Err(failed("外部执行器尾帧未完整保存，停止后续操作")); }`** 顺序结算，确保主错误（如 `codex_event_backpressure`、进程崩溃、RPC 错误）永远原样保留而不被关闭阶段误报覆盖，且失败时不推进水位。
- 同步更新 `external/app_server.rs:880-893`（`forced_cleanup_still_fails_exchange_tail_audit`）：覆盖「`allow_close_timeout=true` + 干净 `codex_close_timeout` 不误置 `tail_failed`」、「`allow_close_timeout=false` 仍置 `tail_failed`」与「`codex_job_reap_timeout` / `codex_stdout_drain_timeout` / `host_drain_timeout` / `Run::cancel()` 缺失终态仍严格置 `tail_failed`」。

### D3: 在 `Group::next_with_work` 既有委托派发与休眠分支内完成单步失败隔离与定向恢复
- 修改 `rust/core-host/src/group_execution.rs`：
  1. **委托提醒恢复派发（`group_execution.rs:590-653, 770-783`）**：
     - 当 `!request.stopped && !request.capped && request.rounds < request.admission.max_rounds` 且存在合法的待处理委托提醒（`delegations_ready` 命中可用且非忙碌成员 `wake.member`）时，允许该委托提醒解除先前的 `Routing::Failed` 与 `serial_failed` 阻塞（重置 `request.serial_failed = false`，若为 `Routing::Failed` 或由 `serial_failed` 中止的旧串行波次 `Routing::Ready(Some(_))` 则清理未执行的旧波次候选并置中间状态为 `Routing::Ready(Some(Vec::new()))`——避免 `Routing::Waiting` 或旧波次未执行第 2 名成员令 `wave_pending()` / `blocked_by_wave` 继续拦截合法委托提醒，同时仍严格保留真实活跃成员的互斥约束），实际派发后沿用 `group_execution.rs:643-647` 按原委托成员 `wake.member` 身份设置路由状态（群主发起的委托以 `owner` 模式派发，普通成员发起的委托以 `reaction` 模式派发）；
     - 关键：该恢复判定**不依赖 `has_delegations_running` 仍为真**，因此即便最后一个在途子群刚结算（`delegationsRunning` 变空、`delegationsReady` 非空），依然能正常派发唤醒原委托人，绝不跳过！
  2. **活跃在途子群保活休眠（`group_execution.rs:699-705`）**：
     - 将 `delegation_sleep` 条件调整为：当 `!request.stopped && !request.capped && request.rounds < request.admission.max_rounds` 且 `has_delegations_running == true` 时，即使当前 `request.serial_failed` 或 `matches!(request.routing, Routing::Failed)` 仍保持 `delegation_sleep = true`（若 `has_delegations_running == false` 且无合法 `delegations_ready` 提醒，则按原规则立即退出休眠并结算，不死等、不无限重试）。
  3. **保留历史失败与显式取消契约**：
     - `group.rs:541-551, 1314-1318` 仍按原 `stepId` 保留单步历史失败记录（恢复调度不抹除历史故障原件）；
     - 用户显式取消/停止（`request.stopped == true`）或达到 `max_rounds`（`request.capped == true`）时 `delegation_sleep == false` 且禁止委托恢复派发，父任务立即结束并经 `cross::supervise()` 终止子群，既有 `cross.rs:1234-1378` 存活守卫不变。

## Risks / Trade-offs

- **风险 1**：历史失败步骤记录仍在 `request.failures` 中，恢复后新步骤跑完时，最终 `group_tasks` 是否仍会标注曾有未恢复步骤失败？
  - **说明**：是的，符合 `AGENTS.md`「保留首败、不掩盖历史故障」与 `group.rs:541-551` 既有契约；同时正在正常运行的兄弟子群已完成合入与交付，外部调用方和群主均能拿到完整成果而非全部白跑取消。
- **风险 2**：放宽 `codex_close_timeout` 后，是否可能漏掉真实尾帧丢失？
  - **缓解**：要求 4 个条件同时满足（`allow_close_timeout == true` 且 `outcome.is_ok()`、`clean == true`、`host_terminal_error_code() == Some("codex_close_timeout")`、排空阶段无解码/写库错误）；任何回收失败（`codex_job_terminate_failed`/`codex_job_reap_timeout`/`codex_reap_timeout`/`codex_wait_failed`）、排空超时（`codex_stdout_drain_timeout`/`host_drain_timeout`）或终态缺失仍严格拦截。
