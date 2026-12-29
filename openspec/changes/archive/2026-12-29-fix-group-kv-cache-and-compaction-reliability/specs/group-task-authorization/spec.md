## ADDED Requirements

### Requirement: 工作与路由工具 schema 按静态角色固定，不因他人工作状态抖动

核心 SHALL 按成员的静态角色（群主或普通成员）生成稳定的 `group_work` 与 `group_route` 工具 schema（包括 `action` 枚举、参数属性与 `continueWork` 字符串字段），不得因同群出现或消失 `open`、`proposed` 或其他成员的 `active` 工作而动态改写这两个控制工具的 JSON schema 或向 `system` 提示词注入活体工作列表。所有状态机与权限约束 SHALL 继续由服务端 `work::manage`、`handoff` 与 `admit` 事务性确定性校验，不得放宽任何既有授权边界。

#### Scenario: 他人发布或完成工作不改变当前执行者的控制工具 schema
- **WHEN** 编码员正在执行已认领工作，同时群主发布新待领工作或完成审查员的工作
- **THEN** 编码员下一次工具续轮收到的 `group_work` 与 `group_route` schema 与上一步逐字节一致，且编码员仍按原有执行授权安全执行工具

#### Scenario: 模型调用当前状态不允许的工作动作仍被服务端拒绝
- **WHEN** 静态 `group_work` schema 中保留角色允许的全部动作，而成员在无待领工作或无权状态下尝试调用 `claim` 或 `complete`
- **THEN** 服务端确定性拒绝该调用并返回清晰原因，不产生副作用、工作状态变更或执行授权
