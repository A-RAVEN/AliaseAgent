## ADDED Requirements

### Requirement: 群主支持单次并行路由中为多名成员显式续签工作授权，并在未续签时给出明确拒因
群主调用 `group_route` 时 SHALL 在保持单字符串 `continueWork` 完全兼容的基础上，支持可选数组字段 `continueWorks`（一项或多项 `state='active'` 工作 ID），允许在同一次并行路由中同时为多名持有进行中工作的成员显式续签本轮执行授权（并可同时路由其他待认领新工单的成员）。仅路由成员而未显式指定 `continueWork` 或 `continueWorks` 时 MUST NOT 自动授予工作执行权限。当成员名下持有 `active` 工作但本轮未获执行授权而调用模板内受限工具时，核心 SHALL 返回明确指向该工作编号与缺少本轮续签授权的拒绝原因，而非泛泛的「当前工具不可用」。

#### Scenario: 群主在一次并行路由中同时续签两名成员的 active 工作并唤醒第三名成员
- **WHEN** 成员 A 持有 `active` 工作 `W1`、成员 B 持有 `active` 工作 `W2`（二者旧步授权均已 `step_ended`），群主在 `group_route` 传入 `members: [A, B, C]` 与 `continueWorks: [W1, W2]`
- **THEN** 校验 `W1`、`W2` 版本快照与负责人均通过后，A 与 B 在本轮各自获得对应工作的新 `work_grant` 并开放全部模板工具，C 正常以无工作态被唤醒可认领新工单；同批传重复工作 ID、同一负责人两项工作、版本已漂移或同时传 `continueWork` 与 `continueWorks` 均被拒绝

#### Scenario: 持有未续签 active 工作的成员误调受限工具时收到明确拒因
- **WHEN** 成员 A 名下仍有 `state='active'` 工作 `W1`，但群主仅用 `group_route(members: [A])` 接话而未传 `continueWork`/`continueWorks`，成员 A 调用 `run_command` 或 `edit_file`
- **THEN** 该调用不被执行，且返回的拒绝文本明确指出其名下进行中工作 `W1` 本轮未获执行授权、当前仅开放只读工具，提示通过 `group_react` 请群主续签授权或按需 `release`
