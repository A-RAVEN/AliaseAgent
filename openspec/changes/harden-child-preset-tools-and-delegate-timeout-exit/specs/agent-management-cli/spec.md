## ADDED Requirements

### Requirement: `dev-group` 等待命令全链路遵守硬超时上限、非 TTY 静默等待进度提示并锁定超时退出码 `5`

`aliasagent dev-group delegate-wait`、`dev-group wait` 与 `dev-group resume` 在等待委托终态时 SHALL 满足：
1. 首次 `resolve_receipt` 以及轮询中每次 `events` 与 `receipt` RPC 调用均在调用前重新计算剩余 `--timeout-ms` 并受 `tokio::time::timeout` 硬截止期约束，到期后确定性向 stdout 输出含 `"timedOut": true` 的合法 JSON（保留已有可信请求标识）并以操作系统退出码 `5` 结束；
2. 人类交互等待进度提示（`"正在等待委托完成，按 Ctrl+C 可停止等待"` 与 `"正在等待续跑委托完成，按 Ctrl+C 可停止等待"`）MUST 仅在 `stderr` 为交互式终端（`is_terminal()`）时输出，非 TTY 自动化管道/脚本调用时不输出该等待进度提示（同时保留退出码 `7` 未结单诊断、真实错误及 `--auto-start-background` 回退警告）；
3. `external.guide` / `guide external-agent` 与 `usage.txt` SHALL 在退出码说明后补充 Windows PowerShell `-Command` 折叠非零退出码的注意事项（建议 `-Command` 末尾追加 `; exit $LASTEXITCODE` 或结合 stdout JSON `timedOut: true` 判别）。

#### Scenario: 非 TTY 子进程调用 `dev-group delegate-wait`/`wait`/`resume` 超时时精确返回退出码 `5` 且不输出等待进度提示

- **WHEN** 外部自动化程序以非 TTY 子进程方式运行 `aliasagent dev-group delegate-wait`、`dev-group wait` 与 `dev-group resume`（基于可续跑前置状态使新委托保持 `running`），且委托在 `--timeout-ms` 内保持 `running` 或回执慢响应超时
- **THEN** 三个命令均在 `--timeout-ms` 截止期附近结束，操作系统退出码均为 `5`，stdout 为合法 JSON 且含 `"timedOut": true`，且 stderr 不输出等待进度提示
