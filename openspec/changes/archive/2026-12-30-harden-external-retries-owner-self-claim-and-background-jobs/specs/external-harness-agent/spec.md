## ADDED Requirements

### Requirement: Codex 投递前瞬时 RPC 错误有界退避重试

Codex 外部执行路径在调用 `turn/start` 投递用户消息**之前**（覆盖 `Server::open` 内 `account/read`、`open_thread` 的 `thread/resume` / `thread/start` 以及群成员 `mcpServerStatus/list` 目录检查），SHALL 先统一识别全部明确鉴权失败（含任一方法的 `401` / `403` 或 `codexErrorInfo == "unauthorized"`）并优先终止绝不重试；仅当遇到非鉴权失败的明确瞬时错误（JSON-RPC `-32603` 或投递前子进程瞬断 EOF）时，SHALL 先关闭已启动子进程并执行最多 2 次有界退避重试。重试休眠与各启动阶段等待期间 SHALL 实时响应步骤取消/跳过立即中止并回收子进程，且不得虚增 `gatewayAttempts`。非瞬时错误、带明确退出码的子进程退出与 `turn/start` 发出后的任何错误 MUST NOT 自动重试；重试耗尽后 SHALL 如实上抛原始错误，不得掩盖授权失效或静默回退到内置模型。

#### Scenario: `account/read` 或投递前 RPC 瞬时 `-32603` 自动退避恢复
- **WHEN** 群聊或单聊成员启动 Codex `Server` 时，`account/read`、`thread/resume`、`thread/start` 或 `mcpServerStatus/list` 首次返回不含 `unauthorized` 标记的 JSON-RPC `-32603`（或投递前子进程瞬断 EOF），第二次启动返回正常结果
- **THEN** 核心关闭失败的 Codex 子进程并退避重试（最多 2 次），在第二次成功建立会话并正常完成本轮投递与回复，不因单次瞬时抖动中断整条反应链，`gatewayAttempts` 仍准确计为 1 次实际 `turn/start`，且 `Server::open` 重试不破坏首次 `open_thread` 的缺失 thread 重建恢复

#### Scenario: 鉴权失效（含 `-32603 + unauthorized`）、未登录、参数错误、明确退出码与已投递后错误绝不重试
- **WHEN** 投递前任一 RPC（含 `account/read`、`thread/resume`、`thread/start`、`model/list`、`mcpServerStatus/list`）返回 `401` / `403` 或 `codexErrorInfo == "unauthorized"`（即使同时携带 `code = -32603`），或返回 `login_required`、`-32601`（`modelListUnsupported`）、`-32602`、带明确退出码的子进程退出（`Codex App Server 退出，退出码 ...`）、`Codex thread missing`、`cancelled`，或 `turn/start` 发出后发生任意 RPC/流式错误
- **THEN** 核心立即按原有语义处理（`Codex thread missing` 走既有重建恢复路径；其余直接返回对应错误），MUST NOT 触发瞬时退避重试，MUST NOT 重复投递 `turn/start`

#### Scenario: 退避休眠或启动阶段收到取消或超时立即回收子进程
- **WHEN** 外部成员在启动握手、`account/read`、`open_thread`、`catalog` 或瞬时错误退避等待窗口内收到整链取消、`group.step.skip` 或外层超时
- **THEN** 等待立即中断并返回 `cancelled`/超时错误，已完成启动的 Codex 子进程树被显式关闭回收，不再发起后续重试也不残留孤儿进程

### Requirement: 外部成员接收本人后台作业私有终态通知

当外部 Codex 或 Antigravity 群成员的后台作业（`run_command` 含 `operator_killed` 或自然终态、`generate_video`）产生 `visibility = 'private-to-author'` 的 `job-settled` 通知并触发后续调度步时，外部投递路径 SHALL 读取并去重投递**仅属于该成员本人**（`author = 当前成员`、`id LIKE 'job-settled-%'`）的未确认私有通知，并在外部轮次成功完成后消费对应 `job_ready` 队列条目；失败或取消时 MUST NOT 丢失未送达通知，且严禁将任何其他成员的私有行、工具入参或命令正文混入外部输入。

#### Scenario: 外部成员后台命令被终止后收到本人 `operator_killed` 通知且与他员严格隔离
- **WHEN** 外部 Codex 成员 A 的后台命令经 `group.job.kill` 终止生成带 `reason = "operator_killed"` 的本人 `job-settled` 私有通知，且同群成员 B 存在自己的私有工具调用与通知
- **THEN** 成员 A 下一轮外部输入收到自己的 `job-settled`（含 `operator_killed`）通知且不含成员 B 的任何私有内容；本轮成功完成后对应待投递条目被确认消费不再重复投递，若本轮在完成前失败则保留供下轮重送
