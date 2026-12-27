# 外部编程 Agent 协作流与本机 MCP 接入

本指南介绍外部编程 Agent（如 Antigravity、Claude Code、Codex 等）如何以**真实外部作者身份**接入本机 AliasAgent：一键建开发群、按角色分工派发编码与代码审查任务、阻塞等待结果并读回结构化交付摘要。

> **权限边界**：`?chat=participant` 通道始终严格非管理化（禁止执行管理 RPC），`participant events` 保持纯事件无正文；`dev-group open` 与 `dev-group summary` 是本机管理 CLI 的客户端组合命令。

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

- 默认等待超时为 `60000` 毫秒（与 `task wait` 的 60 秒默认口径一致），可通过 `--timeout-ms` 调整。
- 使用 `ALIASAGENT_CALLER`（或 `--caller-id`）通过受限参与者通道提交 `participant delegate`，内部静默轮询无正文的 `participant events`（CLI 等待全程至多在 stderr 打印 1 次等待提示，MCP 模式零 stderr 噪声），最后调用显式 `participant receipt`（持 `can_read` 时附带只读公开 `delivery.{publicSeqs, works}` 摘要）和 `participant read` 组装单个结构化 JSON 返回。
- 退出码保持统一口径：`0` 完成、`2` 输入错误、`3` 连接或身份错误、`4` RPC 拒绝、`5` 等待超时、`6` 任务失败/取消。

### 超时后只读续等既有委托（`dev-group wait`）

```powershell
& .\scripts\aliasagent.cmd --profile dev dev-group wait `
  --group $groupId `
  --request-id $clientRequestId `
  --timeout-ms 120000
```

- 当 `dev-group delegate-wait` 因长任务超时返回退出码 `5` 时，直接把返回的 `clientRequestId` 传给 `dev-group wait --request-id`（注意这里传的是 `clientRequestId`，与 `delegate-wait --request-id` 一致）即可纯只读续等终态、回填服务端 `requestId` 并读回完整 `delivery` 与 `messages`，**绝不重复委托**。
- 若传入的是普通 `post` 发言（`status="published"`、`requestId=null`），直接返回退出码 `2` 的输入错误，不空转至超时。

### 读取群内正式工作与公开交付汇总（`dev-group summary`）

```powershell
& .\scripts\aliasagent.cmd --profile dev dev-group summary --group $groupId --request-id $requestId
```

- 支持 `--request-id`（自动经 `group.delegation.get` / `participant receipt` 解析对应的 `clientSendId`）、`--send-id` 或按群查询最近公开消息（`--limit` 默认 20）。
- 返回结构化 `{groupId, requestId, clientSendId, status, works, publicMessages}`。

## 3. 显式 `participant receipt` 的 `delivery` 摘要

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

- **默认模式（11 个标准工具，等待过程不向 stderr 输出提示）**：
  - `aliasagent_dev_group_open`（`owner` 与 `members[]` 支持可选字符串 `rolePreset`，取值 `dev-owner` / `dev-coder` / `dev-reviewer`；返回 JSON 同样带 `appliedPresets`）
  - `aliasagent_dev_group_list`（按可选 `workspace` 与 `limit` 1..=200 列出现有开发群）
  - `aliasagent_dev_group_delegate_wait`
  - `aliasagent_dev_group_wait`（凭 `groupId` + `clientRequestId` 纯只读续等既有委托）
  - `aliasagent_dev_group_summary`
  - `aliasagent_participant_whoami`
  - `aliasagent_participant_read`
  - `aliasagent_participant_post`
  - `aliasagent_participant_delegate`
  - `aliasagent_participant_receipt`
  - `aliasagent_participant_events`
- **受限模式（`aliasagent [--profile ...] mcp-server --participant-only`）**：
  - 仅暴露上述后 **6 个 `aliasagent_participant_*` 工具**，隐藏全部 5 个 `aliasagent_dev_group_*` 工具且以 `-32601` 拒绝调用，永不连接管理 RPC。
