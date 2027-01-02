# agent-management-cli Specification

## Purpose
规定外部 agent 如何通过命令行发现并调用指定环境的核心管理方法，使用 JSON 创建和派生模板，并用同一套模板驱动单聊与群聊。
## Requirements
### Requirement: CLI 可发现并调用指定实例的管理方法

CLI SHALL 支持列举核心方法、查看搭建模板及驱动单聊和群聊所需方法的参数与结果，以及通过 UTF-8 JSON 标准输入调用方法。成功响应 SHALL 可由程序直接解析；失败 SHALL 返回非零退出码并区分输入错误、连接错误和核心返回的错误。

#### Scenario: 外部 agent 首次连接开发版

- **WHEN** 调用方指定 dev，查看模板方法说明，并按说明传入含中文、引号与换行的角色定义
- **THEN** 方法名与核心注册表一致，参数和结果示例足以完成调用，标准输出能直接解析为一个 JSON 值，保存后可逐字读回提示词

#### Scenario: 目标环境不可用或不匹配

- **WHEN** 用户选定的实例未运行，或给出的端点属于另一个 profile
- **THEN** CLI 在执行写操作前报告目标和错误；其他实例的数据保持原状

### Requirement: 外部 agent 可以复用已验收的模板组建并核对群聊

CLI SHALL 支持用已有模板组建群、设置群主、发起任务并读取该次任务的路由、公开回复与操作者可见的工具摘要。结果 SHALL 区分已接受派工、成员执行失败和实际完成。 CLI SHALL 展示带 owner 的原子建群示例、兼容单人创建、邀请和可见范围、转让群主、旧群修复及发送续查。错误应指出迁移调用方式，禁止在参数错误时尝试其他环境或退回空群。

#### Scenario: 主编安排已建好的审稿员读稿

- **WHEN** 外部 agent 用主编模板直接建立有群主的群，再邀请审稿员，以不点名消息发出审稿任务
- **THEN** 可按此次触发记录核对群主实际选中的成员、该成员的读取工具摘要和公开结论，用户可以在 GUI 打开同一群继续对话

#### Scenario: 派工已接收但成员失败

- **WHEN** 发送请求已返回，随后成员步骤失败或等待超时
- **THEN** 使用示例能报告失败步骤或仍待查询的触发标识，只有取得相应实际结果时才报告任务已完成

#### Scenario: 用户从终端回到正在使用的桌面应用

- **WHEN** 外部 agent 新建会话、群或模板，用户随后切回已打开的开发版窗口
- **THEN** 更新后的侧栏与模板列表可以选中新增项目，当前会话、未发送的输入及正在编辑的模板草稿保持原样

#### Scenario: 旧脚本请求创建空群
- **WHEN** 旧 CLI 调用 group.create 未提供 owner
- **THEN** 返回 owner_required 和有效示例，列表里没有新增会话，也不自动创建默认成员

#### Scenario: 旧客户端从单人过渡到多人
- **WHEN** 先按 session.create 和 agent.send 完成请求，再使用同一 ID 加入乙
- **THEN** 旧回执仍可以查询。新的 agent.send 被拒并提示 group.send，不写消息。沿用原发送标识的同请求重放仅返回原结果

### Requirement: CLI 可以按职能发现当前环境的模板工具和执行方式建议

核心的 `template.list` SHALL 在保留既有字段及语义的基础上，提供 GUI 和 CLI 共用的职能组、稳定组 ID、每项的工具原名与用途，以及每个可选执行目标的推荐工具名。各组 SHALL 完整覆盖当前可写的目录且每项只出现一次。推荐 SHALL 只引用当前可选工具。CLI 方法说明 SHALL 解释如何从目录取一组工具、按目标取建议，并用原有写接口提交具体名字。

#### Scenario: 管家使用工具组组装模板

- **WHEN** CLI 调用方读取开发版目录，取文件读取组、去掉图片读取，将其余名字提交给 `template.save`
- **THEN** GUI 重开同一模板时显示相同的逐项选择，保存值可由现有 CLI 回读为名称数组；旧调用方仍可直接使用扁平 `tools` 和 `defaultTools`

#### Scenario: 条件工具随实例可用性变化

- **WHEN** 某个目标实例未注册浏览器或搜索工具，另一个实例注册了这些工具
- **THEN** 各自的目录和建议反映各自实际可选项，两个实例中的同一职能组使用相同 ID；外部 MCP 动态工具和群角色工具不会混入模板可写清单

#### Scenario: 同一执行方式的 GUI 和 CLI 建议一致

- **WHEN** CLI 查询一个同时提供网关与本地 Codex 的实例，GUI 分别为两个目标打开未手选的新建草稿
- **THEN** 两个草稿的初始勾选分别等于该目标在 CLI 返回的推荐；使用老式显式 `tools` 或显式 `[]` 创建的角色保留提交值

### Requirement: 管理 CLI 可发现并操作场景素材及组合

本地管理 CLI SHALL 提供可发现的 JSON 操作，使外部管理 Agent 能在指定运行环境列举和创建场景、查摘要、读指定修订、创建或修订及归档素材、选择共享素材、保存模板组合，并为单聊或指定群成员预览和应用组合。预览 SHALL 无写入副作用，返回顺序、来源版本、目标范围、渲染文本及能力缺口。现有模板创建、派生、局部更新及实例创建调用 SHALL 兼容。

#### Scenario: 外部 Agent 从缺少角色到创建可执行模板

- **WHEN** 外部管理 Agent 通过方法帮助发现接口，在开发场景检索不到合适的验收员，创建卡、派生模板、选择片段并预览后绑定群成员
- **THEN** 全过程可通过结构化调用完成，无需直接编辑本地配置；桌面打开相同目标显示相同版本与组装内容。

### Requirement: 应用内 Agent 使用受限的资料操作

应用内 Agent SHALL 能在已有工具授权范围内查找和读取当前场景素材、起草可复用素材及预览自己的组合。宿主 SHALL 固定调用者上下文并执行与核心一致的可见范围校验。系统 SHALL 阻止通过调用参数冒用本地管理者、另一会话或另一成员身份。

#### Scenario: 成员辅助起草但尝试更换接收者

- **WHEN** 获准编辑场景素材的成员起草“验收记录格式”，随后要求以另一成员身份读取或预览专属资料
- **THEN** 起草成功并返回修订，越界操作不返回对方资料，也不改变会话、模板或工具权限。

### Requirement: CLI 可配置和核对跨群协作

AliasAgent CLI SHALL 提供可发现的方法示例，用于管理层级、邀请和撤销外部参与、指定群主、按跨群请求查询目标回执、定位两群及读取操作者有权核对的身份与上下文。操作不得要求鼠标、浏览器脚本或直接改库。

#### Scenario: CLI 复核完整委托
- **WHEN** 操作者通过 CLI 在来源群发起真实模型请求，A 用工具建立子群并委托，随后读取、追问和公开汇报
- **THEN** 按来源发送 ID 可找到每个跨群请求、目标群与目标发送 ID。按请求可分别查到路由、请求结束原因与目标群工作状态。能通过原成员视图和上下文核对 A 只有一个运行实例
- **AND** CLI 可定位两端同一群会话的可见结果。错误提供可操作的失败原因，不回退到其他数据根

### Requirement: 管理 CLI 可发现并操作 Antigravity
管理 CLI SHALL 在现有方法目录中说明已登记 Antigravity 和可选本地发现，沿用相同核心、模板、会话、群组、工具和取消入口。执行目标返回类型、模型要求、已知目录和建议工具，不暴露账号秘密。未请求新本地目标的旧调用不改变原本地发现语义。

#### Scenario: 无配置的本地发现
- **WHEN** 通过 `template.list` 同时请求 `includeLocalCodex` 和 `includeLocalAntigravity`，主机上两个命令都可用
- **THEN** 分别返回 `localCodex`、`localAntigravity` 与对应的 `executionTargets`，两者允许空模型。已登记 Antigravity 有独立条目且要求模型，不新增隐式配置

#### Scenario: 创建和核对
- **WHEN** CLI 从目标目录选择 Antigravity，保存并重读模板、创建单聊、添加为群成员、任命为群主并发起请求
- **THEN** 使用同一实例和资源 ID 可核对目标、工具、实际回复和调度状态。RPC 调用成功与模型任务终态可区分，命令帮助和示例与实际行为一致

### Requirement: 管理 CLI 可逐次核对网关用量

主机管理 CLI SHALL 通过方法清单和既有 JSON 调用方式提供只读的 `context.usage.list`，按会话和成员分页，支持发送、运行及单次尝试标识筛选。结果 SHALL 能核对归属、请求用途、预算、实际出站状态、允许的原始用量字段、完整输入、校准采用或弃用原因及终态。

#### Scenario: 一次发送触发多次网关调用
- **WHEN** 操作者按 sessionId、memberId 与 clientSendId 分页查询，再按 attemptId 复查一条
- **THEN** 同次发送的尝试稳定排序，不漏不重。复查与原页一致。后台折叠没有 clientSendId 时可按 runId 查询，重开后仍可定位。无记录时返回空结果和可区分的原因

#### Scenario: 不能扩大可见范围
- **WHEN** 通过无权访问的成员、其他群的尝试标识或配对手机调用诊断方法
- **THEN** 不得泄露受限记录或成员是否存在。合法结果不含凭据、消息内容、工具入参和图片原文。配对端只沿用现有已授权的展示通道

### Requirement: CLI 可发现并核对多人建群与配置

AliasAgent CLI SHALL 在方法说明和 UTF-8 JSON 示例中说明 `group.create` 的群主、可选同伴、请求标识、权限、结果顺序和重试语义。UI 与 CLI 使用同一核心能力判断与校验。现有单群主调用保持可用。所有新增的持久化用户操作均需可经 CLI 完成并读回。

#### Scenario: 建群与查询
- **WHEN** 外部 Agent 通过 CLI 提交一个群主和两个同伴并按原请求核对结果
- **THEN** 得到同一组可解析的群和成员标识，可查到正确标题、成员、群主与权限。失败按现有非零退出约定说明字段、冲突或连接状态，不换数据根

#### Scenario: 核心版本较旧
- **WHEN** UI 或 CLI 连接未声明支持扩展的核心并尝试提交批量或依赖去重的请求
- **THEN** 提交前明确提示升级，不静默丢弃同伴字段、不逐个补邀、不换目标。仅使用旧协议的群主调用照常执行

#### Scenario: 读回配置
- **WHEN** 通过 CLI 更改模型、成员推理覆盖、轮数、工具或记忆风格
- **THEN** 可核对配置值及适用的生效值，示例明确省略、清除、关闭和显式空集合的区别，和同一资源的界面保持一致

### Requirement: 通过 CLI 定位编辑器与核对草稿状态

本机 CLI SHALL 可通过 `workspace.show` 定位模板编辑（含按既有 `id` 打开编辑，以及 `action = "create"` 无 `id` 打开新建模板表单，可选指定已配置或本机外部 `provider` 与允许聚焦字段 `focus`）、建群、邀请成员和群输入框并选择允许聚焦的字段。`workspace.inspect` SHALL 只读查询同一核心下唯一已连接工作区的即时状态（含 `templateEditor` `action = "create"` 的匹配与焦点核对），不发送消息、不保存修改、不返回用户输入正文。生产移动端 MUST NOT 获得这些管理能力。

#### Scenario: 定位并核对
- **WHEN** 调用方指定已有模板或群以及允许的字段，再查询对应目标
- **THEN** 导航回执仅表示已请求。核对显示目标匹配情况、实际字段焦点和草稿摘要，不以已发送推断界面结果

#### Scenario: 通过纯 CLI 打开并核对新建外部模板表单
- **WHEN** 本机调用方发送 `workspace.show { "target": "templateEditor", "action": "create", "provider": "@local/codex", "focus": "toolSearch" }`（本机已检测到可用 Codex 或存在引用模板、当前无未保存脏草稿），再发送 `workspace.inspect { "target": "templateEditor", "action": "create" }`
- **THEN** 核心按与 `template.list` 同源的 provider 可用性校验参数合法并向唯一桌面窗口派发导航，窗口打开新建模板表单（非派生表单、且不误判为脏草稿）、预选 `@local/codex` 并带齐其推荐工具勾选、展开并聚焦 `toolSearch`；`workspace.inspect` 返回 `matched: true` 且不保存任何草稿；若传入未知/不可用 `provider`、同时传 `id`/`modelId`、`inspect` 附带 `provider`，或由移动端调用，则核心拒绝请求且前端绝不静默回退到其他 provider

#### Scenario: 保护未保存内容
- **WHEN** 另一个编辑器（或已有模板表单）仍有未保存修改，或核对时窗口离线、存在歧义或响应过期
- **THEN** 不覆盖原草稿，不采用其他窗口或旧请求的状态，不自动执行保存或发送

### Requirement: 管理 CLI 核对原文保留与摘要来源

CLI SHALL 提供可发现的保留、列举、解除、来源分页方法与示例，复用现有数据根和授权。写入带目标成员、消息身份和预期版本。

#### Scenario: 并发设置与撤销
- **WHEN** CLI 与界面先后修改同一保留项，过期请求随后到达
- **THEN** 旧版本不得覆盖新状态，重放同一操作保持幂等。读回可确认成员、有效状态、来源及版本，未授权端无法借此查阅原文

### Requirement: 全部注册方法有可离线读取的结构化帮助

CLI SHALL 为 `methods` 列出的每个方法提供同版的内置说明，包含参数名、类型、必填或条件必填规则、结果示例与重要状态或错误；无参方法以空参数集合表示。已有方法列表、调用语法、标准流、退出码和已公开帮助字段 SHALL 继续可用。

#### Scenario: Agent 从无源码环境发现接口
- **WHEN** 核心关闭，调用方从发布目录逐一查询方法，包括 `group.member.update`、`group.view`、`tool.detail` 和发送回执接口
- **THEN** 每项输出可解析 JSON，覆盖该注册方法的参数与返回语义；Agent 能仅凭随包说明在核心上线后构造合法的成员查询和任务查询

### Requirement: 外部 Agent 可查询并等待指定群任务

CLI SHALL 支持按群 ID 与客户端发送 ID 查询群任务及等待执行终态。两个操作均为只读；一个等待者离开、超时或重新连接不得触发派工。成功、业务失败、取消、中断、未知标识、等待超时与连接错误 SHALL 可由自动化调用方区分。

#### Scenario: 超时后继续核对同一次派工
- **WHEN** 带自选发送 ID 派工，短时等待超时，稍后以返回的同一对标识再次等待
- **THEN** 第一次退出 5，返回 `timedOut: true`、最后已知状态和两个标识；第二次取得该任务的状态与证据入口，两次等待合计只产生原来的一次发送

#### Scenario: 发送回包丢失且查询先于回执落库
- **WHEN** 重连后查询结果为 `unknown`，原发送随后受理并在等待期限内正常完成
- **THEN** status 当即输出 unknown 并退出 0；wait 以同一 ID 继续只读查询，最终退出 0。原消息和工具各执行一次。若始终查不到，wait 在总期限到达时退出 5，返回 unknown 和原标识

#### Scenario: 正常结束但未产生业务交付
- **WHEN** 群主及参与成员均正常 pass，执行自然结束
- **THEN** wait 退出 0 并显示停止原因、公开交付为空；调用方可据此判断本次没有业务交付

#### Scenario: 部分失败或群主无法派工
- **WHEN** 甲已公开交付而乙的最新尝试失败，或群主路由失败且零成员获派，即使整条链显示 completed
- **THEN** 两种情况下 wait 均退出 6，列出本次失败的成员、步骤和原因。前者同时返回甲的交付，后者显示零派发

#### Scenario: 原标识等待人工重试的最新结果
- **WHEN** wait 已因成员失败退出 6，操作者显式重试该步骤，核心受理后调用方用原发送 ID 再次等待，重试成功且所有步骤均已恢复
- **THEN** 第二次等待观察最新尝试，收尾后退出 0；两次尝试的证据和原发送回执均可读回；其他成功成员的工具调用和公开交付各只出现一次

#### Scenario: 任务被后续触发取代或提前停止
- **WHEN** 查询已受理但在起跑前被后续发送取代的派工、被取消的派工或重启中断的派工
- **THEN** wait 退出 6，JSON 分别标明 `superseded`、`cancelled` 或 `interrupted`；前者显示零步骤和零交付。当旧回执只能证明整链结束而本次结果无法判定时，wait 同样退出 6 并给出证据受限的原因

### Requirement: 管理 CLI 与独立调用者入口分离

系统 SHALL 提供可发现的管理入口和独立调用入口。管理端支持登记、按群授权、查看及撤销独立身份。受限端支持核实自己的身份和可访问群、读取公开消息、发言、明确点名、委托、查询回执、等待与补读事件。核心 MUST 在受限入口拒绝管理操作及任意指定作者，保持原用户 CLI 兼容。

#### Scenario: 绑定后直接发送
- **WHEN** 调用者选择已授权群，连续两次使用绑定的独立入口发送
- **THEN** 无需逐次填写作者或配置回调地址。两次均返回可核对的参与身份和发送回执。用户原有的 CLI 会话不受影响，普通发送不能通过自报作者改为外部发言

#### Scenario: 可核对的授权
- **WHEN** 有权管理者通过 CLI 查看授权后在群面板复核同一参与者
- **THEN** 两端显示相同来源、权限与授权状态。受限调用者不能自行提权，帮助、参数、列表与诊断不暴露绑定秘密

#### Scenario: 收取和补读同一通知
- **WHEN** 调用者停止等待后使用原游标重新连接
- **THEN** 可以接续收取有权读取的事件，重复读取不产生新业务请求。无权使用的游标被拒，失效游标给出可操作说明。停止等待不撤销参与关系

### Requirement: 通过 CLI 核对与切换协作消息展示

管理 CLI SHALL 提供与群聊总视图一致的展示依据、完整原文查询、按问题展开及收起、三种模式切换、定位和只读核对能力。系统 MUST 保留公开原件、工作事件、等待语义、游标和既有授权。

#### Scenario: 原件与展示归属

- **WHEN** 按群、发送标识或原序号查询历史、任务和等待结果
- **THEN** 原公开发言与工作事件分别可查。按权限核对原序号、来源步骤、工作版本、展示位置、交付覆盖和回退依据。跨页和重连不按当前页猜测归属。旧参数继续有效

#### Scenario: 受限过程查询

- **WHEN** 以 `publicOnly:true` 或没有原文权限的身份请求过程、结果及摘要来源
- **THEN** 原有受限公开消息仍只含原序号、作者和证据顺序。不得借新增字段或缓存取得正文、摘要、附件路径或私有工具信息

#### Scenario: 切换和定位原消息

- **WHEN** 通过 `workspace.show` 为 `groupComposer` 指定 `display=default|all|brief`，展开、收起或定位获准的原消息
- **THEN** 在同一窗口呈现目标状态。`workspace.inspect` 可只读核对当前群、模式、发送、展开和原序号。切换幂等，定位不更改长期偏好。不得打断草稿、发送消息、执行工作或自动生成摘要

#### Scenario: 目标过期、身份不符或能力缺失

- **WHEN** 群与发送或消息不匹配、缺权限、工作区不唯一、旧版不支持或目标未就绪
- **THEN** 明确返回未匹配或不可用，保留原状态，不跳到最近消息或其他群，不以旧版成功冒充新模式可用

### Requirement: 通过 CLI 管理精简阅读和核对摘要

管理 CLI SHALL 支持与界面同等的摘要目标选择、范围预览、启用、停用、按条生成、重试、状态和来源查询。离线帮助与方法目录 SHALL 包含参数、影响、示例、权限和错误行为。

#### Scenario: 确认范围与授权失效

- **WHEN** 调用者读取当前群的可用模板和目标，预览后明确确认，或在目标改变后重用旧确认
- **THEN** 预览可核对服务、模型、范围和费用提示，不外发内容。身份取自受信的本机连接或已授权配对，操作工作区时还要绑定实际工作区身份，不能自行指定阅读者。确认绑定身份、群、目标版本和范围。过期确认无效，切换模式不代替授权，停用后停止新的自动生成

#### Scenario: 查询和重试

- **WHEN** 调用者按原发送和有效交付版本生成、重试或只读查看摘要
- **THEN** 仅有权操作的身份可针对获准原件触发一次生成，重复提交保持幂等。状态、可见来源和失败说明与界面一致，能回到原文。重试不重跑任务。查询和查看原文不调用模型

### Requirement: 按原问题查过程并定位可操作结果

系统 SHALL 让管理 CLI 和界面按相同群与原始发送定位工作、公开结果、成员、尝试及允许的恢复动作。保留已有回执、权限及原始状态字段。用户可完成的新增操作 SHALL 有对应 CLI 能力与离线帮助。

#### Scenario: 从群消息查看本次过程

- **WHEN** 通过 CLI 对已知群和原始提问定位过程，并在唯一工作区核对
- **THEN** 可只读取得该次发送允许显示的任务、调用状态、回复及归属，界面定位到同一条。缺少关联时返回明确的缺失状态，不用最新一轮填补，不触发执行

#### Scenario: 公开交付与工作事件分开

- **WHEN** 查询新版有工作变更的发送，以及升级前同一群的历史发送
- **THEN** 新增的 `workEvents` 按证据游标分页，含原事件序号、任务、动作、状态及作者。新发送的 `publicMessages` 只包括实际公开发言和附件，只有状态变更时为空。旧记录原样可查，不把没有结构化标记的消息改分类。查询和等待保持同一语义

#### Scenario: 参数过期或越权

- **WHEN** 调用者持有过期步骤、其他群的任务编号或无权查看的内容
- **THEN** 不泄漏私有正文、不代替用户执行、不重放其他成功步骤。当前合法操作继续使用原始尝试标识与服务端重试保护

#### Scenario: 设置和草稿一致性

- **WHEN** CLI 选择已存在的模型、未填首位成员名字就创建子群草稿，或明确导入含本机视频路径的完整原句
- **THEN** 与界面共用模型选中、自动命名和路径解析逻辑，由产品确定名字和路径范围。操作者能核对草稿及最终对象。普通文字发送没有读盘副作用，查看账号或确认状态不触发登录或退出

### Requirement: 公共目录兼容与扩展验证

管理 CLI 的集成检查与单元检查 SHALL 依据同一版本契约区分兼容基线、批准的扩展和内部方法，核对真实公开入口。

#### Scenario: 合法新增公共方法

- **WHEN** 当前目录增加已批准的公开方法且保留旧调用契约
- **THEN** 校验新增项与实际路由后继续端口、参数、模板保存和读回检查，不因总数增加而失败

#### Scenario: 数量没变也可能破坏兼容

- **WHEN** 旧方法被替换、重复或改坏，或发现目录与公开实现不相符
- **THEN** 检查报告具体差异并失败，不能按数量、动态复制当前输出或跳过后续步骤宣称通过

### Requirement: 本机查询逐次上下文

受权本机 CLI SHALL 支持在原群按稳定成员、发送、请求与事件标识定位完整历史，既有 group.view、context.detail 和成员私有查询应可互相定位。支持分页、按字节读取原件、来源与完整性核对，保持默认只读、无额外采集。

#### Scenario: 调查一条未送达的回复
- **WHEN** 在重启后选择成员的一次历史发送
- **THEN** 可以从当时授权与实际请求追到响应、所有工具、程序处理和最终投递或明确断点，不触发模型、重跑、额外采集或改写

#### Scenario: 伪造跨成员游标
- **WHEN** 无权限调用者使用其他成员、群、旧授权或跨会话游标
- **THEN** 不得透出正文、凭据、记录存在性和可用引用

### Requirement: CLI 与群内工作操作一致

CLI SHALL 区分按发送标识读取的原始回执和按群查询的当前工作。按真实身份只公开有权使用的操作，不允许管理调用者冒充群主。新建只写一份任务说明。工具目录、方法帮助与实际入口一致。

#### Scenario: 跨轮处理仍在群里的任务
- **WHEN** 原发送已结束，操作者查群工作并尝试继续处理
- **THEN** 按可见范围显示未结束工作、负责人、最近汇报和实际执行状态。仅负责人可主动放弃，续做无需再次认领。仅当前群主可直接标完成或撤回。原发送回执保持不变，原身份、邀请、批次和重放约束仍有效

#### Scenario: 旧调用和历史
- **WHEN** 新请求带旧验收字段或使用提交、确认、判失败、退回、重开或删除任务动作
- **THEN** 写入前明确拒绝，不提供新写入别名。原有操作者应急权限与按原身份查旧回执不变

### Requirement: `dev-group delegate-wait` 支持从文件或标准输入读取委托正文

管理 CLI 的 `dev-group delegate-wait` SHALL 支持通过 `--text-file <路径>` 读取 UTF-8 文件正文或通过 `--text -` 从标准输入读取正文（先剥离可选 UTF-8 BOM 再校验非空），与内联 `--text <内容>` 严格互斥，拒绝空正文、仅 BOM/空白、缺失/非 UTF-8 文件或重复指定并返回输入错误（退出码 `2`），同时保持既有内联 `--text` 用法完全兼容。

#### Scenario: 从含多行与双引号的 UTF-8 文件派发委托

- **WHEN** 外部编程 Agent 在 Windows 终端运行 `aliasagent dev-group delegate-wait --group <G> --text-file <含多行与英文引号的 UTF-8 文件>`
- **THEN** CLI SHALL 原样读取文件内容（剥离可选 UTF-8 BOM）作为委托正文提交，不发生命令行参数拆分或引号丢失

#### Scenario: 互斥参数、空正文或缺失文件被拒绝

- **WHEN** 同时传入 `--text` 与 `--text-file`，或文件不存在、非 UTF-8 或剥离 BOM 后仅为空白
- **THEN** CLI SHALL 在连接核心前以输入错误（退出码 `2`）中止并给出明确中文提示

### Requirement: CLI provides client-composed `dev-group` workflows
`aliasagent` SHALL provide client-composed `dev-group` subcommands (`open`, `list`, `delegate-wait`, `wait`, `status`, `summary`) combining capability-checked `group.create` (with `clientRequestId`), `group.participant.grant` (`read`/`send`/`delegate`), read-only workspace-filtered group listing (`list`, mapping `id` to `groupId`, counting active non-removed members, returning `{groups, totalMatched}` sorted by `updatedAt` descending within `limit`), external-author delegation/waiting (`delegate-wait`, supporting `--text`, `--text -` stdin, or `--text-file <path>`, defaulting to the existing `task wait` 60-second timeout), read-only delegation resumption (`wait` by `group` and either `clientRequestId` or server `requestId`, backfilling canonical `clientRequestId` and `requestId` from `participant receipt`, rejecting non-delegation `published` receipts, and never re-delegating), read-only progress and restart-block diagnostics (`status`), and work/reply summary retrieval (`summary`). `aliasagent` MUST NOT expose a local stdio `mcp-server` subcommand; external coding agents SHALL interact through the pure CLI `dev-group` and `participant` subcommands. Internal event polling inside `dev-group delegate-wait` and `dev-group wait` SHALL NOT repeatedly emit per-poll waiting notices to stderr (emitting at most one waiting notice on CLI wait, while direct `aliasagent participant events` preserves its single interactive notice). `dev-group open` SHALL accept an optional third colon-separated role preset segment (`<name>:<template>[:<rolePreset>]`) on `--owner` and `--member`. When any member specifies a role preset, the CLI SHALL fetch `template.list` before `group.create`, reject unknown presets or missing templates without creating a group, intersect `preset.tools` with the target template's effective `tools` (narrowing only, never expanding permissions), embed `overrides.toolsSubset` and `overrides.systemPromptAppend` atomically inside `group.create`, and return structured `appliedPresets` (including `omittedTools`) in the response JSON; when no role preset is specified, `dev-group open` SHALL preserve existing behavior without extra `template.list` calls.

#### Scenario: External coding agent opens a dev group and delegates with real external author identity
- **WHEN** an external agent invokes `aliasagent dev-group open` with `--caller-id` followed by `aliasagent dev-group delegate-wait`
- **THEN** the CLI checks `atomicGroupCreate`, creates the group with `clientRequestId`, grants the caller `read`/`send`/`delegate` access, posts the delegated requirement under the caller's real external author identity, and waits until completion (or exits `5` on timeout) returning structured JSON without repeating per-poll waiting notices to stderr

#### Scenario: Removed `mcp-server` subcommand is absent from CLI help and rejected as invalid input
- **WHEN** a caller inspects `aliasagent --help` or invokes `aliasagent mcp-server`
- **THEN** `aliasagent --help` does not list `mcp-server`, and invoking `aliasagent mcp-server` exits with input error code `2` without starting any server or touching core state

#### Scenario: `dev-group open` applies role presets atomically and narrows tools to template bounds
- **WHEN** an external agent runs `aliasagent dev-group open` specifying `dev-owner`, `dev-coder`, and `dev-reviewer` presets for members based on existing templates
- **THEN** the CLI resolves each preset from `template.list`, intersects `preset.tools` with each template's `tools`, submits `overrides.toolsSubset` and `overrides.systemPromptAppend` atomically inside `group.create`, persists the reviewer without `write_file` or `edit_file`, and returns `appliedPresets` listing `toolsSubset` and any `omittedTools`

#### Scenario: Unknown role preset is rejected before creating a group
- **WHEN** a caller passes an unrecognized role preset name to `aliasagent dev-group open`
- **THEN** the CLI fails with an input error listing available presets before calling `group.create`, creating no group and leaving existing sessions untouched

#### Scenario: External agent lists workspace dev groups and resumes waiting read-only
- **WHEN** an external agent runs `aliasagent dev-group list --workspace <dir>` and later runs `aliasagent dev-group wait --group <id> --request-id <clientRequestId-or-requestId>` after a timeout
- **THEN** `dev-group list` returns `{groups, totalMatched}` containing only matching groups with active `memberCount` sorted by `updatedAt` descending within `limit`, and `dev-group wait` resolves the receipt by either `clientRequestId` or server `requestId`, backfills both canonical IDs from `participant receipt`, ignores unrelated historical `result` events, returns complete `delivery` and `messages` without triggering a duplicate delegation, and emits at most one waiting notice on CLI stderr

### Requirement: `dev-group wait` 与 `participant receipt` 同时兼容 `clientRequestId` 与服务端 `requestId`

管理 CLI 的 `dev-group wait --request-id <ID>` 与 `participant receipt` SHALL 同时兼容调用方传入客户端幂等键 `clientRequestId` 或服务端生成的 `requestId`（两者至少提供其一；同时提供两者时须透传校验一致性），按当前参与身份查回对应委托回执、回填规范的 `clientRequestId` 与 `requestId` 并持续等待至终态或超时，不得因传入超时回执中的服务端 `requestId` 而误报回执不存在。

#### Scenario: 使用超时返回的服务端 `requestId` 续等委托成功

- **WHEN** `dev-group delegate-wait` 因短超时返回退出码 `5` 与 JSON（含 `clientRequestId` 与 `requestId`），调用方随后以其中的服务端 `requestId` 调用 `dev-group wait --group <G> --request-id <requestId>`
- **THEN** CLI SHALL 命中该委托回执并等待至完成（退出码 `0`），输出中同时包含规范的 `clientRequestId` 与 `requestId`

### Requirement: 提供只读 `dev-group status`

管理 CLI SHALL 提供纯只读子命令 `dev-group status --group <G> [--request-id <K>] [--send-id <S>]`。该能力 SHALL 复用既有只读群链、工单、委托与分页任务接口，返回群链当前运行态、活跃工单与工具统计，以及在同一执行记录行内精确识别核心重启后仍处于阻塞态（`decision=="started" && live==false && endReason=="core_restarted"` 或 `decision=="unknown"`）工单的结构化诊断（含 `restartBlocked` 及标准 `group.work.resolve` 核销参数模板 `{"groupId", "id", "requestId"}`），且 MUST NOT 修改任何工单状态或放宽重启安全边界。

#### Scenario: 查询含重启残留工单的群返回精准阻塞诊断

- **WHEN** 某开发群存在因核心重启留存 `decision=="started" && live==false && endReason=="core_restarted"` 的工单，外部调用方运行 `aliasagent dev-group status --group <G>`
- **THEN** CLI SHALL 返回退出码 `0` 与结构化 JSON，清晰列出当前链状态、工单列表、标注 `restartBlocked=true` 并给出使用 `groupId`/`id`/`requestId` 的 `group.work.resolve` 核销模板，且不改动数据库中的工单记录；若历史重启已核销而当前存在新的 `live==true` 执行，SHALL NOT 误报 `restartBlocked=true`

### Requirement: `dev-group` 支持显式 `--auto-start-background` 后台拉起

管理 CLI 的 `dev-group` 全部 7 个子命令（`open` / `list` / `delegate-wait` / `wait` / `status` / `summary` / `resume`）SHALL 支持显式可选标志 `--auto-start-background`（默认关闭）：

1. **默认静默不变**：未显式指定 `--auto-start-background` 时，CLI MUST NOT 启动任何桌面壳或核心进程。
2. **仅在端点不可达时同源后台拉起**：显式开启后，仅当首次连接目标端点不可达时，CLI SHALL 按当前 `profile`（仅允许 `daily` 与 `dev`，`test` 返回输入错误退出码 `2`）定位严格同源的 `AliasAgent.Desktop.exe`（发布布局为同目录且存在 `release-manifest.json`，开发布局为同仓 `shell/dist/AliasAgent.Desktop.exe`），以独立分离进程启动 `--profile <profile> --background`（若 CLI 显式指定 `--port`/`--config` 则透传），等待 `core.ping` 就绪并通过 `profile`/数据根/协议身份核验后继续原操作；CLI 结束后后台桌面壳继续常驻托盘。
3. **冲突即止不误拉**：若目标端口已有进程响应但身份或数据根不匹配，CLI MUST 立即返回连接/身份错误（退出码 `3`），MUST NOT 拉起第二个实例或终止已有进程。

#### Scenario: 未运行开发版时通过 `--auto-start-background` 静默后台拉起并完成建群

- **WHEN** 开发版端口 `16706` 未监听，外部编程 Agent 运行 `aliasagent --profile dev dev-group open --auto-start-background ...`
- **THEN** CLI 定位同仓 `shell/dist/AliasAgent.Desktop.exe` 并以 `--profile dev --background` 分离拉起，等待 `core.ping` 核验通过后完成建群与授权返回合法 JSON，且屏幕不弹出可见主窗口、CLI 退出后开发版继续在托盘常驻

#### Scenario: 未传 `--auto-start-background` 或端口身份冲突时不拉起进程

- **WHEN** 目标端口未监听且未传 `--auto-start-background`，或目标端口已被不匹配的实例占用且传了 `--auto-start-background`
- **THEN** CLI 均直接返回连接/身份错误（退出码 `3`），不启动任何新进程也不干扰既有进程

#### Scenario: `--profile test` 拒绝后台拉起

- **WHEN** 调用方对 `--profile test` 传入 `--auto-start-background`
- **THEN** CLI 以输入错误（退出码 `2`）拒绝，不启动任何新进程

### Requirement: 纯 CLI 委托状态与汇总透出运行中与终态缓存命中率及前缀稳定性诊断

本机管理 RPC `group.task.get` SHALL 直接按 `gateway_attempts` 聚合返回运行中与已结算状态的顶层 `metering`（包含 `uncached_input_tokens`、`cache_read_input_tokens`、`cache_creation_input_tokens`、`cache_hit_ratio`、`prefix_changes` 与 `cacheAnomaly`，并在 `publicOnly: true` 移动端查询时遵守既有隐私边界剥离内部诊断明细）；纯 CLI 的 `aliasagent dev-group status` 与 `aliasagent dev-group summary` SHALL 透出该聚合计量与诊断字段，帮助外部编程 Agent 与开发者无需翻查底层日志即可直接核对缓存效率与异常消耗。

#### Scenario: 运行中与已结算的 `dev-group status` / `summary` 和 `group.task.get` 输出缓存命中与前缀变动指标
- **WHEN** 开发者或外部编程 Agent 在一次包含多步工具调用的委托执行中或完成后运行 `aliasagent --profile dev dev-group status` / `summary` 或 `call group.task.get`
- **THEN** 返回 JSON 的计量/诊断结构明确包含 `uncached_input_tokens`、`cache_read_input_tokens`、`cache_hit_ratio` 与 `prefix_changes`，并在存在缓存雪崩告警时包含 `cacheAnomaly` 详情

### Requirement: 管理 CLI 与纯 CLI 受限参与者通道支持策略授权、软归档与独立建群

管理 CLI 的 `methods.json`、冻结扩展清单（`rust/core-host/tests/fixtures/public_extensions_v1.json`）、离线帮助（`usage.txt`）与 `route_contract` SHALL 登记本机管理方法 `caller.policy.set`、`group.archive` 与 `group.restore`（及 `session.list`/`group.list` 的 `includeArchived`/`archivedOnly` 可选参数）。纯 CLI 的 `aliasagent participant` SHALL 在保留既有 6 个受限动作的基础上扩展 `templates`、`create` 与 `archive`（`templates` 支持空输入或 `{}`，`create`/`archive` 从标准输入读取 UTF-8 JSON 对象，其中 `archive` 仅接受 `groupId`），继续严格走 `?chat=participant` 非管理通道且绝不引入 `mcp-server`。

#### Scenario: 纯 CLI `participant` 执行 `templates`、`create` 与 `archive`
- **WHEN** 外部调用方设置 `ALIASAGENT_CALLER` 并依次调用 `aliasagent participant templates`、`aliasagent participant create` 与 `aliasagent participant archive`
- **THEN** CLI 经 `?chat=participant` 签名握手并输出合法 JSON 结果；传入未知动作或非法 JSON 在连接核心前返回退出码 `2`

#### Scenario: 管理 CLI 离线目录、冻结契约与路由契约同步
- **WHEN** 运行 `aliasagent methods`、查看 `aliasagent methods caller.policy.set` / `group.archive` / `group.restore` 及运行 `offline_discovery_matches_the_frozen_public_contract` 与 `route_contract` 单元测试
- **THEN** 新管理方法均在离线目录、冻结扩展清单、帮助与核心桌面路由表中双向一致，不破坏既有公共方法契约

### Requirement: 纯 CLI 支持分层提示词诊断、群级片段绑定、工作区规则开关与素材库实窗直达

管理 CLI 与受限参与者通道 SHALL 保持纯 CLI 入口（不引入 `mcp-server`）：新增公开只读方法 `prompt.layers.inspect` 并在 `methods.json` 与 `public_extensions_v1.json` 登记（保持与既有冻结公共契约插值顺序一致）；`dev-group open` SHALL 支持可选重复参数 `--group-fragment <sceneId>:<itemId>:<revision>`（校验三段非空与正整数修订号）与 `--no-workspace-instructions`（拒绝重复传入）；`group.create` / `group.update` 支持可选 `sharedFragments` 与 `loadWorkspaceInstructions`；`participant create` 的严格字段白名单支持可选布尔 `loadWorkspaceInstructions`；`workspace.show` / `workspace.inspect` SHALL 支持 `target = "promptLibrary"`，使纯 CLI 可直接驱动桌面实窗打开场景素材库。

#### Scenario: 通过纯 CLI 建群绑定共享片段并直达实窗核查

- **WHEN** 外部 Agent 运行 `aliasagent --profile dev dev-group open --group-fragment shared:<id>:1 ...`，并随后调用 `prompt.layers.inspect` 与 `workspace.show {"target":"promptLibrary"}`
- **THEN** 建群成功绑定该共享片段，`prompt.layers.inspect` 与 `group.view` 均返回对应的 L0–L4 分层元数据与 `promptLayersHash`，桌面实窗直接切换到场景素材库视图。

### Requirement: 纯 CLI 暴露运行中成员重试进度与 `group.step.skip` 控制方法

管理 CLI SHALL 保持纯 CLI 入口（不引入 `mcp-server`）：在 `methods.json` 与 `public_extensions_v1.json` 登记本机控制方法 `group.step.skip`（锚定 `group.step.end`, `after: true`，`required: ["groupId"]`），并在 `dev-group status`（顶层 `report.runningSteps`）与 `group.task.get` 输出中统一透出运行中成员步的 `stepId`、`attemptId`、`memberId`、`memberName`、`correctionsUsed`、`gatewayAttempts`、`startedAt`、`elapsedMs` 与脱敏 `lastCorrectionReason`，便于外部 Agent 或开发者通过 `aliasagent call group.step.skip` 精准跳过卡住的单个成员步。

#### Scenario: 通过 `dev-group status` 发现卡顿成员步并经纯 CLI 跳过

- **WHEN** 开发群内某成员运行中持续执行或反复纠正，调用 `aliasagent --profile dev dev-group status` 后使用 `report.runningSteps` 返回的 `stepId` 调用 `aliasagent --profile dev call group.step.skip`
- **THEN** `dev-group status` 无需额外查 `group.list` 即可直接展示该成员的活跃 `stepId`、`memberName`、`correctionsUsed` 与 `elapsedMs`，`call group.step.skip` 立即跳过该步且不取消整个委托。

### Requirement: 纯 CLI 支持模板与成员同伴协作备注及只读草稿查询

纯 CLI 管理入口（`aliasagent call` 及对应模板/成员管理方法）SHALL 与核心管理 RPC 保持完全等价，并同步登记至 `methods.json` 路由契约：
- `template.save`、`template.patch`、`template.derive` 支持四态 `peerNotes` 参数；
- `template.list` 与 `config.get` 返回模板的非空 `peer_notes`，`template.list` 另返回 `fields.peerNotes` 说明；
- `group.member.add`、`group.member.update` 支持 `overrides.peerNotes`，`group.list` 返回成员的 `overrides`；
- `template.peerNotes.draft` 可通过纯 CLI 只读调用获取基于本地既有持久化记录的统计摘要与可编辑草稿，且不产生任何配置或数据库写入。

#### Scenario: 通过纯 CLI 读取草稿并写入模板与成员同伴备注

- **WHEN** 开发者执行 `aliasagent call template.peerNotes.draft` 获取草稿后，人工审定并通过 `aliasagent call template.patch` 写入模板 `peerNotes`，或通过 `aliasagent call group.member.update` 设置成员 `overrides.peerNotes`
- **THEN** 草稿查询返回只读统计与建议文本且不落盘；保存后 `template.list` 与 `group.list` 返回对应生效值，传入空串可清除

### Requirement: 纯 CLI 暴露运行中后台作业元数据与 `group.job.kill` 控制方法

管理 CLI SHALL 保持纯 CLI 入口（严禁引入或恢复 `mcp-server`）：在 `methods.json` 与 `public_extensions_v1.json` 紧跟 `group.step.skip`（`after: true`）登记仅限本机控制方法 `group.job.kill`（`required: ["groupId", "jobId"]`，可选 `memberId`），并在 `dev-group status` 顶层输出中透传 `backgroundJobs`（向后兼容未返回该字段的老核心时回退为 `[]`），使开发者或外部 Agent 无需翻看私有日志即可发现卡住/长时静默的后台命令并通过 `aliasagent call group.job.kill` 精准中止单个后台命令。

#### Scenario: `dev-group status` 透传 `backgroundJobs` 并配合 `call group.job.kill` 止损
- **WHEN** 群内存在在途后台命令时调用 `aliasagent --profile dev dev-group status`，随后使用其返回的 `jobId` 调用 `aliasagent --profile dev call group.job.kill`
- **THEN** `dev-group status` 顶层直接返回含 `jobId`、`kind`、`memberId`、`memberName`、`startedAt`、`elapsedMs`、`lastOutputAt`、`silentMs`、`stdoutBytes`、`stderrBytes`、`progressSeq`、`canKill` 的 `backgroundJobs`（零命令正文与输出正文），老核心缺省该字段时返回 `[]`；`call group.job.kill` 仅受理该后台命令终止而不取消整个委托或并发成员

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

### Requirement: 提供纯 CLI 一键续跑命令 `dev-group resume`
管理 CLI SHALL 在保持纯 CLI 入口（绝不引入 `mcp-server`）的前提下，为 `dev-group` 新增组合子命令 `aliasagent [环境选项] dev-group resume --group <G> [--caller-id <ID>] [--request-id <K>|--client-request-id <K>] [--previous-request-id <P>] [--note <说明>] [--timeout-ms <毫秒>] [--dry-run] [--auto-start-background]`，复用既有只读状态接口（`group.chain`、`group.work.list`、`group.work.get`）与外部参与者委托等待通道：
1. **运行中保护**：若目标群链当前仍在运行（`chain.status == "running"`，或 `runningSteps` / `chain.runningMemberIds` / `backgroundJobs` 任一非空），CLI SHALL 拒绝发送续跑委托，以退出码 `4` 向 stderr 输出结构化 JSON 诊断，引导改用 `dev-group wait`、`dev-group status` 或按需 `group.job.kill`。
2. **重启阻塞保护**：在筛选未结单状态之前，若全量 `works[]` 中任一工单处于核心重启阻塞态或未知操作态（`restartBlocked == true` 或 `hasUnknownOperation == true`），或顶层 `pendingDirectOperations` 非空，CLI SHALL 拒绝自动续跑，以退出码 `4` 向 stderr 输出结构化阻塞清单及标准 `resolveHint`（`group.work.resolve` 模板），MUST NOT 自动核销或绕过重启安全边界。
3. **无待续项幂等返回**：按核心终态语义排除 `done` / `cancelled` / `withdrawn` / `rejected` / `failed` 后的未结单工作为空、且无 `chain.error` 且未传入 `--note` 时，CLI SHALL 向 stdout 输出 `{"groupId": G, "resumed": false, "reason": "nothing_to_resume", ...}` 并返回退出码 `0`，不发送空委托。
4. **`--dry-run` 只读预览**：传入 `--dry-run` 时，CLI SHALL 在通过上述检查后向 stdout 输出结构化续跑预览 JSON（含 `resumed: false`、`dryRun: true`、`prompt`、`pendingWorks`、`chainStatus`、`chainError`）并退出 `0`，不向群发送消息也不要求强制提供 `--caller-id`。
5. **结构化续跑委托、等待与跨轮未结单复核**：正式执行时（须提供 `--caller-id` 或 `ALIASAGENT_CALLER`），CLI SHALL 将上次链失败/中断原因、全部未结单工单（含 `id`、`title`、`state`、`runner`）与可选 `--note` 拼装为结构化续跑提示，经 `participant delegate` 提交并复用既有等待循环，使用 `0`（完成且无未结单工单）/ `2`（输入错误）/ `3`（连接或身份错误）/ `4`（核心或前置守门拒绝）/ `5`（等待超时）/ `6`（委托失败或中断）/ `7`（委托收尾但仍有未结单工单）退出码，并在 stdout 输出 JSON 中包含 `resumed: true`、`resumePrompt` 与 `pendingWorkCount`。当续跑委托以 `completed` 结束且本轮 `delivery.works` 未检出未结单工单、但原待续 `pendingWorks` 非空时，CLI SHALL 追加一次只读 `group.work.list` 复核原待续工单 ID 是否仍处于非终态；若仍存在未结单工单，同样在 stdout JSON 中写入 `incompleteWorks: true`、`unfinishedWorks` 与 `hint`，向 stderr 输出一行提示并以退出码 `7` 退出。
6. **帮助与外部 Agent 提示词同步**：`usage.txt` 与同源 `external_guide`（`guide external-agent` / `external.guide`）SHALL 同步记录 `dev-group resume` 与退出码 `7` 用法。

#### Scenario: 群链失败且存在未结单工单时通过 `--dry-run` 预览并一键续跑
- **WHEN** 某开发群处于空闲/失败态且存在未结单工作，调用方先运行 `aliasagent dev-group resume --group <G> --dry-run`，再运行 `aliasagent dev-group resume --group <G> --caller-id <C>`
- **THEN** `--dry-run` 返回退出码 `0`、`dryRun: true`、`resumed: false` 及包含未结单工单 ID/标题/状态与上次链错误的 `prompt`，且不向群写入任何消息；正式运行发送该结构化续跑委托并等待终态，输出包含 `resumed: true`、`pendingWorkCount`、`requestId` 与标准委托回执

#### Scenario: 续跑后原前轮 open 工单仍未被认领结单时返回退出码 7
- **WHEN** `dev-group resume` 针对原 `pendingWorks` 中的 `open` 工单 `W1` 发出新委托，新委托以 `completed` 收尾且新轮 `delivery.works` 为空，只读复核 `group.work.list` 显示 `W1` 仍为 `open`
- **THEN** CLI 写入 `incompleteWorks: true`、`unfinishedWorks`（含 `W1`）与 `hint`，向 stderr 输出提示并以退出码 `7` 退出

#### Scenario: 群链仍在运行中或存在在途后台作业时拒绝叠发续跑
- **WHEN** 目标群 `chain.status == "running"`、存在活跃 `runningSteps` 或存在在途 `backgroundJobs`，调用方运行 `aliasagent dev-group resume --group <G>`
- **THEN** CLI 以退出码 `4` 向 stderr 输出结构化拒绝诊断并提示改用 `dev-group wait` / `dev-group status`（或在途作业用 `group.job.kill`），绝不发送新的委托

#### Scenario: 存在重启阻塞工单或待决直做操作时拒绝自动续跑并返回核销指引
- **WHEN** 目标群全量 `works[]` 中存在 `restartBlocked == true` 或 `hasUnknownOperation == true` 的工单，或 `pendingDirectOperations` 非空，调用方运行 `aliasagent dev-group resume --group <G>`
- **THEN** CLI 以退出码 `4` 向 stderr 输出阻塞清单与 `group.work.resolve` 核销提示，且不修改数据库或发送委托

#### Scenario: 仅存历史终态工单且无链错误时幂等返回
- **WHEN** 目标群仅包含 `done` / `cancelled` / `withdrawn` / `rejected` / `failed` 终态工单、无 `chain.error` 且未传 `--note`，调用方运行 `aliasagent dev-group resume --group <G>`
- **THEN** CLI 返回退出码 `0`、`resumed: false`、`reason: "nothing_to_resume"`，不把历史终态工单误拼为续跑委托

#### Scenario: 离线帮助与外部 Agent 提示词同步包含 `dev-group resume`
- **WHEN** 调用方运行 `aliasagent --help` 或 `aliasagent guide external-agent`
- **THEN** 输出中包含 `dev-group resume` 子命令与退出码 `7` 说明，且不包含任何 `mcp-server` 入口

### Requirement: `dev-group delegate-wait` 与 `dev-group wait` 检出未结单工单并返回独立退出码 `7`
当 `dev-group delegate-wait` 或 `dev-group wait` 观察到委托终态 `status == "completed"`，且回执 `delivery.works` 中包含至少一个非终态工单（状态不属于 `done`、`cancelled`、`withdrawn`、`rejected`、`failed`）时，CLI SHALL 保持 stdout JSON 中的 `status: "completed"` 如实反映核心状态，同时附带 `incompleteWorks: true`、`unfinishedWorks`（未结单工单数组）与可读 `hint`，向 stderr 输出一行提示，并以独立退出码 **`7`** 退出；当 `delivery.works` 为空、全部工单已处于终态或无 `delivery` 字段时，CLI SHALL 保持退出码 `0`。

#### Scenario: 群主仅创建 open 工单未派活时返回退出码 7 与 unfinishedWorks
- **WHEN** `dev-group delegate-wait` 或 `dev-group wait` 收到的回执为 `status: "completed"` 且 `delivery.works` 包含 `{"id":"W1","state":"open","title":"..."}`
- **THEN** CLI 以退出码 `7` 退出，stdout JSON 包含 `"status":"completed"`、`"incompleteWorks":true`、`"unfinishedWorks":[{"id":"W1","state":"open",...}]` 及 `"hint"`，stderr 输出一行未结单提示

#### Scenario: 全部工单已结单或纯问答无工单时保持退出码 0
- **WHEN** `dev-group delegate-wait` 或 `dev-group wait` 收到的回执为 `status: "completed"` 且 `delivery.works` 为空或所有工单均为 `done`/`cancelled`/`withdrawn`/`rejected`/`failed`
- **THEN** CLI 以退出码 `0` 退出，stdout JSON 不包含 `incompleteWorks: true`

### Requirement: `dev-group open` 对外部执行器模板缺工具套用 `rolePreset` 时提供如实沙箱桥接提示
当 `dev-group open` 对 `providerKind` 为外部执行器（`codex` 或 `antigravity`）的模板应用 `rolePreset`（如 `:dev-owner`）且交集计算产生非空 `omittedTools` 时，CLI SHALL 严格保留“只收紧不越权”的 `overrides.toolsSubset` 与真实 `omittedTools`，不得置空或伪造工具清单，同时在 `appliedPresets` 对应项中补充 `providerKind` 与可读 `hint`（并向 stderr 输出一行提示），说明群聊中外部执行器运行于只读沙箱且依赖模板勾选的 AliasAgent 工具桥、缺失工具可通过模板编辑或 `template.save` 补勾。

#### Scenario: 缺项 Codex 模板套用 `:dev-owner` 保留真实 omittedTools 并输出修复指引
- **WHEN** `dev-group open` 对 `providerKind: "codex"` 且未勾选部分预设工具的模板指定 `:dev-owner`
- **THEN** `overrides.toolsSubset` 仍严格等于模板与预设工具的交集，`appliedPresets` 保留真实 `omittedTools` 并附带 `providerKind: "codex"` 与沙箱桥接补勾 `hint`，同时 stderr 输出对应提示

### Requirement: Windows 下 `--auto-start-background` 优先脱离父 Job Object 并在受限时回退提示
在 Windows 平台执行 `dev-group ... --auto-start-background` 自动拉起 `AliasAgent.Desktop.exe --background` 时，CLI SHALL 在 `CreateProcessW` 中优先传入 `CREATE_BREAKAWAY_FROM_JOB`（结合 `CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW | DETACHED_PROCESS`），使后台桌面壳与核心在父命令执行器关闭 Job Object（如 `delegate-wait` 超时退出码 `5`）后继续存活；若父作业明确禁止 breakaway（`ERROR_ACCESS_DENIED`），CLI SHALL 使用重新构造的命令行缓冲自动回退为不含 `CREATE_BREAKAWAY_FROM_JOB` 的常规后台启动，并在 stderr 输出一行明确提示说明当前父环境可能随命令退出终止后台核心。

#### Scenario: 父 Job Object 允许 breakaway 时后台进程在作业关闭后继续存活
- **WHEN** 在配置了 `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_BREAKAWAY_OK` 的 Windows Job Object 内经隔离测试子进程触发后台拉起逻辑，随后关闭该父 Job Object
- **THEN** 被拉起的后台进程脱离该测试作业并保持存活，不被连带终结

#### Scenario: 父 Job Object 禁止 breakaway 时回退启动并向 stderr 发出警告
- **WHEN** 父 Windows Job Object 未授予 breakaway 权限导致带 `CREATE_BREAKAWAY_FROM_JOB` 的 `CreateProcessW` 返回 `ERROR_ACCESS_DENIED`
- **THEN** CLI 自动回退以常规后台标志成功拉起进程，并在 stderr 输出明确提示告知父环境限制

### Requirement: 纯 CLI 提供 `participant listen` 实时监听与 `caller.direct.open` 直聊房管理能力
纯 CLI（不引入 `mcp-server`）SHALL 提供以下完整外部交互命令与文档入口：
- 新增 `aliasagent participant listen` 子命令，复用 `ALIASAGENT_CALLER` 与本机凭据校验，仅通过命令行参数传参（不读取 stdin，避免无人值守挂起），支持持续流式输出（每批事件按单行 NDJSON 立即 flush 到 stdout，进程存活期间在 AliasAgent 显示「在线」，收到 Ctrl+C/SIGINT 后干净退出并切为「离线」）、单次阻塞等待（`--once` / `--wait-ms <毫秒>`）、可选游标（`--cursor <游标>`）与可选单群过滤（`--group <群名>` / `--group-id <群ID>`）。
- 管理 RPC `caller.direct.open` 与 `caller.list`（含 `online` 与 `directGroupId` 字段）在 `aliasagent call` 与离线结构化帮助目录中完整注册并可离线查询。
- `aliasagent --help` 与同源可复制外部 Agent 提示词（`external_guide`）同步包含 `participant listen` 与外部直聊房的基础用法说明。

#### Scenario: 纯 CLI 持续监听与单次等待均按约定输出结构化 JSON
- **WHEN** 外部 Agent 运行 `aliasagent participant listen` 或 `aliasagent participant listen --once --wait-ms 5000`
- **THEN** 持续模式在连接建立后保持在线并将到达的事件批次以单行 JSON（NDJSON）即时输出至 stdout；单次等待模式在收到首个事件批次或超时后输出单个 JSON 对象并以退出码 `0` 结束

#### Scenario: 离线帮助与外部 Agent 提示词包含直聊与监听入口
- **WHEN** 离线执行 `aliasagent --help`、`aliasagent guide external-agent` 或查询 `caller.direct.open` 帮助
- **THEN** 输出均包含 `participant listen` 与 `caller.direct.open` 的纯 CLI 用法，且不提及已移除的 `mcp-server`

### Requirement: `dev-group` 群级隔离工作区纯 CLI 创建、状态查询与回收

`aliasagent` CLI SHALL 在 `dev-group` 与 RPC 方法目录中提供与桌面端等价的群级隔离工作区完整纯 CLI 能力：
1. `dev-group open` 支持可选 `--isolate git-worktree`（配合可选 `--base-ref <ref>` 与 `--branch <name>`）；当指定 `--isolate git-worktree` 但未提供 `--workspace` 时 MUST 以输入错误（退出码 `2`）拒绝；成功时透传 `workspaceIsolation` 给 `group.create` 并在输出 JSON 中包含实际创建的 `workspace` 与 `workspaceIsolation` 元数据；
2. 新增 `dev-group workspace-status --group <id>`，调用 `group.workspace.status` 并输出 JSON；
3. 新增 `dev-group workspace-reclaim --group <id> [--force] [--delete-branch] [--archive]`，调用 `group.workspace.reclaim` 并输出 JSON；
4. `aliasagent methods` 目录与 `Docs/user-guide/web-core-shim.md` 同步登记 `group.workspace.status` 与 `group.workspace.reclaim`，以及 `group.create` / `group.child.create` 的 `workspaceIsolation` 参数说明。

#### Scenario: 纯 CLI 端到端创建、查看并安全回收隔离开发群

- **WHEN** 外部 Agent 运行 `aliasagent dev-group open --title "<t>" --workspace "<repo>" --isolate git-worktree ...`，随后运行 `dev-group workspace-status --group <id>` 与 `dev-group workspace-reclaim --group <id>`
- **THEN** `dev-group open` 返回新群 ID、同级 Worktree 目录路径与新建分支名；`workspace-status` 返回准确的分支、领先提交与脏文件摘要；`workspace-reclaim` 在干净态成功移除 Worktree 并返回 `state: "reclaimed"`；缺失 `--workspace` 调用 `--isolate git-worktree` 时直接以退出码 `2` 报错。

### Requirement: 统筹群工作流与受控合并纯 CLI 支持

`aliasagent` CLI SHALL 补齐与统筹群多职能隔离开发工作流等价的纯 CLI 能力：
1. `dev-group open` 支持 `--allow-worktree-children`（将新群 `workspaceIsolationEnabled` 设为 `true`）、新内置角色预设 `coordinator-owner`、`coordinator-planner`、`coordinator-reviewer`，以及可重复传入的 `--member-writable-paths "<memberName>:<pattern1>,<pattern2>"`（用于按任意外部工作流目录习惯为指定成员设置或覆盖 `writablePaths`）；
2. 新增 `dev-group workspace-merge --group <id> [--message "<commitMessage>"]`，调用核心 RPC `group.workspace.merge` 并输出 JSON（冲突时清晰输出 `conflicted: true` 与 `conflictFiles`）；
3. `aliasagent methods` 目录、`Docs/user-guide/web-core-shim.md` 与 `Docs/user-guide/agent-management-cli.md` 同步登记 `group.workspace.merge`、`workspaceIsolationEnabled`、`writablePaths` 与统筹群角色预设。

#### Scenario: 纯 CLI 创建多职能统筹群并执行受控合并

- **WHEN** 外部调用方运行 `aliasagent dev-group open --title "<t>" --workspace "<repo>" --allow-worktree-children --owner "统筹群主:<模板>:coordinator-owner" --member "规划员:<模板>:coordinator-planner" --member "审查员:<模板>:coordinator-reviewer" --member-writable-paths "规划员:rfc/**,docs/**"`，并在隔离子群提交改动后运行 `aliasagent dev-group workspace-merge --group <childId>`
- **THEN** 统筹群正确启用 `workspaceIsolationEnabled: true`，三名成员各自应用无 `run_command` 权限且「规划员」应用指定的 `writablePaths`（未传该选项时采用默认白名单）；`workspace-merge` 干净合入分支并返回 `merged: true` 与 `mergeCommit`，遇冲突时自动回滚主仓并返回冲突文件清单。

### Requirement: 日常正式版 CLI 关停保护

管理 CLI 在目标环境为日常正式版（`--profile daily` 或省略 `--profile` 的默认 `daily`）执行 `call core.shutdown` 时，MUST 在读取标准输入与连接核心前默认拒绝并返回输入错误（退出码 `2`），错误文案须明确说明日常正式版仅允许人类用户通过桌面窗口或托盘菜单关闭，且发布升级确需停服时须显式传入 `--allow-daily-shutdown`。显式传入 `--allow-daily-shutdown`、`--profile dev`、`--profile test` 以及桌面壳经 WebSocket 发送的 `core.shutdown` SHALL 保持原有行为不变。外部 Agent 指引（`guide external-agent` / `external.guide`）MUST 明确声明外部 Agent 禁止关闭或重启用户运行中的 AliasAgent，且 `scripts/install_windows_release.ps1` 的日常版停服调用须携带 `--allow-daily-shutdown`。

#### Scenario: 外部 Agent 默认调用日常版 `core.shutdown` 被离线拦截，带显式开关与 dev 环境放行

- **WHEN** 分别执行 `aliasagent --profile daily call core.shutdown --empty`、`aliasagent call core.shutdown --empty`、`aliasagent --profile daily --allow-daily-shutdown call core.shutdown --empty` 与 `aliasagent --profile dev call core.shutdown --empty`
- **THEN** 前两者在连接核心前直接返回退出码 `2` 与清晰中文拒绝提示，不触碰运行中的日常正式版；后两者通过 CLI 入口校验并按既有核心礼停逻辑执行；`guide external-agent` 输出包含禁止外部 Agent 关闭/重启运行中实例的说明。

### Requirement: 免 PAT 的 GitHub Device Flow 短码授权与本机 `gh` 凭据复用

核心 SHALL 提供仅限本机桌面与管理 CLI 调用的 RPC `feedback.github.device.start`、`feedback.github.device.poll`、`feedback.github.device.cancel` 与 `feedback.github.importGh`（并在 `methods.json` 与 `public_extensions_v1.json` 登记，远程移动端与 `?chat=participant` 均拒绝），同时扩展 `feedback.token.status` 返回非敏感字段 `authSource`（`"device_flow" | "gh_cli" | "pat" | null`）、`ghCliAvailable` 与 `deviceClientIdConfigured`。CLI SHALL 提供等价子命令 `aliasagent [环境选项] feedback auth status | login [--client-id <ID>] [--timeout-sec <N>] | import-gh | logout`。所有经 Device Flow 或本机 `gh` 获取的令牌 MUST 直接写入系统凭据管理器，MUST NOT 写入 `config.json`/数据库或在任何 RPC 响应、CLI 输出与错误文本中回显 `device_code` 或 `access_token`。

#### Scenario: 经 Device Flow 短码完成授权且全程不暴露 `device_code` 或 `access_token`

- **WHEN** 客户端调用 `feedback.github.device.start` 后依次调用 `feedback.github.device.poll` 经历 `pending`、`slow_down` 最终收到 `authorized`（或中途调用 `feedback.github.device.cancel`）
- **THEN** `start` 仅返回 `flowId`、`userCode`、`verificationUri`、`expiresIn`、`interval`（不含 `device_code`）；`poll` 在授权成功后将令牌写入系统凭据管理器并返回 `{status: "authorized", configured: true, authSource: "device_flow"}`（不含 `access_token`）；随后 `feedback.token.status` 返回 `configured: true` 且 `authSource: "device_flow"`；取消/过期/拒绝态均清理内存状态且不写入凭据。

#### Scenario: 本机 `gh` 一键导入与远程移动端权限隔离

- **WHEN** 本机用户调用 `feedback.github.importGh` 或 `aliasagent feedback auth import-gh`（含 `gh` 可用与不可用两类场景），另经远程配对移动端调用全部 `feedback.github.*` 方法
- **THEN** 本机 `gh` 已登录时静默导入令牌入系统凭据管理器并返回 `{imported: true, configured: true, authSource: "gh_cli"}`（不回显令牌、不拉起登录弹窗）；`gh` 未安装或未登录时返回清晰中文错误；远程移动端调用全部 `feedback.github.*` 方法一律被核心拒绝。

### Requirement: 外部 Agent 协作指南标准示例包含调用者身份参数

`external.guide` 与 `aliasagent guide external-agent` 输出的第 1 节标准开发群协作示例中，SHALL 使用既有 `{cmd}` 命令前缀明确说明如何确认已登记调用者 ID（`{cmd} call caller.list --empty` 或设置环境变量 `ALIASAGENT_CALLER`），并在 `dev-group open`、`dev-group delegate-wait`、`dev-group wait` 与 `dev-group resume` 示例中统一包含 `--caller-id <callerId>`，确保外部 Agent 按指南顺序首次执行即可正常授权建群并委托而不因缺少调用者身份报错退出码 `2`。

#### Scenario: 外部 Agent 按指南顺序执行建群与委托

- **WHEN** 外部 Agent 调用 `aliasagent guide external-agent`（无论 `--profile daily` 或 `--profile dev`）并照第 1 节命令示例执行建群、委托与续等
- **THEN** 指南以对应 `{cmd}` 展示 `caller.list`/`ALIASAGENT_CALLER` 说明以及 `open`/`delegate-wait`/`wait`/`resume` 的 `--caller-id` 参数，避免建出 `callerId: null` 的群或在首次 `delegate-wait` 触发退出码 `2`

### Requirement: `dev-group` 按工作区与目标群确定性自动解析专属调用者，`participant listen` 支持 `--takeover`

管理 CLI SHALL 消除外部 Agent 手工从 `caller.list` 误借其他项目调用者的路径：
1. `dev-group open` 未显式传 `--caller-id` 且未设 `ALIASAGENT_CALLER` 时，若传入了 `--workspace <目录>`，SHALL 先完成 `group.create`，再以返回群的 `workspaceIsolation.sourceRoot`（非隔离群回退 `--workspace`）调用 `caller.ensure { workspace }` 获取该工作区专属 `callerId` 并完成 `group.participant.grant`，返回非空 `callerId`、`participantId` 与 `callerEnsured: true`；
2. `dev-group delegate-wait` / `wait` / `resume` 未显式传 `--caller-id` 且未设 `ALIASAGENT_CALLER` 时，SHALL 从目标群的活跃外部委托方中确定性解析唯一 `callerId`（`dev-group wait` 在默认列表未命中时回退 `includeArchived: true`；若目标群有多位活跃外部委托方，同步调用 `caller.list` 取 `boundWorkspace` 并与目标群 `workspaceIsolation.sourceRoot` 及 `workspace` 做路径包含比对，仅唯一命中时选用）；若目标群无外部委托方或存在多位无唯一工作区匹配的歧义，MUST 以退出码 `2` 明确报错并列出候选 `callerId` 要求显式指定；
3. `participant listen` SHALL 支持 `--takeover` 布尔选项（不可重复传入），将其作为 `takeover: true` 传给核心以显式接管冲突旧监听，并在收到 `4008` 关闭帧时向 stderr 输出明确接管退出提示；
4. `external.guide` / `guide external-agent`、`usage.txt`、`methods.json` 与 `public_extensions_v1.json` SHALL 同步登记 `caller.ensure`、`dev-group` 工作区自动身份绑定与 `participant listen --takeover`。

#### Scenario: `dev-group open --workspace` 与后续 `delegate-wait` 不传 `--caller-id` 自动绑定专属身份

- **WHEN** 外部 Agent 在未设置 `ALIASAGENT_CALLER` 且未传 `--caller-id` 时，先后对 `RepoA` 执行 `dev-group open --workspace <RepoA>` 与 `dev-group delegate-wait --group <gid>`
- **THEN** `open` 自动调用 `caller.ensure` 为 `RepoA` 绑定专属 `callerId` 并授权入群（不再建出 `callerId: null` 的群），随后 `delegate-wait` 自动解析同一 `callerId` 成功委托；若另一项目传入 `RepoA` 的 `callerId` 去开 `RepoB` 的群，服务端在授权阶段即返回 `caller_workspace_mismatch`

### Requirement: `dev-group` 等待命令全链路遵守硬超时上限、非 TTY 静默等待进度提示并锁定超时退出码 `5`

`aliasagent dev-group delegate-wait`、`dev-group wait` 与 `dev-group resume` 在等待委托终态时 SHALL 满足：
1. 首次 `resolve_receipt` 以及轮询中每次 `events` 与 `receipt` RPC 调用均在调用前重新计算剩余 `--timeout-ms` 并受 `tokio::time::timeout` 硬截止期约束，到期后确定性向 stdout 输出含 `"timedOut": true` 的合法 JSON（保留已有可信请求标识）并以操作系统退出码 `5` 结束；
2. 人类交互等待进度提示（`"正在等待委托完成，按 Ctrl+C 可停止等待"` 与 `"正在等待续跑委托完成，按 Ctrl+C 可停止等待"`）MUST 仅在 `stderr` 为交互式终端（`is_terminal()`）时输出，非 TTY 自动化管道/脚本调用时不输出该等待进度提示（同时保留退出码 `7` 未结单诊断、真实错误及 `--auto-start-background` 回退警告）；
3. `external.guide` / `guide external-agent` 与 `usage.txt` SHALL 在退出码说明后补充 Windows PowerShell `-Command` 折叠非零退出码的注意事项（建议 `-Command` 末尾追加 `; exit $LASTEXITCODE` 或结合 stdout JSON `timedOut: true` 判别）。

#### Scenario: 非 TTY 子进程调用 `dev-group delegate-wait`/`wait`/`resume` 超时时精确返回退出码 `5` 且不输出等待进度提示

- **WHEN** 外部自动化程序以非 TTY 子进程方式运行 `aliasagent dev-group delegate-wait`、`dev-group wait` 与 `dev-group resume`（基于可续跑前置状态使新委托保持 `running`），且委托在 `--timeout-ms` 内保持 `running` 或回执慢响应超时
- **THEN** 三个命令均在 `--timeout-ms` 截止期附近结束，操作系统退出码均为 `5`，stdout 为合法 JSON 且含 `"timedOut": true`，且 stderr 不输出等待进度提示

