## ADDED Requirements

### Requirement: 管理 CLI 与纯 CLI 受限参与者通道支持策略授权、软归档与独立建群

管理 CLI 的 `methods.json`、冻结扩展清单（`rust/core-host/tests/fixtures/public_extensions_v1.json`）、离线帮助（`usage.txt`）与 `route_contract` SHALL 登记本机管理方法 `caller.policy.set`、`group.archive` 与 `group.restore`（及 `session.list`/`group.list` 的 `includeArchived`/`archivedOnly` 可选参数）。纯 CLI 的 `aliasagent participant` SHALL 在保留既有 6 个受限动作的基础上扩展 `templates`、`create` 与 `archive`（`templates` 支持空输入或 `{}`，`create`/`archive` 从标准输入读取 UTF-8 JSON 对象，其中 `archive` 仅接受 `groupId`），继续严格走 `?chat=participant` 非管理通道且绝不引入 `mcp-server`。

#### Scenario: 纯 CLI `participant` 执行 `templates`、`create` 与 `archive`
- **WHEN** 外部调用方设置 `ALIASAGENT_CALLER` 并依次调用 `aliasagent participant templates`、`aliasagent participant create` 与 `aliasagent participant archive`
- **THEN** CLI 经 `?chat=participant` 签名握手并输出合法 JSON 结果；传入未知动作或非法 JSON 在连接核心前返回退出码 `2`

#### Scenario: 管理 CLI 离线目录、冻结契约与路由契约同步
- **WHEN** 运行 `aliasagent methods`、查看 `aliasagent methods caller.policy.set` / `group.archive` / `group.restore` 及运行 `offline_discovery_matches_the_frozen_public_contract` 与 `route_contract` 单元测试
- **THEN** 新管理方法均在离线目录、冻结扩展清单、帮助与核心桌面路由表中双向一致，不破坏既有公共方法契约
