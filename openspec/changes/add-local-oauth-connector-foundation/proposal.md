## Why

`1.9.2` 落地了面向 GitHub Feedback 的本地 OAuth Device Flow 与 Windows 凭据管理器令牌托管（`feedback.rs`），验证了「无需自建服务端、无明文令牌落盘」的授权模式。按 [RoadMap.md](../../../Docs/RoadMap.md) 第二阶段规划，如果把这套本地 OAuth 授权 + 系统凭据托管 + 核心受控代理能力抽成**通用本地 Connector 连接器底座**，就能让用户与 Agent 在**完全不接触明文 token** 的前提下按最小权限接入 GitHub（首版只读查询 Issue/PR/Repo，后续可扩展 Notion/Linear 等外部服务），而无需为每个外部服务反复手写凭据存取和授权流。

## What Changes

- **抽象通用本地凭据托管与 OAuth 授权层（`rust/core-host/src/native/connectors.rs`）**：
  - 使用独立 Windows 凭据管理器命名空间（`AliasAgent/<profile>/connector/<connectorId>/{token,meta}`）与有界 OAuth Device Flow 轮询，并新增标准 **Loopback PKCE** 授权流（绑定 `127.0.0.1:0` 临时端口、校验 `state` 与 `S256 code_verifier`、完成/取消/超时后立即关闭监听）；
  - 保持既有 `feedback.*` RPC 与 `AliasAgent/<profile>/feedback/*` 凭据完全向后兼容，绝不触碰已有 GitHub Feedback 登录状态。
- **内置首个只读连接器契约（`github`）与核心受控代理调用**：
  - 提供仅限本机桌面端的连接器管理 RPC 与等价 CLI（`connector.list`、`connector.status`、`connector.auth.start` / `poll` / `cancel`、`connector.revoke`、`aliasagent connector {list,status,login,logout}`），绝不回显明文令牌；
  - 提供受控核心代理入口 `connector.call` 及默认关闭的 opt-in 群工具 `connector_call`：首版 `github` 连接器**仅开放静态只读 `GET` 白名单**（查询 Issue/PR/Repo，不含写操作），由核心在内存中注入 `Authorization` 头转发（禁跨站重定向跟跳）并擦除任何明文 token 后返回，模型与外部 Agent 全程接触不到明文 token。
- **桌面端极简连接器入口与移动端边界**：复用 `FeedbackPanel` 挂载模式在 `web/src/App.tsx` 的 `!remoteMobile` 侧栏与 overlay 挂载 `ConnectorsPanel.tsx`（**不改动 `GlobalSettingsMenu` 固定两项菜单**）；所有 `connector.*` RPC 不入 `check_mobile` 白名单，配对移动端调用统一返回 `-32601`。

## Capabilities

### New Capabilities

- `local-oauth-connectors`：本地 OAuth Device Flow / Loopback PKCE 授权、Windows 凭据管理器令牌托管、静态只读域名/方法白名单受控代理调用（零明文 token 暴露）与本机 CLI/桌面管理边界。

### Modified Capabilities

- 无（既有 `feedback.*` 行为与凭据保持 100% 向后兼容）。

## Impact

- **Rust**：新增 `rust/core-host/src/native/connectors.rs`、`rust/core-host/src/bin/aliasagent/connector.rs`；最小接入 `rust/core-host/src/native/{mod.rs,rpc.rs,tool_definitions.json,store/template_fields.json,store/video_tools.rs,chat/model.rs}`、`rust/core-host/src/bin/aliasagent.rs`、`rust/core-host/src/bin/aliasagent/{usage.txt,methods.json}`、`rust/core-host/tests/fixtures/public_extensions_v1.json`。
- **Web**：新增极简 `web/src/components/ConnectorsPanel.tsx`，挂入 `web/src/App.tsx` 的 `!remoteMobile` 侧栏与 overlay（不动 `GlobalSettingsMenu.tsx`）及 Vitest 单测。
- **与并行变更边界**：独立于音乐（`music-*`）、工作区隔离（`workspace_isolation.rs`）与 Sidecar C++ 变更。
