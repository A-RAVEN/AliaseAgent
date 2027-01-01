## Why

GitHub Issue #5 暴露了 `1.9.2` 外部 Agent 使用统筹群多 Worktree 并行协作时的两项真实问题（均已对照源码核实）：
1. **5.1 · `guide external-agent` 示例缺少 `--caller-id`**：[external_guide.rs](../../../rust/core-host/src/external_guide.rs) 第 1 节给出的 `dev-group open`、`delegate-wait`、`wait`、`resume` 示例未包含 `--caller-id`（或 `ALIASAGENT_CALLER`），导致外部 Agent 首次照抄命令时 `open` 生成 `callerId: null`、紧接着 `delegate-wait` 以退出码 `2` 失败；
2. **5.2 · 调度层缺少在途跨群委托休眠等待 + 外部桥执行期不注入提醒，逼迫统筹群主单轮高频轮询**：
   - **调度层根因**：[group.rs](../../../rust/core-host/src/native/chat/group.rs#L775-L801) 的 `pending_work()` 只把后台命令与视频作业纳入 [group_execution.rs](../../../rust/core-host/src/group_execution.rs#L568-L575) 的休眠等待集，遗漏了 `delegations` 表中 `operation = 'send' AND status IN ('accepted','running')` 的在途跨群委托；`wake_member()`（`group.rs:5178`）在 `chain.run.is_some()` 时直接返回；且 `group.send` 省略 `clientSendId` 时 `d.source_send` 为 `NULL` 会令交棒后的在途子群失去 `group_tasks` 存活匹配；
   - **外部执行桥根因**：`model.rs:2362-2365` 仅在 `external::execute` 启动前取一次 `participation::take`，运行期间（`external/bridge.rs`）新到达的子群完成/失败提醒不会注入当前外部轮次；
   - **工具诱导偏差**：`tool_definitions.json:230`（`group_external_send`）主动引导「随后用 `group_external_read` 获取结果」，且 `group_external_read` 对同一未变化在途请求零等待重复调用缺少程序级反空刷抑制。

## What Changes

- **5.1 · 补全 `guide external-agent` 调用者身份指引**：更新 `rust/core-host/src/external_guide.rs` 第 1 节，使用 `{cmd}` 保持实例选择补全 `{cmd} call caller.list --empty` / `ALIASAGENT_CALLER` 说明以及 `dev-group open`/`delegate-wait`/`wait`/`resume` 的 `--caller-id <callerId>` 示例。
- **5.2-A · 程序层调度改造：SQLite 驱动的在途跨群委托休眠等待、自动唤醒与撤权收敛**：
  - 复用 `group.rs:1445-1449` 缺省发送标识补齐方式，确保省略 `clientSendId` 的正常 `group.send` 具备稳定发送标识，不因 `d.source_send IS NULL` 导致休眠期子群失权；
  - 在 `group.rs::pending_work()` 通过 `delegations d JOIN work_grants g ON g.execution = d.execution`（`d.source = ?1 AND d.operation = 'send'`）直接从 SQLite 派生独立 `delegationsRunning`（`d.status IN ('accepted','running')`）与 `delegationsReady`（保留现有 `PENDING` 语义，兼容在途 `delivery` 与终态 `result` 而不误将运行期委托判终态）；
  - `group_execution.rs` 在 `!request.stopped && !request.capped && !request.serial_failed` 且核对实际剩余轮次（`rounds < max_rounds`，不单靠 `capped` 标志）的守卫下支持委托休眠等待与唤醒（遵循 `wave_pending()`、成员忙碌判断与 `new_wave()` 清理规则，绝不覆盖上一波未完成派工）；
  - **撤权收敛防永挂**：子委托终态在 `group.rs::settle()` 提交后，即使参与关系已被撤销而未产生 `participation_events`，也驱动对应活跃父链重算一次等待状态以自然收敛结算（绝不重新授权已撤权成员）；
  - **精确绑定原委托的自动续签**：唤醒步（含已有普通群主候选消费同一委托提醒时）从 `d.execution → work_grants` 精确校验原 `(work, scope, member, claim_seq)`，使用经权限确认的群主身份作为 `work::link` 的 `actor`、保持原 `runner` 并经 `Attempt::resume_work()` + `work::resume()` 完成续签（绝不误接管其他工作）。
- **5.2-B · 外部执行桥在途提醒实时注入**：在 `external/bridge.rs` `dispatch_once()` 的 `if entered_closing` 之后（仅 `!entered_closing && result["isError"] != true && self.turn.member().is_some()`）调用 `participation::take(&self.turn)` 追加跨群提醒到 `result["content"]` 末尾。
- **5.2-C · 工具反空刷与描述对齐**：`group_external_read` 仅对原委托人本人（`status IN ('accepted','running') && d.participant == a["id"]`）返回 `autoWakeOnTerminal: true`；对单步内针对同一未变化在途 `(groupId, requestId)` 的第 2+ 次零等待调用执行基于真实状态/消息/工作版本比对的 `1500ms` 短等待并在仍未变化时返回 `unchanged: true`（在保存续读回执之前写入返回值）；同步清除 `tool_definitions.json:230` 过时轮询诱导并精简 `coordinator-owner` 预设说明。

## Capabilities

### New Capabilities

- 无。

### Modified Capabilities

- `agent-management-cli`：`external.guide` / `guide external-agent` 标准开发群示例补全 `--caller-id` 与 `ALIASAGENT_CALLER` / `{cmd} call caller.list --empty` 首次身份说明。
- `coordinator-group-workspace-workflow`：在途跨群委托（`operation='send'`, `status IN ('accepted','running')`）纳入父任务一等休眠等待与自动唤醒（含撤权收敛、缺省 `clientSendId` 补齐、剩余轮次检查、`wave_pending` 守卫与精确原工单同 `claim_seq` 续签），外部执行桥在途注入提醒，工具层执行基于状态比对的 1500ms 重复零等待抑制并清除轮询诱导。

## Impact

- **Rust**：`rust/core-host/src/external_guide.rs`、`rust/core-host/src/group_execution.rs`、`rust/core-host/src/native/chat.rs`、`rust/core-host/src/native/chat/{group.rs,cross.rs,participation.rs,external/bridge.rs}`、`rust/core-host/src/native/store/templates.rs`、`rust/core-host/src/native/tool_definitions.json`。
- **C++ / Web**：零修改。
- **与 Issue #4 并行边界**：生产源码清单零交集，可并行编码实施；`Docs/Regression/specs.md` 同步与唯一开发版构建验收由主 Agent 统一串行合并处理。
