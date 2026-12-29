## ADDED Requirements

### Requirement: 用户文档覆盖运行中成员重试观察与单成员跳过出口

用户指南与核心方法文档 SHALL 更新说明群聊运行中自动纠正/重试次数与耗时的查看方式、本机 UI 与纯 CLI `group.step.skip` 的单成员跳过语义（含不设硬重试上限、不连坐并发成员、退回独占未完正式工作、移动端仅可观察不提供跳过按钮），并在 `Docs/user-guide/web-core-shim.md` 补齐 `group.step.skip` 条目、在 `Docs/user-guide/agent-management-cli.md` 补充 `dev-group status` `runningSteps` 字段说明，同时同步清理 `Docs/known-bugs.md` 中对应已解决项。

#### Scenario: 核心方法文档与群聊/CLI 指南同步 `group.step.skip`

- **WHEN** 检查 `Docs/user-guide/{web-core-shim.md,group-chat.md,external-dev-workflow.md,agent-management-cli.md}`
- **THEN** 四份文档均准确记录 `group.step.skip` 与 `runningSteps` 字段及适用范围，并通过 `check_native_sources.py` 检查。
