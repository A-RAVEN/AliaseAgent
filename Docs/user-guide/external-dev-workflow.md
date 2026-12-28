# 外部编程 Agent 协作流与本机 MCP 接入

本指南介绍外部编程 Agent（如 Antigravity、Claude Code、Codex 等）如何以**真实外部作者身份**接入本机 AliasAgent：一键建开发群、按角色分工派发编码与代码审查任务、阻塞等待结果并读回结构化交付摘要。

> **权限边界**：`?chat=participant` 通道始终严格非管理化（禁止执行管理 RPC），`participant events` 保持纯事件无正文；`dev-group`（`open` / `list` / `delegate-wait` / `wait` / `status` / `summary`，共 6 个子命令）与 `mcp-server` 是本机管理 CLI 的客户端组合命令。

## 1.5 按需后台静默拉起桌面壳（`--auto-start-background`）

默认情况下，`aliasagent dev-group` 与 `mcp-server` **不会**擅自启停任何桌面实例，只连接已运行的本机核心。

若希望在目标环境尚未启动时由外部 Agent 自动在后台托盘拉起（零全屏弹窗、不抢当前输入焦点，并在委托派发与完成时在右下角弹出可点击直达目标群的托盘提示气泡），可显式开启：

- **CLI**：`dev-group` 全部 6 个子命令（`open` / `list` / `delegate-wait` / `wait` / `status` / `summary`）支持无值布尔开关 `--auto-start-background`（默认关闭，重复传报退出码 `2`）：

```powershell
& .\scripts\aliasagent.cmd --profile dev dev-group list --auto-start-background
```

- **MCP 完整模式**：6 个 `aliasagent_dev_group_*` 工具支持可选布尔字段 `autoStartBackground`（默认 `false`）；`--participant-only` 受限模式仍严格只暴露 6 个 `aliasagent_participant_*` 工具，**不提供**后台拉起能力。
- **同源与安全边界**：
  - 仅支持 `daily` 或 `dev`，拒绝 `--profile test`（退出码 `2`）；外部编程 Agent 无人值守规范下仍不得擅自对 `--profile daily` 启用。
  - 先做目标端口 TCP 探测：端口已有监听时**绝不拉起新进程**，直接走既有 `core.ping` 身份/数据根校验（不符时保持退出码 `3`）。
  - 仅在 TCP 不可达时按严格同源布局定位 `AliasAgent.Desktop.exe`（发布目录须与 `release-manifest.json` 同目录；开发版仅使用同仓 `shell/dist/AliasAgent.Desktop.exe`），以分离进程启动 `--profile <daily|dev> --background` 并原样透传显式 `--port`/`--config`（不传 `--exit-stdin`），轮询 `core.ping` 最多 30 秒核验通过后继续原操作。

## 1. 登记外部调用者身份

先在当前环境登记一次外部调用者身份，获取 `callerId`（本机 Windows 凭据绑定自动创建）：

```powershell
'{"name":"Antigravity"}' | & .\scripts\aliasagent.cmd --profile dev call caller.register
```

将返回的 `callerId` 写入调用环境（或在命令中传 `--caller-id`）：

```powershell
$env:ALIASAGENT_CALLER = "<登记返回的 callerId>"
```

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
  - 工具集取 `preset.tools ∩ 模板 tools`（保持预设顺序、去除重复、只收紧不越权）：`dev-owner` / `dev-reviewer` 仅保留只读与命令类工具（**不含** `write_file` / `edit_file`），`dev-coder` 保留完整编码工具（含 `write_file` / `edit_file`）。模板未开放而跳过的预设工具记入 `omittedTools`；若交集为空（如目标为受限/外部模板），仍如实写入 `toolsSubset: []` 并在 `omittedTools` 中列全部未命中项，不静默隐瞒。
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
- 使用 `ALIASAGENT_CALLER`（或 `--caller-id`）通过受限参与者通道提交 `participant delegate`，内部静默轮询无正文的 `participant events`（CLI 等待全程至多在 stderr 打印 1 次等待提示，MCP 模式零 stderr 噪声），最后调用显式 `participant receipt`（持 `can_read` 时附带只读公开 `delivery.{publicSeqs, works}` 摘要）和 `participant read` 组装单个结构化 JSON 返回；输出的 `clientRequestId` 与 `requestId` 均为回执中的规范值。
- 退出码保持统一口径：`0` 完成、`2` 输入错误、`3` 连接或身份错误、`4` RPC 拒绝、`5` 等待超时、`6` 任务失败/取消。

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
- 对应的 MCP `aliasagent_dev_group_wait` 参数为 `groupId` + `clientRequestId?` / `requestId?`（至少提供其一）；两者同时提供时一并透传给 `participant receipt` 由核心校验必须指向同一条回执。

### 只读查看进度与重启阻塞诊断（`dev-group status`）

```powershell
& .\scripts\aliasagent.cmd --profile dev dev-group status --group $groupId
& .\scripts\aliasagent.cmd --profile dev dev-group status --group $groupId --request-id $clientRequestIdOrRequestId
& .\scripts\aliasagent.cmd --profile dev dev-group status --group $groupId --send-id $clientSendId
```

- 纯只读聚合命令（`--group G [--request-id K] [--send-id S]`），零写入、不放宽重启安全边界：依次调用 `group.chain`（链状态/轮数/触发序号/停止原因/运行中成员/步骤计数）、`group.work.list`（全量工单与 `pendingDirectOperations[]`）、仅对含 `operations.started > 0` 或 `operations.unknown > 0` 的工单按需调用 `group.work.get`、可选的 `group.delegation.get`（`--request-id` 先按 `requestId` 查，未命中再以 `{"sourceGroupId":"@caller","clientRequestId":K}` 回退并在客户端按 `groupId` 筛选，设置了 `ALIASAGENT_CALLER` 时优先匹配 `callerId`）与按 `nextCursor` 翻页的 `group.task.get`（`pageSize: 100`，安全上限 20 页，达上限时在 `task.truncated` 标 `true`）。
- 返回结构化 JSON：

```json
{
  "groupId": "...",
  "chain": {"status": "running", "rounds": 2, "triggerSeq": 9, "stopReason": null, "error": null, "runningMemberIds": ["..."], "stepCount": 3},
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
  "task": {"clientSendId": "...", "status": "running", "pages": 1, "publicMessageCount": 2, "toolSummaryCount": 3, "workEventCount": 1, "nextCursor": null, "truncated": false}
}
```

- **重启阻塞诊断在 `executions[]` 的同一条记录行内判定**（绝不跨行聚合）：`decision=="started" && live==false && endReason=="core_restarted"` → `restartBlocked: true`；`decision=="unknown"`（重启时视频工具转未知）→ `hasUnknownOperation: true`。历史重启已核销（`decision=="operator_reconciled"`）而当前有新执行 `live: true` 在跑时**不会误报** `restartBlocked`。
- 两者任一为真时附带标准核销模板 `resolveHint`：`params` 严格为 `group.work.resolve` 必填键 `{groupId, id, requestId}`（`requestId` 为本轮新幂等键占位，`executionIds` 仅作只读上下文）。`group.work.resolve` 只解除重启残留占用、保留任务归属，不会自动撤销正式工单。

### 读取群内正式工作与公开交付汇总（`dev-group summary`）

```powershell
& .\scripts\aliasagent.cmd --profile dev dev-group summary --group $groupId --request-id $requestId
```

- 支持 `--request-id`（自动经 `group.delegation.get` / `participant receipt` 解析对应的 `clientSendId`）、`--send-id` 或按群查询最近公开消息（`--limit` 默认 20）。
- 返回结构化 `{groupId, requestId, clientSendId, status, works, publicMessages}`。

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

## 4. 本机 Stdio MCP 服务端（`aliasagent mcp-server`）

外部支持 MCP 的编程 Agent 可直接把 `aliasagent` 配为本机 stdio MCP server（零额外运行依赖、不监听任何新端口，只经环回 WebSocket 连接已验证的本机核心）：

```json
{
  "mcpServers": {
    "aliasagent": {
      "command": "E:/Projects/AliasAgent/rust/core-host/target/debug/aliasagent.exe",
      "args": ["--profile", "dev", "mcp-server"],
      "env": {
        "ALIASAGENT_CALLER": "<你的 callerId>"
      }
    }
  }
}
```

- **默认模式（12 个标准工具，等待过程不向 stderr 输出提示；6 个 `aliasagent_dev_group_*` 均支持可选布尔 `autoStartBackground`，默认 `false`）**：
  - `aliasagent_dev_group_open`（`owner` 与 `members[]` 支持可选字符串 `rolePreset`，取值 `dev-owner` / `dev-coder` / `dev-reviewer`；返回 JSON 同样带 `appliedPresets`）
  - `aliasagent_dev_group_list`（按可选 `workspace` 与 `limit` 1..=200 列出现有开发群）
  - `aliasagent_dev_group_delegate_wait`
  - `aliasagent_dev_group_wait`（凭 `groupId` + `clientRequestId?` / `requestId?`（至少其一；双传透传校验一致）纯只读续等既有委托，回填规范 `clientRequestId` 与 `requestId`）
  - `aliasagent_dev_group_status`（只读状态与重启阻塞诊断：参数 `groupId`、`requestId?`、`clientSendId?`，与 CLI `dev-group status` 返回相同结构，含 `restartBlocked`、`hasUnknownOperation` 与标准 `group.work.resolve` 模板）
  - `aliasagent_dev_group_summary`
  - `aliasagent_participant_whoami`
  - `aliasagent_participant_read`
  - `aliasagent_participant_post`
  - `aliasagent_participant_delegate`
  - `aliasagent_participant_receipt`（`clientRequestId?` / `requestId?` 至少其一）
  - `aliasagent_participant_events`
- **受限模式（`aliasagent [--profile ...] mcp-server --participant-only`）**：
  - 仅暴露上述后 **6 个 `aliasagent_participant_*` 工具**，隐藏全部 6 个 `aliasagent_dev_group_*` 工具（含 `aliasagent_dev_group_status`）且以 `-32601` 拒绝调用，永不连接管理 RPC。
