## ADDED Requirements

### Requirement: 外部工具桥支持 `tools/list_changed` SSE 实时推送以实现同轮解锁刷新

`/mcp/codex` 本地工具桥（含 Codex 与 Antigravity 外部成员共享的 MCP HTTP 桥）SHALL 在 `initialize` 响应中声明 `capabilities.tools.listChanged = true` 并返回独立的随机非敏感 `mcp-session-id` 响应头（MUST NOT 复用 Bearer 令牌，同时继续兼容不携带该头的 `GET`/`POST` 请求），并在 `GET /mcp/codex` 暴露由当前成员绑定生命周期驱动的真实服务端推送 SSE 流（空闲时维持既有 15 秒心跳且绝不因短请求读超时断开，轮次结束 `Guard::drop` 或客户端断连时立即收尾并释放资源，且不占用常规请求槽位）。

每当一次 `tools/call` 及其后置恢复观察（包括 `group_work` 的 `claim`、`release`、`complete`、`withdraw`、自动认领 `automatic_work` 与 `closing` 状态转换）导致当前成员的有效可提供工具集合发生变化时，桥端 SHALL 立即刷新其内部工具快照并向该绑定的活跃 SSE 订阅者推送标准的 JSON-RPC 2.0 `notifications/tools/list_changed` 事件（若订阅者发生背压滞后 `Lagged`，MUST 合并补发一条 `notifications/tools/list_changed` 而非断开流），使支持该协议的外部客户端在**同一轮内**即可重新请求 `tools/list` 并使用新解锁工具（或感知已收回工具）。客户端不支持实时刷新时，桥端仍须在每次 `tools/call` 实时校验当前授权并保留既有「工作授权变化时保持一致」的下一轮重协商兜底，不得放宽权限。

#### Scenario: 认领工单后同轮通过 SSE 推送 `notifications/tools/list_changed`

- **WHEN** 外部成员模板已勾选 `write_file`/`edit_file`/`run_command`，外部客户端完成 `initialize` 并建立 `GET /mcp/codex` SSE 连接，成员在当前轮调用 `group_work(action="claim")` 认领工单解锁写盘与命令工具
- **THEN** `initialize` 响应包含 `capabilities.tools.listChanged = true` 与非敏感 `mcp-session-id` 响应头，`group_work(claim)` 成功后 `GET /mcp/codex` SSE 流立即收到 `{"jsonrpc":"2.0","method":"notifications/tools/list_changed"}` 事件；客户端随后在同一轮发起 `tools/list` 即可看到新解锁的 `write_file`/`edit_file`/`run_command` 并可直接调用

#### Scenario: 释放、撤回或自动认领导致工具集合变化时推送通知并拒绝旧写调用

- **WHEN** 外部成员释放工单、工单被撤回或自动认领引起可提供工具集合变化
- **THEN** 桥端向活跃 `GET /mcp/codex` SSE 订阅者推送 `notifications/tools/list_changed`，后续 `tools/list` 反映最新工具集合，且任何滞后的已撤权工具调用仍被桥端拒绝

#### Scenario: 轮次结束或客户端断连时安全回收 SSE 流与槽位

- **WHEN** 外部成员当前轮结束（`Guard` 释放）或外部客户端主动断开 `GET /mcp/codex` 连接，或 SSE 流空闲超过 15 秒
- **THEN** 空闲超过 15 秒仅输出心跳不断流；轮次结束或断连时 SSE 流立即关闭、工作进程转发任务被回收且常规资源请求槽位不受长连接占用影响

### Requirement: 外部执行目标新建模板默认推荐群聊编码所需工具

由于群聊模式下外部执行器运行在只读无网络沙箱中、所有文件修改与受控命令均需通过 AliasAgent 工具桥授权执行，`template.list` 返回的 `executionTargets[].recommendedTools` 对外部执行目标（`codex`、`localCodex`、`antigravity`、`localAntigravity`）SHALL 包含当前运行时可用的基础文件读写与命令工具（与网关目标一致的默认推荐集合），不再默认剥离 `read_file`、`write_file`、`edit_file`、`list_dir`、`glob_file`、`grep_file`、`run_command`、`job_output`、`job_list`、`job_kill`。Web 模板工具区（`TemplateToolLibrary`）说明文案 SHALL 同步清晰说明群聊只读沙箱下的桥接授权关系。用户仍可在模板编辑器或 CLI 中自由增删任意工具，且已有已保存模板的工具配置 MUST NOT 被静默修改。

#### Scenario: 新建外部执行目标模板默认带齐编码工具

- **WHEN** 客户端调用 `template.list`（含 `includeLocalCodex: true` 或 `includeLocalAntigravity: true`）或在模板页新建选择 Codex/Antigravity 执行方式的模板
- **THEN** 对应 `executionTargets[].recommendedTools` 包含当前运行时可用的 `read_file`、`write_file`、`edit_file`、`run_command` 等基础编码工具，且模板工具说明准确提示群聊桥接关系；用户取消勾选某工具后保存仍以用户选择为准
