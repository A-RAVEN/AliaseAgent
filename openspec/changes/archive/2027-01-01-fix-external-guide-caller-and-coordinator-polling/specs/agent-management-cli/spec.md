## ADDED Requirements

### Requirement: 外部 Agent 协作指南标准示例包含调用者身份参数

`external.guide` 与 `aliasagent guide external-agent` 输出的第 1 节标准开发群协作示例中，SHALL 使用既有 `{cmd}` 命令前缀明确说明如何确认已登记调用者 ID（`{cmd} call caller.list --empty` 或设置环境变量 `ALIASAGENT_CALLER`），并在 `dev-group open`、`dev-group delegate-wait`、`dev-group wait` 与 `dev-group resume` 示例中统一包含 `--caller-id <callerId>`，确保外部 Agent 按指南顺序首次执行即可正常授权建群并委托而不因缺少调用者身份报错退出码 `2`。

#### Scenario: 外部 Agent 按指南顺序执行建群与委托

- **WHEN** 外部 Agent 调用 `aliasagent guide external-agent`（无论 `--profile daily` 或 `--profile dev`）并照第 1 节命令示例执行建群、委托与续等
- **THEN** 指南以对应 `{cmd}` 展示 `caller.list`/`ALIASAGENT_CALLER` 说明以及 `open`/`delegate-wait`/`wait`/`resume` 的 `--caller-id` 参数，避免建出 `callerId: null` 的群或在首次 `delegate-wait` 触发退出码 `2`
