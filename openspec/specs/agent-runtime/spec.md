# agent-runtime Specification

## Purpose

规定 Agent 运行对象的边界：每个实例持有自己的上下文句柄、创建时解析的不可变生效配置、独立消息历史、模型—工具循环、取消与计量状态，以及统一的创建、注册与销毁路径。界面只负责展示与会话交互，不再直接持有模型执行逻辑；模板与运行实例是两类对象，修改模板只影响之后创建或恢复的实例。当前 Session 的模板切换必须替换运行实例，同时保留同一会话的上下文、消息历史与工具输出溢出文件。
## Requirements
### Requirement: 每个 Agent 使用不可变的实例生效配置

系统 SHALL 在创建 Agent 时由模板与 Provider 目录解析出生效配置。**不可变（创建时解析、运行中不热更新）的范围**：provider 引用、模型、系统提示词、工具清单、上下文窗口、压缩参数、图片输入模态与不可压缩要求——这些 SHALL NOT 因模板或目录随后变化而对已运行实例热更新。`command.grace_ms` 在每次启动命令时按最新全局配置读取。**例外：推理模式与强度**——`thinking_effort` SHALL 在每轮装配时按最新模板与目录重新解析（显式档位 > 目录中间档推导 > `disabled`，见 `agent-config` 的「缺省思考强度的推导」），模板修改从**下一轮装配**起对运行实例生效（在途轮的后续请求仍用旧档）。

上下文窗口 SHALL 按 `agent-config` 的「生效上下文窗口的解析顺序」在创建时解析：目录有正数 `context_window` 一律以目录为准，目录缺失时用配置正整数覆盖，两者皆无 SHALL 显示模板名并**拒绝创建**（不得按 0 继续、静默关闭压缩、整段发送或回落任何写死的窗口数字）。压缩阈值 SHALL 继续由窗口乘百分比推导。provider 密钥 SHALL 仅作为创建时的私有执行依赖使用，SHALL NOT 出现在实例生效配置的可序列化快照、模板菜单或日志中；真实创建与发送路径的日志断言 SHALL 能检出密钥泄漏。

#### Scenario: 双缺窗口拒绝创建

- **WHEN** 一个模板的模型目录无可用窗口值且配置没有合法 `max_context_tokens` 覆盖
- **THEN** 创建失败并显示该模板名，错误消息给出两条出路（探测目录 / 写覆盖值），不得回落任何写死的窗口数字

#### Scenario: 两个实例使用不同配置

- **WHEN** 两个 Agent 分别由不同模板创建，模板的模型与推理强度不同
- **THEN** 两个实例各自发送的模型请求使用各自的模型与推理配置，互不覆盖

#### Scenario: 推理强度修改下一轮装配生效

- **WHEN** 一个 Agent 已创建，随后其来源模板的 `thinking_effort` 被修改并保存
- **THEN** 该 Agent 从下一轮装配起使用新档，在途轮仍用旧档；同模板下新建/恢复的实例直接使用新值

#### Scenario: 其它字段修改仍不热更新

- **WHEN** 一个 Agent 已创建，随后其来源模板的模型、工具清单或窗口被修改并保存（窗口修改只影响目录缺失时的覆盖值）
- **THEN** 该 Agent 后续执行仍使用创建时的生效配置，之后新建或恢复的实例才使用修改后的模板

#### Scenario: 密钥不进入快照

- **WHEN** 一个 Agent 已解析 provider 并生成实例配置或上下文快照
- **THEN** 快照、模板菜单和日志不包含 provider 的 `api_key`

### Requirement: Agent 独立拥有执行状态与消息历史

每个 Agent SHALL 持有自己的上下文句柄、消息历史、模型—工具循环、取消与请求状态、计量和销毁状态。模型、工具与摘要调用产生的数据库写入 SHALL 归属于该 Agent 的会话，不得读取界面当前会话 id 顶替。界面 SHALL 通过 Agent 的事件或回调展示状态，不再直接拥有模型执行逻辑。

#### Scenario: 两个实例交替执行

- **WHEN** 两个 Agent 分别属于不同会话并交替执行模型、工具和摘要调用
- **THEN** 每个请求、工具结果、摘要和消息写入仍归属于各自会话，不共用可变消息列表或请求队列

#### Scenario: 界面切换不改变执行归属

- **WHEN** 一个 Agent 正在执行，界面随后选中另一个会话
- **THEN** 原 Agent 的请求、取消、回调与数据库写入仍使用原句柄，不读取新的当前会话 id

### Requirement: 统一创建、注册与销毁 Agent

系统 SHALL 提供统一的 Agent 工厂与运行实例注册表。工厂 SHALL 在创建时确保对应上下文存在并初始化工作区，注册表 SHALL 按句柄管理运行实例。运行实例 SHALL 统一实现一个**最小运行接口**：句柄、会话 id、模板名、成员上下文（可空）、`send`、取消、销毁、退役、等待在途轮、流式状态、计量、上下文快照与模板选择器所需的只读字段；HTTP provider 的 `Agent` 与 Codex provider 的 `ExternalHarnessRunner` SHALL 都实现该接口，`GroupService` / `HeadlessCore` / `AgentSessionController` SHALL 只依赖接口而不是具体类。HTTP provider 实例的销毁 SHALL 先停止新调用，等待本 Agent 的整轮 Future（模型循环、工具、消息与工具记录写库、后台压缩写库）结束，再通过既有 `disposeContext` 排空桥内队列与 C++ 在途调用，最后释放实例；不得把 `disposeContext` 单独当成整轮写库已经排空。Codex provider 实例 MUST NOT 创建或销毁 sidecar 上下文；其销毁 SHALL 先停止新 turn、等待在途 turn 收尾，再关闭外部 harness 进程。模板注册表与运行实例注册表 SHALL 是不同对象。

#### Scenario: 创建并恢复实例

- **WHEN** 通过工厂新建或恢复一个会话的 Agent
- **THEN** 工厂确保对应上下文存在，实例按该会话句柄登记，且只有 `created:true` 时设置缺省工作区

#### Scenario: 销毁实例

- **WHEN** 销毁一个仍有模型、工具或后台摘要操作的 Agent
- **THEN** 整轮 Future 与后台压缩写库先结束，随后才调用 `disposeContext` 并释放实例；数据库删除或资源释放不得早于最后一次写库，其它实例的上下文、请求和消息历史不受影响

#### Scenario: 两种实现走同一套调度

- **WHEN** 一个组里同时有内置成员与外部成员
- **THEN** 组服务通过同一个运行接口取实例、发轮、取消与销毁，MUST NOT 在两处各写一套分支；内置成员的 sidecar 上下文与外部成员的进程互不替代

### Requirement: Agent 按生效配置过滤实际工具与请求参数

系统 SHALL 以 `ToolCatalog` 作为**本地**工具定义的唯一只读目录，Agent SHALL 按实例生效配置过滤该目录中的工具，只有配置允许的工具才能进入模型请求。配置或编辑结果含目录中不存在的工具名时 SHALL 显式报错并列出名字，不得静默丢弃。模型、`thinkingMode`、`thinkingEffort` 和系统提示词 SHALL 由同一份实例生效配置传入既有 `sendMessage` 路径，不得在发送前从其它全局配置重新读取。

在「目录 ∩ 模板清单」之外，候选工具清单 SHALL **无条件追加**两类不属于本地目录的全局工具：`load_skill`（既有行为）与当前已发现的 MCP 工具（`mcp__` 前缀，见 `mcp-client` 能力）。这两类 MUST NOT 进入 `ToolCatalog`、MUST NOT 进入模板工具清单、MUST NOT 让未列出它们的模板报 `UnknownToolsException`；模板里手写了 `load_skill` 时不得重复追加。MCP 工具 SHOULD 按 `(服务器, 原始名)` 排序后追加，使同一集合的请求前缀稳定。每次实际请求 SHALL 按角色、工作、授权和资源范围再过滤。单人自动工作仅允许在取得执行授权前展示符合条件的入口，执行前仍须取得授权并完整复核。

`mcp__` 前缀的 `tool_use` SHALL 路由到 MCP 客户端执行（见 `mcp-client` 的「调用路由与结果映射」）；该前缀命中但工具不存在、服务器未连接或已移除时 SHALL 返回可归因失败（含名字与服务器），MUST NOT 落到通用 `Unknown tool:` 文案、MUST NOT 静默成功。没有 MCP 配置时不额外注入远程工具。

#### Scenario: 未允许的工具不发送

- **WHEN** 模板允许文件读取工具但不允许命令工具，使用该模板的 Agent 发起模型请求，且允许直接读取
- **THEN** 请求的工具定义包含文件读取工具且不包含命令工具

#### Scenario: 未知工具名必须可见

- **WHEN** 既有配置或模板编辑结果包含 `ToolCatalog` 中不存在的工具名
- **THEN** 创建或保存失败并列出该工具名，不得只从请求中静默移除后继续

#### Scenario: 请求参数来自本实例

- **WHEN** 一个 Agent 使用指定模型、推理强度和系统提示词发起请求
- **THEN** 实际 `sendMessage` 参数与该 Agent 的生效配置一致，不使用 `general` 或其它实例的值

#### Scenario: MCP 工具进入候选且不入本地目录

- **WHEN** 已发现 MCP 工具 2 个，模板的工具清单只写了 `read_file`，当前身份和执行授权允许所有候选
- **THEN** 请求里的工具名包含 `read_file`、2 个 `mcp__*` 与 `load_skill`；`ToolCatalog.nameSet` 不含任何 `mcp__*`；模板保存/创建不因清单里没有它们而报错

#### Scenario: MCP 调用被路由而不是落 Unknown tool

- **WHEN** 模型对一个 `mcp__fixture__echo` 发起 `tool_use`
- **THEN** 该调用被 MCP 客户端处理（假服务端收到原始名 `echo` 的 `tools/call`），工具结果回喂；结果文本不含 `Unknown tool`

#### Scenario: 不存在的 MCP 工具给可归因失败

- **WHEN** 模型对一个不存在的 `mcp__fixture__missing` 发起 `tool_use`
- **THEN** 工具结果失败，错误文本含该名字与服务器名（不是通用 `Unknown tool`），且整轮继续完成

#### Scenario: 没有 MCP 时的工具集合

- **WHEN** 未配置 MCP，模板工具清单为默认列表
- **THEN** 仅原有本地工具、全局工具及当轮控制工具可按权限进入请求，不重复追加

#### Scenario: 认领前后的请求
- **WHEN** 多人群成员认领一项工作，汇报后结束本次执行，随后在另一轮继续原任务，模板和已发现工具均未改变
- **THEN** 保留原认领。仅当本次调度已核准关联该任务时，依赖该授权的工具才可进入实际请求，用户配置不变。先前的工具调用与结果仍可关联，历史记录不赋予新权限

### Requirement: Session 切换模板必须替换运行实例

当前 Session SHALL 提供 Agent 模板选择入口。切换 SHALL 先通过与创建路径一致的候选预检，再在界面提交与数据发送两层阻止该 Session 的新发送和重复切换，等待旧实例整轮操作与后台压缩写库自然结束并退役旧 Agent 对象，持久化新的 `agent_type`，最后用该 Session 的界面回调创建并注册新实例。界面选择、数据库值与实际请求 SHALL 使用同一个模板名，不得只改显示或数据库而继续复用旧实例。

切换 SHALL 保留该 Session 的上下文句柄、工作区、消息、工具记录、摘要数据与工具输出溢出文件，其它 Session 的运行实例不受影响。退役旧 Agent 对象 SHALL NOT 调用 `disposeContext`；新实例 SHALL 沿用同一句柄，使历史 `read_spill` 引用可读且后续输出不覆盖旧文件。只有删除 Session 或关闭应用等真正销毁上下文的路径才删除这些资源。

旧实例的上下文占用快照 SHALL 在切换时清除，直到新实例完成下一次真实请求。普通创建或恢复路径发现已注册实例的模板名与 Session 不一致、或实例正在退役时 SHALL 显式失败，不得静默复用。没有当前会话时只禁用模板选择控件，既有“直接发送则自动创建 `general` Session”行为 SHALL 保持不变。

#### Scenario: 切换后真实请求使用新模板

- **WHEN** 用户把同一 Session 从 `general` 切换到另一合法模板并发送消息
- **THEN** 旧 Agent 对象已退役，新实例恢复同一消息历史，实际请求的模型、推理配置、系统提示词和工具来自新模板，数据库中的 `agent_type` 也已更新，新消息通过界面回调出现在聊天区

#### Scenario: 在途轮次切换先排空

- **WHEN** 一个 Session 正在执行模型、工具或后台压缩写库，用户切换 Agent 模板
- **THEN** 该 Session 不接受新的发送或重复切换，不调用 `cancelRequest` 中断当前轮，旧实例的整轮 Future 和写库自然结束后才退役旧 Agent 对象并创建新实例

#### Scenario: 回车与直接发送不能在切换中穿透

- **WHEN** 切换正在进行，用户按回车、点击发送或调用数据发送入口
- **THEN** 三条路径都被切换状态拒绝，不得在旧实例退役前另建 Agent 或向已退役实例发送

#### Scenario: 切换与删除互斥

- **WHEN** 同一 Session 的切换与删除相继发生
- **THEN** 删除进行中切换被拒绝；切换进行中删除等待切换结束后重新读取 Session，不会提前删行或为已删除 Session 创建新实例

#### Scenario: 切换保留工作区与历史溢出引用

- **WHEN** 旧实例已经产生工作区状态和可供 `read_spill` 读取的工具输出文件，用户切换模板
- **THEN** 退役路径不调用 `disposeContext`，新实例沿用同一句柄与工作区，旧引用仍可读，新写入的溢出文件不覆盖旧引用

#### Scenario: 切换不影响其它 Session

- **WHEN** 两个 Session 各有运行实例，用户只切换其中一个 Session 的模板
- **THEN** 另一个 Session 的实例、配置、消息历史与在途请求保持不变

#### Scenario: 切换后清除旧实例占用快照

- **WHEN** 旧实例已有 `ContextSnapshot`，用户完成 Agent 模板切换
- **THEN** 界面不再把旧实例的窗口与占用环当作新实例状态，直到新实例产生下一次真实请求快照

#### Scenario: 无当前会话时直接发送保持既有行为

- **WHEN** 应用没有当前 Session，用户直接输入并发送
- **THEN** 选择控件不可用，但发送仍自动创建默认 `general` Session 并完成本轮，不因新增切换守卫而被拒绝

#### Scenario: 普通恢复发现实例模板不一致

- **WHEN** `AgentFactory.ensure` 发现注册表中的实例模板名与 Session 当前保存的 `agent_type` 不同，或实例正在退役
- **THEN** 工厂显式报出实际状态与期望模板名，不得直接返回旧实例

#### Scenario: 切换中途失败不伪装成功

- **WHEN** 候选预检之后的退役、持久化或新实例创建失败
- **THEN** 界面显示失败阶段与候选模板名，并重新读取数据库使选择框与实际保存值一致；若新实例未创建成功，不得显示为已正常运行或静默退回 `general`

### Requirement: 同一轮内连续的只读工具调用并发执行

Agent 的模型—工具循环 SHALL 把同一轮内**连续的只读工具调用**归入同一个并发组同时执行；只读集合为 `read_file`、`list_dir`、`glob_file`、`grep_file`、`read_spill`、`read_image`、`get_current_time`、`web_search`、`web_fetch`。写类与有状态工具（`write_file`、`edit_file`、`run_command`、`browser_navigate`、`browser_click`、`browser_type`、`browser_snapshot`、`spawn_subagent`）以及**任何不在只读集合里的工具名** SHALL 逐个单独执行（默认串行，新工具未归类时落在安全侧）。组与组之间、组内成员与相邻写类调用之间的原始先后顺序 SHALL NOT 交换：前一组的最后一个结果产生后，才开始执行下一组。并发组的默认大小 SHALL 等于该连续只读段的成员数、不设硬编码上限；配置项 `tool.parallel_max`（默认 0 = 不设上限；正整数 = 单组一次最多同时启动的成员数）生效时，超出部分 SHALL 按原顺序在其后的子段中执行，交付顺序 SHALL NOT 因此改变。

#### Scenario: 连续三个只读调用重叠执行

- **WHEN** 模型在一轮里连续发出 3 个只读工具调用（如用户判据点名的 3 个 `read_file`），且每个调用在实际执行层耗时明显大于零
- **THEN** 三个调用的执行时间窗重叠，该段的总等待量级等于最慢一个调用的耗时，而不是三个耗时之和

#### Scenario: 单个只读调用维持现有执行路径

- **WHEN** 模型一轮里只发出一个只读工具调用（后续紧跟写类调用或本轮到此为止）
- **THEN** 该调用走与并行化之前相同的执行方式与顺序，行为与时序无回归

#### Scenario: 写类调用前后的只读不被提前

- **WHEN** 模型一轮里依次发出 `grep_file`、`write_file`、`read_file`
- **THEN** `read_file` 的执行在 `write_file` 的结果产生之后才开始（它读到的是写入后的状态），`grep_file` 不与 `write_file` 同时执行

#### Scenario: 连续写类调用保持逐个执行

- **WHEN** 模型一轮里连续发出 2 个 `write_file` 调用
- **THEN** 两个调用按发出顺序逐个执行（各走逐个段），执行时间窗不重叠

#### Scenario: 未知工具名默认串行

- **WHEN** 一轮里出现一个不在只读集合里的工具调用（包括未来加入工具目录的新工具名）
- **THEN** 它单独成段逐个执行，且其后紧邻的只读调用要等它结果产生后才开始

#### Scenario: 配置了并发上限时段按上限拆分

- **WHEN** `tool.parallel_max` 配置为 2，模型一轮里连续发出 4 个只读调用
- **THEN** 前 2 个先并发执行，其结果全部产生后剩下 2 个才并发执行，交付给模型/界面/落库的顺序仍是 4 个调用的发出顺序

### Requirement: 并发结果按模型发出顺序交付

并发组内各成员的**执行**可以任意先后完成，但**交付** SHALL 严格按模型发出 `tool_use` 的原始顺序：写回模型请求体的 `tool_result` 块顺序、界面工具结果卡片的回调顺序、`toolCallsJson` 落库的富化顺序三者 SHALL 与串行执行时逐位一致。组内单个成员失败或超时 SHALL NOT 阻断同组其它成员：失败者按既有错误形态（`ok:false` 与错误文本）交付，成功者照常返回，不存在整组一起失败或结果缺失。失败者的错误文本 SHALL 包含工具名与实际失败原因（异常原文或超时说明），SHALL NOT 用不含原因的通用文案顶替。

#### Scenario: 完成顺序与发出顺序相反时请求体不变形

- **WHEN** 并发组内第 1 个调用比第 3 个调用更晚结束
- **THEN** 发给模型的 `tool_result` 块仍按发出顺序排列（第 1 个的结果在前），界面卡片与落库顺序同样按发出顺序

#### Scenario: 组内一个成员失败不影响其它成员

- **WHEN** 并发组内某个 `web_fetch` 超时返回错误，同组的 `read_file` 与 `grep_file` 正常返回
- **THEN** 三个结果都按发出顺序交付：失败者携带含工具名与超时原因的错误文本，成功者携带各自内容，下一轮模型请求照常组装

### Requirement: 取消对并发组的语义

并发组启动前发现本轮已被取消时 SHALL NOT 启动组内任何调用；组执行途中收到取消时，系统 SHALL 等待已启动的成员自然结束（不泄漏后台执行单元），随后丢弃全部结果，不再向模型追加这一轮的 `tool_result`，并按既有取消路径结束本轮。被丢弃的调用在模型发出 `tool_use` 时已经以"执行中"卡片出现在界面：取消收尾 SHALL 把这些卡片置为终态并写明"本轮被取消，该工具结果未取回"，同一说明 SHALL 随 `toolCallsJson` 落库；后续历史重放为这些 `tool_use` 合成的 `tool_result` SHALL 携带该取消说明，SHALL NOT 是空文本（让模型能区分"工具返回空"与"因取消没有结果"）。

#### Scenario: 取消先于组启动

- **WHEN** 用户在并发组启动前取消了本轮
- **THEN** 组内没有任何工具被实际执行，本轮按取消结果结束

#### Scenario: 取消发生在组执行途中

- **WHEN** 并发组已在执行（界面上各成员卡片显示"执行中"），用户此时取消
- **THEN** 已启动的调用各自自然结束且结果被丢弃、不进入模型请求；这些卡片不再是"执行中"，转为带"因取消未取回结果"说明的终态；后续轮次不再发出

#### Scenario: 取消后重放历史带取消标记

- **WHEN** 上一轮因取消丢弃了并发组结果，用户随后在同一会话继续发消息触发历史重放
- **THEN** 发给模型的该轮 `tool_result` 内容包含"因取消未取回结果"的说明文本，而非空字符串

### Requirement: 子 Agent 复用同一并发执行规则

`spawn_subagent` 创建的子 Agent 运行 SHALL 与主 Agent 使用同一套分组、按序交付与取消规则（子运行本就复用同一循环实现），规范以本条钉住这一事实，防止未来出现"父并行、子串行"的分叉实现。

#### Scenario: 子 Agent 轮内的连续只读同样并发

- **WHEN** 子 Agent 在一轮里连续发出多个只读工具调用
- **THEN** 这些调用按同一分组规则并发执行，结果按发出顺序进入子 Agent 的模型请求

### Requirement: 系统提示词注入当前工作区

Agent SHALL 在一轮开始时读取**该实例上下文当前保存的工作区**（`get_workspace`），并把工作路径注入该轮系统提示词的一个稳定段落（标题与正文取自代码常量：`kWorkspacePromptHeading` / `workspacePromptSection(path)`）。段落 SHALL 说明：这是工作路径；相对路径以它为根；文件工具越出该目录会被拒绝；`run_command` 的缺省工作目录是它，且**命令本身没有沙箱、以用户自己的权限执行、运行后不可撤销**；用户可能切换工作路径，每轮以此处给出的值为准。

同一轮内的所有模型请求 SHALL 使用同一个工作区值（在途轮不中途换根）；用户在轮间切换工作路径后，**下一轮**装配 SHALL 使用新值。该段 SHALL 是**追加**：与既有动态段（`guard.inject()` / 技能段 / 日期段）同一口径，在实例生效配置的系统提示词之后追加；MUST NOT 替换模板系统提示词、组角色说明、成员身份锚或反应提示词，MUST NOT 因此从模板或全局配置重新读取系统提示词；摘要请求的系统文本 SHALL NOT 含该段（摘要不是 Agent 轮）。注入内容 MUST NOT 把工作区描述成沙箱或安全边界。

读不到工作区（`get_workspace` 返回 `ok:false`）或读到空串时，系统提示 SHALL 写明「当前没有可用的工作区（原因）」并以 `workspaceUnavailablePromptSection` 常量给出该形态，MUST NOT 省略整段、MUST NOT 把某个目录伪装成实际工作区；同时 SHALL 留一行日志点名句柄与原因，该轮 SHALL 继续完成（不因读取失败丢弃整轮）。段落内容 SHALL 来自代码常量并包含实际路径的原文，使「请求实际发出的系统提示词」可被逐字断言。**组的分界**：组成员轮在装配前先按 `agent-group-chat` 的「成员轮开始对齐」把成员上下文对齐到组工作区，组工作区读不到 / 为空时由那一步以 `workspace_unavailable` 拒绝（不会进入本条的「不可用段」分支）；本条覆盖单聊，以及对齐完成后成员自身上下文仍读不到的场景。

#### Scenario: 单聊整轮系统提示词含工作路径

- **WHEN** 一个单聊会话的工作区是 `<临时目录>`，用户发一条消息并捕获实际发给模型的 `systemPrompt`
- **THEN** 其中包含 `kWorkspacePromptHeading` 与 `workspacePromptSection(<该目录的实际生效值>)` 的全文（路径逐字出现）；模板提示词仍在（是追加，不是替换）

#### Scenario: 组成员整轮继承组工作路径

- **WHEN** 组的共享工作区是 `<临时目录>`，用户点名一个成员发言并捕获该成员这一轮实际发出的 `systemPrompt`
- **THEN** 其中包含该目录与工作区段标题，且成员身份锚、组角色说明、反应提示词同时仍在

#### Scenario: 切换在下一轮生效

- **WHEN** 同一会话先以目录 A 发一轮（捕获第一轮请求），切换到目录 B 后再发一轮（捕获第二轮请求）
- **THEN** 第一轮请求含 A 且不含 B，第二轮请求含 B 且不含 A；单轮内的多个模型请求（工具循环）工作区值不变

#### Scenario: 读不到工作区时写明不可用

- **WHEN** `get_workspace` 对该实例返回 `ok:false`（或成功但工作区为空串），一轮被装配
- **THEN** 实际请求的 `systemPrompt` 含「当前没有可用的工作区」与原因文本（`workspaceUnavailablePromptSection` 全文），MUST NOT 含任何伪造的目录；该轮仍正常完成（有回复 / 可归因的模型结果），并有一行日志点名句柄与原因

#### Scenario: 快照与成员视图可观察该段

- **WHEN** 一轮完成后读取 `ContextSnapshot.systemPrompt`（或组的 `group.view` 返回的成员快照 `system.systemPrompt`）
- **THEN** 其中含工作区段与路径，界面「真实上下文」不必另开通道就能核对模型看到的工作目录

#### Scenario: 摘要请求不含工作区段

- **WHEN** 一轮触发摘要（折叠）请求，检查摘要请求的系统文本
- **THEN** 其中不含 `kWorkspacePromptHeading` 或 `workspacePromptSection` 的内容（工作区只属于 Agent 轮）

#### Scenario: 不承诺沙箱

- **WHEN** 检查工作区段常量全文与一轮实际发出的系统提示词
- **THEN** 其中写明 `run_command` 没有沙箱、以用户权限执行、不可撤销；MUST NOT 出现「沙箱」「只能访问该目录」这类与实际权限不符的承诺

### Requirement: Codex provider 的执行分流

候选解析、校验、实例创建与恢复 SHALL 按模板的实际 Provider 类型选择执行路径。单聊与群聊 SHALL 都走这条分流：单聊 `agent.send` 与群成员轮都通过运行接口调用外部 runner；`agent.cancel` 对单聊外部实例 SHALL 走到取消路径。外部实例被模板切换或成员编辑重建时 SHALL 按「外部线程列（schema v14→v15）」清空旧 thread 状态，下一次起跑用新人格/新进程 bootstrap。

#### Scenario: 解析本地与已登记执行目标
- **WHEN** 用户选择模板并发起新会话或加入群组
- **THEN** `AgentFactory.resolveCandidate` / `validateCandidate` / `create` / `createMember` / `ensure` SHALL 按 **`template.provider` 的 provider kind** 分流：先解析 `template.provider`（优先解析已登记条目，再识别内置本地 Codex 和 Antigravity）；provider `kind` 缺席/空串（HTTP）⇒ 现有 provider / 窗口 / `ToolCatalog` / `ResolvedAgentConfig` / sidecar 上下文路径逐字不变；provider `kind = "codex"` 或 `kind = "antigravity"` 以及对应内置目标 ⇒ 各自的外部路径。外部路径 MUST NOT 要求 `api_key` / `base_url`、MUST NOT 校验上下文窗口；模板 `tools` SHALL 照常做 `ToolCatalog` 名校验（勾选的工具经 MCP 桥真实暴露——2026-12-05 用户裁定）；其余只校验 provider kind 合法、已登记目标的模型非空、本地目标可省略模型。执行时按需确认适配器可用，并返回一个外部候选。

#### Scenario: 外部执行的运行状态
- **WHEN** 单聊或群聊使用任一外部执行目标
- **THEN** 外部运行实例 SHALL 实现「统一创建、注册与销毁 Agent」的最小运行接口，但 MUST NOT：创建投影/压缩语义上的 sidecar 上下文（按句柄的**工具执行专用** sidecar 上下文除外——它只承载经 MCP 桥转发的应用工具调用，见 `external-harness-agent`）、走内置模型循环的 `ToolCatalog` 工具轮（应用工具经桥暴露与执行，2026-12-05 用户裁定）、创建 `summary_nodes`、产出 `ContextBreakdown`、参与层级压缩或占用环。它的 `contextSnapshot` SHALL 为 `null`（界面据此显示外部占位，不画环）；`compactionStatus` SHALL 恒为 `idle`；`acceptsImages` SHALL 为假（不转发附件）。它的 `send` SHALL 返回与内置相同的 `AgentRunResult` 四态（completed / failed / cancelled / busy），并沿用 `AgentCallbacks` 的流式、思考、工具、消息与计量回调，使界面无需第二套事件通道。

#### Scenario: HTTP provider 仍创建内置 Agent

- **WHEN** 一个会话的模板引用的 provider 没有 `kind`（HTTP provider）
- **THEN** 工厂创建 `Agent`（与变更前同一个类、同一套 provider/窗口/工具校验），MUST NOT 创建外部 runner

#### Scenario: Codex provider 模板创建外部 runner

- **WHEN** 一个会话或群成员的模板引用 `kind: "codex"` 的 provider
- **THEN** 工厂创建 `ExternalHarnessRunner`；创建过程中没有 HTTP api_key/base_url 解析、没有窗口校验；模板 `tools` 照常做 `ToolCatalog` 名校验并按勾选进入 MCP 桥；不建投影/压缩语义的 sidecar 上下文（只建工具执行专用上下文）

#### Scenario: 外部实例不参与压缩与占用环

- **WHEN** 一个外部成员完成多轮对话
- **THEN** `summary_nodes` 里没有它的行、没有 `ContextBreakdown`、占用环不渲染；`group.view` 不用历史拼一份假快照

#### Scenario: 单聊外部会话可发送

- **WHEN** 用户在一个 `agent_type` 指向的模板引用 Codex provider 的单聊会话里发消息
- **THEN** `agent.send` 通过外部 runner 发出一个 turn，流式文本与最终助手消息经既有回调回到界面，返回的 `AgentRunResult` 状态合法

#### Scenario: 取消外部轮返回 cancelled

- **WHEN** 用户在外部单聊轮在途时取消
- **THEN** `agent.cancel` 走中断/兜底路径，该轮返回 `cancelled`，不写公开成功行，界面流式状态收尾

#### Scenario: 提供方变更与切回
- **WHEN** 已发言的会话或成员从 Codex 切换到 Antigravity，或同名已登记提供方更换类型，再次发送消息
- **THEN** 保留可见历史，解除旧原生 ID 与投递进度的绑定，在目标运行器创建新会话。旧请求不得提交到新实例，切回时也不得跨运行器恢复

#### Scenario: 只影响所选执行目标
- **WHEN** Antigravity 不可用或认证失效，已有 HTTP 会话与 Codex 群成员仍可运行
- **THEN** 受影响的请求说明目标、失败阶段与可操作的恢复方法，不转发给其他模型。独立目标可继续运行，原有账号与配置不变

### Requirement: Rust 单聊保留工具、取消与同根恢复

正式 Windows Rust 候选的普通网关单聊 SHALL 保持流式文本、思考、用量、模型工具顺序、错误与取消契约。Codex 单聊 SHALL 由 Rust 监督真实 App Server 进程及原线程续接，保持原选定工具和归属。原消息、工具结果、图片、发送回执和 thread 绑定 SHALL 经既有 旧核心 仓库写入同一数据根，从原 CLI、桌面及已获准的远程入口读回。

#### Scenario: 普通网关真实工具与图片可读回

- **WHEN** 正式管理 CLI 发起普通网关单聊并执行已授权的实际工具，轮次包含图片引用
- **THEN** 保留可见的文字、工具调用和结果顺序，重连或重启后用同一会话读取对应消息、工具结果及已授权图资源

#### Scenario: 取消与重启后没有重复副作用

- **WHEN** 一轮正在生成或等待工具时被取消，或宿主中断后客户端拿原发送 ID 重连
- **THEN** 取消只作用于原轮并按现有语义停止后续步骤，已完成副作用可读回，重复发送不会重放未确认工具

#### Scenario: Codex 真正续接与回收

- **WHEN** 通过正式 Codex App Server 完成一次带工具的单聊，之后重启核心并继续原会话，或者取消启动中或运行中的轮次
- **THEN** 续接使用既有持久 thread，按原契约关联工具和交付，取消或退出只影响本轮所属的 App Server 进程及后代

### Requirement: 大编辑期间保留工作区仲裁与业务响应

普通网关的文件写入 SHALL 复用已验证的工作区授权、同工作区写入次序和版本冲突判据。客户端 SHALL 在耗时编辑期间与另一会话继续正常交互。工具结果超出展示预算时 SHALL 保留既有省略与查读行为。

读取版本与写入前核对 SHALL 复用同一原生工具上下文。Windows 上同一物理工作区的路径别名 SHALL 共享同一写入仲裁。取消与不可撤销的原子提交 SHALL 有明确次序，提交获得执行权后 SHALL 等待实际结果，不提前释放写锁。

#### Scenario: 六千处替换及另一会话应答

- **WHEN** 一轮先读取合成文件的版本，再由实际工具执行 6,000 处替换
- **THEN** 核对编辑结果与文件字节，新旧连接的业务 Ping 与独立会话在编辑尚未结束时得到应答

#### Scenario: 同工作区的第二轮写入遇到过期版本

- **WHEN** 两轮读取同一路径后相继尝试修改，第一轮已经更改文件
- **THEN** 第二轮进入同一写入仲裁，并依据原版本校验返回冲突，不覆盖先前已写数据

#### Scenario: 取消与原子提交竞争

- **WHEN** 已授权写入与取消在同一轮相遇
- **THEN** 取消先取得执行权时不写入，提交先取得执行权时保留实际结果并停止后续步骤。同一工作区的别名请求不得越过该轮的写锁

### Requirement: 后台 job 完成通知触发 Agent 轮

通知 SHALL 仅投递给对应群的原成员，按作业标识去重。通知 MUST NOT 代替任务认领或恢复失效权限。公开回报 SHALL 服从群发言顺序。

后台 job 的完成通知（`background-jobs`「job 完成通知」）SHALL 作为刺激触发 Agent 反应：Agent **空闲**时 SHALL 触发新一轮，让 Agent 读 job 结果并主动回报（无需用户先发消息）；Agent **在跑**时 SHALL 把通知排队/在轮边界注入（下一轮看到），MUST NOT 打断在途工具轮。通知与用户消息 SHALL 吸收式按序处理（不丢、不拒绝用户发送，台账 #28）。通知触发的轮 SHALL 受预算/收敛约束（防「通知→轮→又起 job→又通知」无限循环），预算配置或有出处，MUST NOT 写魔数。通知 SHALL 以运行时通知署名进入上下文（区别于 agent 正文）。

#### Scenario: 空闲时通知触发主动回报
- **WHEN** Agent 已空闲（等用户说话），一个后台 job 结束
- **THEN** SHALL 触发新一轮，Agent 读结果并主动发出回报（如「build 完了，exit 0…」），无需用户先发消息

#### Scenario: 在跑时通知排队不打断
- **WHEN** Agent 正在跑一轮，一个后台 job 结束
- **THEN** 通知 SHALL 排队/在轮边界注入，MUST NOT 打断在途工具轮；Agent 下一轮看到通知

#### Scenario: 通知与用户消息吸收排序
- **WHEN** job 完成通知与用户消息几乎同时到达
- **THEN** 两者 SHALL 都被处理、按序吸收，用户消息 SHALL NOT 被拒绝

#### Scenario: 通知触发轮防循环
- **WHEN** 通知触发的轮又起了一个后台 job
- **THEN** 后续通知触发的轮 SHALL 受预算/收敛约束，不无限循环

#### Scenario: 运行中的原生执行在下一个工具结果之后收到通知
- **WHEN** 同一成员的同一请求已收到作业终态，且仍有新的原生工具续轮
- **THEN** 系统 SHALL 将已就绪的通知按序置于工具结果之后，已成功交付的通知不再额外发起回报请求。未交付或之后新到的作业独立处理

#### Scenario: 回报因请求格式被拒

- **WHEN** 私有网关返回 400 或 422 且具备已知拒绝特征
- **THEN** 成员诊断 SHALL 保留 HTTP 状态和安全分类，不输出响应原文。未知结构不得猜测拒绝字段，群总视图只显示步骤摘要。

