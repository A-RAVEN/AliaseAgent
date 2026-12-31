## Context

- 当前仓库已具备完整基础依赖：`rust/core-host/Cargo.toml` 已包含 `reqwest 0.12`（`native-tls` + `json`）、`percent-encoding 2` 与 `windows-sys`（`Win32_Security_Credentials`）；`rust/core-host/src/caller_key.rs` 已有成熟的 Windows Credential Manager 读写范式（`CredWriteW` / `CredReadW` / `CredFree`）。
- 仓库 GitHub 远端为 `https://github.com/A-RAVEN/AliaseAgent.git`。
- 前端 `web/src/components/GlobalSettingsMenu.tsx` 的规格与测试明确钉死「设置菜单恰好 2 项（Provider 配置 / 模板配置）」，而 `web/src/App.tsx` 的 `sidebarFooter` 在 `GlobalSettingsMenu` 之上已有独立入口行（`连接手机` / `当前电脑`），最适合在不破坏既有菜单契约的前提下放置桌面端「复制 Agent 提示词」与「反馈问题」入口。

## Goals / Non-Goals

**Goals:**
- 用户在桌面界面 **1 次点击**即可复制最新、与当前版本/环境同步的外部 Agent 使用提示词；外部 Agent 也可通过 `aliasagent guide external-agent` 获取完全一致的内容。
- 用户和外部 Agent 都可通过统一入口生成脱敏反馈并提交到 `A-RAVEN/AliaseAgent` GitHub Issues：配了单仓 Fine-grained PAT 时一键直发拿回 Issue URL；没配 Token 时零门槛打开 GitHub 预填网页表单或复制 Markdown。
- 全程零新增第三方依赖、零后端服务器运维、零明文凭据落盘或回传前端。

**Non-Goals:**
- 本次不部署外部中转服务（如 Cloudflare Worker / GitHub App 服务端）；后续若面向大规模陌生公测用户需要免登录直发，可基于同一套脱敏 payload 结构无缝接入。
- 不在反馈中自动抓取或上传用户聊天正文、成员真实上下文、工具输出全文、模型 API Key 或系统全量环境变量。
- 不在远程移动端（`remoteMobile`）或受限 `?chat=participant` 通道开放本机凭据配置或外部提示词/反馈直发管理 RPC。

## Decisions

### 1. 同源外部 Agent 使用提示词（`external_guide.rs` + `external.guide` + `aliasagent guide external-agent`）
- 新增共享模块 `rust/core-host/src/external_guide.rs`，由核心（`native/rpc.rs`）和 CLI（`bin/aliasagent.rs`）通过 `#[path]` 共用，确保 UI 与 CLI 输出 100% 同源、零漂移。
- 生成函数 `render_external_agent_prompt(version, profile)` 返回清晰、可直接粘贴给任意外部编程 Agent 的中文提示词，涵盖：
  - 目标环境与调用方式（`daily` 默认直接 `aliasagent`；`dev` 使用 `aliasagent --profile dev`）；
  - 标准 4 步工作流：`dev-group list` → `dev-group open`（含角色预设 `dev-owner`/`dev-coder`/`dev-reviewer`）→ `dev-group delegate-wait`（含中文/多行用 `--text-file` 或 `--text -`）→ 超时用 `dev-group wait` / `dev-group status` / `dev-group summary`；
  - 退出码速查（`0`/`2`/`3`/`4`/`5`/`6`）与关键边界（不猜参数、先 `methods` 查看、仅在获准时加 `--auto-start-background`）；
  - **反馈闭环指引**：遇到 CLI 报错、协议异常或使用阻塞时，执行 `aliasagent feedback submit --category external-agent --title "..." --body-file ...`（或 `--dry-run` / `prepare`）自动汇总脱敏信息提交到 `A-RAVEN/AliaseAgent` Issue。
- RPC `external.guide`（无参 `{}`，只读，仅本机桌面/CLI）：返回 `{version, profile, cliCommand, repo, prompt}`，版本号统一取 `option_env!("ALIASAGENT_RELEASE_VERSION").unwrap_or("dev")`。
- CLI `aliasagent [环境选项] guide external-agent [--json]`：**离线即可运行**（通过 `profile::Options` 新增离线 profile 解析辅助函数，不提前调用需要端口的 `options.endpoint()`，确保 `--profile test` 也离线可用），默认直接把纯文本 `prompt` 打印到 stdout，传 `--json` 时输出与 `external.guide` 同结构的 JSON 对象。

### 2. 统一反馈与 GitHub Issue 提交（`native/feedback.rs` + `feedback.*` + `aliasagent feedback`）
- **凭据存储（复刻 `caller_key.rs`）**：
  - Windows Credential Manager 目标名：`AliasAgent/{profile}/feedback/github_pat`（`CRED_TYPE_GENERIC`、`CRED_PERSIST_LOCAL_MACHINE`，变长 UTF-8 字节上限 512 字节，按 `CredentialBlobSize` 读回；`CredDeleteW` 返回 `ERROR_NOT_FOUND` 视为幂等成功）。
  - `feedback.token.set` 接收 `{"token": "..."}`（去除首尾空白后须非空且不含换行/控制字符），写入凭据管理器后只返回 `{"configured": true, "repo": "A-RAVEN/AliaseAgent"}`；
  - `feedback.token.clear` 调用 `CredDeleteW`（不存在时幂等成功）返回 `{"configured": false, "repo": "A-RAVEN/AliaseAgent"}`；
  - `feedback.token.status` 只返回 `{"configured": bool, "repo": "A-RAVEN/AliaseAgent"}`，**永不返回 Token 原文或前缀**。
  - CLI `feedback submit` 的 Token 解析优先级：`ALIASAGENT_FEEDBACK_GITHUB_TOKEN` 环境变量 → 已运行核心的 `feedback.submit` RPC（由核心从 Windows Credential Manager 读取，Token 永不跨进程明文回传）。
- **脱敏诊断与 Payload 构建**：
  - 输入字段：`title`（必填，去空白非空，上限 200 字符）、`body`（必填，去空白非空，上限 16000 字符）、`category`（可选，默认 `bug`，枚举 `bug | enhancement | external-agent`）、`includeDiagnostics`（可选布尔，默认 `true`）。
  - 分类映射标签：`bug` → `["bug", "feedback"]`，`enhancement` → `["enhancement", "feedback"]`，`external-agent` → `["external-agent", "feedback"]`。
  - 开启 `includeDiagnostics` 时，仅追加固定格式的脱敏环境块：
    - `AliasAgent Version`（构建版本）
    - `Profile`（`daily` / `dev` / `test`）
    - `OS`（如 `windows x86_64`）
    - `Core`（`running` / `offline`）
  - **绝对不采集**：聊天内容、群名、工作区路径、用户环境变量、原始 `PATH`、模型/GitHub Token。
  - **预填网页链接**：用 `percent-encoding` 生成 `https://github.com/A-RAVEN/AliaseAgent/issues/new?title=...&labels=...&body=...`；若编码后 URL 超过 6000 字符，则截断 URL 中的 `body` 并提示复制完整 Markdown，保证浏览器可正常打开。
- **GitHub REST API 直发**：
  - `POST {api_base}/repos/A-RAVEN/AliaseAgent/issues`（生产固定 `https://api.github.com`，单测可注入本地 mock HTTP server 验证请求头、JSON 体、201 成功与 401/403/422/网络错误映射）；
  - 请求头：`Authorization: Bearer <token>`、`Accept: application/vnd.github+json`、`X-GitHub-Api-Version: 2022-11-28`、`User-Agent: AliasAgent/<version>`，超时 15 秒；
  - 响应 201 时返回 `{submitted: true, issueNumber, issueUrl, title, labels}`；
  - 未配置 Token 时返回 `{submitted: false, reason: "github_token_not_configured", title, labels, markdown, prefilledUrl}`（非致命错误，便于 UI 直接引导网页预填或外部 Agent 展示链接）；
  - 401/403 明确提示「GitHub Token 无效或缺少 `A-RAVEN/AliaseAgent` 仓库的 `Issues: Read and write` 权限」，且错误文本严格不包含 Token 字符串。
- **CLI 命令设计**：
  - `aliasagent [环境选项] feedback prepare --title <T> (--body <B> | --body-file <F> | --body -) [--category bug|enhancement|external-agent] [--no-diagnostics]`（纯离线，输出 JSON `{repo, title, labels, markdown, prefilledUrl}`）
  - `aliasagent [环境选项] feedback submit --title <T> (--body <B> | --body-file <F> | --body -) [--category bug|enhancement|external-agent] [--no-diagnostics] [--dry-run]`
    - 复用与 `dev-group delegate-wait` 相同的 `--body` / `--body-file` / `--body -` 严格互斥与 UTF-8 BOM 剥离逻辑；
    - `--dry-run` 纯离线运行（不连核心、不发网络请求）；非 `--dry-run` 时优先用环境变量 `ALIASAGENT_FEEDBACK_GITHUB_TOKEN` 直接发 GitHub API（离线可用）；无环境变量时若对应 profile 核心在运行则调用 `feedback.submit` RPC，核心未运行则优雅返回 `{submitted: false, reason: "github_token_not_configured", ...}` 附带 `prefilledUrl` 与 `markdown`。
- **安全边界与路由契约**：`external.guide`、`feedback.token.*`、`feedback.prepare`、`feedback.submit` 均在 `rpc.rs::route` 以无属性 `if device.is_none()` 分支注册，不加入 `check_mobile`，同步登记至 `methods.json`、`rust/core-host/tests/fixtures/public_extensions_v1.json`（不改冻结的 `public_methods_v1.txt`）及 `rpc.rs::cross_group_desktop_only`；`?chat=participant` 受限通道不可访问。

### 3. 桌面前端交互（`App.tsx` + `FeedbackPanel.tsx`）
- **侧栏页脚布局**（`App.tsx` `sidebarFooter`，仅 `!remoteMobile` 显示，不改动 `GlobalSettingsMenu` 既有两项菜单）：
  - 在 `连接手机` 与 `GlobalSettingsMenu` 之间增加一行轻量双按钮条：
    - **「复制 Agent 提示词」**（`data-testid="copy-external-agent-prompt-button"`）：点击后调 `client.request('external.guide', {})` 获取当前环境提示词并写入剪贴板，成功后按钮短暂切换为 `已复制`（2 秒自动恢复）；失败时给出轻量可见提示。
    - **「反馈问题」**（`data-testid="open-feedback-panel-button"`）：点击打开 `panel === 'feedback'` 覆盖层 `FeedbackPanel`。
- **`FeedbackPanel.tsx` 覆盖层**：
  - 严格使用项目语义 token 类名（`bg-surface`、`border-line`、`rounded-card`、`text-fg`、`text-muted` 等，确保 `tokens.test.ts` 通过）。
  - 包含：分类切换（缺陷 / 建议 / 外部 Agent）、标题与说明输入、默认勾选的「附带脱敏环境信息」开关、可折叠「预览将发送的脱敏正文」区、可折叠「GitHub 自动提交 Token 设置」区（仅显示已配置/未配置状态与保存/清除操作）。
  - 主操作按 `tokenConfigured` 自适应：
    - 已配置 Token：主按钮「提交到 GitHub Issue」（成功后展示可点击 Issue `#N` 链接与复制链接按钮），次按钮「网页打开预填」「复制 Markdown」；
    - 未配置 Token：主按钮「在 GitHub 网页打开预填表单」（调用 `window.open(prefilledUrl, '_blank', 'noopener,noreferrer')`），次按钮「复制 Markdown」。

### 4. GitHub Issue 模板
- 在 `.github/ISSUE_TEMPLATE/` 新增 `bug_report.yml` 与 `external_agent_feedback.yml`，方便通过网页打开时也有清晰的字段引导。

## Risks / Trade-offs

- **浏览器 URL 长度限制**：极长反馈正文经 URL 编码可能超出部分浏览器限制，因此 `prefilledUrl` 超过 6000 字符时自动截断 URL 中的 `body` 并提示使用「复制 Markdown」粘贴，保证网页提交永远可用。
- **GitHub Token 泄露风险**：仅使用 Windows Credential Manager 存储、永不回传前端、永不写 `config.json` 或日志，并在 UI 引导文案明确只授予单仓 `Issues: Read and write` 最小权限。
- **桌面端剪贴板权限边界**：WebView2 中优先使用 `navigator.clipboard.writeText`，若受环境限制失败则回退 `document.execCommand('copy')`（临时只读 textarea），仍失败时显示提示词供手动复制，确保永不静默失败。
