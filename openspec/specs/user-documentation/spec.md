# user-documentation Specification

## Purpose
Give a reader who has not read the code a way to use every feature the application exposes: what the feature is, where it lives in the UI, how to operate it, what it costs or requires, what the user sees when it fails, and what it cannot do. Two rules keep those documents from rotting: `README.md` indexes every usage document under `Docs/user-guide/` (and the index and the directory agree in both directions), and the names the documents use — configuration keys of `~/.aliasagent/config.json`, tool names — must exist in the product code. Both directions are checked by `test/unit/user_docs_test`; whether a sentence describes the behaviour accurately is not machine-checkable and stays a review duty.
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

`Docs/user-guide/` SHALL 有一份 `mcp.md`，用中文写给没读过代码的人：这个功能是什么（模型能调用外部 MCP 服务端的工具）、在哪里配置（`~/.aliasagent/config.json` 的 `mcp` 块，**不是**界面里的某个页面）、怎么配（stdio 与 Streamable HTTP 两种写法的完整示例）、怎么确认它生效（工具名带 `mcp__<服务器>__` 前缀、聊天里的工具卡片、`mcp.status`）、失败时看到什么（启动日志里点名服务器与原因、调用失败时的可归因错误文案）、以及已知限制。`README.md` 的功能文档索引 SHALL 链接该文件（索引与目录双向一致，既有守卫 `test/unit/user_docs_test` 核对）。

`Docs/user-guide/configuration.md` SHALL 写出 `mcp` 块的完整键表（`servers`、`command`、`args`、`env`、`cwd`、`url`、`headers`、`enabled`、`connect_timeout_ms`、`tool_call_timeout_ms`、`shutdown_timeout_ms`），含每项的默认值与范围，并给出一段可直接照抄的 JSON 示例。这些键 SHALL 与产品代码的配置解析路径双向一致：文档里当成配置键写出的每个键都必须能在 `rust/core-host/src/native/store/config.rs` / `rust/core-host/src/native/mcp.rs` 里找到，代码解析的每个键也必须在文档里出现（该文件因此 SHALL 被加进守卫的配置解析路径清单）。

文档 MUST NOT 声称一份固定的 MCP 工具清单（工具名是运行时从服务端发现的），MUST NOT 把 MCP 工具写进「本地工具」名单，MUST NOT 声称存在 MCP 管理界面；SHALL 说明 MCP 工具是**自动追加**的、不能（也不需要）写进模板的工具清单——写了会被当成未知工具报错。已知限制 SHALL 明确写出：MCP 工具由外部程序执行、工作区边界对它们无效、**没有沙箱也没有审批提示且不可撤销**；不支持 HTTP+SSE（`2024-11-05`）旧传输、不支持 MRTR（需要客户端输入的工具会直接失败）、不支持 resources / prompts / 订阅、不注入服务端 `instructions`；外部改动 `config.json` 需要重启应用/核心才生效；工具结果本版不做截断（超大结果会整段进入上下文）；旧版本应用保存配置会丢掉 `mcp` 块，升级/降级前应备份配置。

#### Scenario: 文档存在且被索引

- **WHEN** 读 `README.md` 的功能文档索引与 `Docs/user-guide/` 目录
- **THEN** `mcp.md` 存在且被索引链接，反向也没有指向不存在文件的条目（既有守卫的双向一致断言全绿）

#### Scenario: 配置键双向一致

- **WHEN** 跑 `test/unit/user_docs_test`
- **THEN** `mcp` 块的每个键都出现在 `configuration.md` 的 JSON 示例里，且文档里出现的这些键都能在产品代码的配置解析路径里找到；代码解析了而文档没写的键 SHALL 让该用例失败

#### Scenario: 不声称固定工具清单与管理界面

- **WHEN** 通读 `mcp.md`
- **THEN** 它把工具名描述成运行时发现（`mcp__<服务器>__<工具>` 形状），MUST NOT 列出任何具体的 MCP 工具名并当成产品自带工具，MUST NOT 描述一个并不存在的 MCP 管理页面

#### Scenario: 失败症状与已知限制写清

- **WHEN** 检查 `mcp.md` 的失败与限制段落
- **THEN** 其中写明「启动日志点名服务器与原因」「调用失败时可归因错误」「没有沙箱 / 没有审批 / 不可撤销」与 §「已知限制」列出的各项（HTTP+SSE、MRTR、resources/prompts、instructions、重启生效、不截断、旧版本丢块）

### Requirement: 浏览器 headless 与按需小窗的用户文档

`Docs/user-guide/tools-browser.md` SHALL 用中文写给没读过代码的人，并随本 change 更新到 headless 现状：浏览器工具默认**全隐 headless**（不再产生用户可见的 OS 窗口），模型代用户调用（用户不直接调工具）；可见性是**可选**的——点 `browser_*` 工具卡上的「看页面」入口开**应用内浮动面板**看当前页截图，关掉浮窗停拉、浏览器后台继续，浮窗只看不操作（不接管/不输入）。文档 SHALL 写清：入口在哪里（浏览器工具卡上）、怎么开/关浮窗、截图配置键、失败时看到什么（浮窗里的可归因错误态、浏览器栈不可用时的可读错误）、以及已知限制。

`Docs/user-guide/configuration.md` SHALL 写出截图配置键表（`browser.screenshot.quality` / `browser.screenshot.max_width` / `browser.screenshot.interval_ms`），含每项**默认值与合法范围**（quality 范围 1–100，JPEG 平台硬限；max_width/interval_ms 范围由 spike 实测定并写明出处），并给一段可照抄的 JSON 示例。这些键 SHALL 与产品代码配置解析路径双向一致：文档当成配置键写出的每个键都能在代码解析路径里找到，代码解析的每个键也在文档里出现（守卫 `test/unit/user_docs_test` 核对）。

文档 MUST NOT 再声称浏览器默认是用户可见的 headed 外置窗口（那已不是现状）；MUST NOT 声称浮窗能接管或向页面输入；SHALL 如实写出 headless 的已知限制（如某些站点 headless 下反爬行为可能不同、浮窗是轮询预览非实时帧、**截图只截视口（`full_page=False`，折叠线以下不截、非全页）**、不做 screencast/常驻指示器/OS 小窗）。`README.md` 的功能文档索引 SHALL 仍链接 `tools-browser.md`（索引与目录双向一致，既有守卫核对）。

#### Scenario: 文档更新到 headless 且被索引
- **WHEN** 读 `Docs/user-guide/tools-browser.md` 与 `README.md` 索引
- **THEN** 文档把浏览器描述成默认全隐 headless、可见性靠工具卡「看页面」入口开应用内浮窗，MUST NOT 声称默认 headed 可见窗口；`tools-browser.md` 仍被索引链接，双向一致断言全绿

#### Scenario: 截图配置键双向一致
- **WHEN** 跑 `test/unit/user_docs_test`
- **THEN** `browser.screenshot.*` 每个键都出现在 `configuration.md` 的键表/示例里，且文档里这些键都能在产品代码配置解析路径里找到；代码解析了而文档没写的键 SHALL 让该用例失败

#### Scenario: 浮窗操作与限制写清
- **WHEN** 通读 `tools-browser.md` 的浮窗与限制段落
- **THEN** 写明入口在浏览器工具卡、开/关浮窗的行为（关浮窗停拉但浏览器继续）、只看不操作，以及已知限制（headless 反爬差异、轮询预览非实时、**只截视口非全页**、不做接管/screencast/OS 小窗）

### Requirement: 核心健康监控的配置与排障文档

`Docs/user-guide/configuration.md` SHALL 登记 `core.health.*` 与 `core.debug_hooks` 全部键（默认值/范围/出处，清单见 `core-health-monitoring` 的「健康监控配置键」要求），与代码解析路径双向一致（既有守卫 `CoreHealthDocumentationTests` 核对）。

排障指南 SHALL 说明界面卡住的现象、自动检测与尝试恢复的区别、关闭自动重启的方法、重复故障、重启失败及可用托盘操作。服务恢复后请到对应对话确认任务。说明事件包和日志的路径、内容、采集失败与隐私边界，dump 仅留本机。通知和操作应与壳一致。

#### Scenario: 配置键双向一致

- **WHEN** 跑 `CoreHealthDocumentationTests`
- **THEN** `core.health.*` / `core.debug_hooks` 每个键都在 configuration.md 键表与代码解析路径双向存在

#### Scenario: 假死排障条目可操作

- **WHEN** 通读 troubleshooting.md 的「核心假死」条目
- **THEN** 读者能区分四种恢复结果、该去哪里确认回复、如何手动重启、如何在本地查找诊断和保护敏感信息

#### Scenario: 诚实边界写明

- **WHEN** 检查该条目的覆盖范围说明
- **THEN** 明确写出整机断电/蓝屏/OS 杀进程不在覆盖范围，MUST NOT 暗示「任何崩溃都能自动定位」

### Requirement: 群聊并行模式的用户文档

`Docs/user-guide/group-chat.md` SHALL 随本 change 更新：① 组设置区新增「允许多名成员同时处理任务」开关（在哪、默认状态——新建组默认开、旧组升级后默认关需手动开）；② 并行与串行的行为差异（已认领的独立工作可并行，发言和认领仍串行；同伴回复在成员下一次起跑时才看到，不插入正在进行的回复——用用户能懂的话写清 catch-up）；③ 预算语义（反应轮数上限在并行下只停新反应、不打断正在跑的长任务）；④ 失败隔离（一个成员失败不影响其他人）；⑤ 已知限制如实写出：`run_command` 不做跨成员排队（两名成员同时跑命令是并发的，写文件请优先用 write_file/edit_file，它们会排队）、并行下成员看不到同伴"正在输入"的内容、并发模型请求更多（上游压力与 token 速率）。文档 MUST NOT 承诺轮中实时可见同伴回复。守卫：文档写的开关名与界面文案 grep 一致（能失败）。

#### Scenario: 文档与界面一致

- **WHEN** 对照 `group-chat.md` 与组设置区实际文案
- **THEN** 「允许多名成员同时处理任务」开关名、默认状态、已知限制（run_command 不排队）在文档与代码/界面文案一致，守卫测试通过

#### Scenario: catch-up 语义说人话

- **WHEN** 通读文档的并行行为差异段
- **THEN** 读者能回答：独立工作能否并行（可以）、同伴刚发的回复我什么时候看到（下一轮起跑时）、上限到了正在跑的任务会不会被打断（不会）

### Requirement: 群主与发言路由的用户文档

群聊指南 SHALL 说明统一会话、创建、转让群主、升级修复和主持人循环，并覆盖以下内容。

① 每个可运行群有一名群主。一个人时自动当群主，直接响应。只有群主能发布工作或批准提议，群主也须跨步骤自领。普通问答不必建任务。

② 说明建群时指定首位成员，成员卡上通过「设为群主」转让，链运行中禁用，禁止直接移除群主。旧空群添加首位成员，旧多人群缺主时从在册成员中选择。说明入群历史、群公告和工作区共享范围。

③ **行为差异（主持人循环）**：多人群开启自发反应时无关成员不再对每条消息起跑；**群主每一轮都可以自己发言**（它和普通成员一样，每轮决定说不说；它的回复与「安排谁接话」是**同一轮**里的一个结构化决定）；**它安排谁接话**（`members`，有序；可以空）；**它把自己写进名单不会生效**——说不说只由它自己的回复决定；被 `@` 点名的成员仍必应（仅首个反应轮；群主被 `@` 也必应）；点名 / 定向不经过群主轮；**没有在途执行、其他必答或未恢复失败时，空数组 + 群主不发言 = 无人需要回应，链自然收敛**（群头不展示空名单结论，用户可从该问题的过程详情查看分派与工作记录）。

④ **Wave（等代表说完再总结）**：群主点名后，**群主自己的下一轮**等这一波被点名的成员都到达终态（成功发言、沉默、失败、取消都算完）才开始；**成员之间不互相等待**（并行照旧）；中途新消息不会打断这一波；`@` 其他成员立即起跑、不等这一波。

⑤ **成本**：群主这一轮是它作为成员的一次**正常反应**，**占**该组的「反应轮数上限」（并行每启动一名成员计 1、串行每轮计 1——群主轮同样计 1；不再有「群主判断不占轮数」的豁免）；群主无限点名会被轮数上限截停（在途跑完）。代价：群主轮吃它**自己的上下文窗口**，长群聊里比别的成员增长快，由既有成员级压缩兜底。

⑥ 群主执行异常不触发全员反应，保留失败步骤和可查询的终止原因。区分执行错误与群主决定，明确未关闭工作不影响收尾。

⑦ **记忆与阅读**。群主按自己的成员身份和可见历史参与。转让职责不会交换成员记忆。更新模板或覆盖设置时，工具上下文和外部线程可能重建，已有提示快照按原绑定保留，不将重建描述为清空持久摘要。群聊阅读方式不改变成员看到的消息，阅读摘要不会成为成员记忆。

⑧ **危险区守卫（用户可见的副作用）**：思考模式下，如果你看到的历史里有「不带思考的 assistant 行」落在最后一条 user 之后（典型是旧版本留下的错误行 / 旧决策行 / 并行时序里的自己的公开回复），产品会在**发送请求时**把它们改写成一条用户注记（「（系统注：这是你刚才的公开发言，原样保留）」+ 原文）——**数据库与界面显示不变**，只是这次请求合法化；每条改写会在核心日志里留一行（点名 seq 与原因）。

⑨ 说明主持质量受模型影响，派工与认领必须使用正式工作工具，公开承诺无法代替授权。说明一次认领持续负责，群主完成或撤回、负责人主动放弃的区别。

文档 MUST NOT 再保留 v1 的「幕后路由、预算豁免、私有决策记忆、只读近期公开行」叙事。守卫：「群主」相关界面文案与代码 grep 一致（能失败）。

#### Scenario: 文档与界面一致

- **WHEN** 对照 `group-chat.md` 与成员卡/组设置区实际文案
- **THEN** 「设为群主」「群主」徽标和路由文案与实际界面一致，不再引导用户清空群主

#### Scenario: 概念说人话

- **WHEN** 通读文档的群主节
- **THEN** 读者能说明谁能主持和发布任务、如何转让、点名和等待成员、怎样处理未交付工作及如何修复旧群

#### Scenario: 文档不再声称旧口径

- **WHEN** 在 `Docs/user-guide/group-chat.md` 里搜「私有决策行」「幕后调用」「不占」「最近 5 条」「最近几条公开行」
- **THEN** 一处都搜不到；群主节改用「主持人循环 / 等代表说完 / 占反应轮数上限 / 公开时间线是记忆」描述；守卫测试对这条断言能失败

### Requirement: 外部 harness agent 的用户文档

指南 SHALL 说明独立 CODEX_HOME 的首次登录、同环境复用、旧线程核对和归档边界。用户指南 SHALL 同时覆盖 Codex 和 Antigravity 的安装、配置、权限、单聊与群聊使用、限制与恢复。

#### Scenario: 首次阅读接入指南
- **WHEN** 用户查看两种外部执行方式
- **THEN** `Docs/user-guide/` SHALL 提供 `external-harness-agent.md`，用中文写给没读过代码的人，覆盖：① 这是什么（把外部 agent harness 当成一种**特殊 provider**：用 Codex provider 建普通模板；它在自己的进程里跑、带自己的工具与上下文；支持 Codex 和 Antigravity；Claude Code 明确不支持；Gemini CLI 后续）；② 在哪里配置（Providers 页的「类型」选择 Codex，或 `~/.aliasagent/config.json` 的 `providers.<名字>.kind = "codex"`；模板仍按 provider 名字引用）；③ 前置条件（本机有 Codex CLI 并完成登录；CLI 不一定在 PATH——应用按自动发现链探测 PATH → MSIX 商店包 → npm 全局 → 版本管理器，逐个 `--version` 验证；MSIX 的安装路径随商店更新变化，文档 MUST NOT 写死版本路径；可在 **Codex provider 条目**的 `command` 显式指定）；④ 怎么创建与使用（先在 Providers 页建 Codex provider，再用它建模板；模型/思考强度在模板编辑器里从 Codex 模型目录下拉选择；单聊、群聊、@mention、群主路由、串/并行都照常；执行中的每个外部成员独占进程）；⑤ 行为与成本（Codex 自带工具、自带压缩；本产品不画占用环、不做层级压缩；进程数与成员数同阶；token 计量来自 Codex 返回的 usage，该版本提供时才有）；⑥ 沉默/发言怎么表达（`group_react` 结构化 PASS，不是文本 `[PASS]`）；⑦ 失败时看到什么（命令发现链全部落空、模型发现两路都失败退回自由文本、握手失败、登录失效、非 git 工作区、thread 丢失恢复、turn 失败的可归因文案）；⑧ 已知限制。

#### Scenario: 判断风险与恢复范围
- **WHEN** 用户核对执行成本、工作区影响与失败恢复
- **THEN** 已知限制 SHALL 如实写出：外部 harness **自带**的工具由外部程序执行（经 MCP 桥转发的应用工具仍由本产品 sidecar 执行）、工作区边界对自带工具无效、Codex 单聊没有沙箱也没有审批提示且操作可能不可撤销，群聊受正式工作授权约束，Antigravity 单聊应注明实际权限与外部策略；不转发图片附件（界面提示「图片未发送」）；turn 失败后下一轮可能重复投递同一批公开行；thread 丢失后更早的 native 历史不可恢复；仅保存模板不重建实例不会热更新运行中的外部成员；每个执行中的外部成员独占相应运行器进程，执行结束回收（内存/句柄成本随成员数增长）；MCP 令牌走 loopback、本机其它进程若拿到令牌可冒充该成员；Codex 版本/协议变化可能导致适配失败；`model/list` 依赖登录/网络，失败时会回退 `<当前数据根>/codex/models_cache.json`，两者都失败只能手填模型。文档 SHALL 写明外部成员**可担任群主**、可经桥使用模板勾选的全部应用工具（2026-12-05 用户裁定），MUST NOT 再出现「外部成员暂不能担任群主」「工具对 Codex provider 不适用」的旧口径。文档 MUST NOT 声称支持 Claude Code、MUST NOT 声称本产品对外部成员做压缩或画占用环、MUST NOT 发明「最近 N 条」历史窗口、MUST NOT 再写模板级 `kind` 或 `external_harness` 顶层块。

#### Scenario: 查找外部目标配置示例
- **WHEN** 用户查找字段和默认值
- **THEN** `Docs/user-guide/configuration.md` SHALL 写出 **provider 条目**的 `kind` / `command` / `startup_timeout_ms` / `shutdown_timeout_ms` 键表（`kind` 在 `providers.<名>` 下，缺省 = HTTP；两种外部类型使用后三个键；含含义、缺省值与范围）和一段可照抄的 JSON 示例；Codex 的 `command` 说明 SHALL 与自动发现链一致（显式优先、缺省按 PATH → MSIX → npm → 版本管理器探测、每个候选 `--version` 验证、MSIX 路径每次现解析）；这些键 SHALL 与 当前 Rust 核心配置 的解析路径双向一致（代码解析了而文档没写 ⇒ 守卫失败；文档当成配置键写而代码没有 ⇒ 守卫失败）。

#### Scenario: 从管理和群聊指南进入
- **WHEN** 查找模板或群成员的外部目标说明
- **THEN** `README.md` 的功能文档索引 SHALL 链接 `external-harness-agent.md`（索引与目录双向一致）；`Docs/user-guide/group-chat.md` SHALL 增加外部成员一节（模板引用 Codex provider、如何参与反应/mention/路由、无占用环、成员视图外部占位），`Docs/user-guide/agent-templates.md` 与 `Docs/user-guide/web-management.md` SHALL 说明 Providers 页的 Codex 类型、模板编辑器的 provider 驱动模型/档位下拉与条件字段（MUST NOT 再写「种类」下拉）。

#### Scenario: 文档存在且被索引

- **WHEN** 读 `README.md` 的功能文档索引与 `Docs/user-guide/` 目录
- **THEN** `external-harness-agent.md` 存在且被索引链接，反向没有指向不存在文件的条目（既有 `test/unit/user_docs_test` 双向一致断言全绿）

#### Scenario: 配置键双向一致

- **WHEN** 跑 `test/unit/user_docs_test`
- **THEN** provider 条目的 `kind` / `command` / `startup_timeout_ms` / `shutdown_timeout_ms` 都在 `configuration.md` 的 JSON 示例/键表里，且都能在 `rust/core-host/src/native/store/config.rs` 的解析路径找到；代码解析了而文档没写的键 SHALL 让该用例失败

#### Scenario: 不声称未实现的能力

- **WHEN** 通读 `external-harness-agent.md`
- **THEN** 它写明支持 Codex 和 Antigravity、Claude Code 不支持、Gemini 后续；MUST NOT 描述 Claude Code 适配器、MUST NOT 描述本产品对外部成员做压缩或画环、MUST NOT 写模板级 `kind` 或 `external_harness` 块

#### Scenario: 失败症状与限制可操作

- **WHEN** 检查文档的失败与限制段落
- **THEN** 读者能回答：发现链找不到 CLI 时看到什么、怎么在 Codex provider 条目上配 `command`、模型发现两路都失败时看到什么、登录失效看到什么、非 git 工作区看到什么、thread 丢失后什么可恢复什么不可恢复、为什么成员卡没有占用环、turn 失败后为什么会重复看到公开行

#### Scenario: 只有桌面版的用户开始使用
- **WHEN** 用户按指南从 Antigravity App 环境配置 CLI
- **THEN** 可查到官方 CLI 获取方式、发现顺序、登录与验证、内置与已登记示例、目录回退、账号和额度边界、原生历史恢复范围、取消、权限风险及换任与认领流程。明确不能接管 App 旧会话，不披露令牌或承诺未经验证的能力

### Requirement: User guides document structured command spill behavior, UTF-8 spill continuation, and group Markdown tables
`Docs/user-guide/tools-command.md`, `Docs/user-guide/tools-file.md`, and `Docs/user-guide/group-chat.md` SHALL document omitted empty spill references and structured `os_error`/`os_error_message` launch diagnostics, `read_spill` `next_offset`/`nearest_valid_offset` continuation, batch `edit_file` overlap `pairs` reporting, and GFM table / single-linebreak rendering in group chat.

#### Scenario: User guide matches implemented fields and UI behavior
- **WHEN** the user-documentation consistency check verifies `tools-command.md`, `tools-file.md`, and `group-chat.md`
- **THEN** the documented field names (`os_error`, `os_error_message`, `next_offset`, `nearest_valid_offset`, `pairs`) and table/linebreak rendering behavior match the implemented C++/Web code

### Requirement: User guides document dev role presets and post-claim tool unlock handoff
`Docs/user-guide/agent-templates.md`, `Docs/user-guide/group-chat.md`, and `README.md` SHALL document the `dev-owner`, `dev-coder`, and `dev-reviewer` `rolePresets` in `template.list` and the `unlockedTools` field returned when claiming group work.

#### Scenario: Documentation matches implemented preset names and claim result field
- **WHEN** documentation verification inspects `agent-templates.md` and `group-chat.md`
- **THEN** the documented `rolePresets` (`dev-owner`, `dev-coder`, `dev-reviewer`) and `unlockedTools` field match `templates.rs` and `work.rs`

### Requirement: User documentation covers the external coding-agent dev workflow
`Docs/user-guide/external-dev-workflow.md` and `Docs/user-guide/agent-management-cli.md` SHALL document registering a caller identity, opening a dev group via `aliasagent dev-group`, delegating coding and code-review work (including `--text-file` / `--text -`, dual-ID `wait`, read-only `status`, and `--auto-start-background`), and reading structured delivery summaries through the pure CLI interface; `README.md` SHALL link to `Docs/user-guide/external-dev-workflow.md` in the feature guide index. These user guides MUST NOT document a removed `aliasagent mcp-server` subcommand or `aliasagent_dev_group_*` / `aliasagent_participant_*` MCP server tools, while preserving `Docs/user-guide/mcp.md` (AliasAgent acting as an MCP client) unchanged.

#### Scenario: External dev workflow guide matches pure CLI subcommands and omits removed `mcp-server`
- **WHEN** documentation checks inspect `Docs/user-guide/external-dev-workflow.md`, `Docs/user-guide/agent-management-cli.md`, and `README.md`
- **THEN** every documented `dev-group` and `participant` subcommand matches `aliasagent --help` and `rust/core-host/src/bin/aliasagent/`, no `aliasagent mcp-server` configuration or tool list remains, and `Docs/user-guide/mcp.md` remains indexed and intact

### Requirement: 用户文档覆盖多外部 Agent 独立建群隔离、策略授权与软归档恢复

`Docs/user-guide/external-dev-workflow.md`、`Docs/user-guide/agent-management-cli.md`、`Docs/user-guide/group-chat.md` 与 `Docs/user-guide/web-core-shim.md` SHALL 使用纯 CLI 口径说明：`caller.policy.set` 显式授权（建群权、归档自建群权、工作区与模板白名单、活跃自建群上限）、纯 CLI `aliasagent participant templates` / `create` / `archive` 隔离协作流、方案 A 软归档保留无损历史及 Web/CLI 恢复（`group.restore`）方式，并明确已知边界（外部调用者不能物理删除群、不能归档运行中或含未归档子群的群、撤销后恢复不自动复权）。

#### Scenario: 文档与纯 CLI 入口及 RPC 目录双向一致
- **WHEN** 核对 `external-dev-workflow.md`、`agent-management-cli.md`、`group-chat.md` 与 `web-core-shim.md`
- **THEN** 新增 RPC（`caller.policy.set`、`group.archive`、`group.restore`）与受限 CLI 动作（`participant templates` / `create` / `archive`）全部与实现、`methods.json` 及 `aliasagent --help` 一致，且通过 `python scripts/check_native_sources.py`

### Requirement: 用户文档覆盖五层提示词加载、群级数据库片段组装与气泡卡片用法

用户指南与核心方法文档 SHALL 同步说明五层系统提示词加载顺序与优先级（L0 `{dataRoot}/AGENTS.md`、L1 仓根至工作区 `AGENTS.md`/`CLAUDE.md` 与 Codex / Antigravity（ACP）外部执行器去重及既有线程复用边界、L2 群共享片段、L3 模板/成员快照与群公告、L4 不可覆盖协议层）、按窗口比例截断说明、Web 卡片网格与气泡框组装操作（含 `Docs/user-guide/web-management.md`），以及纯 CLI `prompt.layers.inspect` / `dev-group open --group-fragment` / `workspace.show`（`promptLibrary`）用法与 `web-core-shim.md` 新方法登记。

#### Scenario: 文档可按代码核对新方法与分层规则

- **WHEN** 运行仓库文档与原生源检查脚本核对 `Docs/user-guide/`
- **THEN** `web-core-shim.md` 包含 `prompt.layers.inspect` 条目，且群聊、管理界面、CLI 与外部协作文档准确描述五层规则、群级片段组装与卡片气泡界面，无过时 `mcp-server` 引用。

### Requirement: 用户文档覆盖运行中成员重试观察与单成员跳过出口

用户指南与核心方法文档 SHALL 更新说明群聊运行中自动纠正/重试次数与耗时的查看方式、本机 UI 与纯 CLI `group.step.skip` 的单成员跳过语义（含不设硬重试上限、不连坐并发成员、退回独占未完正式工作、移动端仅可观察不提供跳过按钮），并在 `Docs/user-guide/web-core-shim.md` 补齐 `group.step.skip` 条目、在 `Docs/user-guide/agent-management-cli.md` 补充 `dev-group status` `runningSteps` 字段说明，同时同步清理 `Docs/known-bugs.md` 中对应已解决项。

#### Scenario: 核心方法文档与群聊/CLI 指南同步 `group.step.skip`

- **WHEN** 检查 `Docs/user-guide/{web-core-shim.md,group-chat.md,external-dev-workflow.md,agent-management-cli.md}`
- **THEN** 四份文档均准确记录 `group.step.skip` 与 `runningSteps` 字段及适用范围，并通过 `check_native_sources.py` 检查。

