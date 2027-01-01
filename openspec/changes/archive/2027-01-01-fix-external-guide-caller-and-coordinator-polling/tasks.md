## 1. 5.1 外部指南调用者身份补全

- [x] 1.1 `[委派 AliasAgent 开发群]` 修改 `rust/core-host/src/external_guide.rs`：在第 1 节使用既有 `{cmd}` 前缀补全 `{cmd} call caller.list --empty` / `ALIASAGENT_CALLER` 说明以及 `dev-group open`/`delegate-wait`/`wait`/`resume` 的 `--caller-id <callerId>` 示例，更新并扩展 `external_guide` 单元测试。

## 2. 5.2 程序层调度改造：SQLite 驱动在途跨群委托休眠、唤醒、撤权收敛与外部桥提醒注入

- [x] 2.1 `[委派 AliasAgent 开发群]` 修改 `rust/core-host/src/native/chat/group.rs` 与 `rust/core-host/src/group_execution.rs`：
  - 复用 `group.rs:1445-1449` 缺省发送标识补齐方式，确保省略 `clientSendId` 的 `group.send` 具备稳定发送标识写入 `group_tasks`；
  - `pending_work()` 通过 `delegations d JOIN work_grants g ON g.execution = d.execution`（`d.source = ?1 AND d.operation = 'send'`）从 SQLite 派生独立 `delegationsRunning`（`d.status IN ('accepted','running')`）与 `delegationsReady`（保留既有 `PENDING` 语义兼容在途 `delivery` 与终态 `result`，附原 `(work, scope, runner, claim_seq)`）；
  - `group_execution.rs` 在 `!request.stopped && !request.capped && !request.serial_failed && request.rounds < request.admission.max_rounds` 守卫下支持委托休眠与唤醒，遵循 `wave_pending()`、成员忙碌判断、`new_wave()` 完整清理与 `charge()` 计费规则（不覆盖上一波未完成派工）；
  - 子委托终态提交后在 `group.rs::settle()` 中通过 `source` 驱动对应活跃父链重算等待状态（即使撤权未产生提醒也立即收敛，绝不永挂或重授权）；`wake_member()` 在 `chain.run.is_some()` 时驱动 `chain.advance(core, sid).await`；
  - `group.rs::launch()` 对携带委托唤醒/提醒的步按 `d.execution → work_grants` 精确校验原工单/负责人/`claim_seq`，以经权限确认的群主 ID 作为 `work::link` 的 `actor` 并经 `Attempt::resume_work()` + `work::resume()` 完成续签（绝不误接管其他工作）。
- [x] 2.2 `[委派 AliasAgent 开发群]` 修改 `rust/core-host/src/native/chat/external/bridge.rs`：在 `dispatch_once()` 的 `if entered_closing` 之后（仅 `!entered_closing && result["isError"] != true && self.turn.member().is_some()`），调用 `participation::take(&self.turn)` 追加跨群私有提醒到 `result["content"]` 末尾；补充 Rust 单元测试覆盖实时带回、`entered_closing` 不误消费、已被 `group_external_read` 消费不重复、他员隔离与 `content[0]` 完整。
- [x] 2.3 `[委派 AliasAgent 开发群]` 修改 `rust/core-host/src/native/chat.rs`、`rust/core-host/src/native/chat/cross.rs`、`rust/core-host/src/native/tool_definitions.json`、`rust/core-host/src/native/store/templates.rs`：`group_external_read` 仅在 `status IN ('accepted','running') && d.participant == a["id"]` 写入 `autoWakeOnTerminal: true`，通过 `Turn` 共享 `Arc<Mutex<...>>` 对同一步内同未变化在途 `(groupId, requestId)` 第 2+ 次零等待调用执行基于真实状态/消息/工作版本比对的 `1500ms` 短等待并在仍未变化时写入 `unchanged: true`（均在 `cross.rs:514` 保存续读回执之前写入）；删除 `group_external_send` 主动轮询诱导并精简 `coordinator-owner` 预设说明。
- [x] 2.4 `[委派 AliasAgent 开发群]` 补齐 Rust 核心单元与集成测试：双并行子群派发→父任务休眠不结算（含省略 `clientSendId` 场景）→子群 A 先终态自动唤醒精确续签并路由审查员→子群 B 在忙碌期终态不覆盖上一波且二次路由同一审查员→全部结清父任务自然结算；撤权后休眠父任务立即收敛不永挂；取消休眠父任务立即结算且令子群失权；轮次耗尽按 `round_cap` 结算；非群主委托人精确续签不报 `work_role_denied`；原委托人 vs 同父群只读审查员区分及 1500ms 状态比对抑制验证。

## 3. 真实用户路径验收与收尾（由主 Agent 统一串行合并回归手册与开发版验收）

- [x] 3.1 `[主 Agent 直做]` 先统一同步 `Docs/Regression/`（`python scripts/sync_regression_cases.py`），再运行全量离线门禁（Rust 6-crate `-D warnings` 全测、`openspec validate --strict`、`sync_regression_cases.py --check`、`check_native_sources.py`），确认 C++/Web 零改动。
- [x] 3.2 `[主 Agent 直做]` 原地更新唯一开发版（`16706`、`%USERPROFILE%\.aliasagent-dev`）完成真实用户路径验收并留存非交互实窗截图（`desktop.alert = 0`）：
  - 运行新 `aliasagent --profile dev guide external-agent` 核实输出示例以对应 `{cmd}` 完整包含 `caller.list` / `ALIASAGENT_CALLER` 与 `--caller-id`；
  - 在唯一开发版启动真实统筹群并行派发 2 个 Worktree 子群，按证据入口分工核实（`message.query(privateMemberId)` 核对私有工具调用与返回的 `autoWakeOnTerminal`/`unchanged` 及提醒追加、`group.task.get` 核对步骤与休眠/唤醒状态、`group.work.get` 核对 `execution` 与 `claimSeq` 续签、`group.view` 仅用于普通网关成员，不拿外部 Codex `group.view` 冒充外部请求快照），确认父任务休眠等待保子群授权有效、终态自动唤醒并在全部完成后自然结算。
- [x] 3.3 `[主 Agent 直做]` 派未参与实施的子 Agent 独立复审最终交付、原始上下文与实窗证据后归档，并在发布上线后关闭 GitHub Issue #5。
