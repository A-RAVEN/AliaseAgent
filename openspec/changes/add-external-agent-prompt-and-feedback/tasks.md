## 1. 共享提示词生成与核心反馈服务（Rust `core-host`）

- [ ] 1.1 新增共享模块 `rust/core-host/src/external_guide.rs`：实现同源的 `render_external_agent_prompt(version, profile)` 与 JSON 载荷构造，覆盖 `dev-group` 工作流、退出码说明与 `aliasagent feedback` 问题上报指引，补齐单测。
- [ ] 1.2 新增反馈模块 `rust/core-host/src/native/feedback.rs`：
  - 复刻 `caller_key.rs` 实现 Windows Credential Manager 存取/删除 `AliasAgent/{profile}/feedback/github_pat`（绝不写 `config.json`，绝不回显 Token）；
  - 实现脱敏诊断拼接、分类标签映射、`prefilledUrl` 构造（超 6000 字符安全截断提示）与 `reqwest` 提交 GitHub REST API `POST /repos/A-RAVEN/AliaseAgent/issues`（支持测试注入本地 mock API 地址）；
  - 补齐单测覆盖脱敏、URL 截断、201 成功、无 Token 降级、401/403 错误且不泄漏 Token。
- [ ] 1.3 在 `rust/core-host/src/native/rpc.rs`（无属性 `if device.is_none()` 路由 + `cross_group_desktop_only`）、`rust/core-host/src/bin/aliasagent/methods.json` 与 `rust/core-host/tests/fixtures/public_extensions_v1.json`（不动冻结的 `public_methods_v1.txt`）注册本机管理 RPC：`external.guide`、`feedback.token.status`、`feedback.token.set`、`feedback.token.clear`、`feedback.prepare`、`feedback.submit`，更新对应 Rust 路由测试。

## 2. 管理 CLI 子命令（`aliasagent`）

- [ ] 2.1 在 `rust/core-host/src/bin/aliasagent/profile.rs` 暴露离线 profile 解析辅助方法，并在 `rust/core-host/src/bin/aliasagent.rs` 与 `rust/core-host/src/bin/aliasagent/usage.txt` 新增：
  - `aliasagent [环境选项] guide external-agent [--json]`（离线可用）；
  - `aliasagent [环境选项] feedback prepare` 与 `aliasagent [环境选项] feedback submit`（支持 `--title`、`--body`/`--body-file`/`--body -` 严格互斥与 UTF-8 BOM 剥离、`--category`、`--no-diagnostics`、`--dry-run`，优先读 `ALIASAGENT_FEEDBACK_GITHUB_TOKEN` 或走核心 RPC）。
- [ ] 2.2 在 `rust/core-host/src/bin/aliasagent/tests.rs` 补齐 CLI 单测（离线 `guide external-agent`、`feedback prepare` 参数互斥/BOM/空值退出码 `2`、`--dry-run`、无 Token 降级与 mock GitHub HTTP 提交）。

## 3. 桌面 Web 界面与仓库 Issue 模板

- [ ] 3.1 新增仓库 GitHub Issue 模板：`.github/ISSUE_TEMPLATE/bug_report.yml` 与 `.github/ISSUE_TEMPLATE/external_agent_feedback.yml`。
- [ ] 3.2 新增 `web/src/components/FeedbackPanel.tsx` 并接入 `web/src/App.tsx` 与 `web/src/protocol.ts`：
  - 在 `sidebarFooter`（仅 `!remoteMobile`）新增「复制 Agent 提示词」（1 次点击复制并显示 2 秒「已复制」）与「反馈问题」按钮，保持 `GlobalSettingsMenu` 恰好 2 项不变；
  - `FeedbackPanel` 支持分类、标题/描述、脱敏环境信息开关与预览、可选 GitHub Token 状态/保存/清除、直接提交 Issue（展示链接）或网页预填打开 / 复制 Markdown，严格使用设计 token。
- [ ] 3.3 新增 `web/src/components/FeedbackPanel.test.tsx` 及侧栏页脚单测，运行 `npm --prefix web run test`、`npm --prefix web run build` 与 `tokens.test.ts`。

## 4. 文档同步、真实验收与归档

- [ ] 4.1 更新 `Docs/user-guide/external-dev-workflow.md`、`Docs/Regression/core.md`、`Docs/RoadMap.md` 并运行 `python scripts/sync_regression_cases.py --check` 与 `python scripts/check_native_sources.py`。
- [ ] 4.2 原地构建唯一开发版，通过 CLI 实测 `guide external-agent`、`feedback prepare`、`feedback submit --dry-run`、`feedback.token.status`，并截取桌面开发版真实 GUI（侧栏「复制 Agent 提示词」与「反馈问题」面板）；完成独立只读复审后归档。
