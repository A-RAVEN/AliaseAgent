## ADDED Requirements

### Requirement: 父群单步失败在仍有活跃子群委托时保持委托休眠，并在子群结算时按原委托人定向恢复

当统筹父群存在至少一个活跃中的子群委托（`has_delegations_running == true`）且父任务未被显式取消/停止或达到最大轮次上限（`!stopped && !capped && rounds < max_rounds`）时，父群某一次步骤（含群主路由步或串行成员步）发生未恢复失败 MUST 保留原步骤失败记录并令父群继续维持 `delegation_sleep`（保持 `group_tasks.status = 'running'`），不得立即结算父任务为 `failed` 从而导致 250ms 监督器级联取消正在正常运行的兄弟子群；当在途子群（含最后一个子群，此时在途集合已变空但 `delegations_ready` 非空）结算产生合法待处理委托提醒时，`Group::next_with_work` 既有委托派发分支 SHALL 解除先前的 `Routing::Failed`/`serial_failed` 阻塞并严格按原委托成员 `wake.member` 定向恢复派发（群主委托用 `owner` 模式，普通成员委托用 `reaction` 模式）。用户显式取消/停止、达到轮次上限或全部子群已结束且无合法待处理委托提醒时，父任务仍按既有规则立即结算并终止关联委托。

#### Scenario: 父群单步异常后健康兄弟子群继续跑完，最后一个子群结算时按原委托人恢复派发

- **WHEN** 父统筹群并行派发子群 A 与子群 B，子群 A 先完成后父群主处理步（或串行成员步）发生单步失败，此时子群 B 仍在正常运行，随后子群 B 作为最后一个子群完成结算（`delegationsRunning` 为空、`delegationsReady` 非空）
- **THEN** 父群在子群 B 运行期间保持 `running` 委托休眠态，子群 B 不被 `cross::supervise` 级联取消；子群 B 结算后 `next_with_work` 解除失败阻塞并按原委托成员定向恢复派发完成收尾；若用户显式取消父群，则子群 B 仍被立即取消
