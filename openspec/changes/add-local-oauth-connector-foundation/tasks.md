## 1. 通用本地连接器底座与受控代发（Rust 核心 + CLI）

- [ ] 1.1 `[委派 AliasAgent 开发群]` 新增 `rust/core-host/src/native/connectors.rs` 并在 `native/mod.rs` 导出：封装独立 Windows 凭据管理器命名空间（`AliasAgent/<profile>/connector/<id>/*`）、OAuth Device Flow 与 Loopback PKCE（`127.0.0.1:0` + `state` + `S256` + 超时/取消即释放）、首版只读 `github` 连接器静态白名单、`redirect::Policy::none()` 令牌擦除代发引擎，以及仅接受 loopback 地址且 `.no_proxy()` 的端点环境变量覆写。
- [ ] 1.2 `[委派 AliasAgent 开发群]` 在 `rust/core-host/src/native/{rpc.rs,tool_definitions.json,store/template_fields.json,store/video_tools.rs,chat/model.rs}` 接入桌面独占 `connector.*` RPC（不入 `check_mobile` 白名单返回 `-32601` + `device.is_none()` 守卫）与默认关闭的 opt-in 群工具 `connector_call`（排除于 `cross_default` `ordinary`），确认 `feedback.*` 100% 兼容；在 `bin/aliasagent.rs` 挂载 `bin/aliasagent/connector.rs` 并更新 `usage.txt`、`methods.json`、`tests/fixtures/public_extensions_v1.json`。
- [ ] 1.3 `[委派 AliasAgent 开发群]` 编写 Rust 单元与 loopback mock OAuth/API 集成测试：Device Flow 与 Loopback PKCE 授权/取消/超时端口释放、非 loopback 环境变量拒绝、白名单外路径/非只读方法拒绝、重定向不跟跳、响应与错误零明文 token 泄漏、`feedback` 凭据零干扰、移动端 `-32601` 拦截。

## 2. 桌面端极简连接器入口（Web）

- [ ] 2.1 `[委派 AliasAgent 开发群]` 新增 `web/src/components/ConnectorsPanel.tsx` 并复用 `FeedbackPanel` 模式挂入 `web/src/App.tsx` 的 `!remoteMobile` 侧栏入口与 overlay（不改动 `GlobalSettingsMenu.tsx` 固定两项菜单，移动端完全隐藏）；补充 Vitest 组件单测。

## 3. 真实用户路径验收与收尾

- [ ] 3.1 `[主 Agent 直做]` 先同步文档与 `Docs/Regression/`（`python scripts/sync_regression_cases.py`），再运行全量离线门禁（Rust `-D warnings`、Web `tsc && vite build && vitest`、`openspec validate --strict`、`sync_regression_cases.py --check`、`check_native_sources.py`）。
- [ ] 3.2 `[主 Agent 直做]` 在唯一开发版（`16706`、`%USERPROFILE%\.aliasagent-dev`）通过本机 loopback mock OAuth + mock API 服务完成端到端验收（不触碰真实日常账号、不发起需人类登录弹窗），留存桌面端面板与 `rustmobile` Android 15 模拟器（隐藏面板 + 移动端 RPC 返回 `-32601`）双端只读截图。
- [ ] 3.3 `[主 Agent 直做]` 派未参与实施的子 Agent 独立复审最终交付后归档。
