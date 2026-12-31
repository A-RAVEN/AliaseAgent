# 用 CLI 搭建 Agent 模板

[视频操作示例](video.md)覆盖上传、草稿预览、群发送、视频工具和视觉委托授权。

Windows 版本目录在桌面程序旁提供 Rust 管理 CLI `aliasagent.exe`。在该目录打开 PowerShell 即可运行下列命令。帮助和方法目录可离线查看，`call` 需要对应环境的核心已启动。CLI 优先使用 `--profile`，其次读取 `ALIASAGENT_PROFILE`，两者都未指定时连接日常版 `daily`。

```powershell
.\aliasagent.exe --help
.\aliasagent.exe methods group.task.get
.\aliasagent.exe --profile daily call core.ping --empty
.\aliasagent.exe --profile daily call group.list --empty
```

开发版在仓库根运行 `.\run.bat` 构建并启动。只构建时用 `pwsh -File scripts/start_development.ps1 -BuildOnly`。`scripts/aliasagent.cmd` 调用 `rust/core-host/target/debug/aliasagent.exe`。使用开发数据时显式指定 `--profile dev`，测试环境用 `--profile test --port <实测端口>`。普通 `call` / `task` / `mobile` 管理命令只连接已有核心，不会另开应用；`dev-group` 仅在显式传入 `--auto-start-background` 且目标端口未监听时，按严格同源方式后台托盘静默拉起 `AliasAgent.Desktop.exe --background`（详见[外部编程 Agent 协作流](external-dev-workflow.md)）。

```powershell
& .\scripts\aliasagent.cmd --profile dev methods
& .\scripts\aliasagent.cmd --profile dev methods template.save
& .\scripts\aliasagent.cmd --profile dev call core.ping --empty
```

前两条命令可以离线列出方法、查阅模板及会话工作流的参数和结果示例。第三条用于核实运行中的开发核心。用 `call <方法名>` 连接核心，参数作为 UTF-8 JSON 对象写入标准输入。无参调用可以在方法名后加 `--empty`。PowerShell 5.1 中先设置管道编码；多行系统提示词交给 `ConvertTo-Json` 转义。退出码 0 表示 RPC 成功，2 表示输入错误，3 表示连接或实例身份错误，4 表示核心拒绝了该方法调用。执行模型任务时还要检查返回结果里的状态。

### 逐次核对成员用量

在主机执行以下命令。先从 `group.list` 取群 ID 和该群的成员 ID。

```powershell
@{ sessionId=$groupId; memberId=$memberId; limit=20 } | ConvertTo-Json -Compress |
  & .\scripts\aliasagent.cmd --profile dev call context.usage.list
@{ target='group'; id=$groupId; memberId=$memberId } | ConvertTo-Json -Compress |
  & .\scripts\aliasagent.cmd --profile dev call workspace.show
```

> **禁止另行采集对话数据。** 通过现有 CLI 直接核对原群相关成员的真实上下文和已有记录。禁止另设监听、轮询抓取、导出正文、复制数据库或另存快照。截图只核对界面，不能只凭前端消息判定对话过程。

`context.usage.list` 只读，默认 20 条，每页最多 100 条。将返回的 `nextCursor` 传给下一页的 `cursor`，空值表示已读完。可加 `clientSendId`、`runId` 或 `attemptId` 筛选。后台摘要可能没有发送 ID。配对设备不能直接调用此方法。

用 `group.view` 返回的 `snapshot.attemptId` 或 `lastUsage.attemptId` 对齐记录。查看 `purpose`、`retryOf`、`uploaded` 和 `status` 区分主请求、工具续轮、摘要和重试。`budget` 中的 `localInputTokens`、`candidateTokens`、`inputTokens` 分别为本地估算、候选预测、实际采用预算。`decision` 说明选择原因。完整回报看 `actualInputTokens`，空值看 `reason`。旧数据返回空列表和 `no_records`。原始计数字段在 `counts`，没有正文、令牌或图片。

摘要、选段及局部纠正的 `purpose` 分别为 `l1`、`l2`、`seam` 和 `summary_repair`。可用 `bodySha256` 比较实际出站载荷。新版本另在 `compaction` 内记录私有输入指纹、`outcome` 和分段命中次数 `reuseCount`。命中时更新原尝试上的次数及最后复用时间，不新增网关调用。直接读取已发布摘要也不会计为分段命中。`validated` 表示分段已校验，是否进入成员上下文请核对 `group.view` 的实际快照。

### 显示同一核心的工作区

```powershell
'{"target":"mobileAccess"}' | & .\scripts\aliasagent.cmd --profile dev call workspace.show
@{target='session'; id=$sessionId} | ConvertTo-Json -Compress | & .\scripts\aliasagent.cmd --profile dev call workspace.show
```

将 `$sessionId` 替换为 `session.list` 返回的 ID。群聊使用 `target='group'` 和 `group.list` 返回的群 ID。测试环境改用 `--profile test --port <端口>`。此命令向连接同一核心的本机工作区发送导航请求。`requested:true` 表示请求已发出。没有打开工作区时不会启动窗口，CLI 无法确认界面已经显示。远程移动客户端不接收此请求。

**定位编辑器并核对草稿**

需要新版 CLI、核心及一个已就绪的工作区。可以先运行 `scripts\aliasagent.cmd methods workspace.inspect` 核对 CLI 是否支持。下面的命令定位已有模板的系统提示词，再按同一模板名称查询。不会保存模板或发送消息。

```powershell
'{"target":"templateEditor","id":"general","focus":"systemPrompt"}' |
  & .\scripts\aliasagent.cmd --profile dev call workspace.show
'{"target":"templateEditor","id":"general"}' |
  & .\scripts\aliasagent.cmd --profile dev call workspace.inspect
```

不传 `id` 而用 `action="create"` 可直接打开「新增模板」表单（可选指定执行方式 `provider` 与焦点，例如展开并聚焦工具搜索）：

```powershell
'{"target":"templateEditor","action":"create","provider":"@local/codex","focus":"toolSearch"}' |
  & .\scripts\aliasagent.cmd --profile dev call workspace.show
'{"target":"templateEditor","action":"create"}' |
  & .\scripts\aliasagent.cmd --profile dev call workspace.inspect
```

`action="create"` 禁止传 `id`、`modelId`；`provider` 只允许 `workspace.show` 传入，且按与 `template.list` 同源的规则校验：已配置的 provider 须存在且 `kind` 省略、为空串、`codex` 或 `antigravity`（普通网关服务省略 `kind` 或留空）；`@local/codex` / `@local/antigravity` 须本机检测到可用或已有模板引用。未知或不可用的 `provider` 由核心拒绝，界面绝不静默回退到其他执行方式；省略 `provider` 时取列表首个可用执行方式。`workspace.inspect` 不接受 `focus` 或 `provider`。已在非派生的新建模板表单且省略 `provider` 或与当前执行方式相同时，请求只聚焦并保留草稿（无论草稿是否已修改）；指定不同 `provider` 时仅当草稿干净才重置为新表单并带齐其推荐工具。干净的派生或已有模板表单会被重置为新的新建模板表单，未保存的脏草稿一律不覆盖；派生表单带有 `data-workspace-derive` 标记，不会被 `workspace.inspect { target: "templateEditor", action: "create" }` 误命中。建群或添加成员里内嵌的新建模板表单标有 `data-workspace-nested`，不算独立的 `templateEditor` 目标，`workspace.show` 的模板或建群导航都不会卸载它，也不会覆盖所在页面的父级草稿。

| target | id / action | show 可选 focus |
| --- | --- | --- |
| templateEditor | 已有模板名；或 `action="create"`（省略 `id`，可选 `provider`） | name、model、systemPrompt、maxContextTokens、toolSearch（工具搜索）、lastTool（可见工具中最后一个可勾选项）、memoryStyle（记忆风格）、videoModel（视频默认模型） |
| groupCreate | 省略 | ownerName、commonNotes |
| groupInvite | 已有群 ID | template、name |
| groupComposer | 已有群 ID | message |

`workspace.inspect` 不接受 focus，也不接受 `action="create"` 以外的 `action` 或 `provider`。先看 `matched`，再核对实际的 `focused` 和 `fieldVisible`。异步加载期间可稍后只读查询。看不到目标时应先核对原有编辑器是否有未保存内容。原窗口断开、未就绪、存在多个已登记窗口或两秒内未响应时，查询失败，不返回历史状态。只有当前页面提供且可聚焦的字段才能取得焦点。

`dirty` 表示草稿已有编辑或群输入框已有内容，`pending` 表示操作尚在处理或等待核对。建群返回 `members` 人数，群输入框返回 `attachments` 数量。场景素材库把未保存的新场景名、已修改的素材草稿与进行中的写入计入 `dirty`/`pending`；存在这些状态时 `workspace.show` 不会关闭或替换素材库（干净素材库仍可被新建模板入口替换）。查询不读取草稿正文、私有提示词或附件内容。编辑器还提供 `viewportHeight` 及适用的 `saveVisible`、`cancelVisible`。`saveHeight` 和 `cancelHeight` 是对应按钮的 CSS 像素高度。可见性按视口和滚动区边界计算。系统键盘是否弹出、实际遮挡和安全区仍需结合设备截图确认。

```powershell
$OutputEncoding = [System.Text.UTF8Encoding]::new($false)
@{ includeLocalCodex = $true } | ConvertTo-Json -Compress |
  & .\scripts\aliasagent.cmd --profile dev call template.list
```

## 选择和管理记忆风格

使用 `template.list` 返回的 `compactionStyles` 列出当前可选名称、通用与两层要求和使用方 `users`。风格可以改名或删除，外部 Agent 应先读列表。下面演示新建模板时同时指定风格和整理模板，再修改已有模板的风格。模型和模板名需换为实际的配置。

```powershell
$catalog = & .\scripts\aliasagent.cmd --profile dev call template.list --empty | ConvertFrom-Json
$catalog.compactionStyles | Select-Object name, users

@{ name='代码审阅'; provider='网关'; model='工作模型'; maxContextTokens=128000
   compactionStyle='软件开发'; compactionTemplate='档案整理员' } |
  ConvertTo-Json -Compress | & .\scripts\aliasagent.cmd --profile dev call template.save

@{ name='代码审阅'; changes=@{ compactionStyle='精简' } } |
  ConvertTo-Json -Depth 5 -Compress | & .\scripts\aliasagent.cmd --profile dev call template.patch
```

`template.derive` 也接受 `changes.compactionStyle`，省略时继承来源。选用风格后无需传三项手填要求，保存会替换原手填内容。将 `compactionStyle` 设为空串或 null 就能解除引用，必要时在同一请求改成手填。读回字段为 `compaction_style`。整理模型由 `compactionTemplate` 单独选择。跨服务前请按下节预览去向。

`compactionStyle.save` 用 `name` 及至少一项要求创建风格。允许的要求为 `compactionInstructions`、`compactionL1Instructions`、`compactionL2Instructions`。要复制就把列表里的三项要求和新名称传入。修改或改名时带上 `originalName`，未提交的要求保留。`compactionStyle.delete` 只需 `name`，原使用方自动保留等价的手填要求。两种写入都会返回 `affectedTemplates` 和新列表。

## 预览和设置整理模板

以下手填示例假设已有两份普通网关模板。先预览，检查 `provider`、`origin`、`model`、`window`、`scope`、`l1` 和 `l2`。预览用占位说明代替随每批可见作者变化的署名规则。

```powershell
$changes = @{
  compactionStyle = ''
  compactionTemplate = '档案整理员'
  compactionInstructions = '保留被否决的方案和理由'
  compactionL1Instructions = '记录复现步骤'
  compactionL2Instructions = '保留最终决定和更正'
}
$draft = @{ name = '工作成员' } + $changes
$reply = @{ compactionPreview = $draft } | ConvertTo-Json -Depth 5 -Compress |
  & .\scripts\aliasagent.cmd --profile dev call template.list | ConvertFrom-Json
$reply.compactionPreview
```

核对后传入预览返回的去向指纹。预览后接收目标再变化时，写入会被拒绝。

```powershell
$changes.compactionRoute = $reply.compactionPreview.route
@{ name = '工作成员'; changes = $changes } | ConvertTo-Json -Depth 5 -Compress |
  & .\scripts\aliasagent.cmd --profile dev call template.patch
@{ target = 'compactionTemplate'; id = '工作成员' } | ConvertTo-Json -Compress |
  & .\scripts\aliasagent.cmd --profile dev call workspace.show
```

`template.save` 直接接收上述整理字段，`template.patch` 和 `template.derive` 放进 `changes`。省略保留原值，空串或 null 清除。列表返回对应的下划线字段。改名用 `template.save` 的 `originalName` 和新 `name`，限制见[模板指南](agent-templates.md)。

`group.view` 返回本成员最近两层的 `recentCompactions`。用其中的 `attemptIds` 逐条查询 `context.usage.list`，传入 `sessionId`、`memberId` 和单个 `attemptId`。核对 `summaryTemplate`、模型、窗口、`counts`、`durationMs` 与 `compaction.generation`。状态 completed 表示网关返回结束，仍需检查 `outcome` 和最终发布记录。署名被拒时，`firstMarkerKind` 只分类第一个行首标记，不能据此认定它就是错误位置。

## 管理移动访问

`mobile status --empty` 只读本机状态，不发送公网保活请求。查看 `phase`、`addressChanged` 和本机专有的 `diagnostics`。其中 `epoch`、`pid` 标识本轮进程，`lastFault`、`lastCheck`、`recoveryMs` 和 `restartCount` 用于分辨就地恢复与重建。诊断日志位于当前数据根的 `logs/mobile-tunnel.jsonl`，另保留最近两份轮转。手机的 `mobilePingCount` 与 `lastRenewalAt` 是不同事件，无法据此判断手机端是否超时。

需要从电脑核对公网入口时，执行 `mobile probe --empty`。它会发起一次外网请求并验证当前网关，不跟随跳转。普通网络不可达不会主动重启，挑战内容不符会立即撤下信任。请勿分享完整 status 输出，其中包含入口地址及设备信息。

使用带 `mobile` 子命令的 CLI 连接已运行的本机核心。CLI 校验核心身份，并通过同一环回端口使用桌面移动访问面板的控制入口。`status` 输出启用状态、入口地址、设置及设备名单。`enable` 和 `apply` 接收完整的设置对象，`{}` 使用动态地址和默认客户端。使用预留地址时同时给出预留名称和对应的 `region`，指定客户端时传本机 `executable` 路径。

```powershell
.\aliasagent.exe mobile status
@{} | ConvertTo-Json -Compress | .\aliasagent.exe mobile enable
@{ reservedSubdomain = $reservedName; region = $region; executable = $cpolarPath } |
  ConvertTo-Json -Compress | .\aliasagent.exe mobile apply
@{ id = $deviceId } | ConvertTo-Json -Compress | .\aliasagent.exe mobile revoke
.\aliasagent.exe mobile disable
```

入口就绪后，`mobile pair` 在 stdout 返回一次性邀请的 `url` 和 `expiresAt`。可用 `$invite = .\aliasagent.exe mobile pair | ConvertFrom-Json` 保存在当前 PowerShell 会话，用于交给本次配对设备。请将邀请 URL 当作临时凭据，截图、日志和报告只记录到期、设备状态与结果。`mobile status` 中的 `invitationExpiresAt` 是仍可使用的邀请到期时间（毫秒），没有可用邀请时为空。该字段不能用于还原二维码。设备配对成功后可通过 `mobile status` 取得撤销用的 `id`，并在相同核心的移动访问面板读回。控制请求被拒绝时，CLI 退出 4 并返回 `httpStatus`。`--profile`、`--port` 和 `--config` 的选用方式与其他命令一致。

## 创建独立角色

1. 查询当前环境的模板目录，从 `executionTargets` 选择执行方式与模型，取该目标的 `recommendedTools` 作为新角色的起点。外部执行目标（`codex`、`localCodex`、`antigravity`、`localAntigravity`）的 `recommendedTools` 同样包含当前可用的基础读写与命令工具。若已发现可用的本地 Codex，模型可留空。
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

## 同伴协作备注与只读草稿

模板的同伴协作备注存在 `peer_notes`（API / CLI 字段名 `peerNotes`），用于告诉**同群其他成员**这个角色在协作中的特点与配合建议。备注只经过成员名录这一条注入路径，不进任何人自己的系统提示词，不进 `caller_summary`，也不会让 `group.list` 成员的 `effective` 多出备注；多人群中只注入别人的非空备注，单人群与全空时不输出任何标题或占位行。管理接口只把它当普通模板字段透出：非空时 `template.list` 与 `config.get` 带 `peer_notes`，`template.list` 另带 `fields.peerNotes` 说明。

四态语义与其它可选字段一致：

- 省略或 `null`：修改已有模板（`template.save` 编辑 / `template.patch`）保留原值；**新建与 `template.derive` 一律留空**，不继承 `general` 或源模板的备注；
- 空串或纯空白：清除并移除 `peer_notes` 键；
- 非空字符串：去首尾空白后不超 1000 个 Unicode 字符，不能带除 `\n`/`\t` 以外的控制字符；
- 非字符串类型：`-32602` 拒绝并点名 `peerNotes`。

`template.peerNotes.draft` 是**只读**方法，仅基于本地已有的 `group_members`、`group_task_evidence(kind='steps')`、`gateway_attempts` 与 `group_activities` 统计返回 `sampleSteps`、`stats`（平均每步工具数、纠偏步数、人工跳过步数、失败步数）、一段可编辑的 `draft` 与 `note`；它不会写 `config.json`、不会广播 `config.changed`、不会写数据库。无样本时 `draft` 为空串并给出原因。草稿只能由人审定后再走保存入口，任何 Agent 不得静默写回。

```powershell
# 1. 只读生成草稿（可加 groupId / memberId 限定统计范围）
@{ templateName = 'dev-coder' } | ConvertTo-Json -Compress |
  & .\scripts\aliasagent.cmd --profile dev call template.peerNotes.draft

# 2. 人工删改后写入模板（空串清除；新建与派生默认留空）
@{ name = 'dev-coder'; changes = @{ peerNotes = '长任务里容易自行先收尾；派工请一次写清验收与自测命令。' } } |
  ConvertTo-Json -Compress |
  & .\scripts\aliasagent.cmd --profile dev call template.patch

# 3. 群内覆盖单个成员：先读回该成员现有 overrides，只改 peerNotes 再整层提交。
#    overrides 是整层替换（core-host store/members.rs）：少交哪个键就等于不保留该覆盖，
#    所以不能只发 peerNotes：那样会把已有的 toolsSubset、systemPromptAppend、thinkingEffort 写丢。
$list = & .\scripts\aliasagent.cmd --profile dev call group.list --empty | ConvertFrom-Json
$matched = @($list.groups | Where-Object { $_.id -eq $groupId })
if (-not $list.groups -or $matched.Count -ne 1) {
  throw "未能唯一匹配到群 $groupId（匹配数 $($matched.Count)），已中止，未提交任何覆盖"
}
$target = @($matched[0].members | Where-Object { $_.id -eq $memberId })
if ($target.Count -ne 1) {
  throw "未能唯一匹配到成员 $memberId（匹配数 $($target.Count)），已中止，未提交任何覆盖"
}
$member = $target[0]
$overrides = @{}
if ($member.overrides) {
  $member.overrides.PSObject.Properties | ForEach-Object { $overrides[$_.Name] = $_.Value }
}
# 清空备注覆盖（回退模板值）；改写成具体备注文本则在本群内覆盖。
$overrides['peerNotes'] = ''
@{ groupId = $groupId; memberId = $memberId; overrides = $overrides } |
  ConvertTo-Json -Depth 5 -Compress |
  & .\scripts\aliasagent.cmd --profile dev call group.member.update

# 核对：清空后 overrides 不残留空 peerNotes 键，toolsSubset 与 thinkingEffort 保持提交前原值。
$after = & .\scripts\aliasagent.cmd --profile dev call group.list --empty | ConvertFrom-Json
$after.groups | Where-Object { $_.id -eq $groupId } |
  ForEach-Object { $_.members | Where-Object { $_.id -eq $memberId } } |
  Select-Object -ExpandProperty overrides
```

注意 `overrides` 里各字段的空串语义不同：`peerNotes` 空串是**清除覆盖、回退模板**；`systemPromptAppend` 空串是“追加内容为空”；`thinkingEffort` 空串是**关闭思考**（不是清除，恢复继承要去掉该键）；`toolsSubset` 显式 `[]` 是零工具。


## 按职能组选择工具

模板页按职能展示查找与读取文件、写入与编辑文件、搜索与读取网页、操作浏览器、执行命令和辅助工具。新注册的工具也可能出现在「其他」组。展开组可查看用途和逐项微调。搜索匹配名字和用途，搜索期间的批量操作只影响匹配项。

CLI 从同一目录的 `toolGroups` 读取稳定的组 ID、显示名称和用途。按 `toolGroups[].id` 查找组，取组内的 `tools[].name`，按职责增删后把具体名字交给 `template.save`、`template.patch` 或 `template.derive`。显式提交 `[]` 可以清空。旧调用方仍可读取 `tools` 与 `defaultTools`。

以下脚本从当前环境的 `file-read` 组读取成员，去掉 `read_image`，保存角色后读回核对。将提供方和模型换成目录中的值，每次运行使用新角色名。

```powershell
& .\scripts\agent_management\create_file_reader.ps1 -Profile dev -Name 读稿员 -Provider '网关名称' -Model '模型名称'
```

重新打开该角色时，「查找与读取文件」组显示已保存的勾选。网关沿用基础建议并自动装配 `load_skill`。本地与已登记的 Codex 使用同一套建议，初始略去重叠的文件查找、文本读写与命令执行工具。可以逐项勾回，例如 `read_file`。勾选决定工具桥向 Codex 提供的 AliasAgent 工具。Codex 自身的读写和命令能力由其运行时配置决定。群聊身份工具按群角色另行提供。

## 复用模板组群

只带 `owner` 就能创建单成员群。一次加入多个成员时，`members` 仅列同伴。先核对 `core.ping` 的 `atomicGroupCreate`，旧核心需升级。每个新请求生成独立的 `clientRequestId`，响应丢失时在相同环境用原来的 `$params` 核对，勿重新生成标识。`initialMemberIds` 依次对应群主和同伴。任何一项失败都不会留下半个群。

通过 `group.list` 核对实际群名、群主和每名成员的 `effective`。用 `group.update` 设置 `maxRounds`，允许整数 1–100，传 null 恢复默认 100，省略保持原值。网关模板未指定推理档时由模型目录决定。成员的 `overrides.thinkingEffort` 传空串代表关闭，重设覆盖对象并去掉该键代表跟随模板，其他自定义项须一并保留。工具子集的空数组表示不选任何可选工具。

建群时在 owner 里指定群主模板。先确保下例的两个模板已保存。旧空群可以直接用 group.member.add 增加首位成员。已有成员的旧群缺主时，先从 group.list 找到在册成员 ID，用 group.update 指定。不能把群主设为空。

~~~powershell
$OutputEncoding = [Text.UTF8Encoding]::new($false)
$params = @{
  owner = @{name='主编'; templateName='主编'}
  members = @(@{name='审稿员'; templateName='审稿员'})
  clientRequestId = [guid]::NewGuid().ToString()
} | ConvertTo-Json -Depth 8 -Compress
$created = $params | .\aliasagent.exe call group.create | ConvertFrom-Json
$group = $created.group
$reviewer = $group.members | Where-Object id -eq $created.initialMemberIds[1]
# 如需转让群主，等当前工作结束后执行
@{groupId=$group.id; ownerMemberId=$reviewer.id} |
  ConvertTo-Json -Compress | .\aliasagent.exe call group.update
~~~

成员只能看到从加入后开始的群消息和工作。群公告和工作目录是共享的。首次创建时省略 owner 会被拒绝。使用旧客户端时可通过 session.create 创建单成员群。

在正式版目录执行下例。将群 ID 替换成 `group.list` 返回的目标群 ID。先保存自选的发送 ID，连接中断或等待超时后仍可用同一对标识续查。

```powershell
$OutputEncoding = [Text.UTF8Encoding]::new($false)
$groupId = '填写已有群的 ID'
$sendId = [guid]::NewGuid().ToString()
@{groupId=$groupId; clientSendId=$sendId; text='请群主安排成员读稿并在群里给出结论。'} |
  ConvertTo-Json -Compress | .\aliasagent.exe call group.send
.\aliasagent.exe task status --group $groupId --send-id $sendId
.\aliasagent.exe task wait --group $groupId --send-id $sendId --timeout 1
.\aliasagent.exe task wait --group $groupId --send-id $sendId --timeout 120
```

`task status` 读取一次。暂时查不到会返回 `unknown`，进程退出 0。`task wait` 默认等待 60 秒，会继续查询尚未落库的回执。任务正常结束时退出 0；全员 pass 时公开交付为空。退出 5 表示到期，可凭原 ID 续查。退出 6 表示任务失败、取消、中断、尚未起跑就被下一次触发取代，或旧回执缺少判断本次任务所需的证据。部分成员失败时，响应保留其他成员的公开交付。退出 2、3、4 分别表示输入、连接或身份、RPC 错误；旧核心缺少新方法时可在错误里看到方法名。

从结果中的 `routingDecisions`、`steps`、`toolSummaries` 和 `publicMessages` 核对实际交付。如果 `nextCursor` 有值，将它作为 `cursor` 与原群 ID、发送 ID 一起传给 `call group.task.get` 读取下一页。成员步骤明确支持重试时，调用 `group.step.retry` 后可用原发送 ID 再次等待。任务查询的 `runningSteps` 列出当前活跃成员步（`stepId`/`attemptId`/`memberName`/`correctionsUsed`/`gatewayAttempts`/`elapsedMs`/脱敏 `lastCorrectionReason`/`canSkip`），并带无正文的阶段与工具进度（`progressSeq` 单调递增序号、`phase`/`phaseLabel`、`activeTool`、`toolCallsCompleted`、`lastActivityAt`；老核心不返回这六项）；卡住的单个成员步可用本机 `call group.step.skip {groupId, stepId, attemptId}` 跳过，只取消那一步，其他成员继续，已发布的公开过程发言与最终回复保留，尚无汇报且无在途或结果未知审计（`work_audit` 的 `started`/`unknown`）的独占正式工作退回 `open`。任务查询的 `backgroundJobs` 列出该发送当前在途的后台作业（`jobId`/`kind`/`memberId`/`memberName`/`startedAt`/`elapsedMs`/`lastOutputAt`/`silentMs`/`stdoutBytes`/`stderrBytes`/`progressSeq`/`canKill`，零命令正文与输出正文；老核心缺该字段时按空数组处理），`group.chain` 与 `dev-group status` 顶层同样透出 `backgroundJobs`；单个卡住的后台命令可用本机 `call group.job.kill {groupId, jobId, memberId}` 终止，只终止该后台命令，不取消其他并发成员或整条链，已归档群与配对移动端被拒。结束暂停步前，从 `group.chain.steps` 核对同一 `attemptId` 的 `reasonCode=protocol_corrections_exhausted` 和 `canEnd=true`，再用 `group.step.end`。配对移动端只能查看。原发送回执可用 `send.status` 查询。

重放跳过请求时保留原 `groupId`、`stepId` 和 `attemptId`。即使新链已经开始，原步骤的跳过记录仍会返回 `alreadySkipped=true`。只传成员标识会定位该成员当前的步骤。若回执报告清理失败，请排除故障，在归档前调用 `group.work.list` 重试。隔离成功时，正常结束的成员保留正式认领。隔离登记也失败时，若能确认原执行已终止，仅该工作失败，其他成员和请求继续。无法确认终止时群内调度停止，结算前逐一撤销或停用受影响的旧授权。无需重启，排除故障后再次查询清单即可重试撤销。已取消的自动工作保留取消原因，失败工作不自动重开。若公开回复已落库但确认失败，先核对原件及回执，避免重复发送。若 `group.work.resolve` 返回 `work_cleanup_pending`，先查清单完成清理，核实原操作已停止后再核销。重复查询不会释放后来认领的工作。归档期间查询只读，旧版遗留记录需恢复群后再处理。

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

## 管理父子群与检查委托

在电脑上用 group.list 查询父群 ID、在册成员 ID 和实际模板名。下面示例创建一个由父群成员主持的审查群。改成 internal 即由 B 主持。重复相同操作沿用原键。

~~~powershell
$cli = '.\aliasagent.exe'
$endpoint = @('--profile', 'daily', 'call')
$group = @{
  parentGroupId = '父群ID'
  sourceMemberId = '父群中A的成员ID'
  title = '审查群'
  clientRequestId = 'review-01'
  ownerKind = 'external'
  members = @(
    @{name = 'B'; templateName = 'general'}
    @{name = 'C'; templateName = 'general'}
  )
}
$group | ConvertTo-Json -Depth 5 | & $cli @endpoint group.child.create
~~~

用 group.parent.set 调整层级，带上 groupId、expectedParentGroupId 和 parentGroupId，根层传 null。group.participant.grant 使用 groupId、sourceGroupId、sourceMemberId 和 read、send、delegate 三个布尔值。撤销用 group.participant.revoke，传 groupId 和目标参与 ID participantId。group.owner.transfer 还须携带 expectedOwnerMemberId。通过 methods 查询各接口的参数示例。

Agent 在自己的执行中调用工具。建群时传入 title、clientRequestId、ownerKind 和 members，其中成员只填 name。发言时传 groupId、clientRequestId、text。外部群主向多人派工时再传 recipientIds 和 tasks，每项填写 title 和 acceptance。读取用 groupId 和 requestId，可传 waitMs、afterSeq、limit。确认用 groupId、requestId、action=confirm、工作 id 和刚读取的 updatedAt。追问用新发送键和 previousRequestId。CLI 不提供冒充成员的发言方法。

~~~powershell
$query = @{sourceGroupId = '父群ID'; sourceClientSendId = '原发送ID'}
$links = $query | ConvertTo-Json | & $cli @endpoint group.delegation.get | ConvertFrom-Json
foreach ($item in $links.requests | Where-Object operation -eq 'send') {
  @{groupId = $item.groupId; clientSendId = $item.clientSendId} |
    ConvertTo-Json | & $cli @endpoint group.task.get
}
~~~

已知跨群请求时也可只传 requestId 调用 group.delegation.get。来源发送、执行、目标回执和审计编号可相互核对。检查重放时应对照请求 ID 和触发序号，相同正文可能来自不同委托。

## 保留消息和核对摘要来源

以 `group.list` 返回的群 ID 和成员 ID、`message.query` 返回的公开消息 ID 为准。以下示例在 PowerShell 中连接已经运行的开发版。将 G、A、M 替换成实际 ID。

```powershell
$cli = '.\scripts\aliasagent.cmd'
$scope = @{sessionId='G'; memberId='A'}
$key = $scope + @{messageId='M'}
$row = $key | ConvertTo-Json -Compress | & $cli --profile dev call context.retention.get | ConvertFrom-Json
$row | Select-Object seq,author,text,version,retained
```

核对原话和成员后再执行写入。保留需要正文指纹，解除用最近一次读取的关系版本。版本冲突时重新读取并核对。一次写入多个成员时，用 `targets` 数组替代顶层的成员和版本字段，每项分别提供 `memberId`、`expectedVersion` 和保留时的 `contentVersion`，任一目标失败都不写入。

```powershell
$pin = $key + @{retained=$true; expectedVersion=$row.version; contentVersion=$row.contentVersion}
$pin | ConvertTo-Json -Compress | & $cli --profile dev call context.retention.set
$library = $scope | ConvertTo-Json -Compress | & $cli --profile dev call context.retention.list | ConvertFrom-Json
$library.sources | Select-Object level,startSeq,endSeq,summary
```

`preview` 预估保留内容和基本开销，实际发送还会计入其他必要消息。查阅下例的第一个来源时，每次原样传回上页的 `nextCursor`。同一条消息跨页时，按 `messageId` 和 `offsetBytes` 拼接文字。来源失效后需重新列举。

```powershell
if ($library.sources.Count) {
    $query = $scope + @{sourceRef=$library.sources[0].sourceRef}
    do {
        $page = $query | ConvertTo-Json -Compress | & $cli --profile dev call context.source.read | ConvertFrom-Json
        if ($LASTEXITCODE) { break }
        $page.items | Select-Object seq,author,messageId,offsetBytes,text
        $query.cursor = $page.nextCursor
    } while ($query.cursor)
}
```

要解除这条消息的保留，执行以下命令。

```powershell
$current = $key | ConvertTo-Json -Compress | & $cli --profile dev call context.retention.get | ConvertFrom-Json
$off = $key + @{retained=$false; expectedVersion=$current.version}
$off | ConvertTo-Json -Compress | & $cli --profile dev call context.retention.set
```

## 查找本地 Antigravity

先用上面的 `core.ping` 核对数据根。开发版示例只查询本机目标。

```powershell
@{ includeLocalCodex = $true; includeLocalAntigravity = $true } | ConvertTo-Json -Compress |
  & .\scripts\aliasagent.cmd --profile dev call template.list
```

选择 `executionTargets` 里的 `localAntigravity`，以其 `provider` 和 `recommendedTools` 调用 `template.save`，模型可留空。按上文 `session.create` 选择隔离工作区，再用 `agent.send` 试发一条消息并核对终态。若仅有已登记的 `antigravity`，使用其名称及有效的模型 ID。发送会消耗 CLI 账号额度。

## 本机 Codex 账号及建群结果

在仓库根目录使用本机管理 CLI。以下命令适用于已在默认数据目录启动、监听 49175 的开发版。变更过配置路径时，额外传入该实例的 `--config` 路径。

~~~powershell
& .\scripts\aliasagent.cmd --profile dev --port 49175 call codex.auth.status --empty
~~~

用以下命令打开本机「设置 → Provider 配置」并核对账号区。需要一个已就绪的桌面窗口。返回 `matched: true` 只代表页面已显示，登录结果以 `codex.auth.status` 为准。

~~~powershell
'{"target":"codexAccount"}' | & .\scripts\aliasagent.cmd --profile dev --port 49175 call workspace.show
'{"target":"codexAccount"}' | & .\scripts\aliasagent.cmd --profile dev --port 49175 call workspace.inspect
~~~

`signedIn` 表示可复用现有登录。关掉开发版或结束验收时保留登录和原数据根。

`signedOut` 表示本环境尚未登录。`expired` 表示授权已过期。`codex.auth.start` 会打开系统浏览器，仅在有人值守、用户主动要求登录、确认在场并明确同意本次操作后调用。无人值守时保留现状，记录受阻项。已打开的本机 Provider 配置页会重新查询状态。只用返回的 `operationId` 调用 `codex.auth.status` 核对本次结果，或交给 `codex.auth.cancel` 取消。取消未确认时使用无参状态查询核对现有登录。无参 `codex.auth.logout` 影响当前根全部成员。不要传入令牌或记录浏览器地址。配对端无账号管理权限。

建群前确认 `core.ping` 同时提供 `atomicGroupCreate` 和 `groupCreateStatus`。若响应丢失，连接到原数据根，用完整原参数调用 `group.create.status`。返回 `group` 时使用该群。返回 `found:false` 后才可主动重试原请求，保留原 `clientRequestId`。不同请求不要复用标识。

`workspace.show` 的 `target=groupCreate` 可省略焦点。用相同目标调用 `workspace.inspect` 检查 `matched`、`advancedOpen` 和 `focused`。要定位某条摘要原文，先用 `context.retention.list` 取该成员当前的来源，再把 `target=group`、群 `id`、`memberId` 和 `sourceRef` 一起交给 `workspace.show`。返回 requested 仅表示导航请求已发出。

## 管理 MCP 服务

在本机用 `aliasagent methods mcp.register` 查看参数。以下 PowerShell 示例先禁用服务，确认目标和目录可信后才能启用。启用 stdio 等同于让本机用户运行该程序。

```powershell
'{"name":"files","command":"my-mcp","args":[],"enabled":false}' | aliasagent call mcp.register
aliasagent call mcp.status --empty
'{"name":"files"}' | aliasagent call mcp.unregister
```

同名提交会覆盖这一条服务。`ok=true` 表示保存成功，只有 `state=connected` 才代表发现成功。模板用 `mcp_register` 授权。通过 `mcp.status` 查看当前服务代次与工具，`context.usage.list` 的 `mcpTools` 查看实际上传的目录，`group.work.get` 的 `executions` 查看实际调用。另查工具返回值确认读取结果。配对客户端无法使用这两个写方法。

## 音频与音乐工具的默认值

新旧模板有普通工具且没有明确限制时，群成员默认可以用已启用的本地模块分析可见音频附件和视频音轨，包括音量、时间区间、音乐段落与音符。无需给制片员补开读图或文件权限。仅知道有音轨不能判断声音内容。本地分析不会自动开启原声外发、剪辑、生成或导出。原生回听仍需已有授权和支持音频输入的模型接口。

用 `template.list` 查看 `toolStates` 的来源和实际可用性，用 `video.capability` 对照成员权限。模板编辑器的“音频阅读”可逐项关闭或恢复。CLI 的 `template.patch` 在 `changes.toolOverrides` 中将 `audio_overview` 或 `read_audio_section` 设为 `false` 可关闭，设为 `null` 可恢复继承。明确空集、受限名单与成员子集继续生效。

工具出错后成员可以换一种办法回答。展开“查看过程”可核对尝试。多次受阻仍无法回答时，先查已有结果，尤其是可能已经提交的生成作业，以免重复计费。

## 视频工具的默认值

模板高级设置里的“视频理解”可以分别选择跟随默认、开启或关闭。旧模板已经允许读图并能接收图片时，默认提供视频概览和连续帧精读。有可用的已授权视觉委托时也可按需读帧。原生回看跟随模型目录和接口。关闭回看不会禁止新附件的原生首投。旧空工具集、已有视频勾选和成员子集不会被默认值扩大。

`template.list` 的 `tools` 是生效列表，`toolStates` 说明来源、可用性和原因。使用 `template.patch` 传 `{"name":"general","changes":{"toolOverrides":{"video_overview":false,"read_video_frames":true,"read_video":null}}}`。`null` 恢复默认，未传的键保留。`template.derive` 同样写在 `changes` 里，`template.save` 写顶层 `toolOverrides`。新客户端分开提交非视频工具清单和逐项选择，避免固定动态结果。成员最终状态见 `video.capability` 和[视频指南](video.md)。

明确限制模板时，可把完整工具列表写进 changes.tools。例如只保留本地音频概览，提交 {"tools":["audio_overview"]}。含音视频或跨群项的名单按整表处理，未选项关闭。仅传空数组清空。普通非空名单没有声明受管项时，保留未改的选择和既有默认继承。编辑器分开传普通项和 toolOverrides，同次逐项选择优先，null 恢复继承。用 template.list 核对实际选择和来源，用 video.capability 的 tools、toolStates 核对新成员的工具目录和受管状态。工作授权和当前动态服务目录单独核对。


## 群聊里查看协作原文

单人群仍用 `group.send`。直接请求唯一内部群主时无需手动派工。按群和发送 ID 查询 `group.task.get` 的 `toolSummaries` 和 `publicMessages`，核对实际执行与公开答复。正式工作另查 `group.work.get` 的 `reports` 和 `executions`，续做沿用 `claimSeq`，每次重新签发 `executionId`。

默认先显示讨论和结果。点击提问下的「查看过程」可以按顺序看认领、交接、提交和工具记录。在群内选择「全部消息」按发言时间阅读，选择「默认」恢复折叠。旧版「精简显示」对应现在的默认模式。没有可靠来源的历史发言继续显示。三种模式都保留原件，成员收到的公开消息相同。

CLI 先用 `group.task.get` 查询原发送，再从 `publicMessages` 选取序号。`message.query` 和普通任务查询保留原文。可选的 `presentation.position` 表示主线（main）或过程（process）。`source`、`audience`、`reason` 分别表示来源、声明的用途和实际显示依据。缺失时显示原文。分页重连时可向消息查询传 `presentationFor` 发送标识数组，用 `presentationUpdates` 按序号校正已加载的历史。任务查询的 `publicOnly` 模式只返回消息引用、作者和顺序，原文由已有权限的历史记录提供。

在支持 `core.ping.historyChunks` 的核心上，给 `message.query` 传 `{"sessionId":"G","pageSize":30,"publicOnly":true,"compact":true,"bytePaging":true}` 获取公开发言及关联提问。把 `publicOnly` 换成 `"privateMemberId":"A"` 单独查询该成员的过程。展开超大结果时用同一会话、成员和调用标识执行 `tool.detail`。如返回 `jsonChunk`，按[历史分段读取](web-core-shim.md#历史分段读取)中的版本和字节偏移继续。

`presentation.delivery` 中的 `report` 指向正式工作的公开答复序号。历史提交和确认序号保持原样。标记完成、撤回或放弃不会生成公开答复。

以下示例沿用已选定的群、发送和消息。用 `workspace.show` 设置目标，用 `workspace.inspect` 只读核对。同一时刻只保留一个就绪工作区。

```powershell
$target = @{target='groupComposer'; id=$groupId; clientSendId=$sendId; display='default'; messageSeq=$seq}
$target | ConvertTo-Json | .\aliasagent.exe --profile dev call workspace.show
$target | ConvertTo-Json | .\aliasagent.exe --profile dev call workspace.inspect
@{target='groupComposer'; id=$groupId; display='all'} | ConvertTo-Json | .\aliasagent.exe --profile dev call workspace.show
@{target='groupComposer'; id=$groupId; clientSendId=$sendId; display='default'; expanded=$false} | ConvertTo-Json | .\aliasagent.exe --profile dev call workspace.show
```

`messageSeq` 指定本次发送的公开成员发言，必要时会自动展开。返回的 `inProcess` 表示原文是否位于过程内。只看过程时省略序号，指定 `expanded` 为真或假，无需猜测原来的开合状态。仅切换阅读模式时省略发送标识。

## 子群、模型和整理设置

- `group.child.create` 的首位成员只需指定 `templateName`。名字留空时会避开创建者和其他成员，例如从 general 改为 general2。手填重名会被拒绝。两种主持方式都给创建者读取、发送和委托权限，选择主持方式不会共享历史或工作目录。
- `workspace.show` 支持 `groupSettings` 和 `groupChild`。前者传群 ID，后者再传 `sourceMemberId`、`templateName` 打开草稿。用 `workspace.inspect` 加目标和 ID 核对是否自动命名、有无冲突。创建仍用 `group.child.create`。
- `templateEditor` 的 `id` 为模板名；传 `action='create'` 时省略 `id` 打开新建模板表单，可配 `provider` 预选执行方式、`focus='toolSearch'` 展开并聚焦工具搜索，`workspace.inspect` 用同样的 `action='create'` 核对（不保存任何草稿，未保存的脏草稿不被覆盖，嵌套在新建群聊/添加成员里的模板表单不算独立目标）。加 `modelId` 在未编辑的草稿里选择目录项。可核对 `modelSelected`、`imageEnabled`、`needsConfirmation`。仅搜索不更改配置，保存仍使用 `template.save`。用 `compactionTemplate` 查看现有模板的整理去向。服务页显示目录上次获取情况，缓存不能证明当前连通。
- 设置、子群和模板页的 `action='close'` 请求退出。只用于未修改的设置和草稿，或原样保留的 CLI 选择。已有手动编辑不会被此操作覆盖。

## 核对视频发送和回复

`group.draft.importVideo` 接受 `groupId`、当前 `draftVersion` 和含路径的原句。先查 `workspace.inspect` 确认输入区没有别人的草稿，再按[视频指南](video.md)核对卡片。直接调用 `group.send` 时传 `text`、同一组 `videoIds` 和唯一的 `clientSendId`。这条命令独立发送，前台输入区可能仍留有草稿，勿再次发送。用原发送标识读取 `group.task.get` 和 `context.usage.list`，分别核对公开回答和本次请求实际上传的帧。查看历史时以 `message.query` 的可见记录为准，工作事件与成员私有过程分别查询。

### 按群启用或停用精简阅读

使用 `aliasagent.exe --profile dev call group.reading`，从标准输入提供 JSON。每次带上 `groupId`，由连接确定本机或配对身份。不能指定另一个阅读者。阅读本身不授予成员任何新权限。

| action | 操作与参数 |
| --- | --- |
| `preview`、`state` | 查看可用模板、服务地址、模型、外发范围与费用提示。只读，不请求模型 |
| `enable` | 用户明确接受后，传所选 `template`、同一项的 `confirmation` 和 `confirm=true`。只自动处理此后在精简模式内新确认且已结清的交付 |
| `mode` | 用 `display=default`、`all` 或已授权的 `brief` 切换。切出精简停止自动生成。回看历史不会补跑 |
| `get` | 传 `clientSendId` 与交付原件 `seq`，查状态、原件来源、当前摘要和用量。只读 |
| `generate`、`retry` | 使用同一原件参数。按条生成可能收费，同一版本已有结果时直接读回。只对失败记录重试时加上最近的 `request`，不重做群工作 |
| `disable` | 撤回该群的摘要授权并恢复默认 |

```powershell
@{groupId=$groupId; action='preview'} | ConvertTo-Json | .\aliasagent.exe --profile dev call group.reading
@{groupId=$groupId; action='get'; clientSendId=$sendId; seq=$seq} | ConvertTo-Json | .\aliasagent.exe --profile dev call group.reading
```

`workspace.show` 可用 `display='brief'` 进入已启用的精简模式。定位 `messageSeq` 展开对应原文。目标或授权变化、来源不适用、未配置服务时保留原文，重新预览后再决定是否启用。不要替用户确认外发。

### 视频生成目标与作业

在本机调用 `provider.probe`，传 `providerName` 和 `video:true`，会同时读取视频工具能力。模板定位用 `workspace.show` 的 `target: "templateEditor"`、模板名称 `id` 与 `focus: "videoModel"`。

视频生成目标是独立的全局默认与模板覆盖，不把生图目录、视频输入能力或 `video_analysis_default` 当作生成能力。`config.get` 返回 `video_generation_default`（已设置时只有 `provider_id`、`model`、`source`）、`video_generation`（`candidates` 每项含 `available` 与 `reason`，`default` 给出当前默认的 `available`/`reason`）和 `providers[*].video_models`。用 `videoGeneration.setDefault` 设全局默认，`{"target":null}` 清除：

```powershell
@{target=@{provider_id=$providerId; model='video-provider/example'; source='catalog'}} | ConvertTo-Json | .\aliasagent.exe --profile dev call videoGeneration.setDefault
@{target=$null} | ConvertTo-Json | .\aliasagent.exe --profile dev call videoGeneration.setDefault
```

模板级覆盖用现有 `template.save`、`template.patch` 或 `template.derive` 的 `videoGenerationModel`（同形对象，`null` 跟随全局，省略则保留源模板选择）。`source` 为 `catalog`（目录或专用 `video_models` 声明的固定模型）、`manual`（手填完整 `provider/model`）或 `default`（网关默认路由，`model` 必须为空，不冒充固定模型；须有单独的默认路由声明，列出固定模型不代表已配置默认值）。目标目录未列出、Provider 已删除、未声明视频生成能力或仅能路由默认时，保存会被拒或读回 `available=false` 及 `reason`；不会自动换成别的来源。保存设置、目录与状态查询不提交生成，但实际生成可能计费。

用 `videoGeneration.list` 看本机有权限的作业（可传 `groupId`、`memberId` 过滤）；`videoGeneration.get`、`videoGeneration.cancel`、`videoGeneration.resume` 传 `jobId`，可选 `memberId`（原成员以外会被拒）。作业 `status` 取 `submitting`、`unknown`（显示“结果未知，可能已计费”，只允许查证，不会重发）、`accepted`、`cancel_requested`（已提交取消请求，不等于已取消）、`cancelled`、`failed`、`retrieving`、`retrieval_failed`、`ready`；`events` 记状态变更，`remote` 是远端 `video_…` 任务，`video` 是本地视频附件 ID，`message` 为可读说明。当前 Magpie 不支持取消，远端可能继续执行与计费。若 `watchStopped=true`，后台已停止查询。`resume` 每次只查一次原作业或取回原结果，不重新生成，不代成员发言。

```powershell
@{groupId=$groupId} | ConvertTo-Json | .\aliasagent.exe --profile dev call videoGeneration.list
@{jobId=$jobId} | ConvertTo-Json | .\aliasagent.exe --profile dev call videoGeneration.get
@{jobId=$jobId} | ConvertTo-Json | .\aliasagent.exe --profile dev call videoGeneration.cancel
@{jobId=$jobId} | ConvertTo-Json | .\aliasagent.exe --profile dev call videoGeneration.resume
```

发起用户侧的生成仍需通过现有模板与 `group.send`：先用 `template.list` / `template.save`（勾选 `generate_video`，需要时以 `videoGenerationModel` 覆盖全局）与 `videoGeneration.setDefault` 配置，再用 `group.send` 发提问，由成员按工具调用 `generate_video` / `video_status` / `video_cancel`；CLI 不能直接代成员提交生成请求或代群主标记工作完成。待成员显式把已完成的视频 ID 交进公开回复后，用 `video.inspect {videoId}`（返回 `videoId`、`filename`、`sha256`、`bytes`、`width`、`height`、`durationMs`、`frames`、`hasAudio`、`mimeType`）和 `video.read {videoId, offset, length}` 核对最终附件。当前成品附件是成员私有（`session_id` 为群、`message_id` 为空）：成员在 `group_react` / `group_route` 的 `attachment_ids` 里显式提交自己已取回的视频 ID 后才进入原群公开消息，沉默或未提交保持私有。`video.inspect/read` 在本机可按视频 ID 读取成员私有成品（配对设备不能读取未公开的成品）；未公开前不会进入其他消息或上下文。等待超时、失联或授权失效只停止轮询并保留原记录与查询入口，不冒称失败、取消或成功；未确认真实视频服务前，配置回读、作业回执和本地附件都不能证明真实视频已生成。

用 `workspace.show` 定位，随后用相同参数调用 `workspace.inspect` 只读核对。定位不会修改目标、生成视频或替成员确认工作。

- `{"target":"videoGeneration"}` 打开全局视频设置，读回 `groupId=global`、`targetSource`、`targetConfigured`、`targetAvailable` 和 `reason`。
- `{"target":"videoGeneration","groupId":"G"}` 打开群设置中的「视频生成记录」。用 `{"target":"groupSettings","id":"G","action":"close"}` 关闭未编辑的设置。
- `{"target":"videoGeneration","groupId":"G","jobId":"vjob_…"}` 优先展开原问题的「查看过程」。未加载或无法关联时打开群内对应的历史详情。核对 `matched`、`groupId`、`jobId`、`status` 和已取回的 `videoId`。仅有列表行或详情不可见时返回 `matched:false`，不会自动展开。

按原提问批量读摘要时，给 `videoGeneration.list` 传 `{"groupId":"G","clientSendIds":["发送标识"]}`。摘要省略提示词和事件。已取回的成品有 `publishedSeq` 数值时可定位原公开消息，空值表示尚未分享，缺字段时无法核实。

### 外部参与者与私有提醒

用 `group.list` 核对 externalParticipants 中身份、来源、授权与撤销记录。`workspace.show` 和 `workspace.inspect` 指定 target 为 groupParticipant、id 为群 ID，省略 participantId 查看名单，提供有效参与 ID 展开对应权限。

模板的 toolOverrides 支持 group_create_child、group_external_read、group_external_send、group_external_decide。true 开启，false 关闭，null 恢复默认，省略不变。template.list 的 toolStates 说明实际选择，成员仍受工具子集和工作授权约束。

群成员用 group_send 的 notifyParticipantId 指定已授权读取的外部参与者。排队后改稿省略该字段保留原目标，null 清除。普通文字提及不会触发通知。group.delegation.get 的 events 可核对委托结束及公开汇报的关联事件。consumed 为 read 表示主动读取，其他非空值指向接收执行，实际模型接收仍需核对输入和请求状态。failure 说明提醒未送达，原委托状态单独查看。

## 应用外调用者

在 Windows 本机，管理者通过 `call caller.register` 传入 `{"name":"Codex"}`，用 `call caller.list --empty` 核对。登记只在当前配置档建立本机绑定。群的「邀请应用外 Agent」或 `group.participant.grant` 传 `groupId`、`callerId`、`read`、`send`、`delegate` 授权。独立来源不传来源群或来源成员。读取范围从加入后开始。点名可能唤醒其他群成员，委托会请求本群模型，均可能产生费用。

将登记返回的 callerId 设置为调用环境的 `ALIASAGENT_CALLER`，凭据留在当前 Windows 凭据管理器内。只向调用者开放固定的 `participant` 子命令及 JSON 输入。受限连接不能执行管理操作，不接收其他群的广播。仅设置环境变量不会隔离原本已有管理权限的本机进程。不要把通用终端、其他绑定、管理接口或普通 `call` 授给需要限制的调用者。普通 CLI 的 `group.send` 仍代表用户。此功能与 AliasAgent 内托管的 Codex 模型和服务登录相互独立。

```powershell
$env:ALIASAGENT_CALLER = $registration.callerId
.\aliasagent.exe --profile dev participant whoami
'{"group":"编辑部"}' | .\aliasagent.exe --profile dev participant read
'{"group":"编辑部","clientRequestId":"note-01","text":"校对已结束。"}' | .\aliasagent.exe --profile dev participant post
'{"group":"编辑部","clientRequestId":"ask-02","text":"请概括最新修改。"}' | .\aliasagent.exe --profile dev participant delegate
'{"group":"编辑部","clientRequestId":"ask-02"}' | .\aliasagent.exe --profile dev participant receipt
'{"group":"编辑部","requestId":"<服务端 requestId>"}' | .\aliasagent.exe --profile dev participant receipt
'{"group":"编辑部","waitMs":30000}' | .\aliasagent.exe --profile dev participant events
```

同名群按 whoami 的结果用 groupId 替代 group。read 只读公开文字，可传 afterSeq 翻页、requestId 限定本人的请求。post 用 canNotify 中的 participantId 作为 notifyParticipantId 点名，不请求本群回复。delegate 需要发言和委托权限。新委托回执中的 `deadline` 为 `null`，没有固定执行时限。历史回执保留原值。退出事件等待不会取消工作。断线重试用原键和相同参数，只取原回执。追问使用新键及 previousRequestId。显式 `participant receipt` 支持传 `clientRequestId` 或服务端 `requestId`（至少提供其一；同时提供两者时须指向同一条回执），并始终限定在当前未撤销的参与 ID 范围内；在调用者拥有 `can_read` 权限时附带只读公开 `delivery.{publicSeqs, works}` 摘要（严守 `historyAfterSeq` 且不含私有工具正文）。返回的 `clientRequestId` 为表内真实键值，不随入参回显。events 返回引用，不含正文，读取后保存 cursor，下次原样传回，按 Ctrl+C 停止等待。旧游标重放仍返回原事件 ID。

**模型上下文里的作者标注**：已获本群 `delegate` 权限的未撤销调用者发起正式 `participant delegate` 时，这条消息在写入的同一事务里就把不可变作者标注写成「应用外委托方（已获本群委托权限） <name> [<participantId>]」，内置模型投影、外部执行器实时投递与 thread 重建恢复三路一致，群主可据此直接在本群权限内派工。普通 `participant post` 与未获委托权限的调用者保持一致，仍严标为「应用外参与者（非用户授权） <name> [<participantId>]」，不作用户授权。撤销或改名都不会改写已落库的历史标注；撤权后新委托会被拒绝，改名本身不撤权（后续新消息按当时授权与名称标注）。外部调用者始终以外部身份出现，从不冒充本机用户。

### 外部编程 Agent 组合命令（`dev-group`）

`dev-group` 共 **6 个子命令**：`open`、`list`、`delegate-wait`、`wait`、`status`、`summary`（均为本机管理 CLI 的客户端组合命令，不新增核心 RPC）：

- `open`：校验 `atomicGroupCreate`、携带 `clientRequestId` 原子建群并可选授予 `read`/`send`/`delegate`。
- `list`：按工作区过滤并列出既有开发群。
- `delegate-wait`：按 `ALIASAGENT_CALLER` 以真实外部作者身份委托并等待交付（默认超时 `60000` 毫秒）；正文用 `--text 内容`、`--text -`（标准输入至 EOF）或 `--text-file 路径`（UTF-8 文件，可带 BOM）三选一且严格互斥。
- `wait`：`--group G --request-id K` 纯只读续等既有委托，`K` 可传 `clientRequestId` 或服务端 `requestId`（先按 `clientRequestId` 查，仅核心返回 `-32602` +「找不到这条回执」时回退按 `requestId` 重查一次，回填规范双 ID）。
- `status`：`--group G [--request-id K] [--send-id S]` 纯只读输出群链状态、顶层 `runningSteps`（活跃成员步的 `stepId`/`memberName`/`correctionsUsed`/`elapsedMs`/脱敏原因与 `canSkip`，以及 `progressSeq`/`phase`/`phaseLabel`/`activeTool`/`toolCallsCompleted`/`lastActivityAt`）、工单与重启阻塞诊断（`restartBlocked` / `hasUnknownOperation` 与标准 `group.work.resolve` `{groupId, id, requestId}` 模板）。
- `summary`：读取正式工作与公开交付汇总。

```powershell
$OutputEncoding = [System.Text.UTF8Encoding]::new($false)
# 含多行与双引号的正文写入 UTF-8 文件，委托时无需手工转义；也可用 --text - 从标准输入读至 EOF
& .\scripts\aliasagent.cmd --profile dev dev-group delegate-wait --group $groupId --text-file .\requirement.txt --timeout-ms 60000
# 超时（退出 5）后把返回的 clientRequestId 或服务端 requestId 任一传给 --request-id 即可续等
& .\scripts\aliasagent.cmd --profile dev dev-group wait --group $groupId --request-id $requestId --timeout-ms 120000
# 只读查看进度与重启残留阻塞诊断
& .\scripts\aliasagent.cmd --profile dev dev-group status --group $groupId --request-id $requestId
& .\scripts\aliasagent.cmd --profile dev dev-group status --group $groupId
# 失败或中断后先预览、再一键安全续跑（运行中或重启阻塞自动向 stderr 退 4 拦截）
& .\scripts\aliasagent.cmd --profile dev dev-group resume --group $groupId --dry-run
& .\scripts\aliasagent.cmd --profile dev dev-group resume --group $groupId --caller-id $env:ALIASAGENT_CALLER --timeout-ms 120000
# 从 report.runningSteps 的同一项取两个标识，只跳过本次尝试
@{groupId=$groupId; stepId='<stepId>'; attemptId='<attemptId>'} | ConvertTo-Json -Compress |
  & .\scripts\aliasagent.cmd --profile dev call group.step.skip
# 从 report.backgroundJobs 的同一项取 jobId，只终止该后台命令（不取消其他成员）
@{groupId=$groupId; jobId='<jobId>'; memberId='<memberId>'} | ConvertTo-Json -Compress |
  & .\scripts\aliasagent.cmd --profile dev call group.job.kill
```

- 完整用法、`dev-group status` 输出示例与无人值守协作约定见 [外部编程 Agent 协作流](external-dev-workflow.md)。

单个群撤权用 `group.participant.revoke` 的 groupId 和 participantId。撤销整个绑定用 `caller.revoke` 的 callerId，会停止所有群授权。原消息与署名保留，重加按新的参与 ID 和可见起点执行，原游标失效。遇到拒绝先核对绑定和群权限，不要切换为用户代发。

### 查看群聊历史和工具原文

对 `workspace.inspect` 传 `{"target":"groupComposer","id":"群 ID"}`，可读取已呈现的首尾消息序号、条数以及内容是否超过一屏（firstSeq、lastSeq、loadedCount、filled）。它不会自动跳转或加载指定旧页。

`workspace.show` 和 `workspace.inspect` 支持 `{"target":"groupTool","id":"群 ID","memberId":"成员 ID","messageSeq":1217,"toolCallId":"该行的调用 ID"}`。先核验归属，再在成员视图展开指定工具。inspect 返回实际展开的结果长度，原文仍通过 message.query 和 tool.detail 读取。成员视图保留私有过程的手动翻页。

模型收到的是实际容量能容纳的正文。过大时工具结果给出 `read_tool_result`、`reference`、`text` 和下一段字节位置 `nextOffset`。按原权限取回后续段，按顺序连接 text，nextOffset 为空时结束。文件翻页和命令的 read_spill 原有入口继续可用。续读只访问原结果，服务绑定或跨群授权改变时会拒绝。真实上下文显示当次实际发送的形式。

## 应用外调用者策略、软归档与归档查询

### 本机管理方法（`device.is_none()`；配对端 `-32601`）

- `caller.policy.set {callerId, canCreateGroup?, canArchiveOwnGroup?, maxActiveGroups?, allowedWorkspaces?, allowedTemplates?}`：显式最小授权，**部分更新**——省略字段或显式 `null` 等同省略，保留现有策略值；首次配置落默认 `false/false/20/[]/[]`；只有显式 `[]` 才清空白名单。`maxActiveGroups` 取 `1..=200` 的整数，可下调到低于当前 `activeOwnedGroups`（仅阻断后续新建，不自动归档）。拒绝不存在或已撤销的 `callerId`。返回 `{callerId, policy, activeOwnedGroups}`；`caller.list` 每项也带这两个字段。
- `group.archive {groupId}`：**只接受 `groupId`**，多余字段不生效。软归档（方案 A）：不删任何消息、工作、摘要或历史原件，只把群从活跃列表隐藏并释放调用者配额。要求群空闲（无运行中成员、无暂停步骤、无未结束工作、无活跃委托、无未归档子群），否则拒绝且保持活跃。已归档时幂等返回 `alreadyArchived: true`。
- `group.restore {groupId}`：**只接受 `groupId`**。把已归档群恢复到活跃列表；不会重新授予已撤销调用者的权限，也不受调用者 `maxActiveGroups` 限制；未归档时幂等返回 `alreadyActive: true`。

```powershell
'{"callerId":"C","canCreateGroup":true,"canArchiveOwnGroup":true,"maxActiveGroups":20,"allowedWorkspaces":["E:\\Projects\\AliasAgent"],"allowedTemplates":["general"]}' | .\aliasagent.exe --profile dev call caller.policy.set
'{"groupId":"G1"}' | .\aliasagent.exe --profile dev call group.archive
'{"groupId":"G1"}' | .\aliasagent.exe --profile dev call group.restore
```

### 归档查询参数（`session.list` / `group.list`）

- `includeArchived?: boolean`：同时列出活跃与已归档项（`group.list` 另含成员名单）。
- `archivedOnly?: boolean`：只列已归档项。
- 两个参数同为 `true`，或传非布尔值（如字符串 `"true"`、整数 `1`），返回 `-32602`。默认（都省略）只列未归档项。
- 顶层恒返回 `archivedCount`（`group.list` 只数顶层群）；行级可选 `archivedAt`、`archivedByKind`（`user` / `caller`）、`archivedById`、`createdByCallerId`、`createdByCallerName`。判断某群当前是否已归档，看 `participant whoami` 的 `groups`（已归档群不在其中）、`session.list`/`group.list` 的 `archivedCount` 与行级 `archivedAt`。

### 受限通道新增三个动作（`aliasagent participant`，纯 CLI）

- `participant templates`：不读标准输入（空输入或 `{}`）；需要未撤销且 `canCreateGroup=true`。返回 `{templates:[{name, tools, external}], rolePresets, allowedWorkspaces, maxActiveGroups, activeOwnedGroups}`，不含任何密钥、Provider 地址或提示词；白名单外的模板与已从配置删除的模板都不返回。
- `participant create`：从标准输入读 UTF-8 JSON；顶层只接 `clientRequestId title workspace owner members commonNotes reactionsEnabled parallelEnabled maxRounds`，`owner`/`members[]` 只接 `name templateName rolePreset overrides`。需 `clientRequestId` 与 `workspace`；工作区必须位于获准目录内（按路径组件比对），模板必须同时在白名单与当前配置；成员名不得与调用者同名、内部不重名；`rolePreset` 与 `overrides` 只收紧工具集；受 `maxActiveGroups` 配额限制。返回含 `groupId` / `participantId` / `createdByCallerId` / `replayed`（带预设时附 `appliedPresets`）。
- `participant archive`：从标准输入读 `{groupId}`（**只接受 `groupId`**）；只能归档本人自建且空闲的群，各类拒绝统一为同一条无授权错误（不泄露群是否存在）；幂等返回 `alreadyArchived: true`。
- 未知动作与非法 JSON 在连接核心之前返回退出码 `2`；`whoami` 与 `templates` 不读标准输入。

## 五层提示词与实窗直达（阶段 O1）

- `dev-group open ... --group-fragment <sceneId>:<itemId>:<revision>`：可重复，为群绑定有序共享片段（三段非空、修订号正整数；素材必须是 `kind = fragment`，同一群不重复）。
- `dev-group open ... --no-workspace-instructions`：关闭该群的 L1 工作区规则（`AGENTS.md` / `CLAUDE.md`）加载；默认开启，重复传入直接报错。
- 只读查看分层：

```powershell
@'
{"groupId":"<群 ID>","memberId":"<成员 ID>"}
'@ | & .\scripts\aliasagent.cmd --profile dev call prompt.layers.inspect
```

  也可传 `sessionId`；单成员群可省 `memberId`。返回 `layers`（L0–L4 的 `source/status/reason/path/sha256/tokens/chars` 与正文）与 `promptLayersHash`；不接受草稿 `workspace`（`-32602`），草稿请用 `prompt.preview`。注意 `prompt.preview` 与 `prompt.layers.inspect` 的 `promptLayersHash` 不可互比（preview 的 L4 是 `skipped/runtime_not_applied_in_preview`）。

- 纯 CLI 实窗直达：
  - `'{"target":"promptLibrary"}'` 调 `workspace.show` —— 打开场景素材库（卡片网格）；
  - `'{"target":"groupSettings","id":"<群 ID>"}'` 调 `workspace.show` —— 群设置里的群共享片段气泡区与「自动加载工作区规则」开关；
  - `'{"target":"group","id":"<群 ID>","memberId":"<成员 ID>"}'` 调 `workspace.show` —— 成员视图的「已加载规则来源（L0–L4）」气泡区。
- 窗口比例截断：L0+L1 合计超过模型上下文窗口 10% 时按 UTF-8 边界截断并附 `read_file` 路径提示，元数据标「已截断」。



## 群级隔离工作区（Git Worktree）

普通群默认共享工作区；仅在需要多群并行改动同一 Git 仓库（要求本机 Git ≥ 2.17）时显式开启群级隔离工作区：

```powershell
# 1. 创建绑定独立同级 Worktree 的开发群（同级 <repo>-worktrees/<slug>，分支 aliasagent/<slug>）
& .\scripts\aliasagent.cmd --profile dev dev-group open `
  --title "并行任务A" --workspace "E:\Projects\demo-repo" `
  --isolate git-worktree --base-ref main --branch feat/task-a `
  --owner "群主:general:dev-owner" --member "编码员:general:dev-coder" `
  --caller-id $env:ALIASAGENT_CALLER

# 2. 只读查看该隔离群分支领先/落后提交、已提交 diffStat 与未提交脏文件（绝不自动 merge）
& .\scripts\aliasagent.cmd --profile dev dev-group workspace-status --group $groupId

# 3. 人工/父群合并后，在群空闲且工作树干净时安全回收 Worktree（永久保留聊天与工单原件）
& .\scripts\aliasagent.cmd --profile dev dev-group workspace-reclaim --group $groupId --delete-branch --archive
```

- 活跃隔离群禁止直接删除（`group.delete` / `session.delete`）或直接切换目录（`group.setWorkspace` / `session.setWorkspace`），防止孤儿 Worktree 与未提交代码丢失。
- 回收后群变为只读历史态（`state = "reclaimed"`），聊天记录、`group.view` 与 `prompt.layers.inspect`（L1 降级为 `workspace_unavailable`）均保持完整可读；发新消息会被拦截，如需恢复可写可通过 `group.setWorkspace` 重新绑定可用目录。
- 底层等价 RPC 为 `group.create` / `group.child.create`（传 `workspaceIsolation: { mode: "git_worktree", baseRef?, branch? }`）、`group.workspace.status`、`group.workspace.merge` 与 `group.workspace.reclaim`（配对移动端仅只读放行 `group.workspace.status` 并剥离主机绝对路径）。

## 多职能统筹群与受控合并工作流

需要让统筹层（规划/工件员、独立审查员、统筹群主）在主仓协同决策而物理无法直接改动业务源码时，可显式开启统筹群模式（`--allow-worktree-children`）：

```powershell
# 1. 创建多职能统筹群（三套预设全员物理不含 run_command；规划员默认附带文档/规格写路径白名单）
& .\scripts\aliasagent.cmd --profile dev dev-group open `
  --title "项目统筹群" --workspace "E:\Projects\demo-repo" `
  --allow-worktree-children `
  --owner "统筹群主:coord_tmpl:coordinator-owner" `
  --member "规划员:coord_tmpl:coordinator-planner" `
  --member "审查员:coord_tmpl:coordinator-reviewer" `
  --member-writable-paths "规划员:openspec/**,Docs/**,docs/**,*.md" `
  --caller-id $env:ALIASAGENT_CALLER

# 2. 人工/外部 CLI 受控合并空闲干净的隔离子群分支回主仓（冲突时自动 git merge --abort 返回 conflictFiles）
& .\scripts\aliasagent.cmd --profile dev dev-group workspace-merge --group $childGroupId --message "merge: feat-a"
```

- **物理边界**：`coordinator-owner`、`coordinator-planner`、`coordinator-reviewer` 三套内置预设物理不含 `run_command` 与 `job_*`；`writablePaths` 在 Rust 统一工具入口（覆盖内置网关与外部 Codex/ACP 工具桥）基于 `canonicalize` 阻断绝对路径、`..` 穿越与符号链接/Junction 逃逸。
- **跨群受控工作区工具**：统筹群开启 `workspaceIsolationEnabled` 后，统筹群主可调用 `group_create_child(workspaceMode="git_worktree", members=[...rolePreset:"dev-coder"...])` 拉起隔离开发子群并自动为同统筹群其他活跃成员授予只读参与权限，审查员可调 `group_workspace_status` 查看非空 `branchDiffStat`，群主可调 `group_workspace_merge` 与 `group_workspace_reclaim`（Agent 侧硬编码 `force=false`）；普通默认模板不自动勾选合并与回收工具。
