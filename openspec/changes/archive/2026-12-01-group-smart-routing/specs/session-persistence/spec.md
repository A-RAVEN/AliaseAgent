## ADDED Requirements

### Requirement: 群主列（schema v13→v14）

数据库 schema SHALL 从 v13 迁移到 v14：`sessions` 表 `ADD COLUMN owner_member_id TEXT`（可空；组群主成员 id，语义见 `agent-group-chat` 的「群主与发言路由」）。迁移 SHALL 只加列、不改既有行其它字段；**无需回填**（NULL = 无群主，即既有行为）。`Session` 模型与序列化 SHALL 暴露 `ownerMemberId`（字符串或 null）；`group.update` 的持久化走同一列，指定/取消 SHALL 用原子条件写入（写时复核目标仍是该组未移除成员）。迁移 SHALL 幂等（重复打开不重复加列）。群主成员被移除时，清空 SHALL 下沉到成员软删（`softRemove`）的同一事务内（覆盖全部软删路径，含加成员失败回滚），不留悬空引用。

#### Scenario: 迁移只加可空列

- **WHEN** 用 v13 库（含若干既有组）打开升级后的应用
- **THEN** `sessions` 表新增 `owner_member_id` 可空列、全部既有行为 NULL（无群主），其它字段不变；再次打开不重复迁移

#### Scenario: 新建组默认无群主

- **WHEN** 迁移后用户新建一个组
- **THEN** 该组 `owner_member_id` 为 NULL，`group.list` 返回 `ownerMemberId: null`（无编排，行为与现状一致）

#### Scenario: 模型序列化双向一致

- **WHEN** 读 `Session` 模型与 `group.list` 输出
- **THEN** `ownerMemberId` 在模型、`sessions` 列与 RPC JSON 三处一致（有群主时为该成员 id，无则为 null）

#### Scenario: 移除群主成员不留悬空引用

- **WHEN** 群主成员被移除（软删）
- **THEN** `owner_member_id` 在同一级联中清空为 NULL；`group.list` 不返回指向已移除成员的 `ownerMemberId`
