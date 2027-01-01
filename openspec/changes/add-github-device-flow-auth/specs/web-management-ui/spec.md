## ADDED Requirements

### Requirement: 桌面端「反馈问题」面板提供免 PAT 的 GitHub 一键连接入口

桌面本机「反馈问题」面板（`FeedbackPanel`）SHALL 在保留原有手动 Fine-grained PAT 兜底入口（默认折叠）的同时，提供「连接 GitHub」免 PAT 授权交互：
1. 已连接时展示连接状态、来源标签（`浏览器授权` / `本机 gh` / `手动 PAT`）与「断开连接」按钮；
2. 未连接时：① 当 `feedback.token.status` 返回 `ghCliAvailable: true` 时展示「一键复用本机 gh 登录」按钮；② 提供「浏览器短码授权」按钮，发起 `feedback.github.device.start` 后展示可一键复制的 `userCode`、`verificationUri` 链接、实时轮询状态与「取消」按钮，在授权完成后自动切换为已连接态并停止轮询，面板关闭时自动取消未完成流程；
3. 远程移动端（`remote`）继续不展示该面板与任何凭据入口。

#### Scenario: 桌面端在反馈面板通过短码授权或复用本机 `gh` 连接 GitHub 并断开

- **WHEN** 用户在桌面端打开「反馈问题」面板，分别执行「一键复用本机 gh 登录」、「浏览器短码授权（展示短码 → 轮询完成 / 点击取消）」与「断开连接」
- **THEN** 界面清晰展示当前授权状态、短码复制与外链入口，授权完成后自动刷新为已连接态并可直接提交 Issue，关闭面板时清理在途轮询，全程不显示任何令牌明文。
