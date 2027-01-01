## ADDED Requirements

### Requirement: 日常正式版 CLI 关停保护

管理 CLI 在目标环境为日常正式版（`--profile daily` 或省略 `--profile` 的默认 `daily`）执行 `call core.shutdown` 时，MUST 在读取标准输入与连接核心前默认拒绝并返回输入错误（退出码 `2`），错误文案须明确说明日常正式版仅允许人类用户通过桌面窗口或托盘菜单关闭，且发布升级确需停服时须显式传入 `--allow-daily-shutdown`。显式传入 `--allow-daily-shutdown`、`--profile dev`、`--profile test` 以及桌面壳经 WebSocket 发送的 `core.shutdown` SHALL 保持原有行为不变。外部 Agent 指引（`guide external-agent` / `external.guide`）MUST 明确声明外部 Agent 禁止关闭或重启用户运行中的 AliasAgent，且 `scripts/install_windows_release.ps1` 的日常版停服调用须携带 `--allow-daily-shutdown`。

#### Scenario: 外部 Agent 默认调用日常版 `core.shutdown` 被离线拦截，带显式开关与 dev 环境放行

- **WHEN** 分别执行 `aliasagent --profile daily call core.shutdown --empty`、`aliasagent call core.shutdown --empty`、`aliasagent --profile daily --allow-daily-shutdown call core.shutdown --empty` 与 `aliasagent --profile dev call core.shutdown --empty`
- **THEN** 前两者在连接核心前直接返回退出码 `2` 与清晰中文拒绝提示，不触碰运行中的日常正式版；后两者通过 CLI 入口校验并按既有核心礼停逻辑执行；`guide external-agent` 输出包含禁止外部 Agent 关闭/重启运行中实例的说明。
