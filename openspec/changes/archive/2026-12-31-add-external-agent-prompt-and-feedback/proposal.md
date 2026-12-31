## Why

随着 AliasAgent 1.8.8 正式版进入固定目录并加入用户 `PATH`，外部编程 Agent（Antigravity、Claude Code、Codex 等）开始频繁通过 CLI 接入本机 AliasAgent 协作。目前缺少两项基础配套设施：
1. **缺少一键交给外部 Agent 的标准使用说明**：每次都要手工整理发给外部 Agent 的提示词，既容易漏掉 `dev-group` 正确用法和退出码约定，也容易随版本迭代过时。
2. **缺少稳定、低摩擦的统一反馈收集机制**：用户或外部 Agent 在使用过程中遇到 CLI 报错、协议异常或体验问题时，只能口头描述或手工整理环境信息去提 Issue，无法自动脱敏汇总并稳定沉淀到 GitHub 仓库（`A-RAVEN/AliaseAgent`）。

## What Changes

1. **同源外部 Agent 使用提示词（一键复制按钮 + 等价 CLI）**
   - 在 Rust 侧提供单一事实来源的外部 Agent 使用指南生成逻辑，自动填当前版本号、当前环境（`daily`/`dev`）、`aliasagent` 调用方式、`dev-group` 常用子命令与问题反馈入口。
   - 新增只读管理 RPC `external.guide` 与离线可用的 CLI 子命令 `aliasagent guide external-agent [--json]`。
   - 在桌面端左侧栏页脚（仅本机桌面端，不改变 `GlobalSettingsMenu` 既有的 2 项契约）增加一键 **「复制 Agent 提示词」** 按钮，点击即复制到剪贴板并给出「已复制」状态反馈。

2. **统一脱敏反馈与 GitHub Issue 提交设施（CLI + UI + Issue 模板）**
   - 新增仓库 GitHub Issue 表单模板：`.github/ISSUE_TEMPLATE/bug_report.yml` 与 `.github/ISSUE_TEMPLATE/external_agent_feedback.yml`。
   - 在 Rust 核心与 CLI 新增反馈与凭据管理能力：
     - 可选单仓 GitHub Fine-grained PAT（仅需 `A-RAVEN/AliaseAgent` 的 `Issues: Read and write`）存入 Windows Credential Manager（复用既有 `caller_key.rs` 的 `CredWriteW`/`CredReadW` 模式，绝不明文落 `config.json`，绝不回显给前端或日志）；CLI 同时支持环境变量 `ALIASAGENT_FEEDBACK_GITHUB_TOKEN`。
     - 管理 RPC：`feedback.token.status`、`feedback.token.set`、`feedback.token.clear`、`feedback.prepare`、`feedback.submit`（仅限本机桌面/管理 CLI，严格拒绝 `?chat=participant` 与远程移动端）。
     - CLI 子命令：`aliasagent feedback prepare` 与 `aliasagent feedback submit`（支持 `--title`、`--body` / `--body-file` / `--body -`、`--category`、`--no-diagnostics`、`--dry-run`）。
     - **双路径自然兜底**：配置了 Token 时直接调用 GitHub REST API `POST /repos/A-RAVEN/AliaseAgent/issues` 创建 Issue 并返回编号与链接；未配置 Token 时自动返回预填好的 `https://github.com/A-RAVEN/AliaseAgent/issues/new?...` 网页链接与脱敏 Markdown 正文。
     - **默认安全脱敏**：自动附带的环境诊断仅含版本号、操作系统、profile 与核心运行状态，绝不包含聊天正文、附件、Token、密钥或完整环境变量。
   - 在桌面端左侧栏页脚增加 **「反馈问题」** 按钮，打开轻量 `FeedbackPanel` 覆盖层，支持填写标题/说明/分类、预览脱敏正文、可选配置/清除 GitHub Token、直接提交 GitHub Issue 或打开浏览器预填表单 / 复制 Markdown。

## Capabilities

### New Capabilities
- 无新增独立能力域（能力自然归属既有 CLI 与 Web 管理界面规格）。

### Modified Capabilities
- `agent-management-cli`：新增 `guide external-agent` 与 `feedback prepare|submit` 子命令及配套 `external.guide`、`feedback.*` 本机管理 RPC 规范。
- `web-management-ui`：新增桌面端侧栏页脚「复制 Agent 提示词」一键按钮与「反馈问题」覆盖层（`FeedbackPanel`）交互规范，并保持 `GlobalSettingsMenu` 既有两项菜单不变。

## Impact

- Rust 核心与 CLI：`rust/core-host/src/external_guide.rs`（新增）、`rust/core-host/src/native/feedback.rs`（新增）、`rust/core-host/src/bin/aliasagent.rs`、`rust/core-host/src/bin/aliasagent/profile.rs`、`rust/core-host/src/bin/aliasagent/methods.json`、`rust/core-host/src/bin/aliasagent/usage.txt`、`rust/core-host/tests/fixtures/public_extensions_v1.json`、`rust/core-host/src/native/rpc.rs`
- Web 前端：`web/src/components/FeedbackPanel.tsx`（新增）、`web/src/App.tsx`、`web/src/protocol.ts` 及配套 Vitest 单测
- 仓库与文档：`.github/ISSUE_TEMPLATE/bug_report.yml`、`.github/ISSUE_TEMPLATE/external_agent_feedback.yml`、`Docs/user-guide/external-dev-workflow.md`、`Docs/Regression/core.md`
- 零新增第三方 Rust / npm 依赖（直接复用现有 `reqwest`、`percent-encoding`、`windows-sys` 与 `lucide-react`）。
