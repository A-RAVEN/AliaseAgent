## ADDED Requirements

### Requirement: 在途跨群委托一等休眠等待、自动唤醒、撤权收敛与在途外部提醒注入

群聊调度器（`group.rs` 与 `group_execution.rs`）SHALL 基于 SQLite 持久化事实将活跃未结算父请求名下 `delegations.operation = 'send' AND delegations.status IN ('accepted','running')` 的在途跨群委托纳入独立休眠等待集（`delegationsRunning`），并按既有 `PENDING` 语义派生 `delegationsReady`（兼容在途 `delivery` 提醒与终态 `result` 而不误将运行期委托判终态）：
1. 正常 `group.send` 省略 `clientSendId` 时 SHALL 补齐稳定发送标识写入 `group_tasks`，防止 `d.source_send IS NULL` 导致父成员交棒休眠后子群失权；
2. 当统筹群主派发并行子群并结束当前步释放发言权时，在 `!request.stopped && !request.capped && !request.serial_failed && request.rounds < request.admission.max_rounds` 条件下父任务 MUST 保持 `running` 休眠状态（释放发言权、不消耗模型轮次、保持 `delegation_still_authorized()` 有效）；用户取消或轮次耗尽时 MUST 立即退出休眠并按原状态结算；
3. 子委托终态提交后，即使参与关系已被撤销而未产生 `participation_events`，系统 SHALL 通知活跃父链重算等待状态以自然收敛结算（绝不永挂、绝不重新授权已撤权成员）；
4. 委托唤醒遵循 `wave_pending()`、成员忙碌判断、`new_wave()` 完整清理与 `charge()` 计费规则（不覆盖上一波未完成派工）；唤醒步精确绑定触发提醒的 `d.execution → work_grants` 原 `(work, scope, runner, claim_seq)`，以经权限确认的群主 ID 作为 `work::link` 的 `actor` 并经 `Attempt::resume_work()`/`work::resume()` 自动续签同 `claim_seq` 活跃父工单（绝不误接管其他工作）；
5. 外部执行器在 `external/bridge.rs` `dispatch_once()` 的 `if entered_closing` 之后，仅在 `!entered_closing && result["isError"] != true && turn.member().is_some()` 时调用 `participation::take` 追加跨群私有提醒至 `result["content"]` 末尾；
6. `group_external_read` 仅在 `status IN ('accepted','running') && d.participant == a["id"]` 返回 `autoWakeOnTerminal: true`，对单步内同未变化在途 `(groupId, requestId)` 的第 2+ 次零等待调用执行基于真实状态/消息/工作版本比对的 `1500ms` 短等待并在仍未变化时写入 `unchanged: true`（均在保存续读回执前写入），同步清除 `tool_definitions.json` 与 `coordinator-owner` 预设的轮询诱导。

#### Scenario: 统筹群主派发两个并行子群后休眠、终态自动唤醒并二次路由同一审查员

- **WHEN** 统筹群主通过 `group_external_send` 并行派发两个 Worktree 子群后结束当前步，随后子群 A、子群 B 先后完成委托
- **THEN** 父任务在途期间休眠保持 `running` 且两子群授权持续有效；子群 A 终态时调度器以 `mode: "owner"` 新波次并精确续签原工单同 `claim_seq` 唤醒群主路由给审查员与合并，子群 B 终态时不覆盖未完成派工并在可切换波次时再次唤醒群主二次路由给同一审查员，全部结清后父任务自然结算

#### Scenario: 休眠期间取消父任务或撤销参与权限均无死锁永挂

- **WHEN** 父任务正休眠等待在途跨群委托时，用户取消父任务或撤销该成员的跨群参与权限
- **THEN** 取消父任务立即退出休眠并结算为 `cancelled`、触发子群终止；撤销参与权限使子群终止后活跃父链收到重算信号并自然收敛结算，绝不永久休眠或重新授权
