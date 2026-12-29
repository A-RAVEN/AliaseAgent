## ADDED Requirements

### Requirement: 独立调用者建群与自建群归档须经显式最小授权

登记独立调用者（`caller.register`）MUST 继续保持零默认权限（`canCreateGroup=false`、`canArchiveOwnGroup=false`、空工作区白名单、空模板白名单、默认活跃自建群上限 `20`）。系统 SHALL 仅在本机管理入口（`device.is_none()`）提供 `caller.policy.set` 由用户显式授予或部分更新未撤销调用者的建群权、归档自建群权、允许工作区白名单（已存在目录的规范路径）、允许模板白名单（当前配置中存在的模板名）与活跃自建群上限（`1..=200`；省略字段保留现有策略值，显式传空数组清空对应白名单，允许下调配额低于当前活跃数且仅阻断新建不自动归档已有群），并在 `caller.list` 返回每个调用者的策略及当前 `activeOwnedGroups`。对不存在或已撤销的 `callerId` 调用 `caller.policy.set` MUST 被拒绝。

#### Scenario: 新登记调用者默认禁止发现模板、建群与归档
- **WHEN** 管理者通过 `caller.register` 登记一名新调用者且未调用 `caller.policy.set`
- **THEN** 该调用者在受限通道调用 `participant templates`、`participant create` 或 `participant archive` 均被拒绝，且不泄露任何模板、目录或群信息

#### Scenario: 显式配置策略支持部分更新且只开放白名单内窄范围模板发现
- **WHEN** 管理者通过 `caller.policy.set` 为调用者授予 `canCreateGroup: true`、白名单模板 `["general"]` 与白名单工作区 `["E:\\Projects\\AliasAgent"]`，随后仅传 `maxActiveGroups: 5` 做部分更新，最后该调用者调用 `participant templates`
- **THEN** 部分更新保留原有白名单与开关不变，且 `participant templates` 仅返回白名单内仍存在于当前配置的模板窄摘要（名称、工具名、是否外部）、只读 `rolePresets`、获准工作区及配额计数，不返回未授权模板、API 密钥、Provider 地址或其他配置

### Requirement: 独立调用者自建群具备不可伪造归属、配额限制与多调用者隔离

获授 `canCreateGroup` 的未撤销调用者 SHALL 可在受限通道通过严格字段白名单的 `participant create`（须提供 `clientRequestId`）原子创建新群：服务端 MUST 从已验签的当前 `callerId` 写入不可篡改的 `created_by_caller_id` 归属记录（数据库触发器在新建库与既有 v37 库均强制拒绝篡改），强制校验目标工作区严格位于 `allowedWorkspaces` 规范组件边界内（防 `..` 与前缀撞名逃逸）、全部成员模板位于 `allowedTemplates` 内、所有成员最终名称不与当前 `caller.name` 冲突、可选 `rolePreset` 与 `overrides` 只收紧工具集不越权、活跃自建群数未达 `maxActiveGroups`（同调用者同 `clientRequestId` 幂等重放按 `caller/<callerId>` 域隔离且不重复计配额；已删群返回 `group_deleted`，已被撤权返回无授权错误），并在同一事务内仅向当前 `callerId` 授予本群 `read`/`send`/`delegate` 权限。不同外部调用者之间 MUST 天然隔离。

#### Scenario: 两名外部调用者互相隔离且越界或重名参数被拒
- **WHEN** 获权调用者 A 通过 `participant create` 在白名单目录和模板内建群，随后调用者 A 尝试越出工作区白名单（含前缀撞名目录）或以与自身同名的成员名建群，以及另一名独立调用者 B 尝试对该群执行 `read`、`post`、`delegate` 或 `archive`
- **THEN** 调用者 A 的合法建群原子成功并自动获得本群 `read`/`send`/`delegate` 与不可伪造的 `createdByCallerId == A`；越界目录或重名建群均被拒绝且不建群；调用者 B 的全部跨群操作均被拒绝且不泄露该群存在性或内容

#### Scenario: 达到活跃自建群上限后拒绝新建，幂等重放不受阻
- **WHEN** 某调用者的 `maxActiveGroups` 设为 `1` 且已存在 1 个未归档自建群，调用者先用新 `clientRequestId` 请求 `participant create`，再用原群的旧 `clientRequestId` 与相同参数重放
- **THEN** 新建请求因达到活跃群配额上限被拒绝且不建群；原 `clientRequestId` 的幂等重放仍正常返回原群回执

### Requirement: 外部调用者仅可软归档本人自建的空闲群且无损保留历史

获授 `canArchiveOwnGroup` 的未撤销调用者 SHALL 可通过仅接受 `groupId` 的 `participant archive` 软归档满足全部条件的群：① `created_by_caller_id == 当前 callerId`；② 群当前空闲（无运行中链/成员、无暂停重试步骤、无未结束工作或待核销操作、无活跃委托）；③ 不存在未归档子群。同调用者重复归档同一已归档自建群 SHALL 幂等返回 `alreadyArchived: true`。软归档 MUST 保留全部消息、工作、摘要与无损历史原件，不得物理删除任何聊天记录；归档后该群从活跃 `session.list`/`group.list`/`participant whoami.groups` 隐藏并立即释放该调用者的 `activeOwnedGroups` 配额，全面拒绝向已归档群写入或拉起模型（`participant post`、`participant delegate`、`group.send`、`agent.send` 兼容入口、`group_external_send`、`group.step.retry` 以及将其设为新子群/挂载父群）；未撤销调用者仍可按显式 `groupId` 调用只读 `participant read`/`participant receipt` 核对原件。本机管理者（`device.is_none()`）SHALL 可通过 `group.archive` 与 `group.restore` 归档或恢复群，配对移动端 MUST 拒绝归档管理与归档查询且不得收到内部 `createdByCallerId`/`archivedById` 字段；恢复已归档群 MUST NOT 重新授予已撤销调用者的权限。

#### Scenario: 归档自建空闲群释放配额并封堵写入、保留无损历史，用户恢复后继续可见
- **WHEN** 调用者 A 对其创建的空闲群两次调用 `participant archive`（传 `groupId`），随后查询 `whoami`、`session.list`、`participant read`（传 `groupId`）、尝试 `participant post`/`group.send`/`group.child.create` 与 `group.view`，最后由本机管理者调用 `group.restore`
- **THEN** 首次归档成功且第二次幂等返回 `alreadyArchived: true`；归档后该群不出现在默认活跃 `session.list` 与 `whoami.groups`、`archivedCount` 增 1、调用者 A 的 `activeOwnedGroups` 减 1、所有写入与新建子群操作均被拒，但显式 `groupId` 的 `participant read` 与管理端 `group.view` 仍可无损读取原件；执行 `group.restore` 后该群恢复到主列表且历史完好

#### Scenario: 拒绝归档他人群、用户群、忙碌/暂停群或含未归档子群的群
- **WHEN** 调用者尝试通过 `participant archive` 归档用户自建群、其他外部调用者建的群、正在运行或处于暂停重试/活跃工单态的自建群，或仍存在未归档子群的自建群
- **THEN** 核心一律拒绝归档，保持原群活跃状态不变，且对非本人归属的群返回统一无授权错误不泄露群存在性
