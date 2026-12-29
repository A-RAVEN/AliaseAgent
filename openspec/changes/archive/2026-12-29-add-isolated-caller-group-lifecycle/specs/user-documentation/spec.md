## ADDED Requirements

### Requirement: 用户文档覆盖多外部 Agent 独立建群隔离、策略授权与软归档恢复

`Docs/user-guide/external-dev-workflow.md`、`Docs/user-guide/agent-management-cli.md`、`Docs/user-guide/group-chat.md` 与 `Docs/user-guide/web-core-shim.md` SHALL 使用纯 CLI 口径说明：`caller.policy.set` 显式授权（建群权、归档自建群权、工作区与模板白名单、活跃自建群上限）、纯 CLI `aliasagent participant templates` / `create` / `archive` 隔离协作流、方案 A 软归档保留无损历史及 Web/CLI 恢复（`group.restore`）方式，并明确已知边界（外部调用者不能物理删除群、不能归档运行中或含未归档子群的群、撤销后恢复不自动复权）。

#### Scenario: 文档与纯 CLI 入口及 RPC 目录双向一致
- **WHEN** 核对 `external-dev-workflow.md`、`agent-management-cli.md`、`group-chat.md` 与 `web-core-shim.md`
- **THEN** 新增 RPC（`caller.policy.set`、`group.archive`、`group.restore`）与受限 CLI 动作（`participant templates` / `create` / `archive`）全部与实现、`methods.json` 及 `aliasagent --help` 一致，且通过 `python scripts/check_native_sources.py`
