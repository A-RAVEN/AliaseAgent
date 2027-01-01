## Context

`rust/core-host/src/native/feedback.rs` 已实现基于 Windows Credential Manager（`CredWriteW`/`CredReadW`/`CredDeleteW`）的零明文落盘存储与 GitHub OAuth Device Flow 轮询。本设计将该机制抽象为独立命名空间的通用本地连接器底座，让后续外部服务接入复用同一套授权、存储、脱敏与核心代发代理边界。

## Goals / Non-Goals

- **Goals**：
  1. 抽象通用本地连接器注册表、独立 Windows 凭据管理器托管（`AliasAgent/<profile>/connector/<id>/{token,meta}`）与两套标准无 Client Secret 授权流（OAuth Device Flow + Loopback PKCE）；
  2. 提供核心受控代理 `connector.call` / 默认关闭的 opt-in 群工具 `connector_call`：由核心严格校验目标连接器的静态允许域名（`allowedHosts`）与只读 `GET` 路径白名单，注入令牌、禁重定向跟跳并擦除响应明文 token；
  3. 严格保持既有 `feedback.*` 与已存 GitHub Feedback PAT 100% 向后兼容。
- **Non-Goals**：
  - 不自建云端 OAuth 中转服务器，不内置任何私有 Client Secret；
  - 首版仅内置 `github` 只读白名单连接器（写操作及显式审批留待后续增量变更）；
  - 不开放任意 URL 的通用 HTTP 代理，不改动 `GlobalSettingsMenu` 固定两项菜单。

## Decisions

### 1. 连接器静态定义、防令牌外泄白名单与 Loopback 验收覆写

首版内置 `github` 连接器静态声明：
- `id = "github"`、`allowedHosts = ["api.github.com"]`、`allowedOperations` 仅限只读 `GET` 白名单（如 `/repos/{owner}/{repo}/issues*`、`/repos/{owner}/{repo}/pulls*`、`/repos/{owner}/{repo}`）；
- 核心代发严禁调用方传入完整 URL 或覆写 `Authorization`/`Cookie` 头；`reqwest::Client` 显式配置 `redirect::Policy::none()` 防 302 跨站带头；响应与错误文本统一擦除当前 token 字面值；
- 用于单测与开发版验收的端点环境变量覆写（如 `ALIASAGENT_CONNECTOR_GITHUB_OAUTH_BASE` / `API_BASE`）**仅接受 loopback 地址**（`http://127.0.0.1`、`http://localhost`、`http://[::1]`）并强制 `.no_proxy()`，避免运行期指向外站泄密或被本机系统代理拦截。

### 2. 授权流实现（Device Flow + Loopback PKCE）

- **Device Flow**：复用有界会话池（上限 8、单次超时上限、自动取消）；
- **Loopback PKCE**：仅在用户显式调用 `connector.auth.start` 时在 `127.0.0.1:0` 临时绑定一次性 HTTP 回调监听，生成 32 字节随机 `state` 与 `S256` `code_verifier`/`code_challenge`，返回授权 URL；收到匹配 `state` 的 `code` 完成换票后立即关闭监听，超时或 `connector.auth.cancel` 立即释放端口。

### 3. 本机隔离、CLI、完整工具注册与桌面 UI 挂载

- 所有 `connector.*` RPC **不纳入 `check_mobile` 白名单**（配对移动端统一返回 **`-32601`**，并在 `route()` 加 `device.is_none()` 双重守卫，与 `feedback.*` 完全一致）；
- CLI 通过 `rust/core-host/src/bin/aliasagent.rs` 挂载 `bin/aliasagent/connector.rs`，提供 `aliasagent connector list|status|login|logout`（绝不打印明文令牌）；同步更新 `bin/aliasagent/methods.json` 与 `tests/fixtures/public_extensions_v1.json`；
- `connector_call` 完整注册于 `native/mod.rs`、`native/tool_definitions.json`、`store/template_fields.json`、`store/video_tools.rs`（默认关闭，且从 `cross_default` 的 `ordinary` 集合排除防止老模板漂移）、`chat/model.rs`（含单聊过滤与活跃群工作授权校验）；
- `web/src/components/ConnectorsPanel.tsx` 复用 `FeedbackPanel` 模式挂入 `web/src/App.tsx` 的 `!remoteMobile` 侧栏入口与 overlay（不碰 `GlobalSettingsMenu.tsx`）。

## Risks / Trade-offs

- **不破坏既有登录**：凭据存放在独立命名空间 `AliasAgent/<profile>/connector/<id>/*`，与 `AliasAgent/<profile>/feedback/*` 完全隔离。
