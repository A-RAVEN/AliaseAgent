## Why

在 1.9.3 正式版多 `git_worktree` 子群并行开发实战中发生了统筹群误中断事故（GitHub Issue `#8`）。结合真实源码与事故时间线（`desktop-shell.log:69046-69051`、`runId=eb11b4dd-6cd7-4627-bbf5-b883092c074a`），我们精确定位到**四环相扣的程序根因**：

1. **Codex 出站流控 3 秒内层超时与 SQLite 10 秒锁等待冲突**：`codex_execution.rs:304-308` 对 `sink.emit(event)` 套了 `IO_TIMEOUT`（3 秒），远短于外层 `OUTPUT_DEADLINE`（30 秒，且 `antigravity_execution.rs:193` 直接用 30 秒）甚至短于 SQLite 自身的 10 秒 `busy_timeout`。并发子群争抢 SQLite 超过 3 秒、填满 `STREAM_WINDOW = 8` 后，第 9 帧触发 `codex_event_backpressure` 直接强杀正在正常输出尾段的 Codex 进程。
2. **`finish_output()` 掩盖主错误并输出不透明日志**：进程因主错误提前结束（`run.ended == true`）后，`deliver()` 仍执行 `finish_output()` 调 `run.send("closeInput")` 触发 `Execution ended`，把 `tail_failed` 设为 `true` 并仅打印 `[native] external shutdown incomplete`（零诊断信息）；随后 `deliver()` 先检查 `tail_failed` 再检查 `outcome?`，把真正的 `codex_event_backpressure` 掩盖成 `"外部执行器尾帧未完整保存，停止后续操作"`。
3. **正常 `turn/completed` 后慢退出（`codex_close_timeout`）误杀已成功步骤**：当 `turn/completed` 已正常返回（`outcome = Ok(reply)`），仅在 `closeInput` 收尾阶段超过 5 秒触发 `codex_close_timeout` 时，即便 `job.terminate_and_wait()` 成功回收且 stdout 全部尾帧均已干净排空，仍抛出 `Err("codex_close_timeout")` 并置 `tail_failed = true`，作废已完成的步骤。
4. **父群单步失败立即级联取消全部健康兄弟子群，且末子群结算无法解除失败路由阻塞**：`group_execution.rs:590-598, 699-705` 在 `Routing::Failed`（或 `serial_failed`）时既拒绝进入委托唤醒派发分支，又立刻令 `delegation_sleep = false`，即便 `has_delegations_running == true` 也立刻将父群 `group_tasks.status` 结算为 `'failed'`；250ms 后 `cross::supervise()` 判定父任务不再处于 `'running'`，直接向所有仍在正常开发的兄弟隔离子群发送取消信号并强杀其后台命令。

## What Changes

1. **消除 Codex 3 秒背压断崖（`rust/core-host/src/codex_execution.rs`）**：
   - 将 `codex_execution::emit` 等待 `sink.emit(event)` 的背压超时对齐为 `OUTPUT_DEADLINE`（30 秒，与外层循环及 `antigravity_execution.rs:193` 一致，`IO_TIMEOUT` 3 秒仅用于向子进程写 stdin）。
2. **修复 `finish_output()` 与 `deliver()` 掩盖主错误、补齐可归因诊断、区分干净强退与真实尾帧丢失（`rust/core-host/src/native/mod.rs`, `rust/core-host/src/native/chat/external.rs`, `external/app_server.rs`, `external/acp.rs`）**：
   - 为 `Run` 增加 `has_ended()`（读取 `AtomicBool` `ended` 或 `host_terminal.is_some()`），并在 `deliver()` → `Runner::close(allow_close_timeout)` → `Server::close` → `Server::finish` → `finish_output(run, history, shutdown, clean, allow_close_timeout)` 透传独立的 `allow_close_timeout: bool`（仅 Codex 轮次 `outcome.is_ok()` 传 `true`，保留 `clean` 对 Antigravity `session/close` 及所有非轮次关闭的原语义）；
   - 运行器已结束时跳过 `closeInput` 不因 `Execution ended` 误判 `clean = false`；
   - 收尾失败日志统一输出结构化原因（`clean`、`drained`、`host_terminal`、`allow_close_timeout`），不再黑盒；
   - `deliver()` 在 `outcome` 本身已为 `Err(...)` 时优先保留原始主错误（先完成关闭清理，再按 `turn.check()?` → `let reply = outcome?;` → `tail_failed` 顺序检查），绝不让 `tail_failed` 掩盖主错误；
   - 仅当 `allow_close_timeout == true`（轮次已成功）、`clean == true`、`run.host_terminal` 精确匹配 `codex_close_timeout` 且排空循环无尾帧写库/解码失败时视为干净强制收尾；真实回收失败（`codex_job_terminate_failed`、`codex_job_reap_timeout`、`codex_reap_timeout`、`codex_wait_failed`）、排空超时（`codex_stdout_drain_timeout`、`host_drain_timeout`）或宿主终态缺失仍严格触发 `tail_failed`。
3. **保护健康兄弟子群不被父群单步异常误级联取消，并按原委托人定向恢复（`rust/core-host/src/group_execution.rs`, `rust/core-host/src/native/chat/group.rs`）**：
   - 在 `Group::next_with_work()` 既有委托派发分支（`group_execution.rs:590-653`）允许合法的待处理委托提醒（`delegations_ready`）解除先前的 `Routing::Failed` / `serial_failed` 阻塞，并严格沿用既有 `wake.member` 定向派发（群主发起的委托以 `owner` 模式恢复，普通成员发起的委托以 `reaction` 模式恢复，不依赖 `has_delegations_running` 仍为真，从而最后一个子群结算时也能正确恢复派发）；
   - 在 `Group::next_with_work()` 的 `delegation_sleep` 判定（`group_execution.rs:699-705`）中，当 `has_delegations_running == true` 且 `!stopped && !capped && rounds < max_rounds` 时，即使存在单步 `Routing::Failed` / `serial_failed` 仍保持 `delegation_sleep = true`（不提前结算 `group_tasks`），避免 `cross::supervise()` 级联取消正在正常运行的兄弟子群；
   - 保留既有历史失败记录契约（`group.rs:541-551, 1314-1318`），且用户显式取消/停止、达到轮次上限或所有子群结束且无待处理提醒时仍按原规则立即结算并终止关联委托。

## Capabilities

### Modified Capabilities
- `external-harness-agent`: Codex 事件流控背压超时对齐 30s `OUTPUT_DEADLINE`；收尾关闭通过独立 `allow_close_timeout` 区分已完成轮次的干净强制回收与真实尾帧丢失，不掩盖主错误并输出可归因诊断字段。
- `cross-group-collaboration`: 父群在仍有活跃子群委托且未被显式取消/超限时，单步异常保持委托休眠不级联取消健康兄弟子群，待子群结算产生合法委托提醒时在 `next_with_work` 中按原委托人定向恢复派发（含最后一个子群结算）。

## Impact

- 仅修改 Rust 核心与测试：`rust/core-host/src/codex_execution.rs`、`codex_execution_tests.rs`、`rust/core-host/src/native/mod.rs`、`rust/core-host/src/native/chat/external.rs`、`external/{app_server,acp,auth,migration}.rs`、`rust/core-host/src/group_execution.rs`、`rust/core-host/src/native/chat/group.rs`、`cross.rs`（测试验证）。
- 零 C++ Sidecar 改动、零 Web 改动、零数据库 schema 变更。
