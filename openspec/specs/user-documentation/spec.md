# user-documentation Specification

## Purpose
Give a reader who has not read the code a way to use every feature the application exposes: what the feature is, where it lives in the UI, how to operate it, what it costs or requires, what the user sees when it fails, and what it cannot do. Two rules keep those documents from rotting: `README.md` indexes every usage document under `Docs/user-guide/` (and the index and the directory agree in both directions), and the names the documents use — configuration keys of `~/.aliasagent/config.json`, tool names — must exist in the product code. Both directions are checked by `test/unit/user_docs_test.dart`; whether a sentence describes the behaviour accurately is not machine-checkable and stays a review duty.
## Requirements
### Requirement: User-facing documentation exists for every user-facing feature

The repository SHALL provide, for every feature a user of the application can reach (the conversation UI, the real-context view, context compaction, the file tools, the web tools, the browser tools, the command tool, per-session / per-group workspaces, configuration, and common trouble symptoms), a usage document under `Docs/user-guide/<feature>.md` written in Chinese for someone who has not read the code. Each such document SHALL cover: what the feature is, where it is used, how to operate it, the parameters or configuration it takes, what the user sees when it fails, and its known limits. No usage document SHALL describe behaviour the code does not have.

#### Scenario: Every user-facing feature has a usage document

- **WHEN** the set of features reachable in the application is compared against the documents under `Docs/user-guide/`
- **THEN** each feature SHALL have exactly one document, and the document SHALL cover the six items listed above (what it is, where, how, parameters, failure symptoms, limits)

#### Scenario: Tools are documented as model-invoked, not user-clicked

- **WHEN** a usage document describes a tool the model calls (`read_file`, `write_file`, `edit_file`, `list_dir`, `glob_file`, `grep_file`, `get_current_time`, `web_search`, `web_fetch`, `browser_navigate`, `browser_click`, `browser_type`, `browser_snapshot`, `run_command`)
- **THEN** the document SHALL state, before describing the tool, that the model invokes it on the user's behalf and the user does not call it directly

#### Scenario: The file tools' workspace boundary is stated

- **WHEN** a usage document describes a file tool
- **THEN** it SHALL state that paths are resolved inside the workspace, that the workspace is **the user's home directory by default**, that a single chat or a group may switch its workspace to another existing directory, and that a path outside the current workspace is refused with an error rather than silently accepted. It MUST NOT state that the workspace is always the home directory (that is no longer true once a session or group has switched).

#### Scenario: The workspace switch and its browser limit are documented

- **WHEN** a usage document describes how to see or switch the workspace
- **THEN** it SHALL state where the control is for a single chat (near the session title) and for a group (the top of the group's right column / member drawer), that the switch opens an **in-app folder picker** (subfolder list, up / breadcrumb, "select this folder", cancel) backed by the core's `workspace.listDirs`; the user browses and **picks** a directory, and the picker also has an editable path address bar that stays in sync with the shown folder (a typed path is validated by `workspace.listDirs`; an invalid one is reported in place and does not navigate), what error appears when the chosen directory is refused (inside the picker, which stays open), that the picker height is fixed at about 70% of the viewport so it does not jump when navigating, and that this is not the OS folder dialog because the browser cannot hand a local absolute path to the page

#### Scenario: The command tool's real effects are stated

- **WHEN** a usage document describes `run_command`
- **THEN** it SHALL state that the command really runs on this machine with the user's own permissions, that it can modify files under the workspace, that it is not sandboxed, and that a running command cannot be approved or undone after the fact; the workspace MUST NOT be described as a sandbox or a permission boundary for commands

### Requirement: The README indexes the usage documents

`README.md` SHALL contain a section that lists every usage document with a one-line description of what its feature does and a link to it, so that a reader can reach any feature's documentation from the repository entry point.

#### Scenario: The index and the directory agree in both directions

- **WHEN** `README.md` and the contents of `Docs/user-guide/` are compared
- **THEN** every document file SHALL be linked from the README index, and every file linked from the README index SHALL exist — a document present in the directory but absent from the index, or an index entry pointing at a missing file, SHALL be a failure

### Requirement: Names used in the documentation are checkable against the code

Configuration keys and tool names that appear in the usage documents SHALL be verifiable against the product code, so that a document cannot describe a key or a tool that does not exist.

#### Scenario: Configuration keys exist in the parsing path

- **WHEN** a usage document mentions a key of `~/.aliasagent/config.json` (for example `api_key`, `base_url`, `provider`, `model`, `system_prompt`, `tools`, `max_context_tokens`, `thinking_effort`, `standing_requirements`, `compaction_threshold_percent`, `command_timeout_ms`, `command_max_timeout_ms`, `command_max_output_chars`, `command_output_full_chars`)
- **THEN** that key SHALL be found in the product code's configuration parsing path (`AgentTypeConfig` / `ProviderConfig` / `ConfigService`), and a key that cannot be found there SHALL be a failure

#### Scenario: Tool names exist in the registered tool list

- **WHEN** a usage document names a tool
- **THEN** that name SHALL be found in the tool definitions the application registers, and a name that cannot be found there SHALL be a failure

### Requirement: MCP 接入的用户文档

`Docs/user-guide/` SHALL 有一份 `mcp.md`，用中文写给没读过代码的人：这个功能是什么（模型能调用外部 MCP 服务端的工具）、在哪里配置（`~/.aliasagent/config.json` 的 `mcp` 块，**不是**界面里的某个页面）、怎么配（stdio 与 Streamable HTTP 两种写法的完整示例）、怎么确认它生效（工具名带 `mcp__<服务器>__` 前缀、聊天里的工具卡片、`mcp.status`）、失败时看到什么（启动日志里点名服务器与原因、调用失败时的可归因错误文案）、以及已知限制。`README.md` 的功能文档索引 SHALL 链接该文件（索引与目录双向一致，既有守卫 `test/unit/user_docs_test.dart` 核对）。

`Docs/user-guide/configuration.md` SHALL 写出 `mcp` 块的完整键表（`servers`、`command`、`args`、`env`、`cwd`、`url`、`headers`、`enabled`、`connect_timeout_ms`、`tool_call_timeout_ms`、`shutdown_timeout_ms`），含每项的默认值与范围，并给出一段可直接照抄的 JSON 示例。这些键 SHALL 与产品代码的配置解析路径双向一致：文档里当成配置键写出的每个键都必须能在 `lib/models/mcp_config.dart` / `lib/models/app_config.dart` 里找到，代码解析的每个键也必须在文档里出现（该文件因此 SHALL 被加进守卫的配置解析路径清单）。

文档 MUST NOT 声称一份固定的 MCP 工具清单（工具名是运行时从服务端发现的），MUST NOT 把 MCP 工具写进「本地工具」名单，MUST NOT 声称存在 MCP 管理界面；SHALL 说明 MCP 工具是**自动追加**的、不能（也不需要）写进模板的工具清单——写了会被当成未知工具报错。已知限制 SHALL 明确写出：MCP 工具由外部程序执行、工作区边界对它们无效、**没有沙箱也没有审批提示且不可撤销**；不支持 HTTP+SSE（`2024-11-05`）旧传输、不支持 MRTR（需要客户端输入的工具会直接失败）、不支持 resources / prompts / 订阅、不注入服务端 `instructions`；外部改动 `config.json` 需要重启应用/核心才生效；工具结果本版不做截断（超大结果会整段进入上下文）；旧版本应用保存配置会丢掉 `mcp` 块，升级/降级前应备份配置。

#### Scenario: 文档存在且被索引

- **WHEN** 读 `README.md` 的功能文档索引与 `Docs/user-guide/` 目录
- **THEN** `mcp.md` 存在且被索引链接，反向也没有指向不存在文件的条目（既有守卫的双向一致断言全绿）

#### Scenario: 配置键双向一致

- **WHEN** 跑 `test/unit/user_docs_test.dart`
- **THEN** `mcp` 块的每个键都出现在 `configuration.md` 的 JSON 示例里，且文档里出现的这些键都能在产品代码的配置解析路径里找到；代码解析了而文档没写的键 SHALL 让该用例失败

#### Scenario: 不声称固定工具清单与管理界面

- **WHEN** 通读 `mcp.md`
- **THEN** 它把工具名描述成运行时发现（`mcp__<服务器>__<工具>` 形状），MUST NOT 列出任何具体的 MCP 工具名并当成产品自带工具，MUST NOT 描述一个并不存在的 MCP 管理页面

#### Scenario: 失败症状与已知限制写清

- **WHEN** 检查 `mcp.md` 的失败与限制段落
- **THEN** 其中写明「启动日志点名服务器与原因」「调用失败时可归因错误」「没有沙箱 / 没有审批 / 不可撤销」与 §「已知限制」列出的各项（HTTP+SSE、MRTR、resources/prompts、instructions、重启生效、不截断、旧版本丢块）

### Requirement: 浏览器 headless 与按需小窗的用户文档

`Docs/user-guide/tools-browser.md` SHALL 用中文写给没读过代码的人，并随本 change 更新到 headless 现状：浏览器工具默认**全隐 headless**（不再产生用户可见的 OS 窗口），模型代用户调用（用户不直接调工具）；可见性是**可选**的——点 `browser_*` 工具卡上的「看页面」入口开**应用内浮动面板**看当前页截图，关掉浮窗停拉、浏览器后台继续，浮窗只看不操作（不接管/不输入）。文档 SHALL 写清：入口在哪里（浏览器工具卡上）、怎么开/关浮窗、截图配置键、失败时看到什么（浮窗里的可归因错误态、浏览器栈不可用时的可读错误）、以及已知限制。

`Docs/user-guide/configuration.md` SHALL 写出截图配置键表（`browser.screenshot.quality` / `browser.screenshot.max_width` / `browser.screenshot.interval_ms`），含每项**默认值与合法范围**（quality 范围 1–100，JPEG 平台硬限；max_width/interval_ms 范围由 spike 实测定并写明出处），并给一段可照抄的 JSON 示例。这些键 SHALL 与产品代码配置解析路径双向一致：文档当成配置键写出的每个键都能在代码解析路径里找到，代码解析的每个键也在文档里出现（守卫 `test/unit/user_docs_test.dart` 核对）。

文档 MUST NOT 再声称浏览器默认是用户可见的 headed 外置窗口（那已不是现状）；MUST NOT 声称浮窗能接管或向页面输入；SHALL 如实写出 headless 的已知限制（如某些站点 headless 下反爬行为可能不同、浮窗是轮询预览非实时帧、**截图只截视口（`full_page=False`，折叠线以下不截、非全页）**、不做 screencast/常驻指示器/OS 小窗）。`README.md` 的功能文档索引 SHALL 仍链接 `tools-browser.md`（索引与目录双向一致，既有守卫核对）。

#### Scenario: 文档更新到 headless 且被索引
- **WHEN** 读 `Docs/user-guide/tools-browser.md` 与 `README.md` 索引
- **THEN** 文档把浏览器描述成默认全隐 headless、可见性靠工具卡「看页面」入口开应用内浮窗，MUST NOT 声称默认 headed 可见窗口；`tools-browser.md` 仍被索引链接，双向一致断言全绿

#### Scenario: 截图配置键双向一致
- **WHEN** 跑 `test/unit/user_docs_test.dart`
- **THEN** `browser.screenshot.*` 每个键都出现在 `configuration.md` 的键表/示例里，且文档里这些键都能在产品代码配置解析路径里找到；代码解析了而文档没写的键 SHALL 让该用例失败

#### Scenario: 浮窗操作与限制写清
- **WHEN** 通读 `tools-browser.md` 的浮窗与限制段落
- **THEN** 写明入口在浏览器工具卡、开/关浮窗的行为（关浮窗停拉但浏览器继续）、只看不操作，以及已知限制（headless 反爬差异、轮询预览非实时、**只截视口非全页**、不做接管/screencast/OS 小窗）

### Requirement: 核心健康监控的配置与排障文档

`Docs/user-guide/configuration.md` SHALL 登记 `core.health.*` 与 `core.debug_hooks` 全部键（默认值/范围/出处，清单见 `core-health-monitoring` 的「健康监控配置键」要求），与代码解析路径双向一致（既有守卫 `test/unit/user_docs_test.dart` 核对）。

`Docs/user-guide/troubleshooting.md` SHALL 新增「核心假死 / 无响应」条目，写给没读过代码的人：① 现象（界面转圈/发不出消息/页面不更新，但应用没退出）；② 系统会**自动**发现并在约半分钟内自动恢复（恢复前已把现场抓进事件包），用户**不需要**做任何操作；③ 事件包在哪（`~/.aliasagent/logs/incidents/<时间戳>/`）、里面有什么（incident.json 判定与信号、stacks.txt 或 dump、快照）、反馈问题时把哪个目录发给维护者；④ dump 含进程内存（可能有密钥）的敏感性提示——只发给可信维护者；⑤ 自动恢复可用 `core.health.auto_restart=false` 关闭（关闭后假死只抓证据 + 托盘提示，需手动重启核心）；⑥ cooldown 内第二次假死不会自动重启（防循环），此时按托盘提示显式重启；⑦ 诚实边界：整机断电/蓝屏/操作系统杀进程不在应用内监控覆盖范围。托盘气泡与日志里关于自动恢复的文案 SHALL 与文档描述一致。

#### Scenario: 配置键双向一致

- **WHEN** 跑 `test/unit/user_docs_test.dart`
- **THEN** `core.health.*` / `core.debug_hooks` 每个键都在 configuration.md 键表与代码解析路径双向存在

#### Scenario: 假死排障条目可操作

- **WHEN** 通读 troubleshooting.md 的「核心假死」条目
- **THEN** 读者能回答：会不会自动恢复（会，约半分钟）、要不要自己操作（不要）、事件包在哪、发给谁、dump 敏感性、怎么关掉自动恢复；且描述与壳的实际行为（气泡文案、恢复动作、cooldown 退化）一致

#### Scenario: 诚实边界写明

- **WHEN** 检查该条目的覆盖范围说明
- **THEN** 明确写出整机断电/蓝屏/OS 杀进程不在覆盖范围，MUST NOT 暗示「任何崩溃都能自动定位」

### Requirement: 群聊并行模式的用户文档

`Docs/user-guide/group-chat.md` SHALL 随本 change 更新：① 组设置区新增「并行反应」开关（在哪、默认状态——新建组默认开、旧组升级后默认关需手动开）；② 并行与串行的行为差异（成员空闲即起跑、慢成员不挡别人；同伴回复在成员下一次起跑时才看到，不插入正在进行的回复——用用户能懂的话写清 catch-up）；③ 预算语义（反应轮数上限在并行下只停新反应、不打断正在跑的长任务）；④ 失败隔离（一个成员失败不影响其他人）；⑤ 已知限制如实写出：`run_command` 不做跨成员排队（两名成员同时跑命令是并发的，写文件请优先用 write_file/edit_file，它们会排队）、并行下成员看不到同伴"正在输入"的内容、并发模型请求更多（上游压力与 token 速率）。文档 MUST NOT 承诺轮中实时可见同伴回复。守卫：文档写的开关名与界面文案 grep 一致（能失败）。

#### Scenario: 文档与界面一致

- **WHEN** 对照 `group-chat.md` 与组设置区实际文案
- **THEN** 「并行反应」开关名、默认状态、已知限制（run_command 不排队）在文档与代码/界面文案一致，守卫测试通过

#### Scenario: catch-up 语义说人话

- **WHEN** 通读文档的并行行为差异段
- **THEN** 读者能回答：慢成员会不会挡别人（不会）、同伴刚发的回复我什么时候看到（下一轮起跑时）、上限到了正在跑的任务会不会被打断（不会）

### Requirement: 群主与发言路由的用户文档

`Docs/user-guide/group-chat.md` 的群主章节 SHALL 随本 change 按**主持人循环（合并轮 + wave）**重写（change `persistent-group-owner`，2026-12-03 重新设计），覆盖：

① **群主是什么**：一名普通成员 + 编排职责；指定即开启发言路由，取消即关闭；任何未移除成员都可担任；不设群主 = 现状（全员可反应）。

② **怎么指定 / 取消**：成员卡齿轮面板里的入口、「群主」徽标、组设置区显示当前群主；链运行中入口禁用（既有 busy 口径）。

③ **行为差异（主持人循环）**：有群主后无关成员不再对每条消息起跑；**群主每一轮都可以自己发言**（它和普通成员一样，每轮决定说不说；它的回复与「安排谁接话」是**同一轮**里的一个结构化决定）；**它安排谁接话**（`members`，有序；可以空）；**它把自己写进名单不会生效**——说不说只由它自己的回复决定；被 `@` 点名的成员仍必应（仅首个反应轮；群主被 `@` 也必应）；点名 / 定向不经过群主轮；**空数组 + 群主不发言 = 无人需要回应，链自然收敛**（界面显示「群主路由：无人需要回应」）。

④ **Wave（等代表说完再总结）**：群主点名后，**群主自己的下一轮**等这一波被点名的成员都到达终态（成功发言、沉默、失败、取消都算完）才开始；**成员之间不互相等待**（并行照旧）；中途新消息不会打断这一波；`@` 其他成员立即起跑、不等这一波。

⑤ **成本**：群主这一轮是它作为成员的一次**正常反应**，**占**该组的「反应轮数上限」（并行每启动一名成员计 1、串行每轮计 1——群主轮同样计 1；不再有「群主判断不占轮数」的豁免）；群主无限点名会被轮数上限截停（在途跑完）。代价：群主轮吃它**自己的上下文窗口**，长群聊里比别的成员增长快，由既有成员级压缩兜底。

⑥ **失败静默（不降级、不告警）**：群主的**外部失败**（API / provider 错误 / 群主实例不可用 / 悬空群主）⇒ 该触发**本轮零接话**，**不降级为全员可反应**；群主步骤只在 `group.chain` 的 `steps` 里记 `failed`（`error` 点名原因），**不产生 `routingDecisions`**，界面「群主路由」保持上一个状态；不写公开错误行、不加告警条、链不 `failed`（`completed` + `stopReason = no_members`），下一条触发照常再试。文档 SHALL 说明，参数错误或纯文本漏交卷共享四次自动纠正机会，继续失败时停止请求并显示成员、原因、已用次数以及重试或结束的操作。普通工具可能已经执行，重试只处理该步骤。用户取消单独记录。

⑦ **记忆**：群主没有单独的「私有决策行」；它的记忆就是**它下一轮在视图里看到谁接话了**（谁在它点名后说了什么）。换群主模板 / 改覆盖层会**重建实例**，实例上下文（含压缩摘要）随之丢失，下一条链从空实例上下文按新配置开始；历史公开行仍在。

⑧ **危险区守卫（用户可见的副作用）**：思考模式下，如果你看到的历史里有「不带思考的 assistant 行」落在最后一条 user 之后（典型是旧版本留下的错误行 / 旧决策行 / 并行时序里的自己的公开回复），产品会在**发送请求时**把它们改写成一条用户注记（「（系统注：这是你刚才的公开发言，原样保留）」+ 原文）——**数据库与界面显示不变**，只是这次请求合法化；每条改写会在核心日志里留一行（点名 seq 与原因）。

⑨ **已知限制**：编排质量 = 群主模型质量；可能漏点但 mention 保底；群主只看得到自己那份视图（看不到他人私有行）；**并行组里群主自己在说话时，它自己的下一轮要等这一波代表说完**（不打断在途成员）；v1 只做「谁回应」不做任务分解；群主可能话多（说与不说由它自己决定）。

文档 MUST NOT 再保留 v1 的「幕后路由、预算豁免、私有决策记忆、只读近期公开行」叙事。守卫：「群主」相关界面文案与代码 grep 一致（能失败）。

#### Scenario: 文档与界面一致

- **WHEN** 对照 `group-chat.md` 与成员卡/组设置区实际文案
- **THEN** 「设为群主」「取消群主」「群主」徽标、「群主路由：…」等文案在文档与代码/界面一致，守卫测试通过

#### Scenario: 概念说人话

- **WHEN** 通读文档的群主节
- **THEN** 读者能回答：群主是谁（一名普通成员）；它干什么（每轮决定自己说不说 + 安排谁接话）；它自己在群里说话吗（会，每一轮都可以）；它怎么安排（名单有序，可以空；写自己不算）；它什么时候总结（等它点名的人说完）；点名谁一定回（被 `@` 的人）；没有群主会怎样（全员反应）；失败会怎样（本轮零接话、静默失败、不降级全员、下一条触发再试）

#### Scenario: 文档不再声称旧口径

- **WHEN** 在 `Docs/user-guide/group-chat.md` 里搜「私有决策行」「幕后调用」「不占」「最近 5 条」「最近几条公开行」
- **THEN** 一处都搜不到；群主节改用「主持人循环 / 等代表说完 / 占反应轮数上限 / 公开时间线是记忆」描述；守卫测试对这条断言能失败

### Requirement: 外部 harness agent 的用户文档

`Docs/user-guide/` SHALL 提供 `external-harness-agent.md`，用中文写给没读过代码的人，覆盖：① 这是什么（把外部 agent harness 当成一种**特殊 provider**：用 Codex provider 建普通模板；它在自己的进程里跑、带自己的工具与上下文；本版只有 Codex；Claude Code 明确不支持；Gemini CLI 后续）；② 在哪里配置（Providers 页的「类型」选择 Codex，或 `~/.aliasagent/config.json` 的 `providers.<名字>.kind = "codex"`；模板仍按 provider 名字引用）；③ 前置条件（本机有 Codex CLI 并完成登录；CLI 不一定在 PATH——应用按自动发现链探测 PATH → MSIX 商店包 → npm 全局 → 版本管理器，逐个 `--version` 验证；MSIX 的安装路径随商店更新变化，文档 MUST NOT 写死版本路径；可在 **Codex provider 条目**的 `command` 显式指定）；④ 怎么创建与使用（先在 Providers 页建 Codex provider，再用它建模板；模型/思考强度在模板编辑器里从 Codex 模型目录下拉选择；单聊、群聊、@mention、群主路由、串/并行都照常；每个外部成员一个进程）；⑤ 行为与成本（Codex 自带工具、自带压缩；本产品不画占用环、不做层级压缩；进程数与成员数同阶；token 计量来自 Codex 返回的 usage，该版本提供时才有）；⑥ 沉默/发言怎么表达（`group_react` 结构化 PASS，不是文本 `[PASS]`）；⑦ 失败时看到什么（命令发现链全部落空、模型发现两路都失败退回自由文本、握手失败、登录失效、非 git 工作区、thread 丢失恢复、turn 失败的可归因文案）；⑧ 已知限制。

已知限制 SHALL 如实写出：外部 harness **自带**的工具由外部程序执行（经 MCP 桥转发的应用工具仍由本产品 sidecar 执行）、工作区边界对自带工具无效、**没有沙箱也没有审批提示且不可撤销**；不转发图片附件（界面提示「图片未发送」）；turn 失败后下一轮可能重复投递同一批公开行；thread 丢失后更早的 native 历史不可恢复；仅保存模板不重建实例不会热更新运行中的外部成员；每个外部成员一个 Codex 进程（内存/句柄成本随成员数增长）；MCP 令牌走 loopback、本机其它进程若拿到令牌可冒充该成员；Codex 版本/协议变化可能导致适配失败；`model/list` 依赖登录/网络，失败时会回退 `~/.codex/models_cache.json`，两者都失败只能手填模型。文档 SHALL 写明外部成员**可担任群主**、可经桥使用模板勾选的全部应用工具（2026-12-05 用户裁定），MUST NOT 再出现「外部成员暂不能担任群主」「工具对 Codex provider 不适用」的旧口径。文档 MUST NOT 声称支持 Claude Code、MUST NOT 声称本产品对外部成员做压缩或画占用环、MUST NOT 发明「最近 N 条」历史窗口、MUST NOT 再写模板级 `kind` 或 `external_harness` 顶层块。

`Docs/user-guide/configuration.md` SHALL 写出 **provider 条目**的 `kind` / `command` / `startup_timeout_ms` / `shutdown_timeout_ms` 键表（`kind` 在 `providers.<名>` 下，缺省 = HTTP；Codex 型才用后三个键；含含义、缺省值与范围）和一段可照抄的 JSON 示例；`command` 的说明 SHALL 与自动发现链一致（显式优先、缺省按 PATH → MSIX → npm → 版本管理器探测、每个候选 `--version` 验证、MSIX 路径每次现解析）；这些键 SHALL 与 `lib/models/provider_config.dart` / `lib/models/app_config.dart` 的解析路径双向一致（代码解析了而文档没写 ⇒ 守卫失败；文档当成配置键写而代码没有 ⇒ 守卫失败）。

`README.md` 的功能文档索引 SHALL 链接 `external-harness-agent.md`（索引与目录双向一致）；`Docs/user-guide/group-chat.md` SHALL 增加外部成员一节（模板引用 Codex provider、如何参与反应/mention/路由、无占用环、成员视图外部占位），`Docs/user-guide/agent-templates.md` 与 `Docs/user-guide/web-management.md` SHALL 说明 Providers 页的 Codex 类型、模板编辑器的 provider 驱动模型/档位下拉与条件字段（MUST NOT 再写「种类」下拉）。

#### Scenario: 文档存在且被索引

- **WHEN** 读 `README.md` 的功能文档索引与 `Docs/user-guide/` 目录
- **THEN** `external-harness-agent.md` 存在且被索引链接，反向没有指向不存在文件的条目（既有 `test/unit/user_docs_test.dart` 双向一致断言全绿）

#### Scenario: 配置键双向一致

- **WHEN** 跑 `test/unit/user_docs_test.dart`
- **THEN** provider 条目的 `kind` / `command` / `startup_timeout_ms` / `shutdown_timeout_ms` 都在 `configuration.md` 的 JSON 示例/键表里，且都能在 `lib/models/provider_config.dart` / `lib/models/app_config.dart` 的解析路径找到；代码解析了而文档没写的键 SHALL 让该用例失败

#### Scenario: 不声称未实现的能力

- **WHEN** 通读 `external-harness-agent.md`
- **THEN** 它写明本版只有 Codex、Claude Code 不支持、Gemini 后续；MUST NOT 描述 Claude Code 适配器、MUST NOT 描述本产品对外部成员做压缩或画环、MUST NOT 写模板级 `kind` 或 `external_harness` 块

#### Scenario: 失败症状与限制可操作

- **WHEN** 检查文档的失败与限制段落
- **THEN** 读者能回答：发现链找不到 CLI 时看到什么、怎么在 Codex provider 条目上配 `command`、模型发现两路都失败时看到什么、登录失效看到什么、非 git 工作区看到什么、thread 丢失后什么可恢复什么不可恢复、为什么成员卡没有占用环、turn 失败后为什么会重复看到公开行
