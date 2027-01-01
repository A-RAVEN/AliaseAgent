## ADDED Requirements

### Requirement: 父群正常交棒期间保持在途隔离子群委托存活

当统筹群（或任意父群）成员在持有活跃父工单（`group_work.state = 'active'`）的执行步内向子群发起跨群委托（`delegations.operation = 'send'` 且 `status IN ('accepted', 'running')`）后，若该执行步因正常交棒其他本群成员而结束（`work_grants.ended = 'step_ended'`），或该成员随后在同一次认领（同 `claim_seq`）下经 `continueWork`/`continueWorks` 续签同一父工单，且参与关系未被撤销（`external_participants.revoked IS NULL`）、原授权与当前授权均 `same_instance = 1` 且无异常中止或清理阻塞、父工单仍为 `active`、且父群本次发送任务（`group_tasks`）仍处于 `accepted` 或 `running` 状态，系统 SHALL 保持在途子群委托继续执行，MUST NOT 因单步 `usable_work_grants` 回收或同认领续签更换执行号而提前取消并发子群。若发生参与撤销、成员变更/移除（`same_instance = 0`）、父工单脱离 `active` 或释放重领（新 `claim_seq`）、父授权异常终止（`ended <> 'step_ended'`，含取消或核心重启）或父群任务脱离 `accepted`/`running`，系统 MUST 立即终止在途子群委托。

#### Scenario: 统筹群主交棒审查员先审子群 A 或续签父工单合并子群 A 时，仍在执行的子群 B 持续存活不被取消

- **WHEN** 统筹群主在持有活跃父工单 `W1` 的同一步内并行向子群 A 与子群 B 发起委托，子群 A 先交付后群主正常交棒给审查员（`work_grants.ended = 'step_ended'`）并随后经 `continueWork` 同认领续签 `W1`（新执行号、同 `claim_seq`），随后分别测试父工单释放/完成、释放后重领、成员变更（`same_instance = 0`）、参与撤销、父授权异常结束与父群任务结束六种终止情形
- **THEN** 正常交棒及同认领续签期间子群 B 的委托持续存活并可继续完成交付；上述六种异常或终态情形触发时，子群委托均被及时判定为不可继续并中止。
