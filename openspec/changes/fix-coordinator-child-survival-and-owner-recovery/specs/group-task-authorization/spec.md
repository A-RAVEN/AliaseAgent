## ADDED Requirements

### Requirement: 群主持单未续签时的清晰自续签提示（原生与外部执行器一致）

当群主名下持有活跃工单（`state = 'active'`）但在当前接话步未获执行授权（`work_execution` 为空）时，系统 SHALL 同时通过尾部动态提示与未授权拦截文案向群主本人给出明确自续签指引：
1. 系统 SHALL 在不修改静态系统提示词前缀的前提下，通过尾部动态步骤提示（`step_notices`）告知群主当前持有的工单编号及通过 `group_route` 传 `members: []` 与 `continueWork`/`continueWorks` 续签授权的合法方式（不要求在 `members` 中填群主自身）；
2. 若群主在该步仍调用所属模板中未授权的受限工具，原生模型拒绝路径（`Attempt::refuse_batch`）与外部执行器 MCP 桥（`external/bridge`）MUST 均在校验 `work::has_template_tool` 后返回面向群主本人的明确自续签提示（引导调用 `group_route` 传 `members: []` + `continueWork`/`continueWorks`，勿原地重试），MUST NOT 对群主本人输出「请群主用 continueWork 续签」或缺失工单编号的泛化拒绝文案。非群主成员保持原有引导文案不变。

#### Scenario: 群主未续签唤醒并误调受限工具时原生与外部桥均返回准确自续签指引

- **WHEN** 群主（原生模型或 Codex 外部执行器）持有活跃工单 `W1`，在未带 `continueWorks` 的接话步被唤醒并尝试调用未授权的跨群/工作区受限工具
- **THEN** `step_notices` 在不改变系统前缀的情况下提示 `W1` 需经 `group_route`（`members: []` + `continueWork`/`continueWorks`）续签；原生拒绝路径与外部执行器桥接拒绝文案均明确包含 `W1` 与合法 `group_route` 自续签写法（不含「请群主」错位提示，也不要求把群主自己填入 `members`），同时仍严格拦截该受限工具不予执行。
