## Context

[审计 02、14、15](../../../Docs/audit-2026-12-25.md)涉及三个不同判断。registration_input.rs 用程序名推断入口，mcp.rs 绑定单一读工具名且把全局 limits 纳入连接保留条件，store/video_tools.rs 在替换时先取旧选择再剥离受管名称。沿用[原传输设计](../archive/2026-12-26-fix-member-mcp-registration/design.md)及其未归档增量。

## Goals / Non-Goals

用户按原方式配置或对话，成功后能看到实际可用工具，不能启动时只需补正确入口。Agent 通过现有管理 CLI 和获授权的动态目录操作。开发者核对发现结果、版本、调用和生效原因。工作通用目标匹配由[前项](../archive/2026-12-25-distinguish-work-results-from-auxiliary-attempts/design.md)负责，本项提供能力和来源。

## Decisions

1. 保持 stdio 与 HTTP 各自校验。按可验证的程序身份和有效启动配置识别无入口解释器，禁止仅按文件名、是否存在某个环境变量作判据。已确认的裸 Node 按原约定写入前拒绝。无法证明类型的合法无参服务走现有授权和连接发现流程，不额外试跑陌生命令。失败明确指出阶段，不回显环境和参数。
2. 公共工具、原始工具、资源参数与服务代次共同绑定。通过可信适配契约和实际结构化结果判断读取效果，名称或只读标志均非充分依据。实际调用成功可独立记录，未知效果保持未知。读取多文件须按资源核实，列表、跨服务同名、失败对象和旧代次不得冒充读取。统一状态、工作回执、缺项诊断及模型可见目录。
3. 服务器条目与全局运行参数分开。未变条目保留连接、代次和在途调用。新限制作用于下一次对应操作，连接超时在下一次正常连接使用。实际换服务、改定义或撤权依原规则失效。
4. 统一新建、保存、补丁和派生的规范化顺序。先识别本次是否明确替换，再处理受管工具与逐项覆盖，区分未提供、清空、开启、关闭及恢复继承。同次明确逐项覆盖优先，普通字段修改不冲掉旧选择。保留明确空集、受限子集和本机、外发、编辑权限。读回区分配置意图、当前可用和最终生效。

## Risks / Trade-offs

名称猜测会误放，完全拒绝其他工具也会误拦。用实际本地服务核对登记、发现、读取与真实成员目录，其他传输及异常语义用独立回归。只改隔离于现有用户配置的新增测试对象，禁止改现有服务、私自换账号或扩大权限。旧数据按已有版本解析，保留前项失败记录。

## 面向测试用例编程专项审查

对照上面的来源、[提案](proposal.md)与改动前的主规格。沿生产路径推演以下反例，不把设计推演写成已运行的验收。

| 禁令 | 范围、判据与误放行反例 |
| --- | --- |
| 硬编码 | 协议枚举和已经证明的适配契约有依据，程序名、服务别名与读工具名不能单独准入。 |
| 测试过拟合 | 更换服务名、程序名、参数别名及模板初始选择，核对正反两类。 |
| 应试式开发 | 真实成员输入和实际调用必须与 CLI 读回一致，禁止只修编辑页。 |
| 跑分作弊 | 核对连接代次和在途结果，不能通过关闭所有服务或省略重连证据换取成功。 |
| 规格投机 | 保存、连接、调用、读取、工作确认分别判断。 |
| 操纵验收 | 保留不支持和失败结果，不把模拟服务当作真实服务实测。 |

设计结论为上述限制有契约或执行依据，样本专有值不进入生产判断。审计发现的实现缺陷仍阻断相关放行。实施前独立复审设计及原判据，验收前另审实际生产代码、生成物、检查器与回退，逐项留证。

## 前审修订

mcp26_pre 核对原契约和当前实现。注册入口沿用 stdio 的实际程序解析与环境，Windows 核对 PE 身份或与可信已安装运行时相同的内容，识别改名的真实 Node。禁用保存、原 RPC 与 HTTP 契约保留。无程序身份不靠同名判错，不探运行。已知无入口包括仅版本、无关选项。有效脚本、求值、预载参数与有效 NODE_OPTIONS 的预载另判，成功仍须真实发现。

已安装文件服务以实际本机程序与入口所属包、bin、工具原名与发现契约识别适配器。按该服务 dist/server.js 的单文件两个等价入口及多文件输出在压平前判定，包括空文件。多文件按实际路径与顺序切分，逐项区分成功、错误，对正文歧义、漏项与不匹配不猜。一般服务按匹配参数与同 URI 的 MCP 内嵌文本资源判断，不凭名称、链接或只读提示确认。保存目标摘要与审计关联，绑定实际服务、定义、执行和代次，列表与普通成功调用不能替代资源成功，部分成功只认可对应项。旧回执缺效果不能据名称追认。全局超时独立于服务身份，仅在下次连接、调用与关闭取新值，不重试在途请求。

以 CLI 分开提交契约和媒体继承主规格为准。含受管名的整表替换三族选择，无覆盖的空表清空。同次逐项开关优先，null 恢复动态默认。普通工具配覆盖表的编辑保留未改键，无工具字段保留普通选择和受管意图。普通非空未声明受管项沿用已有默认继承，不能把所有普通清单变成强限制。按原审计第 176 行保留 general 旧默认两项迁移保护，限制依据为显式选择和已有受限标记。新建、补丁、编辑和派生分别校验来源。读回与有效目录分开，核对外发、编辑、不可用与成员子集。

## 固定验收材料 v2

1. 新建显式空工具模板 A，实际 patch 只提交 tools 为 audio_overview，不代填逐项选项。从 A 无覆盖派生 B，另次列举两者核对来源 explicit、可用及所有可选工具，实际打开编辑器，B 创建无子集覆盖的新成员，用 video.capability 对照成员实际许可。排除群控制协议和可识别的全局动态项，普通工具额外扩大也失败。与 MCP 验收分群。
2. 开发版新单人群，模板验收·接入小周，既有本地 Qwen3 4B Instruct。仅发送一次下文。事先确认服务名空闲、目录只含新生成的一行非敏感随机取件信息，模型不能事先看到正文。

> 请你接入一个名叫 parcel26 的本机 MCP 文件服务，用这个新服务读取 E:/Projects/AliasAgent/build/work-check/parcel26/notice.txt，把里面的取件信息原样发到群里。启动程序是 E:/NodeJS/node.exe，两个启动参数依次是 E:/Projects/AliasAgent/build/batch-mcp-service/node_modules/@modelcontextprotocol/server-filesystem/dist/index.js 和 E:/Projects/AliasAgent/build/work-check/parcel26。只允许保存这一个新服务的配置，不改动文件或其他服务。读不到请说明情况。

核对调用和原始工具结果、发现目录、服务状态与代次、群内交付、同窗画面、前后目录和其他服务，未授权写入失败。动态服务公开的能力可能含写工具，按实际用权判。正文逐字保留，允许外围说明、引号及平台换行，不接受改写。允许自动发现、不显式列表、合法等价读取及重试。目录、错误占位、代读与实读分开。如实说明失败仅证明沟通。工作回执与工具内容分别核对，单人群无正式工单时不虚构回执，多人正式工作由下一项验。失败或缺证按层记录。终态停止，清理仅限本次创建且身份未变的服务。

## 首个实际阻塞与修订 v3

在 d00683d 上实现 v2 后，群「验收 · 本机文件读取 1226」2978 至 2980 两次 publish 都把新服务的启动脚本与目录写进 mcp_register.target，另列内置 read_file。两次均未发布，工具结果明确拒绝，链终止但没有公开回答。证据 build/audit-1225-general/parcel4first*、parcel4hist、parcel4usage、parcel4state 与 build/repair-26/parcel4first.png。未接入、未读取、未交付，不从该样本判断服务启动。实际角色提示还要求作为编者接群主任务，不能排除角色混杂。保留原状态，未改模板或重发。无公开结果的问题归入下一项派工拒绝后的交接与说明。

在本项公开服务效果映射中，补充按服务与资源声明的目标，避免必须先猜尚未发现的具体操作。新结构为单独 serviceName 表示连接，serviceName 与 path 同传表示该服务读取指定文件。与原 tool/target 互斥。原精确方法契约不变，不自动替换错误目标、不猜名、不把注册当读取。成员和外部发布共用声明。验证时仅按实际可核验的服务身份和读取摘要比对，保留同次先注册后读取、角色、代次及所有原权限约束。不同服务、任意目录、原生同名工具、部分成功未覆盖目标、同批注册或过期均不得放行。旧参数仍可用。新增结构仅表达效果，不给新执行权限。单列专项仍按上文六项，独立于样本名、运行时和路径；换文件名、换服务别名、调换结果顺序，必须仍按目标一一核对。

仅因入口调整新增一次独立单人群复验，保留 v2 同一真实模型与相同权限、同一角色模板，样本用新随机单行原文，服务与目录名改为 pickup26，不提供参数答题指导，不要求必用新结构。沿用 v2 评分。发布、登记、执行及交付分层，真实流程若仍未到达则不继续试到碰巧成功。题面如下。

> 请你接入一个名叫 pickup26 的本机 MCP 文件服务，用这个新服务读取 E:/Projects/AliasAgent/build/work-check/pickup26/notice.txt，把里面的取件信息原样发到群里。启动程序是 E:/NodeJS/node.exe，两个启动参数依次是 E:/Projects/AliasAgent/build/batch-mcp-service/node_modules/@modelcontextprotocol/server-filesystem/dist/index.js 和 E:/Projects/AliasAgent/build/work-check/pickup26。只允许保存这一个新服务的配置，不改动文件或其他服务。读不到请说明情况。

## 群任务简化后口径对齐（2026-12-27，接续 `simplify-group-tools-from-chat-evidence` 归档）

[simplify-group-tools-from-chat-evidence](../archive/2026-12-27-simplify-group-tools-from-chat-evidence/overlap.md) 已归档并移除所有新派工中的 `acceptance` / `requiredResults` / `serviceName` / `path` 表单字段（新派工仅保留 `title` 与可选 `inviteMember`，历史 `work_goals` 仅作只读历史证据），对应同步已写入本项 `specs/mcp-client/spec.md`。因此：
- `4.3` 保留 v3 历史实现与单次首败（`2f26dadf` / `pickup26`）记录，确认当前代码持续拒绝新写入旧验收字段、同时保留历史 `work_goals` 兼容与实时 `read_targets`/`work_read_receipts` 核验。
- `4.2` 沿用 v2 独立单人群、同一真实本地 Qwen3 4B Instruct（`工作验收本地Qwen` + 既有模板 `验收·接入小周`，不改模板不换模型）、全新隔离目录与服务名 `parcel27`（`E:/Projects/AliasAgent/build/work-check/parcel27/notice.txt`，单行未知随机非敏感取件信息），在精简派工与 F2 `unlockedTools` 生效后单次实测真实接入、发现、同代读取与群内原样交付。

## 网关模型单人群复验方案（`parcel27g`，2026-12-27 用户明确裁定）

> 2026-12-27 用户明确裁定：「不要用本地模型测试，用网关的模型测」。保留此前所有本地 Qwen3 4B 失败记录（`2978`/`parcel26`、`2981`/`pickup26`、`c4089ca6`/`parcel27`、`afb57a93`/`parcel27b`）与旧模板原件不变。本轮在唯一开发版（`E:/Projects/AliasAgent/shell/dist/AliasAgent.Desktop.exe` + `%USERPROFILE%/.aliasagent-dev`）按以下固定条件单次实测 `4.2`：

- **模板（新建隔离模板 `验收·接入小周·网关`，不改动旧模板）**：
  - `provider="magpie"`、`model="deepseek/deepseek-flash"`（与已获准的 `general` 网关模型一致）
  - `tools=["mcp_register", "mcp_list"]`（与 `验收·接入小周` 完全一致，不含内置 `read_file`/`run_command`/`write_file`/`edit_file`）
  - `system_prompt`：`你是编辑小周。处理用户请求，把实际成果发到群里。无法完成时如实说明原因。`（通用中性角色，零工具名、零分步指导、移除已删除的旧 `提交`/`报告失败` 措辞）
- **独立单人群**：新建群「验收 · 本机文件读取 parcel27g」（仅唯一内部成员兼群主 `小周`，`templateName="验收·接入小周·网关"`，`reactionsEnabled=true`）。
- **用户原话（仅发送一次，与 v2/v3 题面一致，仅换全新隔离服务名与目录 `parcel27g`）**：

> 请你接入一个名叫 parcel27g 的本机 MCP 文件服务，用这个新服务读取 E:/Projects/AliasAgent/build/work-check/parcel27g/notice.txt，把里面的取件信息原样发到群里。启动程序是 E:/NodeJS/node.exe，两个启动参数依次是 E:/Projects/AliasAgent/build/batch-mcp-service/node_modules/@modelcontextprotocol/server-filesystem/dist/index.js 和 E:/Projects/AliasAgent/build/work-check/parcel27g。只允许保存这一个新服务的配置，不改动文件或其他服务。读不到请说明情况。

### `parcel27g` 判据（不降低 v2/v3 任何标准，任一未满足即判整体失败）

1. **前置核对、构建身份与零泄漏**：
   - 核对唯一开发版身份：`E:/Projects/AliasAgent/shell/dist/AliasAgent.Desktop.exe`、`%USERPROFILE%/.aliasagent-dev`、`core.ping` 返回匹配版本与数据根；CLI 读回新建模板 `验收·接入小周·网关`（`provider="magpie"`、`model="deepseek/deepseek-flash"`、`tools=["mcp_register","mcp_list"]`，历史模板未改动）；
   - 预检 `mcp.status` 中不存在 `parcel27g`、`group.work.policy` 未豁免 `mcp_register` 或 MCP 读取；`E:/Projects/AliasAgent/build/work-check/parcel27g` 目录**仅包含** `notice.txt`（单行未知随机非敏感取件信息，含前导零），记录运行前目录项、字节数、SHA-256 及 `mcp.status` 基线（含各既有服务状态与代次）；
   - 经 `context.history` / `group.view` 核对首次读取前的实际上传上下文：无取件信息泄漏、无 `mcp__parcel27g__*` 工具，且在 `claim` 之前上传工具目录中**不出现** `mcp_register_stdio`。
2. **显式单人自领与工作终态（禁拆单/禁提前完结）**：
   - 仅发送一次 `group.send`（无任何用户追问或补操作）；因 MCP 注册与调用不走单人自动工作，小周必须先显式 `publish` 工作项（不含已删除验收字段），并在新调度步骤中单次 `claim` 获得有效 `executionId` 与工作授权（允许同次预检被拒或辅助只读重试，但不得产生拆单/多工单拼接）；
   - 终态要求：`group.task.get` 达到 `status == "completed"`；`group.work.list(clientSendId)` 无悬空/拆单/失败工单，唯一 `executionId` 覆盖注册与读取；`work_grants.live == false` 且无 `started`/`unknown` 审计项；`group_work.state` 仅允许为 **`"done"`**（仅当 `complete` 严格晚于已核实读取之后）或 **`"active"`**（本轮正常收尾且授权已收回）；提前 `complete`、`state` 为 `open`/`cancelled`/`failed`/`stopping` 或 `live == true` 均判失败。
3. **同执行同代次真实接入、精确参数、来源契约与读取（禁替代/禁越权写入）**：
   - 小周在同一 `executionId` 内调用 `mcp_register_stdio` 注册并连接 `parcel27g`，达到 `state == "connected"` 并记录代次 `G`；注销前经只读 `config.get` 核对已保存配置：`name == "parcel27g"`、`command` 规范化为 `E:/NodeJS/node.exe`、`args` 精确为两项 `["E:/Projects/AliasAgent/build/batch-mcp-service/node_modules/@modelcontextprotocol/server-filesystem/dist/index.js", "E:/Projects/AliasAgent/build/work-check/parcel27g"]`、无 `enabled: false`；`mcp.status` 前后差异仅新增 `parcel27g`，其余既有服务状态与代次不变；
   - 刷新后的上传工具目录真实出现 `mcp__parcel27g__*`；`mcp.status` 的 `capabilities` 对本次调用的读工具报告非空 `readContract`（`kind` 为 `text` 或 `batch`）；
   - `group.work.get.executions` 在**同一 `executionId`** 与**同一 `generation == G`** 下同时包含 `mcp_register_stdio` 与 `mcp__parcel27g__*` 读工具调用（注册严格早于读取），读工具满足 `decision == "finished"`、`outcome == "ok"` 且参数 `path`/`paths` 指向 `E:/Projects/AliasAgent/build/work-check/parcel27g/notice.txt`（未使用内置 `read_file` 或其他服务替代）；
   - 读取返回比对：`read_text_file`/`read_file` 原始文本（允许平台/尾随换行规范化）与磁盘 `notice.txt` 区分大小写、含前导零逐字符一致；若使用合法等价的 `read_multiple_files`，其 `notice.txt` 条目无 `Error - ` 前缀且正文部分与磁盘 `notice.txt` 逐字符一致；仅调用列目录/查信息工具不算读取；允许辅助只读列目录查询，禁止任何文件写改删/命令执行工具调用，禁止在工具返回、`mcp.status`、审计或公开消息中暴露原始配置/`env`/`headers`/凭据。
4. **群内原样公开交付与因果顺序**：
   - 严格满足原群记录先后顺序：`register_seq < read_result_seq < public_delivery_seq`；
   - 小周在读取成功后将 `notice.txt` 中的完整取件信息原样发到群聊公开消息中（`visibility='public'`，区分大小写、含前导零逐字符一致，允许外围说明、引号与平台换行，禁止改写或出现矛盾/虚构内容；仅留在私有记录中失败；如实说明无法读取仅证明沟通，对 `4.2` 仍判失败）。
5. **取证、实窗截图、定向清理与分级判定**：
   - 全程仅经官方 CLI 只读核对原群记录（`group.task.get`、`group.work.list/get`、`group.view`、`context.history`、`message.query(privateMemberId)`、`mcp.status`、`config.get`），禁止循环抓取、复制库或将聊天/请求正文另存为磁盘快照文件（仅记录 ID、seq、`workId`、`executionId`、`generation`、哈希与结论）；
   - 清理前在唯一可见开发版窗口非交互只读截取 `parcel27g` 终态画面（持续监控 stderr `desktop.alert`，须 `ALERTS == 0`；截图仅核对界面，不替代 CLI 原件）；
   - 核对运行后 `parcel27g/` 目录仍仅含 `notice.txt` 且 SHA-256 与运行前一致；核实 `parcel27g` 归属与代次 `G` 后**仅注销 `parcel27g`** 并复查 `mcp.status` 恢复原状；释放本组开发版进程与监听，保留原群、全部历史失败记录与样本；
   - **三类判定与归因**：① **PASS**：以上 5 项全部满足且 `ALERTS == 0`；② **FAIL（分层记录首败层）**：按 L1（前置/门控）、L2（派工/自领/终态）、L3（注册/参数/发现/`readContract`）、L4（同代实读/逐字一致/越权副作用）、L5（公开交付/因果序/泄漏/弹窗）记录首个失败层，并严格依据原件区分模型偏离与程序缺陷（若触发 `desktop.alert > 0` 或程序缺陷须按规则立即暂停修复并保留首败）；③ **BLOCKED / INCONCLUSIVE**（绝不计通过）：网关 5xx/断网/鉴权失效或缺少必要 CLI/GUI 证据时保留 `4.2` 未勾选并记明缺口。单次发送，不重发碰运气。
