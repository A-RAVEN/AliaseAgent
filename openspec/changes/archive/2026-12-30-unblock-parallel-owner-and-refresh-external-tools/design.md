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
- 不放宽外部执行器的群聊 `read-only` 沙箱，不绕过 `group_work` 服务端硬鉴权；无论外部客户端是否消费轮中 `listChanged`，未认领前与撤权后均由桥端实时拒绝，而认领后同一轮即可直接执行。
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

### D4. 方案 A：外部 MCP 桥 `tools/list` 静态宣告 + 服务端硬鉴权（`work/surface.rs` + `external/bridge.rs`）

- **背景与实证依据**：在 Part 1 落地真实 SSE 推送后，唯一开发版实测日志（`desktop-shell.log`：`mcp sse subscribed` → `mcp tools/list count=17` → `mcp tools/list_changed before=17 after=22 receivers=1`）证明服务端 SSE 推送链路完全正常，但本机 `codex-cli 0.180.0-alpha.5.1` 客户端在收到 `notifications/tools/list_changed` 后不会于轮中重拉 `tools/list`，导致认领后同轮调用 `run_command` 报客户端侧 `TypeError: tools.mcp__aliasagent__run_command is not a function`。
- **方案**：将外部 MCP 桥的「工具目录宣告（`tools/list`）」与「执行权限拦截（`tools/call`）」职责清晰分离：
  1. **严格保留 `Binding::offered(&self, turn)` 作为服务端唯一执行鉴权真源**：`dispatch_once()`、`invoke()` 与 `refresh_tools()` 继续以 `self.offered(&mut turn)?` 为准；任何不在 `offered` 中的工具在 `invoke()` 被硬拒绝并返回 `execution_permission_required：当前工作未授权此操作`，外部替换执行句柄仍触发 `snapshot.work_execution != turn.work_execution` 返回 `执行授权已变更，请刷新工具清单。`。
  2. **新增 `work::surface::append_deferred_external_tools(...)` + `Binding::advertised(&self, turn)` 专供 `dispatch("tools/list")` 使用**：
     - 先执行 `let mut defs = self.offered(turn)?;`（填入 `turn.work_execution`、`turn.auto_ticket`、角色控制工具、当前免认领/已授权工具与 `closing` 限制）。
     - **严格跳过条件**：若非群成员（`turn.member().is_none()`），或处于 `closing`（`self.recovery.lock().unwrap().closing`），或 `work::dispatch::pending(turn)` / `work::dispatch::stopped(turn)`，或 `outcome_unknown(&c, turn.work_execution.as_deref())?` 为真（**无论正式工作或 solo-owner 自动直做 `automated` 均适用**），或当前已有非自动正式工作（`has_work && !automated`，此时 `offered()` 已包含全部实时授权工具），则直接返回 `defs`、**一律不追加任何待认领工具**。
     - 仅当 `!has_work || automated`（且上述跳过条件全为假）时：
       - 复用 `work/surface.rs` 中同一套 `model::Config::load`（含 `toolsSubset`）、`mcp::bindings()`、`live_capability_key()` 与 `is_control_tool()` 规则，按 `self.catalog` 稳定顺序遍历未在 `defs` 中的条目；
       - **严格过滤**：跳过所有控制工具（非群主绝不暴露 `group_route`）；跳过未通过 `live_capability_key(name, &self.cfg, &live, &bindings)` 校验的条目（未勾选工具、模板已撤销工具、被 `toolsSubset` 排除的工具、以及 MCP 绑定已变更/失效的工具一律不暴露）；宿主无条件注入到 `live.names` 的 `load_skill`（`model.rs:415-417`）沿用 `live_capability_key()` 零特例口径随同待认领前缀宣告；
       - **描述前缀规范化**：对通过校验的待认领应用工具，克隆条目并依次剥离全部既有权限前缀（`【需先通过 group_work(claim) 认领工单授权】`、`【需当前任务授权】`、`【免认领】`、`【本群可见附件直读免认领，本机路径和其他服务需任务授权】`），再统一前置 `【需先通过 group_work(claim) 认领工单授权】`，杜绝双前缀叠加，随后追加到 `defs` 返回给 `tools/list`。
  3. **保留 D2 的全部 SSE 与 `listChanged` 能力**：`group_work(claim|release|complete|withdraw)`、`automatic_work` 与 `closing` 变化时 `refresh_tools()` 仍按实时 `offered()` 变化更新 `offered_turn` 并推送 `notifications/tools/list_changed`，支持轮中重拉的客户端可同步更新工具描述状态，不支持轮中重拉的客户端（如 `codex-cli 0.180.0-alpha.5.1`）在 `group_work(claim)` 后同一轮即可零重连直接调用 `write_file`/`edit_file`/`run_command`。
  4. **既有单测同步与新增负向边界测试**：
     - `rust/core-host/src/native/chat/external/bridge/sse_tests.rs`：
       - 更新 `mcp_http_claim_relist_call_release_and_disconnect_over_worker_pipe`：验证未认领前 `tools/list` 已宣告模板勾选工具且带 `【需先通过 group_work(claim) 认领工单授权】` 前缀、未勾选工具（如 `web_fetch`）绝不出现、认领前 `tools/call` 返回 `execution_permission_required`、`group_work(claim)` 后**不重拉 `tools/list`**即可同轮直接执行 `write_file`/`get_current_time`（同时 SSE 仍收到 `TOOLS_CHANGED`）、`release`/`complete`/`withdraw` 后再次硬拒绝 `execution_permission_required` 且 `tools/list` 恢复待认领前缀；
       - 更新 `automatic_work_exposes_job_output_and_refreshes_the_execution`：验证初始 `tools/list` 已含带待认领前缀的 `job_output` 且直接调用返 `execution_permission_required`；调用 `get_current_time` 触发自动工作后推送 `TOOLS_CHANGED`、`offered_turn.work_execution.is_some()` 为真，重拉 `tools/list` 时 `job_output` 移除待认领前缀且可调用；
       - 新增回归测试验证 `outcome_unknown` 态下（含正式工作与 `automated`）受限工具绝不被 `append_deferred_external_tools` 重新追加回 `tools/list`。
     - `rust/core-host/src/native/chat/external/bridge.rs`：`catalog_access_follows_policy_binding_and_bridge` 验证绑定失效的 `mcp__demo__read` 仍不出现在 `tools/list`，而模板已勾选但取消豁免的 `read_file` 在 `tools/list` 带规范单前缀 `【需先通过 group_work(claim) 认领工单授权】`（无双前缀残留）且未认领调用返回 `execution_permission_required`；`video_generation_on_external_bridge_uses_lease_and_member_identity` 保持模板清空后 `generate_video` 立即从 `tools/list` 消失且被拒绝；
     - `rust/core-host/src/native/chat/external/acp_tests.rs`：更新 `acp_role_catalog_and_submission_replay` 的组内 `tools/list` 断言为 `catalog ∩ template ∩ toolsSubset` ∪ `{"load_skill"}` ∪ 角色控制工具（含验证非群主无 `group_route` 且未认领调用受限工具被拒）。

### D5. 纯 CLI 新建模板入口（`workspace.show` / `workspace.inspect` `templateEditor` `action="create"`）

- **方案**：
  1. **Rust 核心校验与帮助文档（`rust/core-host/src/native/workspace.rs`、`rust/core-host/src/bin/aliasagent/methods.json`）**：
     - 抽取 `TEMPLATE_EDITOR_FIELDS` 常量，在 `workspace.rs::validate()` 中为 `target == "templateEditor" && p["action"] == "create"` 设独立前置分支：
       - 严禁传入 `id` 或 `modelId`；非 `action == "create"` 分支同样禁止传入 `provider`；
       - `workspace.inspect` 仅接受恰好 2 键 `{ "target": "templateEditor", "action": "create" }`；
       - `workspace.show` 仅接受白名单键 `{ "target", "action", "provider"?, "focus"? }`，其中可选 `focus` 必须属于 `TEMPLATE_EDITOR_FIELDS`（含 `toolSearch`），可选 `provider` 须与 `templates::list` 同源校验：
         - 若为配置中 `providers` 的键，须同时满足其 `kind` 属于 `"" | "codex" | "antigravity"`；
         - 若为 `@local/codex`，须满足本机检测到可用 Codex（`providers::codex_path().is_some()`）或已有模板引用 `@local/codex`；
         - 若为 `@local/antigravity`，须满足本机检测到可用 Antigravity（`acp::path().is_some()`）或已有模板引用 `@local/antigravity`；否则明确拒绝，杜绝静默回退假通过。
     - 在 `workspace.rs::editor()` 的移动端过滤中将 `p["action"] == "create" && p["target"] == "templateEditor"` 同 `close` 一并排除于配对移动端之外（与 `rpc.rs::check_mobile` 形成双防线）；
     - 在 `rust/core-host/src/bin/aliasagent/methods.json` 同步更新 `workspace.show.parameters`（新增 `provider`、更新 `action` 与 `id` 说明）与 `workspace.inspect.parameters`（新增 `action` 说明、更新 `id` 说明），保持 `public_parameters_v1.json` 既有键零删减，并在 `tests.rs::workspace_editor_catalog` 补充断言。
  2. **Web 工作区协议与模板页状态机（`web/src/workspaceEditor.ts`、`web/src/protocol.ts`、`web/src/components/TemplatesPage.tsx`）**：
     - `web/src/workspaceEditor.ts`：扩展 `EditorTarget`、`isEditor()` 与 `matches()`；在 `isEditor()` 中将 `p.target === 'templateEditor' && p.action === 'create'` 分支置于通用必填 `id` 校验之前，严格白名单校验仅允许 `['target', 'action', 'provider', 'focus']`（禁止 `id`/`modelId`），`provider` 若存在须为非空字符串，`focus` 若存在须在 `fields.templateEditor` 内；`matches()` 在 `action === 'create'` 时匹配 `root.dataset.workspaceEditor === 'templateEditor' && !root.dataset.workspaceId && !root.dataset.workspaceDerive`（避免把派生表单误判为新建表单）；
     - `web/src/protocol.ts`：`workspace.inspect` 的前端守卫同步拒绝 `'provider' in params.editor`；
     - `web/src/components/TemplatesPage.tsx`：
       - 在 `<section>` 增加 `data-workspace-derive={deriveSource ? 'true' : undefined}`；
       - 在处理 `editorRequest` 的 `useEffect`（依赖数组同步包含 `providers`、`targets`、`defaultTools`）中新增 `destination.action === 'create'` 分支：
         - 当 `destination.provider` 已指定但不在 `providers` 中时，**绝不静默回退到 `providers[0]`**，直接 `editorRequest.done()` 放弃打开，使 `workspace.inspect` 如实返回 `matched: false`；仅省略 `destination.provider` 时默认取 `providers[0]`；
         - 若当前已处于非派生新建表单（`form && form.originalName === null && !deriveSource`）且 provider 匹配（或未指定 `destination.provider`），无论表单是否已脏，均不覆盖草稿，仅执行 `focusEditor(destination)` 并 `editorRequest.done()`；
         - 否则若 `!dirty.current && !busy` 且目标 provider 有效：若 `showLibrary` 为真先关闭素材库（`setShowLibrary(false)`），随后执行完整干净重置（`formStart.current = false`、`setError(null)`、`setAvatarDraft(undefined)`、`resetPeerNotes()`、`setToolsEdited(false)`、`setDeriveSource(undefined)`、`setComposition(undefined)`、`setShowComposition(false)`、`setFormVersion(v => v + 1)`、`setForm({ ...EMPTY_FORM, provider: desiredProvider, tools: recommendedTools(desiredProvider) })`）并返回，待下一渲染周期自动完成 `focusEditor(destination)` 与 `editorRequest.done()`；存在未保存脏草稿时绝不覆盖。
  3. **单测覆盖**：`rust/core-host/src/native/workspace.rs` 与 `tests.rs::workspace_editor_catalog` 覆盖 `templateEditor` `action="create"` 正反向校验（已配置 provider、本地 `@local/codex` 可用/不可用、非法 `kind`、多余 `id`/`modelId`、非 create 带 `provider`、`inspect` 带 `provider`、移动端排除）；`web/src/components/TemplatesPage.test.tsx` 与 `web/src/workspaceEditor.test.ts`（或现有测试文件）覆盖纯 CLI 打开 `@local/codex` 新建表单、未安装指定 provider 不静默回退、从 `showLibrary` / 干净编辑表单切换无误判脏态、派生表单不被 `inspect(action="create")` 误匹配、脏草稿保护及 `focus: "toolSearch"` 聚焦展开。

## 交互与分层视角

- **普通用户看到什么**：
  - 并发群里成员在后台跑任务时，直接发消息无需 `@群主`，群主立刻回复或派发其他空闲成员；界面顶部/侧栏同时展示仍在跑的旧成员与新响应的群主。
  - 新建 Codex / Antigravity 模板时默认已勾选读写与命令工具，且说明准确解释群聊只读沙箱与桥接工具的关系。
- **Agent 怎样协作**：
  - 群主收到新消息立即决策（答疑、追加约束、撤回/调整工单、或派发给其他空闲成员），互不等待；同一在途成员若被新路由选中则按租约自动排队衔接；同一请求内同波次成员未全部结束前仍守住 wave 屏障。
  - 外部成员轮初通过静态 `tools/list` 获知模板配置允许的工具及待认领提示；认领前与撤权后由服务端 `invoke()` 硬拦截；调用 `group_work(claim)` 后同一轮内零重连直接执行新解锁工具，同时桥端通过 `GET /mcp/codex` SSE 推送 `notifications/tools/list_changed` 通知支持实时刷新的客户端更新状态。
- **开发者在哪里查证**：
  - 调度租约与并发轨迹：`group.task.get`、`group.view`、`dev-group status` 与 `group_execution_tests.rs`。
  - MCP 桥 SSE 与 `listChanged` 推送：`resources.rs` / `bridge.rs` 协议单测、原群私有工具调用记录（`message.query` 指定 `privateMemberId`）与核心日志。

## Risks / Trade-offs

- **[Risk] 已安装版本的 Codex CLI / ACP 客户端不消费轮中 `notifications/tools/list_changed`** → Mitigation：采用方案 A，轮初 `tools/list` 按成员实时模板 + `toolsSubset` + 活跃 MCP 绑定静态宣告配置允许的工具并标注待认领前缀，服务端 `invoke()` 100% 硬鉴权；由此无论客户端是否消费 `listChanged`，认领后同一轮均可零重连直接执行，同时未认领前与释放后仍被服务端严格拦截。
- **[Risk] 方案 A 若实现不慎可能错误暴露未勾选工具、失效 MCP 绑定或非群主 `group_route`** → Mitigation：强制复用 `work/surface.rs` 同一套 `live_capability_key()` 与 `is_control_tool()` 过滤，跳过 `closing`、`dispatch` 挂起/终止及 `outcome_unknown` 态，并由 `sse_tests.rs`、`bridge.rs` 与 `acp_tests.rs` 显式断言上述全部负向边界。
- **[Risk] SSE 长连接并发时耗尽 `ACTIVE` 或 `CONTROL_QUEUE` 导致常规请求被误杀** → Mitigation：`CONTROL_QUEUE` 扩容至 `(ACTIVE + SSE_STREAMS) * (CREDITS + 2) = 192`；在 `exchange()` 中申请 `SSE_STREAMS` 许可后再释放 `ACTIVE` 槽；新增并发满载与断连清理单测验证常规 `POST` 不受阻。
- **[Risk] 放开并发群空闲群主后，新请求群主与旧请求在途成员并发交互** → Mitigation：保留同请求 `wave_pending`、单成员 `busy.contains(member)` 非重入、成员起跑视图快照与同工作区 `write_file`/`edit_file` 串行写锁不变。

## 验证策略

- **单元测试 / 协议回归（自动化）**：
  - `rust/core-host/src/group_execution_tests.rs`：保留 `handoff_parallel_claim_keeps_inflight_targets_in_the_owner_barrier` 零修改通过；更新 `delayed_owner_routes_its_own_request_and_preserves_a_later_forced_dispatch`；新增并发群空闲群主直接答复、并行派发第三成员、同成员非重入排队、`Routing::Waiting`/`Unplanned` FIFO 与 `parallel = false` 串行回归用例。
  - `rust/core-host/src/resources.rs`、`rust/core-host/src/native/chat/external/bridge.rs`、`bridge/sse_tests.rs` & `acp_tests.rs`：覆盖 `initialize` `listChanged: true` + 非敏感 `mcp-session-id`、`GET /mcp/codex` 跨 15s 心跳不误杀并实时收到 `notifications/tools/list_changed`、`RecvError::Lagged` 合并补发、方案 A 静态 `tools/list`（含待认领单前缀规范化、未勾选/撤销/失效 MCP 绑定/非群主 `group_route`/`outcome_unknown` 均不泄露、认领前硬拒、认领后不重拉同轮直接执行、`release`/`withdraw`/`complete` 与外部替换句柄硬拒、`automatic_work` 刷新）、满载 SSE 槽返回 `503` 不崩核、客户端断连与 `Guard::drop` 立即释放任务与槽位。
  - `rust/core-host/src/native/store/tests.rs`、`rust/core-host/src/native/workspace.rs`、`web/src/components/TemplatesPage.test.tsx` & `web/src/workspaceEditor.test.ts`：验证外部执行目标 `recommendedTools` 包含读写/命令工具、切换目标刷新逻辑保持覆盖、`TemplateToolLibrary` 显示更新后文案，以及纯 CLI `workspace.show`/`workspace.inspect` `templateEditor` `action="create"` 正反向校验、无静默回退、派生表单隔离与脏草稿保护。
- **唯一开发版真实验收（`%USERPROFILE%\.aliasagent-dev`，复用真实网关与已登录 Codex，绝不触发登录弹窗）**：
  - **路径 A（并发群空闲群主实时响应）**：纯 CLI 在 `parallelEnabled: true, reactionsEnabled: true` 真实网关（`deepseek/deepseek-flash`）多人群先派发耗时多步工具任务给成员 A；趁 `dev-group status` 确认成员 A 仍在途且群主空闲时发送不带 `@群主` 的普通用户消息，通过原群真实上下文与租约时序证明空闲群主在成员 A 完成前立即响应回复且成员 A 正常完成不中断；采集真实可见窗口非交互截图（`ALERTS=0`）。
  - **路径 B（外部模板推荐工具 GUI + 已登录 Codex 方案 A 同轮认领即执行实测）**：核对 `template.list` 与通过纯 CLI `workspace.show { target: "templateEditor", action: "create", provider: "@local/codex", focus: "toolSearch" }` 在唯一可见开发版窗口打开的新建外部模板页非交互截图（默认勾选全部推荐编码工具 + 更新后说明文案）；经 `codex.auth.status` 确认 `signedIn`（否则记受阻待验、绝不弹登录框），在真实多人群让初始空闲（无活跃工单）的 Codex 成员在同一 `stepId` / 同一轮内完成 `group_work(claim)` 后直接执行 `run_command`（如 `git rev-parse --short HEAD`）返回真实结果，核对原群真实上下文（`group.view` + `message.query(privateMemberId=...)` + `group.chain`）与 `desktop.alert = 0`。
