## ADDED Requirements

### Requirement: 免 PAT 的 GitHub Device Flow 短码授权与本机 `gh` 凭据复用

核心 SHALL 提供仅限本机桌面与管理 CLI 调用的 RPC `feedback.github.device.start`、`feedback.github.device.poll`、`feedback.github.device.cancel` 与 `feedback.github.importGh`（并在 `methods.json` 与 `public_extensions_v1.json` 登记，远程移动端与 `?chat=participant` 均拒绝），同时扩展 `feedback.token.status` 返回非敏感字段 `authSource`（`"device_flow" | "gh_cli" | "pat" | null`）、`ghCliAvailable` 与 `deviceClientIdConfigured`。CLI SHALL 提供等价子命令 `aliasagent [环境选项] feedback auth status | login [--client-id <ID>] [--timeout-sec <N>] | import-gh | logout`。所有经 Device Flow 或本机 `gh` 获取的令牌 MUST 直接写入系统凭据管理器，MUST NOT 写入 `config.json`/数据库或在任何 RPC 响应、CLI 输出与错误文本中回显 `device_code` 或 `access_token`。

#### Scenario: 经 Device Flow 短码完成授权且全程不暴露 `device_code` 或 `access_token`

- **WHEN** 客户端调用 `feedback.github.device.start` 后依次调用 `feedback.github.device.poll` 经历 `pending`、`slow_down` 最终收到 `authorized`（或中途调用 `feedback.github.device.cancel`）
- **THEN** `start` 仅返回 `flowId`、`userCode`、`verificationUri`、`expiresIn`、`interval`（不含 `device_code`）；`poll` 在授权成功后将令牌写入系统凭据管理器并返回 `{status: "authorized", configured: true, authSource: "device_flow"}`（不含 `access_token`）；随后 `feedback.token.status` 返回 `configured: true` 且 `authSource: "device_flow"`；取消/过期/拒绝态均清理内存状态且不写入凭据。

#### Scenario: 本机 `gh` 一键导入与远程移动端权限隔离

- **WHEN** 本机用户调用 `feedback.github.importGh` 或 `aliasagent feedback auth import-gh`（含 `gh` 可用与不可用两类场景），另经远程配对移动端调用全部 `feedback.github.*` 方法
- **THEN** 本机 `gh` 已登录时静默导入令牌入系统凭据管理器并返回 `{imported: true, configured: true, authSource: "gh_cli"}`（不回显令牌、不拉起登录弹窗）；`gh` 未安装或未登录时返回清晰中文错误；远程移动端调用全部 `feedback.github.*` 方法一律被核心拒绝。
