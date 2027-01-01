## ADDED Requirements

### Requirement: 同父群只读成员按委托 `requestId` 定向读取子群交付

系统 SHALL 在 `group_external_read(groupId, requestId)` 的只读路径中，对持有目标子群有效未撤销 `read` 参与权限的调用方放行两类 `requestId` 查询：① 该委托由调用方本人（`d.participant = caller.id`）发起；② 调用方为群成员参与者（`caller.source <> '@caller'`），且该委托指向同一目标子群（`d.target = groupId`）并由**同一父群**内未撤销的参与者（`d.source = caller.source` 且发起方 `external_participants.revoked IS NULL`）发起。查询结果 MUST 继续严格遵守调用方的 `historyAfterSeq` 与公开可见性边界，且 MUST NOT 向无 `delegate` 权限或非子群外部群主的只读成员暴露工单管理列表或授予验收权。跨父群、独立调用者（`@caller`）之间、无有效 `read` 权限、或发起方/调用方已撤销的请求 MUST 返回 `invalid_reference` 或权限拒绝。

#### Scenario: 统筹群只读审查员按统筹群主的委托 `requestId` 读取子群公开交付

- **WHEN** 统筹群主向已开启隔离的同父群子群派发委托并获得 `requestId`，同父群持有只读参与权限的审查员调用 `group_external_read(groupId=<子群ID>, requestId=<委托requestId>)`；另由无权限成员、跨父群成员、独立 `@caller` 参与者或已撤销参与者以同一 `requestId` 调用
- **THEN** 同父群只读审查员成功获得该委托的 `status` 与对应公开交付消息（`work` 数组仍为空、不暴露私有过程与授权前消息）；跨父群、独立 `@caller`、无 `read` 权限及已撤销调用方均被拒绝（`invalid_reference` / `permission_denied` / `participant_unavailable`）。
