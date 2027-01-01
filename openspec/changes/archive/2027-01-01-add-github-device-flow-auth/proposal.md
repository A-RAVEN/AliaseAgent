# Change: `add-github-device-flow-auth`

## Why

当前 AliasAgent 的统一反馈与 GitHub Issue 提交流程（`feedback.token.set` / `feedback.submit`）虽然已通过 Windows 系统凭据管理器安全隔离令牌、绝不落明文文件，但用户仍需手动打开 GitHub 设置页创建 Fine-grained PAT、勾选单仓 `Issues` 权限并复制粘贴到桌面端。相比现代工具的浏览器一键授权或本机 `gh` 复用，手动 PAT 接入摩擦较高。

按 [Docs/RoadMap.md](../../../Docs/RoadMap.md) 已拍板的第一阶段方向，在不引入任何后端中转服务、不保存任何 Client Secret、不降低令牌隔离边界的前提下，为桌面端与 CLI 增加 **GitHub OAuth Device Flow 短码浏览器授权** 与 **显式一键复用本机 `gh` CLI 登录态**，同时保留原有手动 PAT 入口作为高级兜底。

## What Changes

1. **核心本机管理 RPC（`rust/core-host/src/native/feedback.rs` + `rpc.rs`，严格 `device.is_none()` 仅限本机）**：
   - 新增 4 个仅限本机的管理 RPC，并在 `methods.json` 与 `public_extensions_v1.json` 紧跟 `feedback.submit` 登记：
     - `feedback.github.device.start`：向 GitHub OAuth Device Flow（`POST <oauth_base>/login/device/code`，支持 `ALIASAGENT_FEEDBACK_GITHUB_OAUTH_BASE` 测试覆盖）申请短码，要求显式 `clientId` 或环境变量 `ALIASAGENT_GITHUB_CLIENT_ID`（零硬编码密钥、无 Client Secret），仅返回 `{ flowId, userCode, verificationUri, expiresIn, interval }`，**绝不向前端/CLI 暴露 `device_code`**。
     - `feedback.github.device.poll`：按 `flowId` 执行单次非阻塞轮询（`POST <oauth_base>/login/oauth/access_token`），返回 `status: "pending" | "slow_down" | "authorized" | "expired" | "denied" | "cancelled"`（含 `interval` 建议值）；授权成功时直接将 `access_token` 写入 Windows 系统凭据管理器（`AliasAgent/{profile}/feedback/github_pat`），绝不回显 token，并记录非敏感来源标记（`authSource = "device_flow"`）与脱敏登录名（可选，失败不阻断）。
     - `feedback.github.device.cancel`：取消并清理内存中的在途 Device Flow 状态。
     - `feedback.github.importGh`：用户主动触发时检测并调用本机已登录的 `gh auth token`（绝不在日志或响应中打印 token），直接写入系统凭据管理器并记录 `authSource = "gh_cli"`；未安装或未登录 `gh` 时返回清晰中文错误，不触发任何登录弹窗。
   - 扩展 `feedback.token.status` 返回 `{ configured, repo, authSource, ghCliAvailable, deviceClientIdConfigured }`（仍绝不返回任何令牌字符）。
   - `feedback.token.set` 写入时标记 `authSource = "pat"`，`feedback.token.clear` 同步清理凭据与来源标记。
   - 远程移动端（`device.is_some()`）与受限 `?chat=participant` 均严格拒绝全部新增 RPC。
2. **纯 CLI 等价能力（`rust/core-host/src/bin/aliasagent/feedback_cli.rs` + `usage.txt`）**：
   - 新增 `aliasagent [环境选项] feedback auth status | login [--client-id <ID>] [--timeout-sec <N>] | import-gh | logout`，与桌面端能力完全等价（`login` 打印 `userCode` 与 `verificationUri` 并按 `interval` 有界轮询至授权或超时/取消，全程不回显 token）。
3. **桌面端「反馈问题」面板一键连接（`web/src/components/FeedbackPanel.tsx`，仅桌面本机）**：
   - 将原有 PAT 配置区升级为清晰的「连接 GitHub」区块：
     - 已连接时显示已连接状态与来源标签（`浏览器授权` / `本机 gh` / `手动 PAT`）+「断开连接」；
     - 未连接时提供：① 若 `ghCliAvailable` 为真，展示「一键复用本机 gh 登录」按钮；②「浏览器短码授权」按钮（展示大号 `userCode` + 一键复制 + 打开 `verificationUri` 链接 + 轮询状态 +「取消」；若未配置 `clientId` 则提供简明公开 Client ID 输入框）；③ 折叠的「手动粘贴 Fine-grained PAT（高级）」兜底入口。

## Impact

- **受影响规格**：`agent-management-cli`、`web-management-ui`
- **文件归属（与并行 Change A / C 零交集）**：
  - `rust/core-host/src/native/feedback.rs`（可拆内部子模块 `rust/core-host/src/native/feedback/device_flow.rs`）
  - `rust/core-host/src/native/rpc.rs`（仅 `feedback.*` 分发与 `check_mobile` 单测数组）
  - `rust/core-host/src/bin/aliasagent/feedback_cli.rs`、`methods.json`、`usage.txt`、`tests.rs`
  - `rust/core-host/tests/fixtures/public_extensions_v1.json`
  - `web/src/components/FeedbackPanel.tsx`、`web/src/components/FeedbackPanel.test.tsx`
- **移动端影响**：`FeedbackPanel` 与全部 `feedback.*` RPC 严格仅限本机桌面端（`!remote` / `device.is_none()`），Android 移动端不渲染该面板且 RPC 拒绝访问（零改变移动端 UI）。
