# Tasks: `add-github-device-flow-auth`

> **并行归属**：本 change 仅修改 `feedback.rs`、`rpc.rs`（`feedback.*` 路由）、`feedback_cli.rs`、`methods.json`、`public_extensions_v1.json`、`usage.txt`、`aliasagent/tests.rs` 与 `FeedbackPanel.{tsx,test.tsx}`，与 `fix-coordinator-child-survival-and-owner-recovery` 及 `add-coordinator-worktree-status-badges` 文件零交集，可由独立 `git_worktree` 子群完整并行开发。

## 1. Rust 核心 Device Flow 与本机 `gh` 导入（仅限本机）

- [ ] 1.1 `[AliasAgent 隔离子群 B]` 在 `rust/core-host/src/native/feedback.rs`（或子模块 `feedback/device_flow.rs`）实现 `feedback.github.device.start`、`feedback.github.device.poll`、`feedback.github.device.cancel`、`feedback.github.importGh` 与 `feedback.token.status` 扩展字段（`authSource`、`ghCliAvailable`、`deviceClientIdConfigured`）；支持 `ALIASAGENT_FEEDBACK_GITHUB_OAUTH_BASE` 与 `ALIASAGENT_GH_EXE` 以便离线环回测试；严格保证 `device_code` 与 `access_token` 永不落盘 `config.json` 或回显。
- [ ] 1.2 `[AliasAgent 隔离子群 B]` 在 `rust/core-host/src/native/rpc.rs` 仅注册 `device.is_none()` 下的 4 个新 RPC 并同步加入 `check_mobile` 拒绝单测；在 `feedback.rs` 补齐离线环回 mock HTTP 单测覆盖 `start -> pending -> slow_down -> authorized`、`cancel`、`expired`、`denied`、以及 `importGh` 成功/失败路径。

## 2. 纯 CLI `feedback auth` 与离线契约同步

- [ ] 2.1 `[AliasAgent 隔离子群 B]` 在 `rust/core-host/src/bin/aliasagent/feedback_cli.rs` 新增 `feedback auth status | login [--client-id <ID>] [--timeout-sec <N>] | import-gh | logout`，同步更新 `methods.json`、`rust/core-host/tests/fixtures/public_extensions_v1.json`（紧跟 `feedback.submit`）、`usage.txt` 与 `rust/core-host/src/bin/aliasagent/tests.rs`（确保 `offline_discovery_matches_the_frozen_public_contract` 与 `route_contract` 全绿）。

## 3. 桌面端「反馈问题」面板一键连接 UI

- [ ] 3.1 `[AliasAgent 隔离子群 B]` 在 `web/src/components/FeedbackPanel.tsx` 增加「连接 GitHub」区块：已连接来源徽标与「断开连接」、条件展示「一键复用本机 gh 登录」、「浏览器短码授权」（短码复制、`verificationUri` 外链、遵循 `interval`/`slow_down` 轮询与卸载自动 `cancel`）、折叠的「手动粘贴 PAT（高级）」兜底。
- [ ] 3.2 `[AliasAgent 隔离子群 B]` 在 `web/src/components/FeedbackPanel.test.tsx` 补齐组件测试覆盖 Device Flow `start -> pending -> authorized`、取消与卸载清理、`importGh` 成功/报错、以及已连接态切换与断开；确认 `tokens.test.ts` 0 违规。

## 4. 离线门禁与唯一开发版实窗验收

- [ ] 4.1 `[主 Agent / 子群自检]` 运行 `RUSTFLAGS='-D warnings' cargo test --locked --manifest-path rust/core-host/Cargo.toml -- --test-threads=1`、`npm --prefix web test -- src/components/FeedbackPanel.test.tsx src/tokens.test.ts`、`npm --prefix web run build`、`openspec validate add-github-device-flow-auth --strict`、`python scripts/sync_regression_cases.py --check` 与 `python scripts/check_native_sources.py`。
- [ ] 4.2 `[主 Agent：唯一开发版实窗 + Android 模拟器双端验收]` 原地构建唯一开发版（`16706`），在 `desktop_alerts.ps1` 监听下（使用本机环回 mock OAuth 服务验证 Device Flow 完整状态机，不触碰日常版 `16705` 且不要求真人扫码弹窗）：实测 `aliasagent --profile dev feedback auth status` 与实窗打开「反馈问题」面板核验「连接 GitHub」短码展示/复制/取消与 `gh` 检测入口，留存非交互只读桌面窗口截图；并按 `AGENTS.md` 拉起本机 Android 15 模拟器 `rustmobile` 连接唯一开发版（`16706`）（可与同批 Web change 共用同次开发版与模拟器实例，不重复起停），核验配对移动端侧栏不展示「反馈问题」/GitHub 授权入口且移动端调用全部 `feedback.github.*` RPC 被拒绝，留存非交互只读 Android 截图；确认 `desktop.alert == 0` 后经独立只读子 Agent 后审 `VERDICT: PASS` 并归档。
