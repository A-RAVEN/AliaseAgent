## ADDED Requirements

### Requirement: 并行反应开关列（schema v12→v13）

数据库 schema SHALL 从 v12 迁移到 v13：`sessions` 表 `ADD COLUMN parallel_enabled INTEGER NOT NULL DEFAULT 0`（组并行反应开关，语义见 `agent-group-chat` 的「群聊并行反应模式」）。迁移 SHALL 只加列、不改既有行其它字段；**既有行回填 0（关闭）**，使升级不改变旧组行为（沿用 `reactions_enabled` v9→v11 的迁移先例）。新建组代码路径 SHALL 显式写 1（默认开启）；单会话行带该列但不影响行为。`Session` 模型与序列化 SHALL 暴露 `parallelEnabled`（布尔）；`group.create` / `group.update` 的持久化走同一列。迁移 SHALL 幂等（重复打开不重复加列），旧版本库打开新库（v13）时的行为与既有版本协商一致。

#### Scenario: 迁移只加列并回填关闭

- **WHEN** 用 v12 库（含若干既有组）打开升级后的应用
- **THEN** `sessions` 表新增 `parallel_enabled` 列、既有组行值为 0（串行，行为不变），其它字段不变；再次打开不重复迁移

#### Scenario: 新建组默认开启

- **WHEN** 迁移后用户新建一个组（不显式传 `parallelEnabled`）
- **THEN** 该组 `parallel_enabled = 1`（并行默认开启），`group.list` 返回 `parallelEnabled: true`

#### Scenario: 模型序列化双向一致

- **WHEN** 读 `Session` 模型与 `group.list` 输出
- **THEN** `parallelEnabled` 在模型、`sessions` 列与 RPC JSON 三处一致（缺列的旧库经迁移后同样有值）
