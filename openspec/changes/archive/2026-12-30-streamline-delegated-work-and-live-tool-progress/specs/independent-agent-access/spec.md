## MODIFIED Requirements

### Requirement: 根群使用真实外部作者

系统 SHALL 在成员区、公开时间线、历史、引用及模型输入中保留经核心确认的外部参与者身份和来源。应用外的调用者 MUST NOT 被视为用户、托管模型、本群回复者或绕过群权限的替身。

- **普通外部发言（`participant post` 或无委托权）**：核心写入 `history_labels` 并在内置模型投影（`model::projection`）、外部执行器实时投递（`external::delivery`）及恢复重建（`recovery_bootstrap`）中统一标注为 `应用外参与者（非用户授权） <name> [<participantId>]`，不能作为用户授权。
- **已获本群委托权限的正式委托（`participant delegate`）**：仅当未撤销的独立调用者已获目标群显式 `can_delegate = 1` 授权且通过正式 `participant delegate` 提交并在同一数据库事务内写入 `delegations` 记录时，核心 SHALL 在同一事务内将该条消息的不可变 `history_labels` 标注为 `应用外委托方（已获本群委托权限） <name> [<participantId>]`，并在内置模型投影、外部执行器实时投递及恢复重建中一致优先读取 `history_labels` 呈现该标注，使群主能够识别这是经本群授权的正式委托并直接在本群工作区与工具权限边界内开展拆解、派工与执行，而无需阻断等待用户二次确认；外部调用者身份与 `[participantId]` 仍须如实保留且绝不冒充本机用户。既有已落库的历史消息标注 MUST NOT 被批量改写。

#### Scenario: 用户和 Codex 发出相同普通发言内容
- **WHEN** 用户与获准的独立调用者分别向根群发送相同文字（其中独立调用者通过 `participant post` 发言）
- **THEN** 用户保留本人署名，另一条明确显示外部身份。重开仍能区分，成员区显示应用外来源，没有虚构的父群链接、模板或本地模型活动
- **AND** 模型收到的外部普通发言标注为 `应用外参与者（非用户授权） <name> [<participantId>]`，不能作为用户授权

#### Scenario: 已获本群委托权限的独立调用者发起正式 `participant delegate`
- **WHEN** 已获本群 `can_delegate = 1` 权限的未撤销独立调用者发起正式 `participant delegate` 请求，随后内置成员或外部 Codex 群主读取上下文（含正常增量投递与 thread 恢复重建）
- **THEN** 该条消息在同事务内落库的 `history_labels` 与模型输入均标注为 `应用外委托方（已获本群委托权限） <name> [<participantId>]`（仍明确区分于本机用户），群主可直接在本群权限内发布工单与派工而无需二次人工确认；同调用者随后发起的 `participant post` 仍保持 `应用外参与者（非用户授权） <name> [<participantId>]`；后续撤销该调用者后，历史消息标注保持不变且新委托被拒绝

#### Scenario: 只有发送权限
- **WHEN** 调用者有发言权限但未获委托权限
- **THEN** 可以按群内顺序发布公开消息（标注 `应用外参与者（非用户授权）`），显式委托和正式派工均被拒绝。仅发布消息不会启动本地模型、创建委托或授予来源群执行许可

#### Scenario: 外部参与者头像
- **WHEN** 用户查看外部参与者名单、消息和引用
- **THEN** 系统 SHALL 对同一外部作者显示一致的头像。可见的来源成员沿用现有头像，独立调用者按身份生成，历史记录不会因同名重加换成新作者。不可见的来源不得泄露。
