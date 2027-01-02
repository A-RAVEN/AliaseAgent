## ADDED Requirements

### Requirement: Codex 事件背压对齐 30s 截止期且收尾关闭不掩盖主错误或误作废已完成轮次

Codex 外部执行器在向核心发送出站事件等待流控额度时 SHALL 使用与外层输出截止期一致的 `OUTPUT_DEADLINE`（30 秒），不得使用短于 SQLite 锁等待窗口的 3 秒 `IO_TIMEOUT`（3 秒超时仅限向子进程 stdin 写入）。关闭收尾阶段（`finish_output` 与 `deliver`）SHALL 遵守以下规则：
1. 关闭调用链 MUST 独立透传 `allow_close_timeout: bool`（仅在 Codex 轮次 `outcome.is_ok()` 时为 `true`，保留 `clean` 对 Antigravity `session/close` 及非轮次关闭的原语义）；若运行器已因主错误提前结束（`has_ended()`），关闭阶段跳过 `closeInput` 且 MUST NOT 因此将 `clean` 置为 `false`；`deliver()` 在完成清理后 MUST 先于 `tail_failed` 返回原始主错误 `outcome`，不得用「外部执行器尾帧未完整保存」掩盖根因；
2. 任何真正的收尾异常日志 MUST 包含统一可归因字段（`clean`、`drained`、`host_terminal`、`allow_close_timeout`），不得仅输出无上下文的 `external shutdown incomplete`；
3. 当 `allow_close_timeout == true`、`clean == true`、`run.host_terminal` 精确匹配 `codex_close_timeout` 且 stdout 尾帧已完整排空无写库/解码错误时，系统 SHALL 视为干净强制收尾并保留本步成功结果；若发生进程回收失败（`codex_job_terminate_failed`、`codex_job_reap_timeout`、`codex_reap_timeout`、`codex_wait_failed`）、排空超时（`codex_stdout_drain_timeout`、`host_drain_timeout`）或宿主终态缺失，仍 MUST 判定尾帧审计失败。

#### Scenario: 窗口打满并延迟 ACK 4 秒不触发 Codex 背压强杀，主错误不被尾帧报错掩盖

- **WHEN** 核心消费事件填满 `STREAM_WINDOW` 并延迟 ACK 4 秒（短于 30 秒 `OUTPUT_DEADLINE`），或外部执行器在轮次中途经 `run.next()` 返回宿主错误终态提前退出
- **THEN** 4 秒延迟期间 Codex 运行器等待流控额度并在恢复消费后正常结束，不触发 `codex_event_backpressure` 强杀；当确实返回宿主主错误时，`deliver()` 原样保留该主错误而不被「外部执行器尾帧未完整保存」覆盖

#### Scenario: `turn/completed` 后慢退出且已干净排空并确认回收时不作废本步

- **WHEN** Codex 外部执行器仅发送一次 `turn/start` 并正常返回 `turn/completed`，随后在 `closeInput` 阶段超过 `shutdown_timeout_ms` 触发 `codex_close_timeout`，但进程树被确认回收且 stdout 剩余帧全部排空至 EOF
- **THEN** 本步保留成功结果而不报错失败；若改为 `codex_job_reap_timeout` / `codex_stdout_drain_timeout` / `host_drain_timeout` 或 `Run::cancel()` 导致宿主终态缺失，仍严格判定 `tail_failed` 并中止后续操作
