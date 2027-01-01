# 外部编程 Agent 协作流（纯 CLI）

本指南介绍外部编程 Agent（如 Antigravity、Claude Code、Codex 等）如何以**真实外部作者身份**接入本机 AliasAgent：一键建开发群、按角色分工派发编码与代码审查任务、阻塞等待结果并读回结构化交付摘要。

> **CLI 入口**：本机正式版通过 `scripts/install_windows_release.ps1 -UpdateUserPath` 安装后，固定目录 `%LOCALAPPDATA%\Programs\AliasAgent\app\aliasagent.exe` 已加入用户 `PATH`，外部 Agent 可直接调用 `aliasagent`（默认 `--profile daily`）；仓库开发版继续使用 `.\scripts\aliasagent.cmd --profile dev`。
> **一键导出外部 Agent 提示词与统一反馈**：桌面端左侧栏页脚提供「复制 Agent 提示词」与「反馈问题」入口；等价 CLI 为离线可用的 `aliasagent guide external-agent [--json]`，以及脱敏反馈命令 `aliasagent feedback prepare|submit --title "<标题>" --body-file <说明.txt> [--category external-agent]`（支持 Windows 凭据管理器或 `ALIASAGENT_FEEDBACK_GITHUB_TOKEN` 单仓 Fine-grained PAT 直发 GitHub Issue，未配置时自动返回预填网页链接）。

> **权限边界**：`?chat=participant` 通道始终严格非管理化（禁止执行管理 RPC），`participant events` 保持纯事件无正文；`dev-group`（`open` / `list` / `delegate-wait` / `wait` / `status` / `summary` / `resume` / `workspace-status` / `workspace-merge` / `workspace-reclaim`，共 10 个子命令）与 `participant` 是本机管理 CLI 的客户端组合命令。

## 1.5 按需后台静默拉起桌面壳（`--auto-start-background`）

默认情况下，`aliasagent dev-group` **不会**擅自启停任何桌面实例，只连接已运行的本机核心。

若希望在目标环境尚未启动时由外部 Agent 自动在后台托盘拉起（零全屏弹窗、不抢当前输入焦点，并在委托派发与完成时在右下角弹出可点击直达目标群的托盘提示气泡），可显式开启：

- **CLI**：`dev-group` 全部 10 个子命令（`open` / `list` / `delegate-wait` / `wait` / `status` / `summary` / `resume` / `workspace-status` / `workspace-merge` / `workspace-reclaim`）支持无值布尔开关 `--auto-start-background`（默认关闭，重复传报退出码 `2`）：

```powershell
& .\scripts\aliasagent.cmd --profile dev dev-group list --auto-start-background
```

- **同源与安全边界**：
  - 仅支持 `daily` 或 `dev`，拒绝 `--profile test`（退出码 `2`）；外部编程 Agent 无人值守规范下仍不得擅自对 `--profile daily` 启用。
  - 先做目标端口 TCP 探测：端口已有监听时**绝不拉起新进程**，直接走既有 `core.ping` 身份/数据根校验（不符时保持退出码 `3`）。
  - 仅在 TCP 不可达时按严格同源布局定位 `AliasAgent.Desktop.exe`（发布目录须与 `release-manifest.json` 同目录；开发版仅使用同仓 `shell/dist/AliasAgent.Desktop.exe`），在 Windows 优先以 `CREATE_BREAKAWAY_FROM_JOB | CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW | DETACHED_PROCESS` 脱离父 Job Object 启动 `--profile <daily|dev> --background`（若父作业禁止 breakaway 则自动回退常规后台启动并在 stderr 给出提示），原样透传显式 `--port`/`--config`（不传 `--exit-stdin`），轮询 `core.ping` 最多 30 秒核验通过后继续原操作。

## 1. 登记外部调用者身份

先在当前环境登记一次外部调用者身份，获取 `callerId`（本机 Windows 凭据绑定自动创建）：

```powershell
'{"name":"Antigravity"}' | & .\scripts\aliasagent.cmd --profile dev call caller.register
```

将返回的 `callerId` 写入调用环境（或在命令中传 `--caller-id`）：

```powershell
$env:ALIASAGENT_CALLER = "<登记返回的 callerId>"
```

### 在线监听与 1 对 1 外部直聊房（`participant listen` / `caller.direct.open`）

外部 Agent 可以以「在线」状态保持实时收信，既能在 1 对 1 零内部成员直聊房中与用户直接收发文字、图片与通用文件（零内部模型费用），也能在普通多人群中通过 `@<外部调用者名>` 被即时唤醒：

1. **打开或复用 1 对 1 直聊房（幂等，仅本机管理入口；桌面左侧栏亦提供一键入口）**：
   ```powershell
   '{"callerId":"<callerId>"}' | & .\scripts\aliasagent.cmd --profile dev call caller.direct.open
   ```
2. **保持在线并实时流式接收事件（按行输出 NDJSON，绝不读 stdin；`--once` / `--wait-ms` 支持单次阻塞等待）**：
   ```powershell
   & .\scripts\aliasagent.cmd --profile dev participant listen --caller-id $env:ALIASAGENT_CALLER
   ```
   - 建连期间 `caller.list`、侧栏直聊房与群成员面板实时显示绿色「在线」点；客户端退出、心跳超时或 `caller.revoke` 后自动切回「离线」。
   - 收到 `mention` 事件后，用 `aliasagent participant read` 读取正文与只读附件元数据（含图片与通用文件路径），再用 `aliasagent participant post` 回复（非前台同群时桌面端自动在右下角弹出无正文托盘提醒，点击直达该房）。
   - 在普通多人群中仅 `@<外部调用者名>` 发言会直接短路唤醒外部 Agent，不触发任何内部成员模型调用；同时 `@` 外部与内部成员时双边生效。

可先通过 `template.list` 查看内置的只读软件开发角色预设 `rolePresets`（`dev-owner`、`dev-coder`、`dev-reviewer`），再按需用 `template.save` 保存对应模板（见 [Agent 模板](agent-templates.md)）。

## 2. 使用 `aliasagent dev-group` 组合命令

### 创建开发群并授予外部参与权限（`dev-group open`）

`--owner` 与 `--member` 支持向后兼容的 `<名称>:<模板>[:<角色预设>]`（两段时与旧调用完全一致）：

```powershell
& .\scripts\aliasagent.cmd --profile dev dev-group open `
  --title "登录模块重构" `
  --workspace "E:\Projects\MyRepo" `
  --owner "开发群主:general:dev-owner" `
  --member "开发编码员:general:dev-coder" `
  --member "代码审查员:general:dev-reviewer" `
  --caller-id $env:ALIASAGENT_CALLER
```

- 自动先核验核心 `atomicGroupCreate` 能力，携带 `clientRequestId` 原子建群，再调用 `group.participant.grant` 授予 `read` / `send` / `delegate` 权限。
- **角色预设（第 3 段，可选）**取自 `template.list` 的只读 `rolePresets`：`dev-owner`、`dev-coder`、`dev-reviewer`。
  - 只要有一位成员指定了预设，CLI 会在 `group.create` 之前调用一次 `template.list`：未知预设名、缺失模板、或命中对象的 `tools` 不是数组时直接返回退出码 `2` 的输入错误（错误文案列出可用预设名），**不会**发出 `group.create`，也不会留下半成品群。
  - 工具集取 `preset.tools ∩ 模板 tools`（保持预设顺序、去除重复、只收紧不越权）：`dev-owner` / `dev-reviewer` 仅保留只读与命令类工具（**不含** `write_file` / `edit_file`），`dev-coder` 保留完整编码工具（含 `write_file` / `edit_file`）。模板未开放而跳过的预设工具记入 `omittedTools`；若目标为 `codex` / `antigravity` 外部执行器模板且 `omittedTools` 非空，会在 `appliedPresets` 额外给出 `providerKind` 与可读 `hint`（同步 stderr 提示），说明群聊只读沙箱依赖模板勾选的 AliasAgent 工具桥并指引通过模板编辑或 `template.save` 补勾。
  - 预设的 `systemPrompt` 作为 `overrides.systemPromptAppend`，与 `overrides.toolsSubset` 一并嵌入同一次 `group.create`，不新增任何写 RPC，`clientRequestId` 幂等语义不变。
  - 未指定任何预设时，行为与旧版本完全一致（零额外 `template.list` 调用，输出字段不变）。
- stdout 返回单个 JSON 对象，包含 `groupId`、`ownerMemberId`、`members`、`callerId`、`participantId` 和 `clientRequestId`；指定了预设时额外带 `appliedPresets`（按 `owner` 优先、其余按 `members` 传入顺序，仅含指定预设的成员）：

```json
{
  "groupId": "...",
  "appliedPresets": [
    {
      "name": "代码审查员",
      "templateName": "general",
      "rolePreset": "dev-reviewer",
      "toolsSubset": ["read_file", "list_dir", "get_current_time", "glob_file", "grep_file", "run_command", "job_output", "job_list", "job_kill", "read_spill"],
      "omittedTools": []
    }
  ]
}
```

### 按工作区列出现有开发群（`dev-group list`）

```powershell
& .\scripts\aliasagent.cmd --profile dev dev-group list --workspace "E:\Projects\MyRepo" --limit 20
```

- 纯只读查询 `group.list`，按规范化工作区路径（跨斜杠/Windows 盘符大小写一致）过滤并忽略无工作区群，按 `updatedAt` 降序返回 `{groups: [{groupId, title, workspace, ownerMemberId, memberCount, updatedAt}], totalMatched}`（`memberCount` 仅统计未移除成员）。

### 以真实外部作者身份委托并等待交付（`dev-group delegate-wait`）

```powershell
& .\scripts\aliasagent.cmd --profile dev dev-group delegate-wait `
  --group $groupId `
  --text "请开发编码员修复 parser 空行处理并补单测，再请代码审查员只读核查 diff 后汇总结论。" `
  --timeout-ms 120000
```

- 委托正文三种来源**严格三选一且互斥**（重复传同一选项也报错）：
  - `--text 内容`：内联正文（向后兼容，原样行为）。
  - `--text-file 路径`：读取 UTF-8 文件（可含多行、英文双引号），在 Windows 终端无需手工转义引号。
  - `--text -`：从标准输入读取至 EOF，便于管道传入长文本。
- 三种来源统一先 `.strip_prefix('\u{feff}')` 剥离可选 UTF-8 BOM 再判非空（仅 BOM/纯空白也报错），正文内容本身原样提交（不 trim）；文件缺失/非 UTF-8/标准输入读取失败与互斥混用一律返回输入错误（退出码 `2`），且**在连接核心前**就拦截。

```powershell
# 含多行中文与英文双引号的需求写入 UTF-8 文件（可带 BOM），无需手工转义
$OutputEncoding = [System.Text.UTF8Encoding]::new($false)
@'
请修复 parser 空行处理并补单测。
验收要求：错误文案必须包含 "找不到这条回执"。
'@ | Set-Content -LiteralPath .\requirement.txt -Encoding utf8
& .\scripts\aliasagent.cmd --profile dev dev-group delegate-wait --group $groupId --text-file .\requirement.txt --timeout-ms 120000

# 或从标准输入（stdin）读取至 EOF 派发
"请修复 parser 空行处理并补单测" | & .\scripts\aliasagent.cmd --profile dev dev-group delegate-wait --group $groupId --text -
```

- 默认等待超时为 `60000` 毫秒（与 `task wait` 的 60 秒默认口径一致），可通过 `--timeout-ms` 调整。
- 使用 `ALIASAGENT_CALLER`（或 `--caller-id`）通过受限参与者通道提交 `participant delegate`，内部静默轮询无正文的 `participant events`（CLI 等待全程至多在 stderr 打印 1 次等待提示，不随轮询重复刷屏），最后调用显式 `participant receipt`（持 `can_read` 时附带只读公开 `delivery.{publicSeqs, works}` 摘要）和 `participant read` 组装单个结构化 JSON 返回；输出的 `clientRequestId` 与 `requestId` 均为回执中的规范值。
- 退出码保持统一口径：`0` 完成且无未结单工单、`2` 输入错误、`3` 连接或身份错误、`4` RPC 拒绝、`5` 等待超时、`6` 任务失败/取消、`7` 委托已收尾但仍有未结单工单（如群主仅留 `open` 工单未派活，stdout 含 `incompleteWorks: true`、`unfinishedWorks` 与 `hint`，`dev-group resume` 还会对原待续工单 ID 执行一次只读 `group.work.list` 跨轮复核防漏报）。

### 失败或中断后一键安全续跑（`dev-group resume`）

```powershell
# 1. 先只读预览将要发给群主的续跑提示（零写入，无需 --caller-id）
& .\scripts\aliasagent.cmd --profile dev dev-group resume --group $groupId --dry-run

# 2. 确认无阻塞后正式续跑并等待终态
& .\scripts\aliasagent.cmd --profile dev dev-group resume --group $groupId --caller-id $env:ALIASAGENT_CALLER --note "优先修完剩余单测" --timeout-ms 120000
```

- **三道程序守门**：
  1. 群链仍在运行（`chain.status == "running"`、`runningSteps`/`runningMemberIds` 非空）或存在在途 `backgroundJobs` 时，向 stderr 输出结构化 JSON 并以退出码 `4` 拒绝，绝不叠发委托；
  2. 在未结单筛选前检查全量 `works[]` 重启阻塞（`restartBlocked` / `hasUnknownOperation`）与 `pendingDirectOperations`，命中即向 stderr 输出阻塞清单与 `resolveHint` 并以退出码 `4` 拒绝，绝不自动核销；
  3. 排除终态（`done` / `cancelled` / `withdrawn` / `rejected` / `failed`）后无未结单工作、无 `chain.error` 且未传 `--note` 时，向 stdout 幂等返回 `{"resumed": false, "reason": "nothing_to_resume", ...}` 并退出 `0`。
- 正式委托在模型上下文里标注为「应用外委托方（已获本群委托权限） <name> [<participantId>]」（仅当调用者在该群持有 `delegate` 且未被撤销），群主可据此直接派工而无需二次确认；同一调用者的 `participant post` 仍严格标注为「应用外参与者（非用户授权） <name> [<participantId>]」。

### 超时后只读续等既有委托（`dev-group wait`）

```powershell
& .\scripts\aliasagent.cmd --profile dev dev-group wait `
  --group $groupId `
  --request-id $requestId `
  --timeout-ms 120000
```

- `--request-id` 既接受客户端幂等键 `clientRequestId`，也接受服务端生成的 `requestId`（即 `delegate-wait` 超时返回 JSON 中的两个 ID 任一）。CLI 先按 `clientRequestId` 查 `participant receipt`，**仅当**核心返回 `-32602` 且消息含「找不到这条回执」时才回退按 `requestId` 重查一次并固定命中的查询键；权限拒绝等其他 `-32602` 不会误触发二次查询；两次都未命中保持退出码 `4`。
- 回执命中后**回填规范的 `clientRequestId` 与 `requestId`**（来自 `latest` 回执，不照抄入参），纯只读续等终态并读回完整 `delivery` 与 `messages`，**绝不重复委托**。
- 若传入的是普通 `post` 发言（`status="published"`、`requestId=null`），直接返回退出码 `2` 的输入错误，不空转至超时。
- `--request-id` 一次只传一个 ID；若在其他入口（如显式 `participant` `receipt`）同时提供 `clientRequestId` 与 `requestId`，核心要求两者必须指向同一条回执。

### 只读查看进度与重启阻塞诊断（`dev-group status`）

```powershell
& .\scripts\aliasagent.cmd --profile dev dev-group status --group $groupId
& .\scripts\aliasagent.cmd --profile dev dev-group status --group $groupId --request-id $clientRequestIdOrRequestId
& .\scripts\aliasagent.cmd --profile dev dev-group status --group $groupId --send-id $clientSendId
```

- 纯只读聚合命令（`--group G [--request-id K] [--send-id S]`），零写入、不放宽重启安全边界：依次调用 `group.chain`（链状态/轮数/触发序号/停止原因/运行中成员/`runningSteps`/步骤计数）、`group.work.list`（全量工单与 `pendingDirectOperations[]`）、仅对含 `operations.started > 0` 或 `operations.unknown > 0` 的工单按需调用 `group.work.get`、可选的 `group.delegation.get`（`--request-id` 先按 `requestId` 查，未命中再以 `{"sourceGroupId":"@caller","clientRequestId":K}` 回退并在客户端按 `groupId` 筛选，设置了 `ALIASAGENT_CALLER` 时优先匹配 `callerId`）与按 `nextCursor` 翻页的 `group.task.get`（`pageSize: 100`，安全上限 20 页，达上限时在 `task.truncated` 标 `true`）。
- **顶层 `report.runningSteps`**：直接从 `group.chain.runningSteps` 透出当前活跃成员步（`stepId`/`attemptId`/`memberId`/`memberName`/`correctionsUsed`/`gatewayAttempts`/`startedAt`/`elapsedMs`/脱敏 `lastCorrectionReason`/`canSkip`，以及无正文的 `progressSeq`/`phase`/`phaseLabel`/`activeTool`/`toolCallsCompleted`/`lastActivityAt`），无需另查 `group.list` 即可定位卡顿步骤并用返回的 `stepId` 调用 `aliasagent call group.step.skip`。旧核心没有该字段时输出空数组，缺新六项时按老格式输出。
- **顶层 `report.backgroundJobs`**：直接从 `group.chain.backgroundJobs` 透出当前在途后台作业（`jobId`/`kind`/`memberId`/`memberName`/`startedAt`/`elapsedMs`/`lastOutputAt`/`silentMs`/`stdoutBytes`/`stderrBytes`/`progressSeq`/`canKill`，零命令正文与输出正文），旧核心回退为空数组 `[]`。拿到 `jobId` 后用 `aliasagent call group.job.kill` 精准终止那一个后台命令，不取消其他并发成员或整条委托。
- 返回结构化 JSON：

```json
{
  "groupId": "...",
  "chain": {"status": "running", "rounds": 2, "triggerSeq": 9, "stopReason": null, "error": null, "runningMemberIds": ["..."], "stepCount": 3},
  "runningSteps": [
    {
      "groupId": "...",
      "clientSendId": "...",
      "stepId": "...",
      "attemptId": "...",
      "memberId": "...",
      "memberName": "编码员",
      "startedAt": 1700000000000,
      "elapsedMs": 1500,
      "correctionsUsed": 2,
      "gatewayAttempts": 3,
      "lastCorrectionReason": "成员未按约定提交本轮回复",
      "canSkip": true,
      "progressSeq": 12,
      "phase": "tool",
      "phaseLabel": "正在执行工具",
      "activeTool": "run_command",
      "toolCallsCompleted": 4,
      "lastActivityAt": 1700000002400
    }
  ],
  "works": [
    {
      "id": "W...",
      "title": "...",
      "state": "active",
      "runner": "...",
      "executionId": "E-old",
      "updatedAt": 1700000000000,
      "operations": {"started": 1},
      "restartBlocked": true,
      "hasUnknownOperation": false,
      "executionIds": ["E-old"],
      "resolveHint": {
        "method": "group.work.resolve",
        "params": {"groupId": "...", "id": "W...", "requestId": "<new-idempotency-key>"},
        "executionIds": ["E-old"]
      }
    }
  ],
  "pendingDirectOperations": [],
  "requestedRequestId": "...",
  "delegation": {"requestId": "...", "clientRequestId": "...", "clientSendId": "...", "groupId": "...", "status": "running"},
  "task": {
    "clientSendId": "...",
    "status": "running",
    "pages": 1,
    "publicMessageCount": 2,
    "toolSummaryCount": 3,
    "workEventCount": 1,
    "nextCursor": null,
    "truncated": false,
    "metering": {
      "requests": 5,
      "uncached_input_tokens": 1200,
      "cache_read_input_tokens": 180000,
      "cache_creation_input_tokens": 12000,
      "cache_hit_ratio": 0.9317,
      "prefix_changes": 1,
      "cacheAnomaly": null
    }
  }
}
```

- **实时与终态缓存计量（`task.metering` / `cacheAnomaly`）**：`group.task.get`（本机管理通道，非 `publicOnly`）直接聚合 `gateway_attempts`，在任务运行中与终态均返回 `uncached_input_tokens`、`cache_read_input_tokens`、`cache_creation_input_tokens`、`cache_hit_ratio`、`prefix_changes` 与 `cacheAnomaly`；若触发连续大上下文低命中告警或 `cache_miss_storm_stopped` 可恢复保护中止，会在 `task.cacheAnomaly` 中直接透出（未上报缓存字段的本地非缓存模型保持 `cache_hit_ratio: null`，不触发误报）。

- **重启阻塞诊断在 `executions[]` 的同一条记录行内判定**（绝不跨行聚合）：`decision=="started" && live==false && endReason=="core_restarted"` → `restartBlocked: true`；`decision=="unknown"`（重启时视频工具转未知）→ `hasUnknownOperation: true`。历史重启已核销（`decision=="operator_reconciled"`）而当前有新执行 `live: true` 在跑时**不会误报** `restartBlocked`。
- 两者任一为真时附带标准核销模板 `resolveHint`：`params` 严格为 `group.work.resolve` 必填键 `{groupId, id, requestId}`（`requestId` 为本轮新幂等键占位，`executionIds` 仅作只读上下文）。`group.work.resolve` 只解除重启残留占用、保留任务归属，不会自动撤销正式工单。

**跳过运行中的单个成员步**

- 本机从 `report.runningSteps` 的同一项取 `stepId` 和 `attemptId`，连同 `groupId` 传给 `call group.step.skip`。确认后仅取消该步，其他并发成员继续，已发出的公开原件保留。按原三项标识精确重放，即使已有新链也会返回 `alreadySkipped: true`。归档群与配对移动端拒绝此操作。此操作不增加自动重试上限。
**终止运行中的单个后台命令**

- 本机从 `report.backgroundJobs`（或 `group.chain.backgroundJobs` / `group.task.get.backgroundJobs`）的同一项取 `jobId` 与 `memberId`，连同 `groupId` 传给 `call group.job.kill`。首次受理返回 `{ok: true, killing: true, jobId, memberId}`（已受理终止并通知底层进程树终止，底层等待上限 5000ms，不声称已同步退出）；终止尚未收尾前重复提交幂等返回 `alreadyKilling: true`。拒绝分三类：配对移动端连接不提供该方法（`-32601`）；本机对非法作业目标（未知或已结束的 `jobId`、后台视频作业、已取消或已进入终态收尾、`memberId` 不匹配）返回 `-32602`；已归档群按归档规则拒（同样是 `-32602`，消息为「该群已归档，恢复后方可继续操作」，需先恢复群）。仅终止该后台命令，其他并发成员与整条链继续；被终止命令仍记取消审计，实际以 `killed` 结束且确认为本机终止时在 `job-settled` 私有通知与 `command.settled` 记录 `reason = "operator_killed"`，并在调度允许时唤醒该成员继续后续工作。
- 结束暂停步前，用 `group.chain.steps` 核对当前 `attemptId`、`reasonCode = "protocol_corrections_exhausted"` 和 `canEnd = true`，然后调用 `group.step.end`。重试产生新 `attemptId`。链的 `stopReason` 无法判定单步权限。`group.task.get.steps` 是历史记录，不含动态 `canEnd`，`publicOnly` 还会过滤暂停原因。
- 跳过成员的独占工作仅在无汇报且无 `started` 或 `unknown` 审计时退回 `open`。若授权撤销失败且隔离已提交，对应工作进入 `stopping`，旧授权不可用。并发成员仍能提交正常回复并保留正式认领。等其他成员结束后，核对原任务及 `send.status` 的失败回执。
- 如果隔离登记也失败，核心会尝试只终止原群、原请求中对应成员的那次工作执行。确认终止已落库后，该工作为 `failed`，原回执保留撤销和登记错误，其他成员和请求继续。若无法确认终止，核心会报告终止错误并停止群内调度，在结算前逐一撤销或停用受影响的旧授权。解除故障后，查询未归档群的工作清单即可重试，无需重启。已经取消的自动工作保留原取消原因。
- 若公开回复已落库但调度确认失败，原件仍保留。核对原件序号及 `send.status` 中的确认和清理错误，避免重复发送。正常认领的正式工作在撤销授权后保留归属，异常结束的自动工作会取消。
- 排除故障后，在归档前调用 `group.work.list`。核心按原执行标识重试清理，重新核对汇报与审计，保留原失败回执。重启后仍有待清理记录时归档返回 `busy`。已归档群的查询只读，旧版遗留的待清理记录须恢复群后再查询。若 `group.work.resolve` 返回 `work_cleanup_pending`，请先让清单查询成功，再核对原操作确已停止并重试核销。核销会保留 `operator_reconciled` 审计。

### 读取群内正式工作与公开交付汇总（`dev-group summary`）

```powershell
& .\scripts\aliasagent.cmd --profile dev dev-group summary --group $groupId --request-id $requestId
```

- 支持 `--request-id`（自动经 `group.delegation.get` / `participant receipt` 解析对应的 `clientSendId`）、`--send-id` 或按群查询最近公开消息（`--limit` 默认 20）。
- 返回结构化 `{groupId, requestId, clientSendId, status, works, publicMessages, metering}`（当解析到 `clientSendId` 时一并透出缓存命中率、未命中输入与前缀变动计量；存在缓存异常时同步附带 `cacheAnomaly`）。

## 2.5 群级 Git Worktree 隔离开发与多职能统筹群并行工作流

普通开发群共享同一工作目录，适合单线任务；当多个无强依赖任务需要**并行改动同一 Git 仓库**时，使用 Git Worktree 隔离与多职能统筹群：

1. **单群隔离工作区（`--isolate git-worktree`）**：
   - `dev-group open --workspace "<Git主仓>" --isolate git-worktree [--base-ref main] [--branch aliasagent/task-a] ...` 自动在同级 `<repo>-worktrees/` 下创建独立工作树与分支（共享同一 `.git` 对象库，秒级创建，不重新克隆）。
   - 配套只读/受控维护命令：`dev-group workspace-status --group <G>`、`dev-group workspace-merge --group <G> [--message "..."]`、`dev-group workspace-reclaim --group <G> [--delete-branch] [--archive]`（永久保留聊天、工具与工单原件，回收后自动降级为只读历史）。
2. **多职能统筹群并行多子群（`--allow-worktree-children`）**：
   - 建群时开启 `--allow-worktree-children`，配合三套全员物理无 `run_command` 的内置角色预设：`coordinator-owner`（统筹群主，仅负责拆解、并行拉子群、跨群派发与合入回收）、`coordinator-planner`（规划员，写文件被 `writablePaths` 物理限定在 `openspec/**, Docs/**, docs/**, *.md`）、`coordinator-reviewer`（审查员，只读核查规划与子群 `branchDiffStat`）。
   - **前置模板授权**：普通默认模板不自动启用 `group_workspace_status` / `group_workspace_merge` / `group_workspace_reclaim`，须在统筹群主模板显式勾选三项、审查员模板显式勾选 `group_workspace_status`（建议用 `template.derive` 派生专用模板）。
   - **推荐并行节奏**：① 统筹群内先对齐需求、接口契约与互不重叠的文件边界；② 对无强依赖任务由 `统筹群主` **一次并行拉起多个 `git_worktree` 子群**同时推进，避免串行排队；③ 子群先完先由 `审查员` 用 `group_workspace_status` 复核 `branchDiffStat`；④ 审查通过后由 `统筹群主` 逐个 `group_workspace_merge` 合回干净主仓（冲突自动 `merge --abort` 并列 `conflictFiles`）并 `group_workspace_reclaim` 回收目录；⑤ 全部合入后在主仓做统一构建与回归验收。

## 3. 显式 `participant receipt` 的 `delivery` 摘要

`participant receipt` 支持传 `clientRequestId` 或服务端 `requestId`（至少提供其一；同时提供两者时须指向同一条回执），并且始终限定在当前未撤销的 `participantId` 范围内。

```powershell
# 任一 ID 都可以查回同一条回执（同传双 ID 时核心校验一致性）
'{"group":"编辑部","clientRequestId":"ask-02"}' | .\aliasagent.exe --profile dev participant receipt
'{"group":"编辑部","requestId":"<服务端 requestId>"}' | .\aliasagent.exe --profile dev participant receipt
```

当外部调用者拥有 `can_read` 权限并显式调用 `participant receipt` 时，回执附带只读公开摘要：

```json
{
  "groupId": "...",
  "requestId": "...",
  "status": "completed",
  "delivery": {
    "publicSeqs": [104, 108],
    "works": [
      { "id": "W...", "state": "done", "title": "..." }
    ]
  }
}
```

- 严格遵守 `historyAfterSeq` 边界，不包含成员私有工具参数、私有思考或授权前的历史消息。
- 未授予 `can_read` 时不返回 `delivery` 字段；`post` / `delegate` 幂等重放仍返回原始基础回执，不引入可变漂移。

## 3.1 多外部 Agent 独立建群与自建群软归档（纯 CLI）

同一本机可以登记多名应用外调用者（Antigravity、Codex、Claude Code 等）。它们彼此**完全隔离**：调用者不能列出、读取或归档其他调用者与用户的群，也不能物理删除任何群。

### 显式最小授权（`caller.policy.set`，仅本机管理）

`caller.register` 仍然**零默认权**：新登记的调用者既不能发现模板、也不能建群或归档。必须由管理者显式授权：

```powershell
'{"callerId":"<callerId>","canCreateGroup":true,"canArchiveOwnGroup":true,"maxActiveGroups":2,"allowedWorkspaces":["E:\\Projects\\AliasAgent"],"allowedTemplates":["general"]}' | .\aliasagent.exe --profile dev call caller.policy.set
```

- **部分更新**：省略字段或显式 `null` 等同省略，保留现有策略值；首次配置落默认 `false/false/20/[]/[]`；只有显式 `[]` 才清空对应白名单。
- `maxActiveGroups` 默认 `20`，范围 `1..=200`；允许下调到低于当前 `activeOwnedGroups`（仅阻断后续新建，**绝不自动归档已有群**）。
- `allowedWorkspaces` 保存已存在目录的规范路径（已剥离 Windows `\\?\` 前缀并去重）；`allowedTemplates` 每项必须存在于当前配置。
- 不存在或已撤销的 `callerId` 一律拒绝。`caller.list` 返回每个调用者的 `policy` 与当前 `activeOwnedGroups`。

### 调用者侧闭环（`participant templates` / `create` / `archive`）

```powershell
& .\aliasagent.exe --profile dev participant templates
'{"clientRequestId":"ask-01","title":"外部协作群","workspace":"E:\\Projects\\AliasAgent","owner":{"name":"甲","templateName":"general"},"members":[{"name":"乙","templateName":"general","rolePreset":"dev-coder"}]}' | .\aliasagent.exe --profile dev participant create
'{"groupId":"<groupId>"}' | .\aliasagent.exe --profile dev participant archive
```

- `templates` 只返回白名单内仍在当前配置中的窄摘要（名称、工具、是否外部）与只读 `rolePresets`、获准工作区与配额，不返回任何密钥、Provider 地址或提示词。
- `create` 走严格字段白名单；`workspace` 必须严格位于获准目录内（按路径组件比对，`..`、`Repo2` 撞 `Repo` 一律拒），全部成员模板命中白名单且存在于配置，成员名称不得与调用者同名、内部不重名；`rolePreset` 与 `overrides` 只收紧工具集。
- **幂等**：同一 `clientRequestId` 的合法重放只返回原建群回执且**不消耗配额**（重放只返回原回执，不改变群当前归档态；判断某群当前是否已归档，看 `participant whoami` 的 `groups`（已归档群不在其中）、`session.list`/`group.list` 的 `archivedCount` 与行级 `archivedAt`）；载荷不同报 `request_conflict`；原群已删报 `group_deleted`；本群授权已被管理员撤销报统一无授权错误，绝不重新授权。
- `archive` 只接受 `groupId`；只能归档**本人自建**且空闲的群（无运行中成员、无暂停步骤、无未结束工作、无活跃委托、无未归档子群）；重复归档幂等返回 `alreadyArchived: true`。

### 已知边界

- 外部调用者**不能物理删除群**，也不能归档用户群或其他调用者的群；对这类目标一律返回同一条无授权错误，不泄露群是否存在。
- 归档后该群从活跃 `session.list` / `whoami.groups` 隐藏并释放调用者配额，写入与拉起模型全面被拒（文案：该群已归档，恢复后方可继续操作）；持有未撤销授权仍可按显式 `groupId` 只读 `participant read` / `receipt` / `events`。
- 本机恢复用 `group.restore`（或 Web 已归档区「恢复到列表」）：恢复**不会**重新授予已撤销调用者的权限，也不受调用者 `maxActiveGroups` 限制。
- 撤销整个绑定用 `caller.revoke`；只撤一个群的授权用 `group.participant.revoke`。

## 4. 无人值守长任务协作约定

批量推进 OpenSpec change 或无人值守长跑时，按 `.agent/skills/unattended-long-task/SKILL.md` 的纯 CLI 委派模板与三道可核门禁执行：

- **实施前预标注**：`tasks.md` 每个实现 / 单测 / 文档条目标注 `[AliasAgent 开发群]` 或 `[主 Agent：具体理由]`。
- **实施中留账**：`execution.md` 必填「AliasAgent 委派核对表」（任务项、标注归属、群 ID、委托 `requestId`、实际执行者、跳过委派的具体原因）。
- **实施后复审**：独立后审子 Agent 须核查是否存在无合理依据跳过委派的情形；缺表或无故跳过要在复审结论中明确指出。

**严禁对 `--profile daily` 传 `--auto-start-background`**：日常正式版只允许只读探测复用已运行实例，未运行绝不拉起；后台编码委派改用唯一开发版 `--profile dev`。

## 五层提示词与外部执行器边界（阶段 O1）

- 调用者（`participant create`）建群时仅新增可选布尔 `loadWorkspaceInstructions`（默认 `true`）；严格白名单不变，未知字段仍直接报错（群共享片段 `sharedFragments` 通过本机管理入口 `group.create` / `group.update` 或 `dev-group open --group-fragment` 绑定）。
- 被调用成员若使用 Codex / Antigravity（ACP）模板，核心跳过 L1 工作区规则并记 `external_harness_native_discovery`：这类执行器用自己的发现机制读 `AGENTS.md`，不会重复收到一份规则文件；L0 全局规则与 L2 群共享片段仍随系统提示词生效。
- 已复用的既有外部线程不会被重新插发整段规则文件；L0/L2 的改动在新建或恢复线程时生效。
- 只读核对分层：`prompt.layers.inspect { groupId | sessionId, memberId? }` 返回 L0–L4 的 `source/status/reason/path/sha256/tokens/chars`（正文只在本机返回；配对移动端会把 `path` 与截断提示内的路径降为文件名）。`group.view` 的 `promptLayers` 是同一事实源的摘要，不含正文。
- `group.view` 的 `promptLayers` 每个未移除成员都带（包含外部执行器占位分支）。
