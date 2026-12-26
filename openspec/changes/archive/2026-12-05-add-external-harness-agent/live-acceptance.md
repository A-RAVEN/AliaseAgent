# live / 验收记录（add-external-harness-agent）

> **禁止额外采集对话数据。** 仅通过现有 CLI 查原群相关成员的真实上下文和已有记录，不监听、抓取、另存、导出或复制。截图只验界面，不能单凭前端消息判定对话过程。 下文为历史记录，旧取证方法不得复用。

> 按 tasks.md 的顺序逐条追加实施与实测记录。数字与命令都是实际执行的输出；没跑的
> 明确写「未跑」，不把推断写成实测。

## 3.3 本机重新生成 App Server 协议 schema（2026-12-04）

命令（MSIX 商店包，InstallLocation 现解析）：

```powershell
$pkg = Get-AppxPackage OpenAI.Codex
$pkg.Version                       # 26.1120.6357.0
$pkg.InstallLocation               # C:\Program Files\WindowsApps\OpenAI.Codex_26.1120.6357.0_x64__2p2nqsd0c76g0
& "$($pkg.InstallLocation)\app\resources\codex.exe" --version
# codex-cli 0.171.0-alpha.13.2
& "$($pkg.InstallLocation)\app\resources\codex.exe" app-server generate-json-schema --out E:\Projects\AliasAgent\build\codex-schema
```

产物：`build/codex-schema/`（仓库内忽略目录，**不入库、不作为运行时依赖**）。
`codex_app_server_protocol.v2.schemas.json` = **714 个 definitions**，与 design 的 714 一致。

逐项核对（读的是生成出来的 schema 原文，不是印象）：

| 核对项 | 结果 |
|---|---|
| `ThreadStartParams.developerInstructions` | 存在，`type: ["string","null"]` |
| `ThreadStartParams.config` | 存在，`additionalProperties: true` |
| `ThreadStartParams.approvalPolicy` | `AskForApproval`（含 `"never"`）；`sandbox` = `SandboxMode`（`read-only` / `workspace-write` / `danger-full-access`） |
| `ThreadStartParams.model` / `cwd` | 存在（string/null） |
| `ThreadResumeParams.threadId` | 存在且 required；`developerInstructions` 同样存在 |
| `TurnStartParams.developerInstructions` | **不存在**（人格是 thread 级参数，已核销） |
| `TurnStartParams` 其它字段 | `input`（required，`UserInput[]`）、`model`、`effort`（`ReasoningEffort`，非空字符串）、`cwd`、`sandboxPolicy`、`summary` |
| `TurnInterruptParams` / `TurnInterruptResponse` | 均存在（`threadId` + `turnId`；response 无字段） |
| `ThreadTokenUsage` | `{last, total, modelContextWindow}`；`last`/`total` = `TokenUsageBreakdown{inputTokens, outputTokens, cachedInputTokens, reasoningOutputTokens, totalTokens}` |
| `ThreadTokenUsageUpdatedNotification` | 存在（`threadId` + `turnId` + `tokenUsage`） |
| `ModelListParams` / `ModelListResponse` | `cursor` / `limit` / `modelProvider` / `includeHidden`；`data` / `nextCursor` |
| `Model` | 含 `id` / `displayName` / `inputModalities` / `supportedReasoningEfforts` / `defaultReasoningEffort` |
| `TurnCompletedNotification` | **只有 `threadId` + `turn`**；`turn.status` ∈ `completed / interrupted / failed / inProgress`，**没有 usage 字段** |
| `TurnStatus` | 同上四值；失败原因在 `turn.error.message`（`TurnError`） |
| `ServerNotification` 方法名 | 87 条，本轮用到：`thread/started`、`turn/started`、`turn/completed`、`item/started`、`item/completed`、`item/agentMessage/delta`、`thread/tokenUsage/updated`、`error`、`thread/compacted` |
| `UserInput` 文本项 | `{type:"text", text:"...", text_elements?:[]}` |

**对 design 假设的两处修正（按 schema 原文，后续任务照此实现）**：

1. usage **不在** `turn/completed` 里，而在 `thread/tokenUsage/updated` 通知里（`tokenUsage.last` / `total`）。任务 5.3 按这个事实映射计量；缺失字段按 0 + 一行日志。
2. 没有 `turn.failed` 方法：turn 失败表现为 `turn/completed` 的 `turn.status = "failed"`（`turn.error.message` 给原因），另有独立的 `error` 通知（`willRetry`）。任务 5.4 两条都当失败信号。

> 单文件版 schema（`v2/` 目录与 bundle 都是生成产物）只在 apply 期间作对照源；实现只依赖上表里已核实的方法/字段。
