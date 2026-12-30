## Context

2026-12-30 在唯一开发版 `parallelEnabled: true, reactionsEnabled: true` 并发群（`141ecfb7-6cba-43e1-a21b-854aca9ac27a`）的实战中，通过原群真实上下文与源码定位到两处制约并发多 Agent 协作的根因缺陷：

1. **并发群 `owner_barrier` 与同请求 wave 屏障混用导致空闲群主被误阻塞**：
   - `rust/core-host/src/group_execution.rs` 中 `Request::blocks_owner()`（L613–627）被两处语义完全不同的调用点共用：
     - **L497**：`!request.blocks_owner(&self.active)` 判定**同一请求自身**是否已收尾当前波次、可进入 `request.new_wave()`（`group_handoff.rs:116-119` 与 `group_execution_tests.rs:1067-1088` `handoff_parallel_claim_keeps_inflight_targets_in_the_owner_barrier` 强依赖该同请求波次屏障）；
     - **L579**：`owner_barrier |= request.blocks_owner(&self.active)` 向**后续其他请求**传播 `owner_barrier`，进而在 `candidate()` L187（`!owner_barrier || forced`）中拦住后续请求的空闲群主。
   - 结果在 `parallelEnabled: true` 下，旧请求中群主派出去的成员正在后台执行长任务时，用户发来不带 `@群主` 的新消息（新请求）时，哪怕群主已经完全空闲（`!busy.contains(owner)`），也无法启动群主合并轮，整群退化为串行阻塞。
2. **外部执行器 `/mcp/codex` 缺少 `listChanged` SSE 推送与 `mcp-session-id`，且新建外部模板默认漏掉编码工具**：
   - 群聊下 `rust/core-host/src/native/chat/external.rs:229-233` 将 Codex 沙箱锁为 `read-only`，并在 `codex_thread_params()` 预审批了完整 `guard.tool_names()`。
   - 但 `bridge.rs:468` 未声明 `capabilities.tools.listChanged = true`、未发 `mcp-session-id`；同时 `native/resources.rs:212-235` 与 `resources.rs:734-743` 的 `ResourceMode::Sse` 发完 `resource.head` 后立刻 `resource.end`、仅由宿主侧循环发 `: ping\n\n`，且存在三个底层传输细节须一并修复：① `Download::next()` 内置与 `HEARTBEAT` 同为 15 秒的 `IO_TIMEOUT`；② `CONTROL_QUEUE` 原按 `ACTIVE * (CREDITS + 2) = 64` 估算未计入 `SSE_STREAMS = 32`；③ `parse_head()` 仅按 `mcp_get` 而非 `ResourceRoute::Mcp` 过滤响应头。
   - 此外 `templates.rs:216-235` 的 `execution_target()` 对外部目标剥离了文件读写与命令工具，`web/src/components/TemplateToolLibrary.tsx:44-47` 仍写旧文案，导致用户新建外部模板进群后默认缺少编码写盘与命令权限。

## Goals / Non-Goals

**Goals:**
- 将 `group_execution.rs` 的同请求 wave 屏障与跨请求群主屏障彻底拆分，在 `parallelEnabled: true` 并发群中解除旧请求已路由在途成员对后续新请求空闲群主的阻塞，同时完整保留同请求 wave 屏障、未完成路由 FIFO、单成员非重入与 `parallelEnabled: false` 串行语义。
- 在严格保证背压、队列容量、槽位隔离与零空闲超时误杀的前提下，打通 host ↔ worker 管道的真实 `ResourceMode::Sse` 服务端推送通路，使 `/mcp/codex` 声明 `capabilities.tools.listChanged: true`、返回非敏感 `mcp-session-id` 并在任意工具调用引起有效工具集变化时推送 `notifications/tools/list_changed`。
- 对齐外部执行目标的 `recommendedTools` 与 `TemplateToolLibrary.tsx` / `template_fields.json` 说明，使新建外部模板在群聊只读沙箱下默认具备读写与命令工具。

**Non-Goals:**
- 不改变 `parallelEnabled: false` 串行群的阻塞与调度行为，不破坏同一请求内的定向 Wave 屏障。
- 不放宽外部执行器的群聊 `read-only` 沙箱，不绕过 `group_work` 授权校验；若外部客户端版本未消费 `listChanged`，仍由桥端实时校验与下一轮重协商兜底。
- 不触碰 `rust/core-host/src/compaction_plan.rs`、`sidecar/`、`shell/`、`android/`；不引入或恢复 `aliasagent mcp-server`。

## Decisions

### D1. 拆分 `wave_pending`（同请求）与 `blocks_later_owner`（跨请求）（`group_execution.rs`）

- **方案**：在 `impl Request` 上拆出两个边界清晰的方法：
  1. **`wave_pending(&self, active: &HashMap<String, Lease>) -> bool`（仅供 L497 同请求 `new_wave()` 判定）**：
     - 保留原 `blocks_owner` 的完整实现逻辑，一字不改——确保同一请求内只要本波次被选成员仍在途或仍待派，绝不提前切波次，`handoff_parallel_claim_keeps_inflight_targets_in_the_owner_barrier` 与主规格同请求定向 Wave 屏障 100% 保持不变。
  2. **`blocks_later_owner(&self, active: &HashMap<String, Lease>) -> bool`（专供 L579 传播 `owner_barrier` 给后续请求）**：
     - 当 `self.stopped || self.serial_failed` 时返回 `false`。
     - 当 `!self.admission.parallel`（串行请求）时，直接委托 `self.wave_pending(active)`，串行行为逐字不变。
     - 当 `self.admission.parallel`（并发请求）时：
       - `Routing::Waiting` ⇒ `true`（该请求自身的群主合并轮正在途）；
       - `Routing::Unplanned` ⇒ 当且仅当 `!self.admission.private_notice && self.admission.reactions_enabled && self.trigger.is_some()` 且 `self.admission.owner_id.as_deref().is_some_and(|owner| self.has_member(owner) && (self.can_count() || self.mentions.iter().any(|id| id == owner)))` 时返回 `true`（保证更早到达且仍待群主路由的请求优先按 FIFO 获得群主）；
       - `Routing::Ready(_)` / `Routing::Failed` ⇒ `false`（该请求的群主路由已经结束，其被选成员在后台异步执行期间**不再**阻挡后续新请求的空闲群主）。
- **不变量核查**：
  - **单成员非重入**：若新请求 B 的群主再次选中仍在执行 A 的成员 M，因 `busy.contains(M) == true`，`candidate()` 不会双发 M，`Request::waiting()`（L651）保留 B 待派，待 M 完成 A 后再派发 B。
  - **真正并行**：若 B 的群主直接答复（`members: []`），B 立即结算而不中断 A；若 B 路由给空闲成员 N，N 立刻与 A 的在途成员 M 并行起跑。
  - **既有单测处理**：保留 `handoff_parallel_claim_keeps_inflight_targets_in_the_owner_barrier` 零修改通过；按新并发契约更新 `delayed_owner_routes_its_own_request_and_preserves_a_later_forced_dispatch`（验证 A 路由完 `reader` 后 B 的空闲 `owner` 与 A 的 `reader` 立即并行起跑，同时不干扰 B 的 forced `reviewer`），并新增 5 组回归单测覆盖直接答复、并行派发第三成员、路由到同在途成员排队不重入、`Routing::Waiting`/`Unplanned` FIFO 保序与 `parallel = false` 串行保持。

### D2. `/mcp/codex` 真实 SSE 推送通道、槽位/队列安全与 `notifications/tools/list_changed`

- **宿主侧管道加固（`rust/core-host/src/resources.rs`）**：
  1. **控制队列扩容**：将 `CONTROL_QUEUE` 从 `ACTIVE * (CREDITS + 2)`（64）调整为 `(ACTIVE + SSE_STREAMS) * (CREDITS + 2)`（192），使满载 `16` 个常规并发请求 + `32` 条存活 SSE 长连接（共 48 个 `Peer`、各持 1 个 `cancel` 预留 + 最多 `CREDITS = 2` 个在途 `ResourceCredit` 帧）绝不因 `controls.try_send` 满溢误杀正常流。工作进程侧 `pending.len() >= 64` 上限已覆盖 `48 < 64`。
  2. **SSE 槽位切换必须在 `exchange()` 执行（绝不在 `dispatch()` 抛错崩核）**：
     - 将 `Peer._slot` 改为 `Option<OwnedSemaphorePermit>`；
     - 在 `exchange()` 收到 `head.mode == ResourceMode::Sse` 后，先在 `exchange()` 中调用 `resources.sse.clone().try_acquire_owned().map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?`（满额仅对当前 HTTP 请求返回 `503`，`ResourceLease::drop` 正常向 worker 发送 `ResourceCancel`，绝不触碰 `main.rs:254` 的读循环错误退出）；
     - 获取 SSE 许可成功后调用 `resources.promote_sse(rid)` 释放该 `Peer` 占用的常规 `ACTIVE` `_slot`，并不为该 SSE `Peer` 启动 15 秒短请求停滞 `monitor()`；SSE 的 `OwnedSemaphorePermit` 随 HTTP 响应流存活直至流结束或客户端断连。
  3. **专用无超时 `Download::next_sse()`（杜绝 15s `IO_TIMEOUT` 误杀）**：
     - 禁止 SSE 分支调用内置 `timeout(IO_TIMEOUT, self.body.recv())` 的 `Download::next()`；
     - 新增 `Download::next_sse(&mut self) -> Result<Option<Bytes>, StatusCode>`：在 `loop` 内 `tokio::select!` 监听不带超时的 `self.body.recv()` 与 `self.terminal.changed()`（收到 `Terminal::End` 后先排空 `self.body` 缓冲帧再返回 `Ok(None)`；每消费一帧调用 `self.lease.shared.consumed(self.lease.rid, true)` 补充 credit）；
     - `exchange()` 在 `ResourceMode::Sse` 响应流里将 `download.next_sse()` 与 `tokio::time::sleep(HEARTBEAT)` 外层 `select!`：有工作进程推送帧立即发出字节，空闲满 15 秒发出 `: ping\n\n`，收到 `Ok(None)` 或 `Err(_)` 正常结束流并释放 `lease` 与 SSE 许可。
  4. **chunk 放行与响应头扩展**：
     - `dispatch()` 允许 `peer.mode == Some(ResourceMode::Sse)` 接收 `WorkerFrame::ResourceChunk`（保持 `credit > 0` 与单帧 `<= CHUNK` 校验，不按 `Body` 累计总量套 `RESPONSE_MAX` 截断长期事件流）。
     - `parse_head()` 新增 `mcp: bool`（`peer.route == ResourceRoute::Mcp`，同时覆盖 `POST` 与 `GET`），允许 `mcp-session-id` 响应头通过。
- **工作进程侧 SSE 转发与桥端事件（`native/resources.rs` + `external/bridge.rs`）**：
  1. `native/resources.rs::Response` 新增可选 `sse_stream: Option<tokio::sync::mpsc::Receiver<Vec<u8>>>`（或 `broadcast` 适配器）；`transmit()` 在 `response.sse` 为真时先发 `resource.head(mode="sse")`，再循环消费事件帧并按 `credits` 发 `resource.responseChunk`，流自然结束时发 `resource.end`，收到 `resource.cancel` 时 task abort 立即退出并清理 `pending`。
  2. `Binding` 新增：
     - `session_id: String`（构造时生成的独立随机非敏感 ID，**严禁复用 Bearer `token`**）；`initialize` 返回 `"capabilities":{"tools":{"listChanged":true}}` 且响应附带 `mcp-session-id: <session_id>` 头（`GET`/`POST` 不强求客户端必带该头，保持与 `acp_tests.rs` 及既有客户端 100% 兼容）；
     - `notifications: Mutex<Option<tokio::sync::broadcast::Sender<Vec<u8>>>>`（容量 16）：`Guard::drop` 调用 `self.binding.notifications.lock().unwrap().take()` 立刻丢弃唯一 `Sender`（无论是否仍有其他 `Arc<Binding>` 持有引用），确保所有在途 `GET /mcp/codex` 转发任务即时退出并发送 `resource.end`；
     - 订阅转发器捕获 `broadcast::error::RecvError::Lagged(_)` 时**不**报错断流，而是合并补发 1 帧标准 SSE 事件 `event: message\ndata: {"jsonrpc":"2.0","method":"notifications/tools/list_changed"}\n\n` 并继续监听。
  3. **全路径工具变更检测（`Binding::dispatch_once()`）**：
     - 在 `dispatch_once()` 执行 `invoke()` 与 `recovery.observe` 前后分别计算有序可提供工具名列表 `before` / `after`（覆盖 `group_work` `claim`/`release`/`complete`/`withdraw`、`automatic_work` 首次触发、`recovery.closing` / `outcome_unknown` 等全部变更路径）；
     - 只要 `before != after`，更新 `offered_turn` 并向 `notifications` 发送标准 `notifications/tools/list_changed` SSE 帧。

### D3. 外部模板推荐工具集与 UI 说明对齐（`templates.rs` + `template_fields.json` + `TemplateToolLibrary.tsx`）

- **方案**：
  - 修改 `rust/core-host/src/native/store/templates.rs::execution_target()`：移除非网关目标对 `read_file`/`list_dir`/`glob_file`/`grep_file`/`write_file`/`edit_file`/`run_command`/`job_output`/`job_list`/`job_kill` 的过滤，使外部执行目标默认推荐工具与当前可用 `DEFAULTS` 对齐；已有已保存模板配置完全不受影响。
  - 更新 `rust/core-host/src/native/store/template_fields.json` 中 `fields.tools` 说明与 `web/src/components/TemplateToolLibrary.tsx:44-47` 渲染文案，准确告知用户：在群聊只读沙箱下，外部成员通过 AliasAgent 工具桥在认领工作后执行文件修改与命令，可按需勾选或取消。
  - 测试分工：`rust/core-host/src/native/store/tests.rs` 断言 `templates::list` 为 `codex`/`localCodex`/`antigravity`/`localAntigravity` 返回包含 `read_file`/`write_file`/`edit_file`/`run_command` 的 `recommendedTools`；`web/src/components/TemplatesPage.test.tsx` 保留对“切换不同 `recommendedTools` 目标时自动刷新工具勾选”的既有 mock 差异断言，并补充对 `TemplateToolLibrary` 更新后说明文案的断言。

## 交互与分层视角

- **普通用户看到什么**：
  - 并发群里成员在后台跑任务时，直接发消息无需 `@群主`，群主立刻回复或派发其他空闲成员；界面顶部/侧栏同时展示仍在跑的旧成员与新响应的群主。
  - 新建 Codex / Antigravity 模板时默认已勾选读写与命令工具，且说明准确解释群聊只读沙箱与桥接工具的关系。
- **Agent 怎样协作**：
  - 群主收到新消息立即决策（答疑、追加约束、撤回/调整工单、或派发给其他空闲成员），互不等待；同一在途成员若被新路由选中则按租约自动排队衔接；同一请求内同波次成员未全部结束前仍守住 wave 屏障。
  - 外部成员工具权限发生变化时，桥端通过 `GET /mcp/codex` SSE 推送 `notifications/tools/list_changed`，支持该协议的客户端同轮拉取新 `tools/list` 执行写盘/命令，不支持的客户端由桥端实时校验与下一轮重协商兜底。
- **开发者在哪里查证**：
  - 调度租约与并发轨迹：`group.task.get`、`group.view`、`dev-group status` 与 `group_execution_tests.rs`。
  - MCP 桥 SSE 与 `listChanged` 推送：`resources.rs` / `bridge.rs` 协议单测、原群私有工具调用记录（`message.query` 指定 `privateMemberId`）与核心日志。

## Risks / Trade-offs

- **[Risk] 已安装版本的 Codex CLI / ACP 客户端可能未开启 `GET /mcp/codex` 或不支持轮中热刷新 `notifications/tools/list_changed`** → Mitigation：协议与 host↔worker 管道单测完整证明服务端能力声明、SSE 推送、`Lagged` 合并与资源回收；在唯一开发版使用真实已登录 Codex 实测并核对真实日志与原群上下文——若本机 Codex CLI 版本确不支持轮中消费 `listChanged`，严格按 `AGENTS.md` / `Docs/TESTING.md` 如实报告外部客户端版本限制，绝不以协议单测冒充真实客户端同轮解锁通过。
- **[Risk] SSE 长连接并发时耗尽 `ACTIVE` 或 `CONTROL_QUEUE` 导致常规请求被误杀** → Mitigation：`CONTROL_QUEUE` 扩容至 `(ACTIVE + SSE_STREAMS) * (CREDITS + 2) = 192`；在 `exchange()` 中申请 `SSE_STREAMS` 许可后再释放 `ACTIVE` 槽；新增并发满载与断连清理单测验证常规 `POST` 不受阻。
- **[Risk] 放开并发群空闲群主后，新请求群主与旧请求在途成员并发交互** → Mitigation：保留同请求 `wave_pending`、单成员 `busy.contains(member)` 非重入、成员起跑视图快照与同工作区 `write_file`/`edit_file` 串行写锁不变。

## 验证策略

- **单元测试 / 协议回归（自动化）**：
  - `rust/core-host/src/group_execution_tests.rs`：保留 `handoff_parallel_claim_keeps_inflight_targets_in_the_owner_barrier` 零修改通过；更新 `delayed_owner_routes_its_own_request_and_preserves_a_later_forced_dispatch`；新增并发群空闲群主直接答复、并行派发第三成员、同成员非重入排队、`Routing::Waiting`/`Unplanned` FIFO 与 `parallel = false` 串行回归用例。
  - `rust/core-host/src/resources.rs` & `rust/core-host/src/native/chat/external/bridge.rs`：覆盖 `initialize` `listChanged: true` + 非敏感 `mcp-session-id`、`GET /mcp/codex` 跨 15s 心跳不误杀并实时收到 `notifications/tools/list_changed`、`RecvError::Lagged` 合并补发、`group_work(claim)`/`automatic_work`/`release`/`withdraw` 推送刷新、满载 SSE 槽返回 `503` 不崩核、客户端断连与 `Guard::drop` 立即释放任务与槽位。
  - `rust/core-host/src/native/store/tests.rs` & `web/src/components/TemplatesPage.test.tsx`：验证外部执行目标 `recommendedTools` 包含读写/命令工具、切换目标刷新逻辑保持覆盖，且 `TemplateToolLibrary` 显示更新后文案。
- **唯一开发版真实验收（`%USERPROFILE%\.aliasagent-dev`，复用真实网关与已登录 Codex，绝不触发登录弹窗）**：
  - **路径 A（并发群空闲群主实时响应）**：纯 CLI 在 `parallelEnabled: true, reactionsEnabled: true` 真实网关（`deepseek/deepseek-flash`）多人群先派发耗时多步工具任务给成员 A；趁 `dev-group status` 确认成员 A 仍在途且群主空闲时发送不带 `@群主` 的普通用户消息，通过原群真实上下文与租约时序证明空闲群主在成员 A 完成前立即响应回复且成员 A 正常完成不中断；采集真实可见窗口非交互截图（`ALERTS=0`）。
  - **路径 B（外部模板推荐工具 GUI + 已登录 Codex 同轮刷新实测）**：核对 `template.list` 与唯一开发版新建外部模板真实可见窗口非交互截图（默认勾选读写/命令工具 + 更新后说明文案）；经 `codex.auth.status` 确认 `signedIn`（否则记受阻待验、绝不弹登录框），在真实多人群让 Codex 成员认领工单并核对同 `stepId` 原群真实上下文与核心日志，如实判定真实客户端是否完成同轮解锁或受限于本机 Codex CLI 版本。
