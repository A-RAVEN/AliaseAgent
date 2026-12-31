## ADDED Requirements

### Requirement: CLI 提供同源的外部 Agent 使用提示词导出
CLI SHALL 提供离线可用的 `aliasagent [环境选项] guide external-agent [--json]` 子命令，核心 SHALL 提供只读本机管理 RPC `external.guide`；两者共用同一份生成逻辑，按当前版本与目标环境（`daily` / `dev`）输出可直接交给外部编程 Agent 的完整使用提示词（包含 `dev-group` 协作流程、退出码说明与问题反馈方式）。

#### Scenario: 离线导出当前环境的外部 Agent 提示词
- **WHEN** 在核心未启动时运行 `aliasagent guide external-agent` 或 `aliasagent --profile dev guide external-agent --json`
- **THEN** 命令返回退出码 `0`，前者向 stdout 输出包含对应版本、目标环境调用命令、`dev-group` 工作流与 `feedback` 指引的纯文本提示词，后者输出含 `version`、`profile`、`cliCommand`、`repo`、`prompt` 的合法 JSON 对象

#### Scenario: 管理 RPC 与 CLI 输出保持同源一致
- **WHEN** 桌面端或管理 CLI 调用 `external.guide`
- **THEN** 返回的 `prompt` 与同环境 `aliasagent guide external-agent` 一致；该 RPC 仅限本机桌面/管理入口，受限 `?chat=participant` 与远程移动端不可调用

### Requirement: CLI 与核心提供统一的脱敏反馈及 GitHub Issue 提交能力
核心 SHALL 提供本机管理 RPC `feedback.token.status`、`feedback.token.set`、`feedback.token.clear`、`feedback.prepare` 与 `feedback.submit`；CLI SHALL 提供 `aliasagent [环境选项] feedback prepare` 与 `aliasagent [环境选项] feedback submit`（支持 `--title`、`--body`/`--body-file`/`--body -` 严格互斥及 UTF-8 BOM 剥离、`--category`、`--no-diagnostics` 与 `--dry-run`）。可选 GitHub Fine-grained PAT SHALL 仅存于系统凭据管理器（或命令行显式环境变量），MUST NOT 明文落盘至 `config.json` 或由任何 RPC/错误回显。自动附加的环境诊断信息 SHALL 仅包含脱敏基础元数据（版本、profile、操作系统、核心状态），MUST NOT 包含聊天正文、凭据、密钥或全量环境变量。

#### Scenario: 未配置 GitHub Token 时生成脱敏预览与预填链接
- **WHEN** 未配置 GitHub Token 时运行 `aliasagent feedback prepare` 或 `aliasagent feedback submit`
- **THEN** 输出结构化 JSON，包含脱敏 `markdown` 与指向 `https://github.com/A-RAVEN/AliaseAgent/issues/new?...` 的 `prefilledUrl`（超长正文自动截断 URL `body` 防止超限）；`submit` 返回 `submitted: false` 与 `reason: "github_token_not_configured"`，不发出无效网络请求

#### Scenario: 配置单仓 GitHub Token 后直接提交 Issue 并隔离凭据
- **WHEN** 通过 `feedback.token.set` 或环境变量提供有效 GitHub Token 后调用 `feedback.submit` / `aliasagent feedback submit`
- **THEN** 向 GitHub REST API（`/repos/A-RAVEN/AliaseAgent/issues`）提交脱敏标题、正文与分类标签，返回 `{submitted: true, issueNumber, issueUrl, title, labels}`；`feedback.token.status` 仅返回 `configured: true` 而不回显 Token；`--dry-run` 仅返回预览而不发网络请求；Token 无效或权限不足时返回明确中文错误且不泄漏 Token

#### Scenario: 反馈正文来源参数非法或越权通道访问被拒绝
- **WHEN** `feedback prepare|submit` 同时传入 `--body` 与 `--body-file`、传入空标题/空正文，或通过远程移动端 / `?chat=participant` 调用 `feedback.*` RPC
- **THEN** CLI 在联网前以退出码 `2` 拒绝；越权通道被核心拒绝且不触碰凭据或外部网络
