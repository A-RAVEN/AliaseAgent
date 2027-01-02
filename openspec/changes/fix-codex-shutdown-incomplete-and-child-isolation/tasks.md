## 1. Codex 背压超时与收尾错误归因修复

- [ ] 1.1 修改 `rust/core-host/src/codex_execution.rs:304-308`：将 `emit()` 中 `sink.emit(event)` 的背压等待超时从 `IO_TIMEOUT`（3s）对齐为 `OUTPUT_DEADLINE`（30s），保留 `IO_TIMEOUT` 仅用于 stdin 写入（`:424`）。
- [ ] 1.2 修改 `rust/core-host/src/native/mod.rs`（为 `Run` 增加 `has_ended()` 读取 `AtomicBool` `ended` 及 `host_terminal_error_code()`）与 `rust/core-host/src/native/chat/{external.rs,external/app_server.rs,external/acp.rs,external/auth.rs,external/migration.rs}`：在关闭调用链独立透传 `allow_close_timeout: bool`（保留 `clean` 原语义，`auth.rs` 与 `migration.rs` 等非轮次调用传 `false`）；已结束运行跳过 `closeInput` 不误置 `clean = false`；收尾异常日志统一输出 `clean`/`drained`/`host_terminal`/`allow_close_timeout`；`deliver()` 先完成关闭清理再按 `turn.check()?` → `outcome?` → `tail_failed` 顺序结算；仅当 `allow_close_timeout && clean && host_terminal == "codex_close_timeout"` 且排空无误时不置 `tail_failed`（真实回收失败 `codex_job_terminate_failed`/`codex_job_reap_timeout`/`codex_reap_timeout`/`codex_wait_failed`、排空超时 `codex_stdout_drain_timeout`/`host_drain_timeout` 及 `Run::cancel()` 缺失终态仍严格置 `tail_failed`）。
- [ ] 1.3 补充并更新确定性单元测试：
  - `codex_execution_tests.rs`：填满 `STREAM_WINDOW` 并延迟 ACK 4 秒后恢复消费，验证不触发 `codex_event_backpressure` 且正常完成；
  - `external/app_server.rs` 与 `external.rs`（`fake_app_server_setup`）：保留原 setup `forced-close` 用例，新增「成功 `turn/completed` 后慢退出（断言仅发送一次 `turn/start`）不作废步骤」、「`run.next()` 已返回宿主主错误时原样保留主错误不被 `tail_failed` 覆盖」以及「真实 `codex_job_reap_timeout` / `codex_stdout_drain_timeout` / `Run::cancel()` 缺失终态仍严格置 `tail_failed`」。

## 2. 父群单步失败与活跃兄弟子群隔离保护

- [ ] 2.1 修改 `rust/core-host/src/group_execution.rs`（`next_with_work` 第 590-653 行委托派发分支、第 699-705 行 `delegation_sleep` 分支与 `wave_pending`/`blocked_by_wave` 判定）：在 `has_delegations_running == true` 且 `!stopped && !capped && rounds < max_rounds` 时，单步 `Routing::Failed`/`serial_failed` 保持 `delegation_sleep` 不提前结算；在 `delegations_ready` 存在合法待处理提醒时（即使 `delegationsRunning` 已为空）解除失败阻塞、清理被 `serial_failed` 中止的旧串行波次未执行候选（保留真实活跃成员互斥）并按原委托成员 `wake.member` 定向恢复派发（群主 `owner` / 普通成员 `reaction`）；保留既有历史失败记录与用户显式取消/超限立即终止契约。
- [ ] 2.2 在 `rust/core-host/src/group_execution.rs` 与 `rust/core-host/src/native/chat/cross.rs` / `group.rs` 补充确定性测试：分别覆盖「群主步失败 + 最后一个子群结算（`delegationsRunning` 为空、`delegationsReady` 非空）」、「串行多成员波次中首名成员失败（留有未执行第二名成员）+ 最后一个子群结算」断言不被旧波次 `blocked_by_wave` 拦截且按原委托人实际派发与最终结算，以及「用户显式取消父群」仍立即终止在途子群。

## 3. 全量门禁、真实开发版验收与复审归档

- [ ] 3.1 先运行 `python scripts/sync_regression_cases.py` 同步 `Docs/Regression/`，再运行全量 Rust 6-crate `-D warnings` 测试、`openspec validate --strict`、`sync_regression_cases.py --check`、`check_native_sources.py`。
- [ ] 3.2 原地更新唯一开发版（`16706`），在已有可用 Codex 授权前提下执行真实多子群并行统筹正常使用路径验收（核对原群真实上下文、`group.task.get`、`desktop-shell.log` 无 `external shutdown incomplete` 报错，且 `desktop.alert = 0`；故障注入分支由 1.3 与 2.2 确定性单测证明）。
- [ ] 3.3 派未参与实施的子 Agent 独立复审最终交付并归档。
