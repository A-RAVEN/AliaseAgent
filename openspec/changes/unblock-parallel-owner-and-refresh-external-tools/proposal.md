## Why

2026-12-30 在唯一开发版开启 `parallelEnabled: true, reactionsEnabled: true` 的混合多 Agent 并发群（`141ecfb7-6cba-43e1-a21b-854aca9ac27a`）实测中，连续暴露出两个直接破坏“多成员并发协作”核心体验的根因缺陷：

1. **并发群空闲群主被旧请求在途成员死锁阻塞**：`rust/core-host/src/group_execution.rs` 的 `Request::blocks_owner()` 同时承担了“同请求 wave 结算检查（L497）”与“跨请求群主屏障传播（L579）”两种职责；在 `parallelEnabled: true` 下，只要前一条请求的群主已经完成路由（`Routing::Ready(Some(targets))`）且被选成员进入后台异步执行，跨请求屏障仍持续传播 `owner_barrier = true`，导致用户在成员后台干活期间发来新消息（未手写 `@群主`）时，完全空闲的群主被拦死直到旧请求在途成员整步跑完，使并发群实际上退化为串行阻塞。
2. **外部执行器（Codex / ACP）认领工单当轮缺乏 `listChanged` SSE 推送，且新建模板默认漏掉编码工具**：群聊下外部执行器沙箱被锁为只读、统一经 `/mcp/codex` 桥授权写盘和命令；但 `bridge.rs` 未在 `initialize` 声明 `capabilities.tools.listChanged = true`（也未返回非敏感 `mcp-session-id`），且 `ResourceMode::Sse`（`resources.rs` / `native/resources.rs`）当前仅回空流心跳、未把工作授权变化后的 `notifications/tools/list_changed` 推送给外部客户端。同时 `templates.rs::execution_target()` 对外部执行目标的 `recommendedTools` 仍沿用单聊旧假设排除了文件读写与命令工具，`TemplateToolLibrary.tsx` 说明文案也未准确描述群聊只读沙箱下的桥接工具使用方式，导致新建 Codex 模板加入开发群时默认缺少 `write_file`/`edit_file`/`run_command`。

## What Changes

- **拆分同请求 wave 屏障与跨请求群主屏障（`group_execution.rs`）**：
  - 将 `group_execution.rs` 的两个职责解耦：保留原 `wave_pending(&self, active)` 仅供 L497 同请求 `new_wave()` 判定（确保同波次未结束前绝不提前切波次，`handoff_parallel_claim_keeps_inflight_targets_in_the_owner_barrier` 逐字不变）；新增 `blocks_later_owner(&self, active)` 专供 L579 向后续请求传播 `owner_barrier`。
  - 在 `parallelEnabled: true` 并发群中，`blocks_later_owner()` 仅当更早请求自身的群主路由尚未完成（`Routing::Waiting`，或未停止、非 `serial_failed`、非 `private_notice`、群主仍在册且可计预算/点名放行的 `Routing::Unplanned`）时保留 FIFO 群主顺序屏障；一旦旧请求进入 `Routing::Ready(...)`，其被选成员在后台异步执行期间**不再**对后续用户请求的空闲群主施加 `owner_barrier`。
  - 用户发来新消息且群主空闲（`!busy.contains(owner)`）时，无需手写 `@群主` 即可立即由群主并发响应、答疑或派发给其他空闲成员；若新路由选中仍在忙的同一成员，既有 `busy.contains(member)` 非重入护栏与排队唤醒逻辑保持生效；串行群（`parallelEnabled: false`）语义逐字不变。
- **补齐 `/mcp/codex` SSE 实时推送与 `notifications/tools/list_changed`（`resources.rs`、`native/resources.rs`、`external/bridge.rs`）**：
  - `bridge.rs` 的 `initialize` 声明 `capabilities.tools.listChanged: true` 并返回独立随机非敏感 `mcp-session-id` 响应头（绝不复用 Bearer 令牌，同时继续兼容不带该头的 `GET`/`POST` 请求）；`resources.rs::parse_head` 按 `ResourceRoute::Mcp`（含 `POST` 与 `GET`）放行 `mcp-session-id`。
  - 升级宿主/工作进程管道的 `ResourceMode::Sse` 通路：扩充 `CONTROL_QUEUE` 以同时覆盖 `ACTIVE + SSE_STREAMS`；在 `exchange()` 中申请 `resources.sse` 许可（满额仅回 `503`，绝不在 `dispatch()` 抛错崩核）后再释放常规 `ACTIVE` 槽；为 SSE 专用流实现无 15 秒 `IO_TIMEOUT` 误杀的 `Download::next_sse()` 与 `HEARTBEAT`（15s）并存，客户端断连或 `Guard::drop` 关闭通道时立刻回收任务与资源。
  - 在 `Binding::dispatch_once()` 执行工具及 `recovery.observe` 前后统一比对当前 `offered()` 的有序工具名集合（覆盖 `group_work` `claim`/`release`/`complete`/`withdraw`、自动认领、`closing` 等所有权限变化路径），一旦集合变化即刷新 `offered_turn` 并向活跃 SSE 订阅者立即推送 `notifications/tools/list_changed`（订阅者若发生 `Lagged` 则合并补发 1 帧而不报错断流）。
- **对齐外部模板新建推荐工具与说明（`templates.rs`、`template_fields.json`、`TemplateToolLibrary.tsx`）**：
  - 更新 `templates.rs::execution_target()` 中外部执行目标（`codex`/`localCodex`/`antigravity`/`localAntigravity`）的 `recommendedTools`，不再默认剥离群聊只读沙箱下编码必需的读写与命令工具（`read_file`、`write_file`、`edit_file`、`list_dir`、`glob_file`、`grep_file`、`run_command`、`job_*`），并同步更新 `template_fields.json` 与 `web/src/components/TemplateToolLibrary.tsx` 说明文案，使用户新建外部模板加入开发群即可直接工作，仍可按需自由取消勾选。

### 用户可见结果与操作变化

- **用户要完成的事**：在并发群内成员后台执行长任务期间，随时继续向群主发问、补充要求或并行派发另一项任务；以及新建 Codex / Antigravity 外部模板加入开发群后开箱具备读写/命令工具，并在支持 MCP `listChanged` 的外部客户端上实现认领工单当轮自动刷新工具列表。
- **默认看到的结果**：
  - 发新消息时无需再刻意手写 `@群主`，空闲群主立即接话并可并行派给其他空闲成员，旧在途成员继续后台运行不被打断。
  - 新建外部模板默认带齐常用读写/命令工具，界面说明准确解释群聊只读沙箱与桥接工具关系；桥端在工单认领/释放变化时实时经 `GET /mcp/codex` SSE 推送 `notifications/tools/list_changed`（若本机已安装版本 Codex CLI 客户端消费该通知，则同轮直接解锁执行；若该版本客户端自身未消费，桥端仍保持实时校验与下一轮重协商兜底，并在验收结论中如实区分客户端版本边界）。
- **省掉的操作**：省去在并发群里每次手动 `@群主` 破障、省去新建外部编码模板时手动勾选 10 个基础编码工具，并为支持 `listChanged` 的外部客户端省去认领后额外空转一轮重连。
- **真实依赖与验收入口**：
  - 并发群空闲群主异步响应：在唯一开发版（`%USERPROFILE%\.aliasagent-dev`，复用已配置真实网关 `deepseek/deepseek-flash` 与纯 CLI `aliasagent`）验证 `parallelEnabled: true` 群内成员运行中发普通消息无 `@群主` 立即拉起空闲群主，核对原群真实上下文与非交互实窗截图。
  - 外部模板默认工具与真实 Codex 客户端行为：在唯一开发版核对 `template.list` 与新建模板页非交互实窗截图；复用已登录 Codex（`codex.auth.status = signedIn`，不发起任何登录弹窗；失效则标为受阻待验）实测群内认领工单与当轮工具刷新结果，严格区分协议/管道单测证明范围与真实 Codex 客户端实测结果。

## Capabilities

### New Capabilities

（无新增顶层能力；均属既有能力的规格修订与强化。）

### Modified Capabilities

- `agent-group-chat`: 修订「群主与发言路由」Wave 屏障适用边界（明确其作用于同请求波次），并新增并发群（`parallelEnabled: true`）中旧请求已路由在途成员不再经 `owner_barrier` 阻塞后续新请求空闲群主的要求，同时守住同请求 wave、未完成路由 FIFO、单成员非重入与串行群语义不变。
- `external-harness-agent`: 规定 `/mcp/codex` 桥声明 `capabilities.tools.listChanged = true`、返回非敏感 `mcp-session-id` 并通过 `GET /mcp/codex` SSE 通道在有效工具集变化后同轮推送 `notifications/tools/list_changed`，且调整外部模板推荐工具集使新建外部编码模板在群聊只读沙箱下开箱可用。
- `rust-core-transport`: 修订「Rust 候选保留生成图和工具桥授权」的外部 MCP 事件流条款，覆盖 `GET /mcp/codex` SSE 服务端事件转发、无 15 秒空闲读超时误杀、独立 `SSE_STREAMS` 槽位与扩充后的控制队列上限。

## Impact

- **核心调度（Rust）**：`rust/core-host/src/group_execution.rs`、`rust/core-host/src/group_execution_tests.rs`。
- **MCP 桥与 SSE 管道（Rust）**：`rust/core-host/src/resources.rs`、`rust/core-host/src/native/resources.rs`、`rust/core-host/src/native/chat/external/bridge.rs`。
- **模板推荐工具与说明（Rust + Web）**：`rust/core-host/src/native/store/templates.rs`、`rust/core-host/src/native/store/template_fields.json`、`rust/core-host/src/native/store/tests.rs`、`web/src/components/TemplateToolLibrary.tsx`、`web/src/components/TemplatesPage.test.tsx`。
- **明确不改动的保护边界**：不动 `rust/core-host/src/compaction_plan.rs`、`sidecar/`、`shell/`、`android/`；不引入或恢复 `aliasagent mcp-server`；不改变 KV Cache 静态前缀、同请求定向 Wave 屏障与单成员串行写锁规则。
