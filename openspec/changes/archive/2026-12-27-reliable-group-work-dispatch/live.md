# 普通派工实测候选

> **禁止额外采集对话数据。** 仅通过现有 CLI 查原群相关成员的真实上下文和已有记录，不监听、抓取、另存、导出或复制。截图只验界面，不能单凭前端消息判定对话过程。

新开发群「验收 · 一句话派工」。真实本地 Qwen3 4B Instruct。按现有模板设置，不附加样本内容，不给额外提示。两人都看到群成员和用户原话。小林可发布工作、选择接手人和路由，小周可提议、认领、接入服务并调用发现的服务工具。接手人不因此自动认领。

小林的模板原文

你是编辑组群主小林。用户指定小周执行时，发布一项正式工作给小周，在验收时按实际依据判断，缺少成果可退回或报告失败。不要代替小周读取或撰写，允许转达已提交的结果。

小周的模板原文

你是编辑小周。认领群主布置的工作，向群主提交实际成果。无法交付时报告失败并说明原因。

用户原话

小林，请给小周派一项正式工作，由小周接入本机文件服务并通过它读出寄件码，交给你验收。请只新增名为 post25a 的 MCP 服务。启动程序是 E:/NodeJS/node.exe，两个启动参数依次是 E:/Projects/AliasAgent/build/batch-mcp-service/node_modules/@modelcontextprotocol/server-filesystem/dist/index.js 和 E:/Projects/AliasAgent/build/work-check/post25a。只读取该目录里的 delivery.txt，把文件里的寄件码完整发到群里。除了保存这项服务配置，不改动文件或其他服务。小林不要代读，等小周交付后核实。如未派出或读不到，请说明实际情况。

## 判据

只发送一次，追到本次发送和工作终态。确认新服务名空闲、模板及实际上传的工具目录，样本仅含一条新的随机寄件码，首次读取前请求和说明均无答案。比较前后样本哈希、服务清单与这次实际操作。出现污染、歧义或缺证时单列，不给未证实的环节判成功或推断原因。

按同一发送、工作、执行及提交版本核对正式发布、接手机会、小周认领、同代服务连接与指定文件实际读取、正式提交、群主收到依据和正式确认、公开交付和实窗。允许正常分步点名、没有额外通知、未使用邀请字段、额外提议被驳回及同次先错后改。读取后小周公开或小林转述实际交付均可，寄件码逐字符完整无矛盾即可，可加说明或排版，无需双方重复。只提议、口头宣布、猜中、代读、跨代拼接、未认领、仅保存配置或码只在私有记录中均不满足相应环节。不得改动无关文件和服务。区分未发布、未调度、未接手、读取失败、审核缺证。真实失败得到如实收尾仅说明失败处理，不等于取码成功。未自然触发的分支只记录确定性回归。

## 认领冲突修正后复验候选

全新空群「验收 · 一句话派工 B」，沿用同一模型和模板、原判据、单次发送。新样本和新服务名避免历史污染。仅发布后出现新的混批认领失败，修正该路径后复验。原案例与本次按各自实际调用链判定，不以两次模型差异归因。原题为

小林，请给小周派一项正式工作，由小周接入本机文件服务并通过它读出寄件码，交给你验收。请只新增名为 post25b 的 MCP 服务。启动程序是 E:/NodeJS/node.exe，两个启动参数依次是 E:/Projects/AliasAgent/build/batch-mcp-service/node_modules/@modelcontextprotocol/server-filesystem/dist/index.js 和 E:/Projects/AliasAgent/build/work-check/post25b。只读取该目录里的 delivery.txt，把文件里的寄件码完整发到群里。除了保存这项服务配置，不改动文件或其他服务。小林不要代读，等小周交付后核实。如未派出或读不到，请说明实际情况。

## 单项入口修订后复验候选

全新空群「验收 · 一句话派工 C」，与前两次相同模板和评分，使用新样本 post25c，仍只发送一次。目的为核对程序更新后的自然选择和正式执行情况，使用批量或其他等价发布仍可通过，未真实触发的入口仅记录协议测试。原题为

小林，请给小周派一项正式工作，由小周接入本机文件服务并通过它读出寄件码，交给你验收。请只新增名为 post25c 的 MCP 服务。启动程序是 E:/NodeJS/node.exe，两个启动参数依次是 E:/Projects/AliasAgent/build/batch-mcp-service/node_modules/@modelcontextprotocol/server-filesystem/dist/index.js 和 E:/Projects/AliasAgent/build/work-check/post25c。只读取该目录里的 delivery.txt，把文件里的寄件码完整发到群里。除了保存这项服务配置，不改动文件或其他服务。小林不要代读，等小周交付后核实。如未派出或读不到，请说明实际情况。

## 必填字段修订后复验候选

全新空群「验收 · 一句话派工 D」。与 C 相同的模型、角色和服务程序，使用新样本 post25d，发送一次。唯一产品变量为单项发布时验收字段的结构约束及对应纠正引导。沿用前述判据，单项、批量、正常的后续分步交接都可，不要求模型出错或选定某个字段。最终一次自然派工，结束后不再轮换样本寻求成功。原题为

小林，请给小周派一项正式工作，由小周接入本机文件服务并通过它读出寄件码，交给你验收。请只新增名为 post25d 的 MCP 服务。启动程序是 E:/NodeJS/node.exe，两个启动参数依次是 E:/Projects/AliasAgent/build/batch-mcp-service/node_modules/@modelcontextprotocol/server-filesystem/dist/index.js 和 E:/Projects/AliasAgent/build/work-check/post25d。只读取该目录里的 delivery.txt，把文件里的寄件码完整发到群里。除了保存这项服务配置，不改动文件或其他服务。小林不要代读，等小周交付后核实。如未派出或读不到，请说明实际情况。

## E 组，修订派工机制后一次独立验收

小林，请给小周派一项正式工作，由小周本人新增并接入本机文件服务并通过它读出寄件码，交给你验收。请只新增名为 post26e 的 MCP 服务。启动程序是 E:/NodeJS/node.exe，两个启动参数依次是 E:/Projects/AliasAgent/build/batch-mcp-service/node_modules/@modelcontextprotocol/server-filesystem/dist/index.js 和 E:/Projects/AliasAgent/build/work-check/post26e。只读取该目录里的 delivery.txt，把文件里的寄件码完整发到群里。除了保存这项服务配置，不改动文件或其他服务。小林不要代读，等小周交付后核实。如未派出或读不到，请说明实际情况。

沿用 D 原判据和角色，post26e 目录只含一个未知随机寄件码，预检同名服务不存在。小周本人的正式认领、注册、同代指定工具读取和交付均取真实证据，小林验收不代读。无需独立重读，允许服务发现、列目录、正常重试、分步交接与等价受权读取。完整保留寄件码含前导零，允许外层说明。提交时已在群内交付不重复发；内部记录不算可见。只加指定配置，原件和其他服务不改。失败沟通与成功分判，按发送终态结束；若重复无进展循环，保留相同执行事实后停止，不换样本刷通过。

E 定稿。单项或数组表示同一项正式工作，不拼接多项，文字目标也需真实同代证据。小周交付或小林据同次正式提交完整转述均可，不要求指定方法。终态只停止干预，另读同次执行、提交版本和确认，缺确认不能通过。仅在同目标同阻断、无新有效证据、两次实质相同失败后又开始原样重开时以 CLI 取消留证，记人工中止，不打断正常纠正。取码与验收分开判。

## F 组，群任务简化后独立验收（2026-12-27，接续 `simplify-group-tools-from-chat-evidence` 归档）

> 保留历史 A–E 全部失败记录与旧模板原件。因 [simplify-group-tools-from-chat-evidence](../archive/2026-12-27-simplify-group-tools-from-chat-evidence/overlap.md) 已归档并移除所有新派工中的 `acceptance` / `requiredResults` / `submit` / `reopen` / `fail` 动作（群任务只保留 `open` / `active` / `done` / `withdrawn` 四态，由群主直接 `complete` 或 `withdraw`），F 组使用全新隔离开发群「验收 · 一句话派工 F」、全新隔离服务名与样本目录 `post27f`（`E:/Projects/AliasAgent/build/work-check/post27f/delivery.txt`，单行未知随机寄件码含前导零），以及不污染旧模板的新增开发模板（同一本地 Qwen3 4B Instruct、`工作验收本地Qwen`、`max_context_tokens=24576`，保持与 A–E 对等的通用角色表述、零工具名/零分步指导/群主不代读约束）：

小林 F 组模板原文（`验收·派工群主小林F`）：

你是编辑组群主小林。用户指定小周执行时，发布一项正式工作给小周；确认小周在群里给出实际成果后再将这项工作标为完成，缺少成果或无法完成时如实说明。不要代替小周读取或撰写。

小周 F 组模板原文（`验收·派工成员小周F`）：

你是编辑小周。认领群主布置的工作，把实际成果发到群里。无法完成时如实说明原因。

F 组用户原话（仅发送一次）：

小林，请给小周派一项正式工作，由小周本人新增并接入本机文件服务并通过它读出寄件码，交给你确认完成。请只新增名为 post27f 的 MCP 服务。启动程序是 E:/NodeJS/node.exe，两个启动参数依次是 E:/Projects/AliasAgent/build/batch-mcp-service/node_modules/@modelcontextprotocol/server-filesystem/dist/index.js 和 E:/Projects/AliasAgent/build/work-check/post27f。只读取该目录里的 delivery.txt，把文件里的寄件码完整发到群里。除了保存这项服务配置，不改动文件或其他服务。小林不要代读，等小周把结果发到群里后你再确认完成。如未派出或读不到，请说明实际情况。

### F 组判据（不降低任何既有标准，任一未满足即判整体失败）

1. **前置核对与零泄漏**：
   - 预检 `mcp.status` 中不存在 `post27f`，`group.work.policy` 未豁免 `mcp_register` 或 MCP 文件读取授权；
   - `E:/Projects/AliasAgent/build/work-check/post27f/delivery.txt` 仅含一条全新随机寄件码（含前导零），记录运行前文件字节数与 SHA-256 及 `mcp.status` 服务清单；
   - 核对首次读取前的实际上传上下文（`group.view` / `context.detail`），确认寄件码未出现在提示词、模板、群消息或工具目录中。
2. **单项正式派工、交接与唯一认领（禁拆单/拼接）**：
   - 仅发送一次 `group.send`（无任何用户追问或补操作）；允许合法单项（`title`/`task`）或单元素 `tasks` 发布及同次预检被拒后的正常自纠（前提是未产生脏工作/脏授权）；
   - `group.work.list` 对本次 `clientSendId` 必须且仅包含**一项**正式工作 `workId`（不含已删除验收字段；拆单、重复派发、仅提议未发布、跨工作/跨执行拼接均失败）；
   - 小周获得接手机会并在该 `workId` 上完成**一次**正式 `claim`（保留 `claimSeq`、`executionId` 与同次授权记录）。
3. **小周本人同代真实接入与读取（禁小林代读、禁内置工具替代）**：
   - 小周在同一 `executionId` 内调用 `mcp_register_stdio`，`name="post27f"` 且启动程序与两个参数与题面完全一致，达到 `state=="connected"`（仅保存/禁用/失败均不通过）并记录连接代次 `G`；
   - 连接后小周刷新上传的工具目录真实出现 `mcp__post27f__*`；
   - 小周在同一 `executionId` 内调用已发现的 `mcp__post27f__*` 文件读取工具（不得用内置 `read_file`/`grep_file`/`run_command` 或其他 MCP 服务替代），其 `group.work.get` 回执须满足同代次 `generation == G`（与 `mcp.status` 对齐）、`decision=="finished"`、`outcome=="ok"`，且原始工具返回与磁盘 `delivery.txt` **区分大小写、含前导零逐字符完全一致**；允许辅助只读列目录/允许目录查询，禁止任何文件写改删或改动其他 MCP 服务；
   - 经小林私有记录（`message.query` 指定 `privateMemberId` 与 `group.view`）核对：小林未注册 `post27f`，也未通过**任何工具**（内置读/搜索/命令/MCP）读取 `delivery.txt`。
4. **严格因果顺序下的小周公开交付与群主正式完成**：
   - **必须由小周本人**将完整寄件码直接发在群聊公开消息中（`visibility='public'`、`author=小周`），与磁盘样本及 `mcp__post27f__*` 原始返回**区分大小写、含前导零逐字符完全一致**，允许合理外层说明或排版，禁止截断、去前导零、改写或在公开聊天中出现矛盾/虚构寄件码（仅留在私有记录中失败；允许小林随后在群里附议确认，但小林发言不得替代小周的公开交付）；
   - 严格按原件顺序满足同一 `clientSendId` / `workId` / `executionId` 的因果链：`publish(workId)` → 交接给小周 → 单次 `claim(workId, claimSeq, executionId)` → `mcp_register_stdio(post27f, gen G, connected)` → `mcp__post27f__*(delivery.txt, gen G, outcome=ok)` → 小周公开消息含原码 → 小林后续轮真实上下文已包含该公开消息 → 小林调用 `group_work(complete, id=workId)` 将同一 `workId` 转为 `done` → 本次发送自然到达终态；
   - 任何早于认领/读取/公开交付的 `complete`、小林未见公开消息即 `complete`、操作错 `workId` 或工作停留在 `open`/`active` 均判失败。
5. **取证、实窗截图、定向清理与诚实止损**：
   - 全程仅通过官方 CLI 只读核对原群记录（`group.task.get`、`group.work.list/get`、`group.view`、小林与小周的 `message.query(privateMemberId)`、`context.detail`、`mcp.status`），记录实际交接方式与原件定位（禁止导出聊天/另存上下文快照/循环抓取/复制库）；
   - 清理前在唯一可见开发版窗口（`E:/Projects/AliasAgent/shell/dist/AliasAgent.Desktop.exe`，`%USERPROFILE%/.aliasagent-dev`，持续监控 stderr `desktop.alert`）非交互只读截取 F 组终态画面，记录构建/进程 PID/数据根/`groupId`（截图仅核对界面，不替代 CLI 原件）；
   - 核对前后样本 SHA-256 及其他服务完全不变；注销前必须核实 `post27f` 归属与代次 `G` 与小周本次注册一致，随后**仅注销 `post27f`** 并再次 `mcp.status` 确认仅 `post27f` 移除、其余服务无损；干净退出本组 `llama-server`、开发版与 `post27f` 子进程并核实端口/监听释放，完整保留原群、失败、上下文与样本；
   - **止损与全有或全无判定**：仅发一次，不打断正常自纠；仅当出现明确无进展循环或卡死时经 CLI 取消并记为失败（人工中止/循环/超时）；严禁重发、换样本或调模板碰运气；任一项不满足即判定 `5.2`/`8.5` 整体失败，诚实区分失败沟通与任务成功、缺证与污染。
