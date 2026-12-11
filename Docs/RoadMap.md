# RoadMap

> 这份文件只讲**顺序与理由**：先做什么、为什么是这个顺序、哪一步是哪一步的前提。
> **可以勾选的待办条目只有一份，在根目录 `TODO.md`** —— 这里不复制清单，避免两处真相打架。
> 每个阶段做完，回来改本节的状态行，并在 `TODO.md` 里勾掉对应条目。

## 一、判断依据（为什么是这个顺序）

1. **先修"看得见内容不全会丢"的问题**。工具输出只留尾部会丢掉构建的第一条错误 —— 这是每天都会踩的痛，而且修法明确、不牵动架构。
2. **再修"状态是全局的"问题**。今天 sidecar 的工作区根、结果缓冲、浏览器 worker 都是进程级单例，因此**任何并发都不可能安全**。不先把它们变成"每 agent 一份上下文"，后面谈并行、谈子 agent、谈多 agent 都是空话。
3. **先完善 Agent 概念与基础配置**。上下文句柄只隔离执行状态，不等于 Agent 实体；先让每个 Agent 可指定模型、推理强度、系统提示词、工具集合与工作区，并拥有独立消息历史、模型—工具循环和生命周期，再谈子 agent。
4. **子 agent 只是 Agent 的创建接口**。主 Agent 与子 Agent 共用创建、配置校验、注册、取消与销毁设施；`spawn_subagent` 只是父 Agent 创建另一个 Agent、分配任务并取回结论。只读工具并行是独立的效率优化，可按需提前单独立项。
5. **多 agent 消息放在一次性子 agent 之后**。子 agent 在同一个 Flutter 进程内开新上下文、保持独立消息历史并复用现有模型—工具循环，只回传结论；等出现多个长期运行 agent 的真实协作场景再做异步消息，群聊暂不排阶段。
6. **进程隔离是"等崩怕了再做"**。它真正的收益是崩溃隔离（今天 C++ 一崩整个 App 跟着死），代价是流式回调要改成跨进程帧协议。前提是第 2 步的句柄化 API 先落地。
7. **模型元数据要有实测来源，不能手填**。Agent 已可按配置"用哪个模型"运行（阶段 3），但模型的上下文窗口与输入模态仍是每个模板手打的字符串，没有校验出处：本机实测手填窗口 1000000，网关目录真实值 1048576（差 48576 token，直接决定压缩阈值 250000 还是 262144）。用户已明确今后使用 magpie 网关（`yetone/magpie`，本机 127.0.0.1:3425 实测一个网关下 10 个模型、3 个上游），所以 **Provider 登记与模型探测插在效率优化（只读工具并行）之前**——窗口填错影响的是压缩正确性，并行快慢影响的只是等待。

## 二、阶段

### 阶段 1 —— 工具输出的交付契约（已完成，2026-10-25 归档）

- **change**：`openspec/changes/archive/2026-10-25-spill-large-tool-output`（36/36 任务；已归档，主规范 53 → 54 份）
- **状态**：已实现、已同步规范、已归档、已提交（`fbc4cef`）
- **做完的标志（实测，两条都成立）**：① 一条**真的失败**的 C++ 构建里，头部第 2 行的 `error C2065: "undeclared_symbol_at_line_1"` 出现在结果里；② `read_spill(offset=1018, limit=2000)` 读回的 2000 字节与 spill 文件对应区间逐字节相同（`integration_test/live_spill_output_test.dart`）
- **为什么第一个**：修法明确、不牵动架构，且它先把"输出怎么交付"这套契约定下来，后面子 agent 回传结果时可以直接复用
- **本期没做**：`web_fetch` / `grep_file` / `read_file` 的迁移（design D7 明确划到本期外）——~~`web_fetch` 的 2000 字硬切仍是缺陷，作为一条待办记在 `TODO.md`~~ **已完成**：`web_fetch` 于 2026-11-08 迁入 spill 通道（提交 `91e7512`），`grep_file`/`read_file` 本就只留必要摘要，不再迁。

### 阶段 2 —— 上下文句柄化（已完成，2026-11-01 归档）

- **change**：`openspec/changes/archive/2026-11-01-add-context-handles`（28/28 任务；已归档，主规范 54 → 55 份）
- **状态**：已实现、已同步规范、已归档、已提交（`778b933`）
- **做什么**：`sidecar` 增加 `create_context` / `dispose_context`；`g_workspace`、结果缓冲、浏览器 worker 全部变成"每上下文一份"；其余导出函数首参改成句柄。**Dart 侧要按会话/agent 建销句柄**，`sendMessage` 的串行化也按上下文分（现在是一条全局 `_chain`，只包模型请求，不包工具）。
- **本阶段必须覆盖的全局状态（2026-10-25 补全）**：
  - `sidecar/src/tools.cpp` 的 `static std::string g_workspace`；
  - `sidecar/src/sidecar_api.cpp` 的 `static std::string g_*_result`（含 `g_last_tool_result` 与 `g_read_spill_result` —— 后者是 spill 这次新引入的）；
  - `sidecar/src/browser.cpp` 的唯一 worker：要变成"每上下文一个 worker"或"每上下文一个浏览器会话"，不是只挪缓冲；
  - `sidecar/src/spill.cpp` 的 `static unsigned g_call_seq`（`++g_call_seq` 非原子：**同一会话内**并发调用会撞序号写同一文件；跨会话因目录不同不撞）。
- **做完的标志**：① 两个上下文同时存在且互不干扰（一个设工作区、另一个调工具，结果不串）；② 同一会话内并发跑 `run_command` / `read_spill` 时结果与 spill 文件都不串、序号不撞；③ 两个会话能各自发模型请求，不再被一条全局 `_chain` 排队。
- **为什么第二个**：它是并发、子 agent、进程隔离三件事共同的前置。跳过它，后面每一步都要先绕开全局状态。
- **一个常见误解**：这一步**不是**给"开两个 session"做内容隔离 —— 消息本来就按 `session_id` 存在 SQLite 里（`queryBySession` 用 `where: 'session_id = ?'`），模型上下文在 Dart 侧按会话拼装。它要解决的是**工具执行时的全局状态在并发下被覆盖**。

### 阶段 3 —— Agent 对象与基础配置（已完成，2026-11-01 归档）

- **change**：`openspec/changes/archive/2026-11-01-agent-object-and-templates`（Agent 对象与模板；提交 `92f7569` 起）
- **状态**：已实现、已归档、已提交。当前聊天由主 Agent 实例运行，模板可配模型/推理强度/系统提示词/工具/工作区，实例间配置互不覆盖。

### 阶段 4 —— 子 agent 当工具（已完成，2026-11-01 归档）

- **change**：`openspec/changes/archive/2026-11-01-add-spawn-subagent-tool`（提交 `e2543f6`）
- **状态**：已实现、已归档。子 Agent 共用阶段 3 的创建设施，独立消息历史/取消/计量，只回传结论；live 实测通过。

### 阶段 5 —— Provider 登记与模型探测（已完成，2026-11-04 立项；事实标准收归，2026-11-10 归档）

- **change**：Provider 探测登记（`c4fa102`）→ **模型事实源收归网关目录** `openspec/changes/archive/2026-11-10-model-truth-from-gateway`（提交 `57e2cdb`）：上下文窗口与缺省思考强度以 magpie 目录为唯一事实源（目录为准/覆盖兜底/双缺显式失败）、首启向导探测门+目录写回、脏模型名可见、推理强度每轮重解析（改完下一条消息生效）、首启删硬编码模型串。
- **状态**：已实现、已同步规范（60→61 份含 slash-commands）、已归档、已提交。原阶段描述（手填窗口无校验的担忧）已被本阶段的机制化落地彻底解决。

### 阶段 6 —— 只读工具并行（已完成，2026-11-01 归档）

- **change**：`openspec/changes/archive/2026-11-01-parallelize-readonly-tool-calls`（提交 `d2b2abf`）
- **状态**：已实现。只读工具按组并行、写类串行，正确性由阶段 2 的句柄化保证。

### 阶段 7 —— 多 agent 异步消息（候选，看需要）

- **做什么**：为多个长期运行的 agent 传递异步消息。一次性子 agent 只走"任务 → 结论"的回传，不需要这套消息机制；群聊暂不另列阶段
- **什么时候立项**：出现多个长期运行 agent 的真实协作场景，再把消息投递、恢复与调度写成能失败的验收
- **为什么在这里**：它是子 agent 之后的协作增强，不是 Agent 对象化、子 agent、只读工具并行或进程隔离的前置

### 阶段 8 —— 进程即 agent（未立项，长期）

- **做什么**：把上下文塞进独立进程，句柄改成"进程 + 会话 id"，用仓库里 `browser.cpp` 已有的 stdin/stdout JSON 帧协议
- **做完的标志**：故意让 sidecar 段错误，App 只报"这个 agent 挂了"，界面与其它会话不受影响
- **为什么不急**：它的主要收益是崩溃隔离；流式回调改成跨进程协议是整块工作量

### 阶段 9 —— 符号索引（未立项，看需要）

- **做什么**：给"找代码"提供定义/调用/所在文件的结构化查询，替代纯文本 grep 试错
- **为什么最后**：只在大仓库里才痛；而且有了阶段 4 的子 agent 之后，"翻代码"的 token 压力已经小很多

## 三、独立能力候选（不阻塞上述主线）

**群成员压缩摘要的固定视角（2026-12-11 已实现）。** 普通网关群成员的私有摘要按稳定成员 ID 确定归属。一级摘要记录本人的行为时写成 `你[成员名]`；二级合并继续读取并保存带名正文。其他成员沿用各自署名，用户称“用户”，直接引语保留原话。[OpenSpec 提案](../openspec/changes/archive/2026-12-11-anchor-group-summary-perspective/proposal.md) · [群聊读回验收](../openspec/changes/archive/2026-12-11-anchor-group-summary-perspective/acceptance.md) · [真实摘要生成验收](../openspec/changes/archive/2026-12-11-anchor-group-summary-perspective/generation-acceptance.md)

组装该成员的行动请求时，只把摘要叙述中明确指向本人的标记读成“你”。例如小林的库存摘要“你[小林]答应阿岚修改文件”，发给小林时显示为“你答应阿岚修改文件”。转换仅作用于本次请求里的摘要副本，引语、他人署名和历史原文保持原样；成员改名后仍按原成员 ID 识别归属。

验收使用生产格式的摘要，从同一群聊快照对照两种读法，分别核对成员是否被叫起、谁实际写了哪个文件、结果是否符合要求。“继续吧”和明确要求执行原分工分别统计。DeepSeek 复测中，明确执行时两种读法均有 9/9 按分工准确写入，足以支持方案可行，尚不足以认定剥离名字能提高交付率。[实验与夹具复核](experiments/2026-12-11-compaction-readback-audit/README.md)

**移动端 Web 聊天与弱网恢复（2026-12-07 已实现，USB 安卓真机待验）。** 手机使用 PC 核心的现有会话，小屏单页导航覆盖群聊、成员、群资料和文件预览。已用隔离核心与 Edge 验证阅读返回、限速加载、发送回执丢失及工具执行期间断线。后续在安卓真机确认输入法、系统返回与锁屏恢复；公网接入服务选型与 APK 封装另行评估。[本地验收与截图](../openspec/changes/archive/2026-12-07-add-mobile-web-chat/acceptance.md) · [手机访问指南](user-guide/mobile-web.md)

**聊天面板与群信息（2026-12-07 已在 Windows 开发版实现、验收并归档）。** 接续文件预览，分别记住会话栏、群信息栏和文件预览的拖动宽度，统一深色滚动条。群信息按「群工作路径、群公告、成员」排列，加号打开成员配置窗口。建群共用说明作为初始公告，保存后的下一次网关请求或 Codex turn 使用当前值，覆盖在册成员、新成员和群主路由。保留创建时的实例快照，当前公告在每轮调用时生效。[开发版截图与验收](../openspec/changes/archive/2026-12-07-refine-chat-panels-and-group-announcements/acceptance.md) · [OpenSpec 提案](../openspec/changes/archive/2026-12-07-refine-chat-panels-and-group-announcements/proposal.md)

**聊天引用与文件预览（2026-12-07 开发版已验收、已归档）。** 优先改善群聊简报和工件交付的阅读体验。单聊与群聊共用短引用样式，有标题时显示标题，裸网址显示域名，本地文件显示文件名。点击网页来源打开浏览器，点击本地文本、代码、Markdown 或 HTML 时在聊天右侧预览。自包含 HTML 报告可运行内嵌 JavaScript，直接操作图表和筛选条件。验收覆盖含长网址和中文路径的无图群消息、文中插图及交互报告。[OpenSpec 提案](../openspec/changes/archive/2026-12-07-add-chat-reference-preview/proposal.md)

**混合群换任群主与成员工具动态（2026-12-06 已在 Windows 开发版验收）。** 网关和 Codex 共用群聊工具摘要，结果返回时更新原行，成员页可展开命令和结果。同一三人群已验证网关派工、已发言的 Codex 升任后首次派工，以及换回后 Codex 接续原题。一般漏交卷的进度提示与线程丢失后的恢复体验留待后续评估。[验收记录与截图](../openspec/changes/archive/2026-12-06-show-group-member-tool-activity/acceptance.md)

系统提示词分层、技能、斜杠命令与 MCP 是彼此独立的能力候选，不是句柄化、子 agent 或多 agent 消息的前置。具体待办见 `TODO.md`；确定要做时分别单独立项。群聊已实现并归档（见下文 GUI web 化节）；管理 CLI 已交付，见下条。

- **Agent 友好 CLI（2026-11-28 explore 定方向，用户拍板记录）**：暂不做应用内自持管家，改为给应用全部操作补一套 agent 友好 CLI，让外部 agent（如 DSH）当管家——接 provider、建模板、开对话、派任务拿结论都走它。形态是**薄 JSON-RPC 客户端**（WebSocket `/ws`），复用无头核心已有的 34 个管理 RPC（`kCoreRpcMethodNames`）：generic `call` + `methods` 发现，不写逐方法子命令（JSON 是模型的母语，flag 翻译层是幻觉面，且新增 RPC 自动可用）；JSON 进出 + 退出码、长参数走 stdin、端口解析复用 `resolveCorePort`、核心不在报可归因错误（v1 不自动拉起，生命周期归桌面壳）。关键事实（已核代码）：`agent.send` 的响应本来就阻塞到整轮结束、返回 `{status, finalText, error, metering}`，「任务 → 结论」形状协议层已在，CLI 不需要事件订阅（`--follow` 观察通道留后续）；`config.save` 是全量替换语义（缺省的现存 provider 视为删除），外部管家必须 get→合并→save。**为什么独立且便宜**：前置 `web-core-shim` 已归档，操作层零新增；核心 Dart→TS 迁移（④）时 WS 协议不变，薄客户端不受影响；MCP 管理形状等 `add-mcp-client` 落定后 generic call 自动暴露、CLI 零改动。**与既有决策的关系**：不推翻「子 agent 不需要 CLI」（那条指进程内子 agent；本 CLI 的消费者是外部 agent），但反转「CLI 不列待办」——现在有了具体消费者。应用内管家是暂缓不是否决：操作层同一份，将来想要随时可加。待办见 `TODO.md` 对应条目。

  **2026-12-06 已交付。** 管理 CLI 已在开发版完成独立模板创建、修改、派生、读稿试跑和混合群派工验收。Windows 仓库入口为 `scripts/aliasagent.cmd`。[命令和可执行示例](user-guide/agent-management-cli.md)

  **模板工具库（2026-12-06 已在开发版验收）。** 桌面模板页和管理 CLI 共用按职能分组的工具目录，新建 Codex 模板默认略去重叠的应用工具。网关与本地 Codex 已分别完成中文样稿读取。后续可推进 agent 自助注册 MCP，扩充可用工具来源。[验收记录与截图](../openspec/changes/archive/2026-12-06-add-template-tool-library/acceptance.md)

- **角色卡、提示词库与按需组群（2026-12-06，第一阶段已提案）。** 接续模板工具库，让用户、应用内 Agent 和外部管理 CLI 能按场景查找角色卡与提示词片段，为单聊或某位群成员组装并预览指令。开发协作与桌面跑团作为两条验收路径。模板编辑弹窗已有独立待办。[第一阶段 OpenSpec 提案](../openspec/changes/add-scenario-prompt-library/proposal.md)

  **第一阶段，按场景复用，按接收者组装。** 角色卡记录长期职责、典型交付和所需能力，提示词片段记录可复用的工作方法或规则。各运行环境用自己的 SQLite 保存 Markdown 正文与版本，按名称、用途和标签查摘要，按需取全文。默认只查当前场景，跨场景复用须显式选择共享条目。具体项目或战役再限定本次会话的共用说明与成员专属资料。单聊和每位群成员保存实际采用的版本、顺序与正文。待真实检索出现明显漏项时，再评估向量索引。

  **第二阶段候选，用群组模板描述协作并按需建群。** 群组模板记录共用约定、必需与可选身份、各自需要的能力及默认群主。建群草案列明每个位置可复用的模板、交付物及能力缺口。缺合适的可执行模板时可派生或新建，缺角色卡时可一并起草。应用草案时绑定共享工作目录、创建成员实例，并用实际成员 ID 任命群主。创建中断后应可继续，避免重复群或模板。

  **验收看每位成员收到什么。** 开发群中，群主与用户讨论并修订工件，执行者收到分工和交付规则，群主身份由运行时任命。跑团群中，城主收到剧情底稿，玩家收到公开设定和自己的角色背景，NPC 收到自己的行动动机。两场战役可使用同一张城主卡，各自的剧情留在本场。第二阶段再验收按需补建执行者或验收员并一次建群。全局及项目提示词文件的自动加载另有待办。[相关待办](../TODO.md)

- **技能（已定方向，2026-11-06 用户拍板）**：加载技能全文由一个专门工具承担——不给 `read_file` 开工作区边界例外，也不把技能文件放进工作区来绕开工具；首版只做全局安装的技能目录，不做工作区一级的技能。目录注入与按需加载在 `TODO.md` 对应条目。
- **落地状态（2026-11-11）**：技能机制、每轮热刷新、创建简则、斜杠触发均已归档（`add-skill-mechanism` / `refresh-skill-catalog-each-turn` / `add-slash-commands`）；技能名 Tab 补全已实现并归档（`slash-command-completion`，2026-11-12，提交 `3e5ec1c`）。

- **GUI 改造（2026-11-16 用户拍板：直接 web 化，路线 A 取消）**：背景——同类项目（DSH=纯 web、Magpie=Wails v3+WebView2、Cherry Studio/Chatbox/Jan/Claude Desktop=Electron/Tauri）几乎清一色 web 技术栈，图的是 Markdown/流式渲染生态与现成设计组件；AliasAgent 的 Flutter 自绘路线缺少可抄作业，观感债在累积（反馈台账 F-002 卡片折叠、F-003/004 滚动，均记于 `Docs/feedback.md`）。**路线 C（唯一路线）：UI 层 web 化**——Dart 业务层（Agent/压缩/技能/spill/配置/DB，全部 live 实测资产）抽成无头进程加 WebSocket/JSON-RPC shim，C++ sidecar 仍由该进程 FFI 加载，界面用 web 技术栈重写（Tauri 壳或直接内嵌浏览器窗口）；周级战略工程、独立多 change 项目、逐屏灰度迁移；架构先例=DSH（核心+web GUI）。**F-002~F-004 并入 C 的新界面需求，不在旧 Flutter 界面修**（2026-11-16 用户选定）。历史：2026-11-11 explore 曾定「A（Flutter 内立设计系统）先、C 后」，2026-11-16 用户反转——原话「既然web化是目标，就没有A的必要吧」，A 不再单独立项。
- **阶段顺序（2026-11-18 登记，2026-11-22 更新，条目在 `TODO.md` 的 GUI web 化节）**：① `web-ui-core-shim`（无头核心 + RPC + 静态服务 + 最小验证页）——先做，因为它把「无头核心能否复用全部业务 / RPC 通道 / web 渲染」这条架构先验证掉，后续屏才敢往上堆；② 完整聊天屏 change（F-002~F-004、虚拟滚动、分页落地）——必须在 ① 之后，屏幕要复用已验证的通道与事件契约；③ `agent-group-chat`（群聊/聊天组：单一共享原文 + 逐成员视图投影 + 逐视图压缩 + 成员定制覆盖层）——排在聊天屏与管理界面之后，复用已验证的通道/事件契约/管理屏；**规模优化（`Agent.restore`/`_history` 内存边界）并入 ③ 当前置任务**——N 成员视图才是内存压力的真实触发器，用真实群跑测出压力再定边界（原「排在完整屏之后」的理由在此落地）；④ 核心 Dart→TS 迁移 change（终态 C++ + TS）——最后，等界面与 RPC 契约稳定后再迁；C++ sidecar 恒留。**进度（2026-11-22）**：① 已归档（`fd9f340`）；② 已归档（`2f57b43`）；② 与 ③ 之间插入的管理界面 change `web-management-ui`（会话管理/图片+占用环/provider/模板/首启向导，2026-11-22 用户拍板三阶段合一）已归档（`f396feb`）——web 端可独立完成首启与全部管理；③ `agent-group-chat` 已归档（2026-11-22，66/66 + 主循环复核：全量 +1039、四变异红证据、真核心视觉 design_audit 0/86、live 真模型隐私隔离；用户拍板群聊方向：共享对话记录作公开上下文、各成员工具/思考仅自己与用户可见、单一原文 + 可见性剔除 + 主客体解析的视图口径、逐成员视图为压缩对象）——自动编排（@mention/主持人/并行）留待后续；③ 的延伸 `group-reactive-mode`（群聊自发反应）已归档（2026-11-23，34/34 + 主循环复核：全量 +1171、七变异红证据、live 真模型沉默率 80%/57% + all_passed 自然收敛 + @乙 重试后 replied）——用户实测推动四处根本修订：用户发送永不拒绝（吸收式执行器，台账#28）、结构化 group_react PASS 取代文本哨兵（台账#29）、缺调用纠正重试、默认沉默提示词；每组轮数上限可配置；③ 的口吻精修 `group-member-identity` 已归档（2026-11-23，15/15 + 主循环复核：全量 +1177、live 丙先讲甲乙评真笑话无编造）——用户实测推动六处提示词定制：身份锚第一人称视角、群成员名单每轮现读、不替别人发言、名点识别、禁自我署名、评价对象未出现等待不编造；自动编排（任务先后依赖）留后续；③ 的界面微信化 `group-chat-layout` 已归档（2026-11-24，43/43 + 主循环复核：web 115+20+39、flutter 1192、真核心老群重启后反应正常、隔离核心 reactions 脚本 exit 0 + 成员视图视觉验收；提交 `0132c5f`）——会话列表常驻 + 群聊会话化 + 成员右置 + `[群聊 | 成员视图]` 双标签 + 窄屏抽屉；返工修复单聊加载错误出口 / 群加载代次入口 / 重载保留已加载内容 / 抽屉跨断点 / main 地标 / 群上下文跨核心重启存活 / `group.chain` 失败可归因。③ 的观感精修 `chat-bubbles-avatars` 已立项（2026-11-24，用户确认 SVG 样式稿「看起来还行」）——头像（模板 + 用户，默认 GitHub 式 identicon 哈希图案 + 可选上传覆盖）+ 聊天气泡（用户靠右 / 成员靠左带头像名字，单聊群聊一致）+ 右侧成员卡片重设计（头像 + 工作状态徽标 + 占用环只画环悬停看详情 + 齿轮 ⚙ 收纳模板/工具/提示词/思考/移除，隐藏工具长列表）；**插在 `group-chat-layout` 之后、④ 之前**——复用已稳定的群聊界面与 RPC 契约，纯界面 + 少量头像数据字段，不动投影/压缩/调度。③ 的桌面交付 `windows-desktop-shell` 已归档（2026-11-24 用户拍板方向 B 立项，2026-11-25 归档，43/43 任务含 6.1a–e 返工，`openspec/changes/archive/2026-11-25-windows-desktop-shell`）——Windows 桌面壳：WebView2 独立窗口 + 系统托盘后台运行（关窗隐藏到托盘、托盘菜单重开/退出停核心）+ 固定端口 + 核心子进程管理 + 单实例 + 就绪探测，解决「每次开界面都要助手手动开网页」的痛点；壳技术选型（C# WinForms+WebView2+NotifyIcon / Node+TS / PowerShell+.NET 程序集）由 propose 权衡项目 C+++TS 终态与工具链成本后定；**插在 `chat-bubbles-avatars` 之后、④ 之前**——复用已稳定的 web 界面与核心 RPC，是路线 C「Tauri 壳或内嵌浏览器窗口」里先落地的轻量原生壳（Tauri 正式壳留后续；主 spec `desktop-shell` 新建，`web-core-shim` / `desktop-build` delta 已同步，`openspec validate --specs` 66 → 67）。④ 未开始。 spawn_subagent 保持一次性委托形态不变，群聊是其持久化对等泛化，两形态并存。
- **进度（2026-11-28，两个 web 界面 / 核心契约 change 归档，条目在 `TODO.md` 的 GUI web 化节）**：① `global-settings-menu` 已归档（2026-11-25 立项，15/15，`openspec/changes/archive/2026-11-28-global-settings-menu`）——把 web 管理入口从单聊头部两个小按钮收归**左栏底部全局设置菜单**（恰好两项：Provider 配置 / 模板配置，复用既有 `ProvidersPage` / `TemplatesPage` 与 `App.panel`），群视图与空选中都可达；**插在 `web-management-ui` 之后、`windows-desktop-shell` 之前**——它只改管理入口的宿主位置与形态，前置是管理页已存在（没有 `ProvidersPage` / `TemplatesPage` 就没有可复用的两项），而入口搬家牵动 e2e 与两份文档守卫锚点，先在壳之前收口可避免壳侧文档再跟着改一遍。② `custom-workspace` 已归档（2026-11-27 立项，47/47 含 12.1~12.13 返工，`openspec/changes/archive/2026-11-28-custom-workspace`）——工作路径变成单聊 / 群可见可切：`sessions.workspace`（v11→v12 只加列）+ `session.setWorkspace` / `group.setWorkspace` / `workspace.listDirs` + 每轮系统提示注入当前工作区 + 群切换传播到成员 + web 单聊头部 / 群右栏顶部两处入口（应用内文件夹选择框、可编辑地址栏、固定 70dvh 高、「此电脑」可跨盘）；**插在桌面壳之后、④ Dart→TS 迁移之前**——它复用已稳定的 web 界面与核心 RPC，不引入新的界面范式；而 `sessions.workspace` 与三个工作路径 RPC 是核心契约的一部分，必须在 ④ 把核心迁到 TS 前定稿，否则迁移要连带改一遍契约。两者都只动 web / Dart 层，C++ sidecar 未改；主 spec 已同步（`web-management-ui` / `web-chat-screen` / `session-persistence` / `web-core-shim` / `agent-group-chat` / `agent-runtime` / `user-documentation`），`openspec validate --specs` 67 → 67 passed；④ 仍未开始。

## 四、明确不做

| 不做 | 原因 |
|---|---|
| 文件快照 + 一键回退 | 用户否决：只是 git 的补充、用得少、静默回退会让模型上下文变成假的（台账第 24 条） |
| 命令审批 / 沙箱 / 危险命令拦截 | 用户否决：明确要零审批的全权限运行（台账第 25 条，`CLAUDE.md` 已写成立场） |
| 向量检索 / RAG | 这个项目里"找代码"靠名字与结构就够，语义相似度是次要的；符号索引更划算 |

## 五、维护规则

- 阶段推进时，先改 `TODO.md` 里对应条目的勾选，再回来更新本节的"状态"行；
- 新阶段插入时说明它**插在谁之前、为什么**；
- 本文件不写具体任务（那些在 change 的 `tasks.md` 里）。
