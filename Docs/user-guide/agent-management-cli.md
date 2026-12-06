# 用 CLI 搭建 Agent 模板

在仓库根目录打开 PowerShell，启动目标环境的 AliasAgent，再运行管理命令。以下例子使用开发版。目标环境的模板、会话和群可以在同一环境的桌面应用里继续编辑和使用。

```powershell
& .\scripts\aliasagent.cmd --profile dev methods
& .\scripts\aliasagent.cmd --profile dev methods template.save
```

上面两条命令可以离线列出方法、查阅模板及会话工作流的参数和结果示例。用 `call <方法名>` 连接核心，参数作为 UTF-8 JSON 对象写入标准输入。无参调用可以在方法名后加 `--empty`。PowerShell 5.1 中先设置管道编码；多行系统提示词交给 `ConvertTo-Json` 转义。退出码 0 表示 RPC 成功，2 表示输入错误，3 表示连接或实例身份错误，4 表示核心拒绝了该方法调用。执行模型任务时还要检查返回结果里的状态。

```powershell
$OutputEncoding = [System.Text.UTF8Encoding]::new($false)
@{ includeLocalCodex = $true } | ConvertTo-Json -Compress |
  & .\scripts\aliasagent.cmd --profile dev call template.list
```

## 创建独立角色

1. 查询当前环境的模板目录，从 `executionTargets` 选择执行方式与模型，取该目标的 `recommendedTools` 作为新角色的起点。若已发现可用的本地 Codex，模型可留空。
2. 用 `template.save` 创建模板。指定角色名、`provider`、`model`、`systemPrompt` 和 `tools`。例如把审稿员的职责写成“先读取样稿，列出事实，再给一句修改意见”，工具选 `read_file`。
3. 用 `session.create` 将 `agentType` 设为模板名，`workspace` 指向样稿所在的目录。用返回的会话 ID 调用 `agent.send`。查看 `status`、`finalText` 和 `message.query` 的工具结果，可以核对角色是否真的读到了样稿。
4. 只改职责时用 `template.patch`，创建独立角色时用 `template.derive`。两个操作都通过核心应用变更。未指定字段继承当前值，重复创建同名角色会得到错误。修改提示词、工具或模型后新建单聊验证；对已运行实例，只有推理强度从下一条消息起生效。

```powershell
@{ name = '审稿员'; changes = @{ systemPrompt = ("先读样稿。", "先列事实，再给一句修改意见。" -join [Environment]::NewLine) } } |
  ConvertTo-Json -Depth 5 -Compress |
  & .\scripts\aliasagent.cmd --profile dev call template.patch

@{ source = '审稿员'; name = '技术审稿员'; changes = @{ tools = @('read_file') } } |
  ConvertTo-Json -Depth 5 -Compress |
  & .\scripts\aliasagent.cmd --profile dev call template.derive
```

在开发应用左下角选择「设置 → 模板配置」，打开角色核对配置。从终端切回已打开的桌面窗口时，侧栏和模板列表会刷新；可以直接选择 CLI 刚创建的会话或群，此前正在输入的草稿也会保留。


## 按职能组选择工具

模板页按职能展示查找与读取文件、写入与编辑文件、搜索与读取网页、操作浏览器、执行命令和辅助工具。新注册的工具也可能出现在「其他」组。展开组可查看用途和逐项微调。搜索匹配名字和用途，搜索期间的批量操作只影响匹配项。

CLI 从同一目录的 `toolGroups` 读取稳定的组 ID、显示名称和用途。按 `toolGroups[].id` 查找组，取组内的 `tools[].name`，按职责增删后把具体名字交给 `template.save`、`template.patch` 或 `template.derive`。显式提交 `[]` 可以清空。旧调用方仍可读取 `tools` 与 `defaultTools`。

以下脚本从当前环境的 `file-read` 组读取成员，去掉 `read_image`，保存角色后读回核对。将提供方和模型换成目录中的值，每次运行使用新角色名。

```powershell
& .\scripts\agent_management\create_file_reader.ps1 -Profile dev -Name 读稿员 -Provider '网关名称' -Model '模型名称'
```

重新打开该角色时，「查找与读取文件」组显示已保存的勾选。网关沿用基础建议并自动装配 `load_skill`。本地与已登记的 Codex 使用同一套建议，初始略去重叠的文件查找、文本读写与命令执行工具。可以逐项勾回，例如 `read_file`。勾选决定工具桥向 Codex 提供的 AliasAgent 工具。Codex 自身的读写和命令能力由其运行时配置决定。群聊身份工具按群角色另行提供。

## 复用模板组群

用 `group.create` 建群并指定工作目录，然后用 `group.member.add` 为主编和审稿员各选一个模板。用返回的**成员 ID** 调用 `group.update` 设置 `ownerMemberId`。调用 `group.send` 时省略 `speaker`，由主编自己选择人手。

发送返回的 `triggerSeq` 标记这次请求已被接收。查询 `group.chain` 核对路由、步骤和错误，再从 `message.query` 读取本轮公开发言及工具摘要。已有别的请求开始时，先核对触发标识。遇到超时保留群 ID 与触发标识，继续查询同一轮。

需要改用日常版时显式选择 `--profile daily`。测试核心使用 `--profile test --port <已分配的端口>`。核心未启动时请先打开所选环境。

## 两个可以直接跑的示例

以下示例使用 Python 3.10 或更高版本。先建一个样稿目录，选择本机已有的网关与模型。下面取开发版 `general` 模板正在使用的值，运行前可在模板配置页核对。每次运行使用新的角色名，产生的模板与对话会保存在开发版。

```powershell
$OutputEncoding = [System.Text.UTF8Encoding]::new($false)
$catalog = & .\scripts\aliasagent.cmd --profile dev call template.list --empty | ConvertFrom-Json
$base = $catalog.templates | Where-Object name -eq 'general'
$suffix = [guid]::NewGuid().ToString('N').Substring(0, 6)
$reviewer = "审稿员-$suffix"
$editor = "主编-$suffix"
$work = (New-Item -ItemType Directory -Path (Join-Path $env:TEMP "AliasAgent-稿件-$suffix")).FullName
Set-Content -LiteralPath (Join-Path $work 'sample.txt') -Value '北岸书屋周三有12人报名，周四有15人报名。' -Encoding utf8

python scripts/agent_management/create_reviewer.py --profile dev --workspace "$work" --sample sample.txt --name "$reviewer" --provider "$($base.provider)" --model "$($base.model)"
```

第一个脚本会创建只勾选 `read_file` 的角色，在单聊里读稿，再修改输出格式并开启第二次单聊。两次试跑的会话 ID 和工具记录都在输出 JSON 里。确认角色合用后，从它派生主编，让主编安排审稿员工作。

```powershell
@{ source = $reviewer; name = $editor; changes = @{ systemPrompt = '你是主编。把读稿任务交给审稿员；收到公开审稿结论后结束本轮。' } } |
  ConvertTo-Json -Depth 5 -Compress |
  & .\scripts\aliasagent.cmd --profile dev call template.derive
if ($LASTEXITCODE -eq 0) {
  python scripts/agent_management/review_group.py --profile dev --workspace "$work" --sample sample.txt --editor "$editor" --reviewer "$reviewer" --timeout 120
}
```

第二个脚本复用两个已有模板，返回群 ID、触发序号、路由决定、步骤、公开发言及工具摘要。默认等待 120 秒；超时保留这些标识，仍可打开 GUI 查看群的后续进展。
