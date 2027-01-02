# external-harness-agent Specification

## Purpose

用户可用内置或已登记的外部执行目标创建普通模板，无需增加模板字段。已登记的目标通过 `providers.<名字>.kind` 区分 Codex（`codex`）和 Antigravity（`antigravity`）。外部执行器在独立进程中管理原生会话历史与压缩，成员沿用现有的群聊路由、工作区和任务授权。

Codex 使用 App Server 协议，Antigravity 通过 ACP 使用其账号可用的模型，包括可用的 Gemini 模型。Gemini CLI 仅预留适配器接口，当前不接入 Gemini CLI 或 Claude Code。

**外部成员与内置成员权限完全对齐（2026-12-05 用户裁定）**：模板勾选的全部应用工具经 MCP 桥真实暴露（与内置同一 `ToolCatalog` 与勾选语义），外部成员可担任群主（群主合并轮经 runner 执行、`group_route` 经桥交卷）。本能力 MUST NOT 出现「外部成员暂不能担任群主」「工具对 Codex provider 不适用」或「v1 只能……」之类的旧口径——那是助手自造的缩水，用户已否决并记入 `Docs/rejected-approaches.md`。
## Requirements
### Requirement: Codex provider 与适配器边界

系统 SHALL 只有一条通用外部执行路径，每家 harness 一个薄适配器；适配器边界 SHALL 覆盖启动/停止、开 thread / 续 thread、跑一轮并流式回调、取消、能力与限制。支持 Codex 和 Antigravity；Gemini CLI MUST NOT 在本能力内实现（只保留同一适配器接口）；Claude Code MUST NOT 提供适配器或半成品 stub。

#### Scenario: 按目标选择执行协议和人格
- **WHEN** 加载一个指向已登记或内置目标的模板
- **THEN** `providers.<名字>.kind` SHALL 是可选字符串：缺席、空串或 `null` 时该 provider 是 **HTTP provider**，其 `api_key` / `base_url` / 目录探测与既有行为 MUST 逐字不变；`kind = "codex"` 时该 provider 是**外部 Codex harness provider**；`kind = "antigravity"` 使用官方 Antigravity CLI 的 ACP 路径；其它非空 `kind` 值 SHALL 被可归因拒绝并列出当前支持的类型，MUST NOT 被静默当作 HTTP provider。**模板侧零新字段**：`agent_types.<名字>.provider` SHALL 引用已配置的 provider 或内置执行方式 `@local/codex`、`@local/antigravity`。选择任一本地目标时 SHALL 复用 CLI 自动发现，允许 `model` 为空并在创建线程、恢复和发送时省略模型覆盖。模型探测与模板保存 SHALL 保持 `providers` 中的用户条目不变；对 Codex，模板的 `model` SHALL 作为 Codex 的模型选择，`thinking_effort` SHALL 作为 Codex 的 effort（档位集合遵守 Codex 模型规范，见 `provider-model-discovery`；MUST NOT 再套本产品五档白名单），`system_prompt` SHALL 作为人格，`avatar_path` SHALL 只影响界面。

#### Scenario: Codex 模板桥接与配置兼容
- **WHEN** 载入 Codex 配置并创建实例
- **THEN** Codex provider 下模板的 `tools` 与内置成员**同语义**（2026-12-05 用户裁定）：勾选的工具经下方 MCP 桥真实暴露给外部进程，未勾选的不暴露；`input_modalities` / `max_context_tokens` / `compaction_threshold_percent` / `compaction_wait_threshold_percent` MUST NOT 影响执行（这些是内置管线概念，由外部 harness 自管上下文）；这些不适用的键若存在 SHALL 原样保留在配置中，并在实例创建时打一行日志点名「对 Codex provider 不适用」，MUST NOT 静默删除用户配置。Codex provider 的 `api_key` / `base_url` MUST NOT 被要求；`kind` 的合法性 SHALL 在 provider 保存 / 候选预检 / 实例创建三处一致校验；`AppConfig` 解析 MUST NOT 因未知 `kind` 让应用启动失败。

#### Scenario: Codex 发现与超时生效
- **WHEN** 解析 Codex 运行器的命令和超时选项
- **THEN** Codex provider 的进程发现与超时 SHALL 是 **provider 条目字段**：`providers.<名字>.command`（字符串；显式配置优先，缺省/`codex` 走自动发现链：PATH → MSIX 商店包（`Get-AppxPackage -Name OpenAI.Codex` 或 `C:\Program Files\WindowsApps\OpenAI.Codex_*` 前缀匹配 → `<InstallLocation>\app\resources\codex.exe`，**每次启动现解析，MUST NOT 写死版本路径**）→ npm 全局 → 版本管理器 shim（volta / fnm / scoop）；每个候选 SHALL 跑 `--version` 验证可用才采纳，全部落空 SHALL 给可归因错误并列出该 provider 名、试过的位置与结果）、`startup_timeout_ms`（整数，缺省 60000，范围 1000..600000）、`shutdown_timeout_ms`（整数，缺省 5000，范围 100..60000）。后两者的缺省与范围**复用** MCP 连接/关闭超时常量（`rust/core-host/src/native/store/config.rs` / `rust/core-host/src/native/mcp.rs`），不另编数字。配置结构不拒绝多个 Codex provider 条目，但语义按单个 Codex provider 走（见 `agent-config` 的 Provider definition）；每个条目的 `command` 各自解析；非法值 SHALL 回落缺省并逐键打一行日志；三键 SHALL 写回该 provider 的配置并登记进 `Docs/user-guide/configuration.md` 的键表。进程启动 SHALL 允许使用 `-c, --config <key=value>`（本机 help 已核实 app-server 接受 dotted path）作为备选注入面。

#### Scenario: 旧 HTTP provider 无 kind 逐字不变

- **WHEN** 一份既有配置的所有 provider 都没有 `kind` 键
- **THEN** 全部 provider 按 HTTP 加载，`api_key` / `base_url` / 目录探测与行为与本能力引入前逐字一致，`toJson` 不新增 `kind` 键

#### Scenario: Codex provider 不需要 api_key/base_url

- **WHEN** 用户保存 `{"kind":"codex","command":"...","startup_timeout_ms":60000}` 的 provider，没有 `api_key` / `base_url`
- **THEN** provider 保存成功；配置里该条目没有 `api_key` / `base_url`，`kind` / `command` / 超时原样写回；引用它的模板才需要提供 `provider`

#### Scenario: 模板引用 Codex provider 时 provider 仍必填

- **WHEN** 用户保存一个 `model` 非空、`provider` 为空或未提供的模板
- **THEN** 模板保存/创建被拒绝并指出 provider 必填；MUST NOT 因为系统里存在 Codex provider 就允许模板省略 provider

#### Scenario: 未知 provider kind 可归因拒绝

- **WHEN** 用户把 provider 的 `kind` 写成 `"gemini"`（本版未实现）或 `"claude-code"`
- **THEN** provider 保存/候选预检被拒绝，错误文本点名该值并列出当前支持的类型（`codex`、`antigravity`），MUST NOT 落成 HTTP provider、MUST NOT 崩溃

#### Scenario: Codex provider 下不适用的模板键保留且可见

- **WHEN** 一个引用 Codex provider 的模板同时带着 `tools`、`max_context_tokens` 与压缩阈值
- **THEN** 这些键仍在配置里原样保留；创建实例时日志只点名窗口与压缩参数不适用，勾选的工具按模板进入应用桥

#### Scenario: provider 配置键有缺省与范围

- **WHEN** 某个 Codex provider 的 `startup_timeout_ms` 写成 0 或字符串
- **THEN** 生效值回落 60000，日志点名该 provider、键与原始值；`configuration.md` 的键表能查到该键、缺省与范围

#### Scenario: provider 显式 command 优先

- **WHEN** 某个 Codex provider 显式写了 `command`（例如一个可用的绝对路径）
- **THEN** 发现链 MUST NOT 覆盖它；启动使用该路径，且仍以 `--version` 成功作为可用判据

#### Scenario: 缺省 command 走发现链并逐个验证

- **WHEN** 某个 Codex provider 没有显式 `command`（或为 `codex`），PATH 上没有 codex，但本机存在 MSIX 商店包
- **THEN** 发现链按 PATH → MSIX（`Get-AppxPackage` / `WindowsApps\OpenAI.Codex_*` → `<InstallLocation>\app\resources\codex.exe`）→ npm → 版本管理器的顺序探测；只有 `--version` 成功的候选被采纳；全部落空时错误列出该 provider 名、试过的位置与结果，MUST NOT 回落到一个未经 `--version` 验证的路径

#### Scenario: 多个 Codex 条目不被拒绝、命令互不覆盖

- **WHEN** 配置里出现两条 Codex provider，各自 `command` 指向不同路径
- **THEN** 结构不拒绝；两条 provider 各自解析/启动自己的命令，互不覆盖；一个 provider 的命令失败不影响另一个（语义按单个 Codex provider 走，此场景只钉「不拒绝、互不污染」的健壮性）

#### Scenario: MSIX 版本目录变化后重新解析

- **WHEN** 商店更新使 `InstallLocation` 的版本号目录变化
- **THEN** 下一次启动发现链重新解析出新路径并启动成功；实现里 MUST NOT 存在写死的旧版本路径常量

### Requirement: 每成员独立 App Server 进程与生命周期

每个 Codex 外部成员（群成员）与每个使用 **Codex provider 模板**的单聊会话 SHALL 各自拥有**一个独立的 App Server 进程**；同一成员同时 MUST NOT 有两个进程。进程 SHALL 在第一次需要发轮时懒启动，MUST NOT 在应用启动时批量拉起。一个 runner 同时 MUST NOT 有两个在途 turn。

#### Scenario: 独立进程的通道和工作区
- **WHEN** Codex App Server 启动并开始收发消息
- **THEN** 进程 SHALL 通过 stdio 交换 newline-delimited JSON、JSON-RPC 2.0（线上不带 `"jsonrpc":"2.0"` 字段），并在任何其它方法之前完成 `initialize` 请求与 `initialized` 通知。客户端 SHALL 为每个请求分配唯一 id 并正确配对响应与通知；MUST NOT 把 A 请求的响应交给 B。stdout 里的非 JSON 行 SHALL 记一行日志后继续读下一行（MUST NOT 因一行坏数据把整轮判死）；stderr 逐行进日志但 MUST NOT 被当成失败信号。进程的工作目录 SHALL 是该外部成员/会话的工作区，且同一进程的 `thread/start` SHALL 使用同一路径。

#### Scenario: 启动和销毁边界
- **WHEN** 实例启动失败、被移除或产品退出
- **THEN** 进程生命周期 SHALL 由实例生命周期驱动：移除群成员、删除组、删除会话、应用停机 SHALL 关闭对应进程；关闭顺序 SHALL 是「关闭 stdin → 等待不超过 `shutdown_timeout_ms` → 强制终止进程树（Windows 上含子进程）」，MUST NOT 留下孤儿进程。关闭期间在途 turn SHALL 以可归因失败/取消结束，MUST NOT 永远挂起。启动失败（命令不存在、退出码非零、握手超时）SHALL 产生点名命令、退出码或超时、以及 stderr 尾部的可归因错误；MUST NOT 静默回落到内置执行。

#### Scenario: 按安装方式启动
- **WHEN** 通过本地已安装的 Codex 建立连接
- **THEN** 启动命令 SHALL 来自自动发现链或显式配置；MSIX 商店包内是原生 `codex.exe`（`<InstallLocation>\app\resources\codex.exe`），`InstallLocation` 含版本号，SHALL 每次启动现解析，MUST NOT 写死版本路径；npm 的 `.cmd` / `.bat` 包装 SHALL 用 `cmd.exe /c` 启动（参数仍按列表传，MUST NOT 拼 shell 字符串）。本机 CLI 的 `daemon`（本地 app-server 守护进程管理）与 `proxy`（stdio 桥到运行中的 control socket）形态 SHALL NOT 作为实现前提；SHALL 每成员直接起 `codex app-server` 的 stdio 子进程，是否/如何复用共享 daemon 留后续。

#### Scenario: 一个成员一个进程

- **WHEN** 一个组里有 2 个外部成员，且两者都开始过轮
- **THEN** 并行期间各有独立的 App Server 进程，各自的 cwd 与配置互不覆盖。一次执行结束后回收进程，同一成员下一轮恢复同一原生会话

#### Scenario: 握手顺序正确

- **WHEN** runner 启动进程并发送第一个业务请求
- **THEN** 该请求之前已经发出 `initialize` 并收到响应、随后发出 `initialized`；未握手就发业务请求会被假服务端拒绝并被适配器报告为启动失败

#### Scenario: 启动失败可归因且不回落内置

- **WHEN** 某个 Codex provider 的 `command` 指向一个不存在的可执行文件
- **THEN** 该轮失败，错误文本点名该 provider、命令、原因与（若有）退出码；没有发生任何 HTTP 模型请求，也没有写公开回复

#### Scenario: 销毁杀进程树不留孤儿

- **WHEN** 一个外部成员进程自己再起一个子进程，随后该成员被移除或应用停机
- **THEN** 关闭返回后两个进程都不在运行（按 pid 检查），关闭耗时不超过 `shutdown_timeout_ms` 加合理余量

### Requirement: native-thread 增量上下文与 bootstrap

每个外部成员（单聊会话同理）SHALL 对应一条持久的外部 thread；`thread_id` SHALL 落库（`sessions.external_thread_id` 或 `group_members.external_thread_id`），进程重启/替换后 SHALL 用 `thread/resume` 续上。

新 thread SHALL 在 `thread/start` 带人格（`developerInstructions`，见「人格注入与工作区纪律」）；其第一条 turn SHALL 是 **bootstrap 情境**：情境（单聊或群名、当前工作区路径）、群聊时的成员名册（只含显示名），以及当前触发它的公开消息（若有）。bootstrap MUST NOT 发明「最近 N 条」窗口；文本 SHALL 明确说明「更早的 native 历史不在本 thread 里」。

首轮之后 SHALL 只发增量，且 MUST 可追溯到持久水位 `external_last_seq`：

- 单聊：自水位之后的**新用户消息**；助手自己的回复 MUST NOT 回灌。
- 群聊：自水位之后的**新公开行**，SHALL 经既有的逐成员投影规则过滤（剔除他人私有行；他人公开行加「Y 说：」归属；用户消息原样），并 MUST 去掉作者是本人的公开行（它已在 native thread 里）。这一批 SHALL 按 `seq` 升序拼成一次输入。

水位 SHALL 只在 `turn/completed` 成功后推进；turn 失败/被取消时水位 MUST NOT 前进（下一轮可能重发同一批增量，这是有意的 at-least-once 语义，MUST NOT 被实现成丢消息）。外部成员的 thread 压缩 SHALL 由外部 harness 自己负责：本产品 MUST NOT 为它创建 `summary_nodes`、MUST NOT 产出 `ContextBreakdown`、MUST NOT 画占用环。

#### Scenario: 首轮 bootstrap

- **WHEN** 一个新加入组的外部成员第一次被触发反应
- **THEN** 该 turn 之前先执行 `thread/start` 且其 `developerInstructions` 含人格；turn 输入含群名册、当前工作区与触发消息

#### Scenario: 第二轮只发增量

- **WHEN** 同一外部成员在首轮成功后又收到一条新的用户消息与两条他人公开回复
- **THEN** 第二次 turn 的输入只含这三条新内容（带归属），MUST NOT 重发首轮已投递的历史，MUST NOT 包含该成员自己此前的回复

#### Scenario: 他人私有行永不进入外部输入

- **WHEN** 同组的内置成员产生了 thinking 与工具调用私有行，随后外部成员起跑
- **THEN** 发给 App Server 的 turn 文本里不含这些私有内容（正文、工具名、结果都没有），只含公开行

#### Scenario: 水位跨重启保留

- **WHEN** 核心重启后同一个外部成员再次起跑
- **THEN** 从数据库读回 `external_thread_id` 与 `external_last_seq`，先 `thread/resume`，只投递水位之后的公开行，MUST NOT 从头重发

#### Scenario: turn 失败不推进水位

- **WHEN** 一次外部 turn 在 `turn/completed` 之前失败
- **THEN** `external_last_seq` 保持原值；下一轮会再次投递同一批增量（日志可见重复投递是预期）

### Requirement: 人格注入与工作区纪律

外部成员的人格 SHALL 由模板 `system_prompt` 注入；群聊时 SHALL 追加成员显示名的自我身份锚与群成员角色纪律（与 `kGroupMemberIdentityPrompt` / `kGroupMemberRolePrompt` 同义），MUST NOT 把模板名/角色名作为身份写进模型可见处。人格注入 MUST NOT 写 `AGENTS.md`、MUST NOT 修改用户工作区里的任何指令文件。

人格的主通道 SHALL 是 `thread/start` 与 `thread/resume` 的 thread 级 `developerInstructions` 参数（本机 v2 schema 已核实这两个参数对象都含该字段；`TurnStartParams` 没有该字段）。新 thread SHALL 在 `thread/start` 供给当前人格；进程重启 / resume SHALL 在 `thread/resume` **重新供给同一值**；模板或成员重建后的新 thread SHALL 用新值。进程级 `config.toml` 的 `developer_instructions` SHALL 只作为备选（仅在 live 发现 thread 级参数不生效时用），MUST NOT 作为默认路径。每轮会变的部分（自愿/必应纪律、当前群名册、身份提醒）SHALL 放在 turn 输入的情境头里，MUST NOT 作为人格的唯一载体。

群成员名册 SHALL 每轮现读（未移除成员的显示名、加入顺序）；改名/加人/移除 SHALL 在下一轮外部输入里可见，MUST NOT 缓存成进程启动那一刻的名单。模板或成员覆盖层变化后，实例重建 SHALL 让新 thread 使用新人格（`thread/start` 重新供给 `developerInstructions`）；仅保存模板而不重建实例时，运行中的外部成员 MUST NOT 被声称已热更新。

#### Scenario: 人格来自模板且不写 AGENTS.md

- **WHEN** 一个引用 Codex provider 的模板的 `system_prompt` 是「你是审稿人」，该成员第一次起跑
- **THEN** 发给 App Server 的 `thread/start` 参数里 `developerInstructions` 含这段人格；工作区里没有新建或修改 `AGENTS.md`（文件不存在或逐字未变）

#### Scenario: resume 重新供给人格

- **WHEN** 进程重启后对同一 thread 调 `thread/resume`
- **THEN** 请求带当前模板的 `developerInstructions`（与 `thread/start` 同值，或模板重建后的新值），MUST NOT 省略该字段让 Codex 沿用旧人格

#### Scenario: 名册变更下一轮可见

- **WHEN** 组里新增成员「丁」后，外部成员「甲」再次起跑
- **THEN** 本轮情境头里的名册包含「丁」，MUST NOT 仍只列旧名册

#### Scenario: 模板名不进模型可见处

- **WHEN** 捕获外部成员一轮实际发出的 `thread/start` / `thread/resume` 参数与 turn 文本
- **THEN** 其中不含该成员的模板名（身份只用显示名）；MUST NOT 出现「你是模板 X」这类句子

### Requirement: Codex 事件翻译与历史落库

适配器 SHALL 消费 App Server 的 thread / turn / item 通知，并翻译成现有的 `AgentCallbacks` 事件与历史行。翻译规则：

- `thread/started`（或 `thread/start` 结果）⇒ 记录并持久化 thread id；
- turn 开始 ⇒ 流式状态置真；
- reasoning 项 ⇒ 群成员写 `private-to-author` 的 thinking 行；单聊按内置中间 assistant 行形态；
- 工具项（command execution / file change / MCP tool call / web search / plan）⇒ `ToolCallActivity` 与 `onToolCall` / `onToolResult`；群成员写 `private-to-author` 行，单聊写 public 中间 assistant 行；**其中 `group_react` 自身的调用 MUST NOT 写 tool 行**（与内置结构化终态工具一致）；
- `item/agentMessage/delta` ⇒ 文本增量回调；
- final agent message ⇒ 单聊写助手消息；群成员写**公开回复**（`author` = 成员 id、`visibility=public`、保存正文及显式交卷获准的生成图引用，`tool_calls` / `thinking_json` 为 NULL）——**除非本轮 `group_react` 判定为沉默**，此时 MUST NOT 写公开行（语义见「作为 MCP server 的 group_react 桥」）；
- `turn/completed` 的 usage ⇒ 计量记录（本机 v2 schema 已核实 `ThreadTokenUsage` = `{last, total, modelContextWindow}`；`last`/`total` 到我们的 input/output 计的映射待 live 确认；字段缺失时按 0 并打一行日志，MUST NOT 编造数字）；
- `turn/failed` / `error` ⇒ `AgentRunResult.failed`，错误文本含 turn id 与原因，MUST NOT 写公开成功行。

未知 item 类型或未知通知类型 MUST NOT 被静默丢弃：SHALL 写一条可见的私有文本行注明类型名（每类型只打一次日志，避免刷屏）。整轮失败/取消时 MUST NOT 写「成功」的公开行；已产生的私有行保留。

#### Scenario: 思考与工具落私有行、最终回复公开

- **WHEN** 一个外部群成员一轮里产生 reasoning、一次命令执行与最终回复「结论是 A」
- **THEN** reasoning 与命令执行各落一条 `private-to-author` 行（author 为该成员），最终公开行只含「结论是 A」、`tool_calls` 与 `thinking_json` 为 NULL

#### Scenario: 事件增量回调可见

- **WHEN** App Server 流式发出 agent message 的多个 delta
- **THEN** 界面收到对应的流式文本回调（`onChunk`），最终消息只落库一次

#### Scenario: usage 映射计量

- **WHEN** `turn/completed` 带 `input_tokens` / `output_tokens`
- **THEN** 该轮计量记录累加这两个数并计一次请求；缺失字段时对应值为 0 且日志有一行点名缺失

#### Scenario: 未知 item 类型可见

- **WHEN** App Server 发来一个适配器不认识的 `item/completed` 类型
- **THEN** 库里出现一条私有文本行点名该类型，日志只打一次；该轮继续完成，MUST NOT 崩

#### Scenario: 失败不写成功行

- **WHEN** 一轮以 `turn/failed` 结束
- **THEN** 该轮结果为 failed、错误文本含 turn id 与原因；没有公开回复行，链步骤按既有失败口径记录

### Requirement: 零审批全权限与工作目录

外部 harness 的工具 SHALL 由外部 harness 自己执行；本产品 MUST NOT 为 Codex provider 增加审批弹窗、权限模式开关、危险命令拦截或沙箱设置。Codex 单聊发起的 thread SHALL 使用 `approvalPolicy = "never"` 与全盘访问档（`sandbox = "danger-full-access"`）；外部 harness 以本应用用户的权限运行，产品 MUST 在用户文档里如实写明「没有沙箱、没有审批提示、效果不可撤销」。群聊遵守正式工作授权，外部运行器不得借原生工具绕过。Antigravity 的执行方式见下文。MUST NOT 把图片附件发给外部 harness（本 change 不含图片输入）：`acceptsImages` 为假，界面 SHALL 走既有的「图片未发送」可见提示，MUST NOT 静默丢图。

#### Scenario: 外部工作区来源
- **WHEN** 单聊或群成员准备执行
- **THEN** 外部成员的工作目录 SHALL 等于会话/组的工作区（单聊取 `sessions.workspace`，群成员取组的共享工作区；NULL 时用产品既有缺省 `ConfigService.homeDir`），成员 MUST NOT 有私有工作区。若外部 harness 要求工作目录是 Git 仓库且没有可用的关闭配置，启动/该轮 SHALL 失败并给出点名工作区路径与「要求 git 仓库」的可归因错误；产品 MUST NOT 擅自在用户工作区执行 `git init`，MUST NOT 把工作区描述成沙箱。

#### Scenario: 请求带零审批全权限

- **WHEN** Codex 单聊开 thread
- **THEN** 请求里 `approvalPolicy` 为 `never`、`sandbox` 为 `danger-full-access`；执行路径上没有「等待用户确认」的分支

#### Scenario: Codex 只对当前 AliasAgent 桥逐工具审批

- **WHEN** 新建或恢复 Codex 线程，当前回环桥发布本轮工具目录
- **THEN** 系统 SHALL 只为该目录中的工具向 `mcp_servers.aliasagent.tools` 传递逐项 `approval_mode = "approve"`，空目录不附加审批配置。保留 `approvalPolicy = "never"`、原生沙箱和群工作授权。MUST NOT 将此设置扩展至服务默认策略、其他 MCP 服务或用户全局配置

#### Scenario: 工作目录是会话/组工作区

- **WHEN** 群组工作区被切换到 `<目录 B>`，外部成员随后起跑
- **THEN** 该进程/thread 的 cwd 是 `<目录 B>`，MUST NOT 是成员私有目录或旧工作区

#### Scenario: 非 git 工作区失败可归因

- **WHEN** 外部 harness 拒绝非 Git 工作区且没有关闭检查的配置
- **THEN** 该轮失败，错误文本点名工作区路径与实际执行目标及其 Git 要求；工作区里没有多出 `.git` 目录

#### Scenario: 图片不静默丢

- **WHEN** 用户给一个 provider 为 Codex 的单聊会话贴图并发送
- **THEN** 界面显示「图片未发送」的可见提示；实际发给外部 harness 的输入不含该图片，MUST NOT 假装发送成功

### Requirement: 取消、进程回收与 thread 丢失恢复

取消一个在途外部 turn SHALL 优先调用外部 harness 的中断 RPC（Codex 为 `turn/interrupt`；本机 `codex-cli 0.171.0-alpha.13.2` 的 v2 schema 已核实 `TurnInterruptParams` / `TurnInterruptResponse` 存在），并在 `shutdown_timeout_ms` 内等待该 turn 以 `interrupted` 状态收尾（等待上界复用同一个配置键，不另造数）；中断 RPC 无响应、报错或超时 SHALL 兜底终止进程树。取消 SHALL 返回取消结果、MUST NOT 挂起，MUST NOT 写公开成功行。

进程被终止后若 rollout 里留下未完成的 turn，下一次起跑 SHALL 先尝试 `thread/resume`（或 ACP `session/resume`/`session/load`）；resume 成功则只发水位之后的增量、并在 resume 请求里重新供给当前 `developerInstructions`。resume 失败（rollout 被删、损坏、thread/session id 失效）SHALL 走恢复路径：区分首次建会话与失效重建会话（并在 Codex catalog 重试中保留重建标记），开新会话（`thread/start` / `session/new` 带当前人格），在首轮发请求前推送瞬态 `external.phase` 恢复提示（`phase="recovered"`，不落入 `messages` 持久化表，且首轮 MUST NOT 被 `"sending"` 阶段覆写），按需经有界字节预算（按 UTF-8 字符边界安全截断）向新会话补喂该成员严格有权查看的近期公开对话片段（群聊遵守 `visibility='public'`、`m.seq > history_after_seq`、`m.seq < trigger_msg_seq`、`visibilitySeq` 上界、`history_labels` 与外部参与者防伪造标注且绝不泄露他人私有行或本地附件路径；单聊仅取非空公开用户/助手正文），更新持久化的 thread/session id 与水位，并打一行点名旧 id 与失败原因的可归因日志。恢复 MUST NOT 假装旧历史仍存在；bootstrap 与 UI/文档 SHALL 明确说明「更早的 native 历史不在本 thread 里 / 不可恢复」。

系统 MUST NOT 为恢复发明自动重试次数或退避间隔：每次恢复由一次用户轮触发，失败就如实失败，下一轮再试。

#### Scenario: 取消优先走中断 RPC

- **WHEN** 一个外部 turn 在途时用户取消
- **THEN** 适配器发出中断 RPC；收到 `interrupted` 后该轮以 cancelled 结束，没有公开回复行

#### Scenario: 中断失败兜底杀进程

- **WHEN** 中断 RPC 超时或报错
- **THEN** 适配器终止该进程树，该轮以 cancelled 结束；后续再次起跑会重新启动进程

#### Scenario: thread 丢失后新 thread 恢复并发出不被覆写的瞬态恢复提示

- **WHEN** 持久化的 thread/session id 已失效，下一次 `thread/resume`（或 ACP `session/resume`）返回缺失错误
- **THEN** 系统开新会话、在首轮发请求前发出瞬态 `external.phase`（`phase="recovered"`，不被首轮 `"sending"` 覆写）、向新会话发送含恢复点声明与权限内有界近期公开对话片段的 bootstrap、把新 id 与水位置回数据库；日志点名旧 id 与失败原因，该轮正常完成而不是失败，且不泄露他人私有行、早于 `history_after_seq` 行或超出 `visibilitySeq` 的消息

#### Scenario: 恢复不伪造历史

- **WHEN** thread 丢失后恢复并再次提问
- **THEN** bootstrap/文档明确说明更早的 native 历史不在新 thread 里且不可恢复、所附片段仅为近期可见公开对话；MUST NOT 声称「已恢复全部历史」

### Requirement: 作为 MCP server 的通用工具桥

无头核心 SHALL 在既有 loopback HTTP 监听器上提供 Streamable HTTP MCP server（独立路径、每令牌一方）。桥是**通用工具面**（2026-12-05 用户裁定：外部成员与内置成员遵守相同的工具权限），工具分三类：① `group_react`（群成员反应轮交卷，`input_schema` 与内置逐字一致：`{pass: boolean, message: string, attachment_ids?: string[]}`，前两项必填）；② `group_route`（仅群主成员挂，群主合并轮交卷，多人群须给接话名单，单人群可省略成员列表，明确非空正文可省 pass，续做可用 continueWork，图片或视频附件可选 `{pass, message, members, attachment_ids?}` 与内置逐字一致）；③ **模板和覆盖允许的应用工具**（与内置同一 `ToolCatalog` 目录、同一份勾选语义，含 browser 四件套 / 文件 / 命令 / `spawn_subagent`）。MCP server MUST NOT 依赖 旧界面框架、MUST NOT 新开第二个对外端口（复用核心 HTTP 监听器）。

已启用的 `read_video_frames` SHALL 按绑定身份与群权限校验，支持多图的模型依次接收时间和图片块，不能接收时走声明的文字路径或报告限制。历史不得记录原始媒体编码。已启用的 `read_image` SHALL 支持工作区路径和公开附件引用。支持视觉输入的 Codex 模型显式调用后从 MCP 工具结果接收图片块。AliasAgent SHALL 仅记录此次读取的文本摘要，包括 App Server 将其结果封装为文本的情况。

每个外部进程（群成员与单聊会话）SHALL 被注入该 MCP server 的配置（`mcp_servers` 的 Streamable HTTP 端点）。调用者身份 SHALL 由**令牌**决定（令牌在 URL 路径里、只在内存中映射到 `(groupId, memberId)` 或单聊 `sessionId`），MUST NOT 由工具参数里的 id 决定。未知或失效令牌 SHALL 得到 MCP 错误，MUST NOT 改动任何状态、MUST NOT 写任何行；令牌 MUST NOT 出现在日志、错误文本、消息行或 RPC 返回里。单聊会话 SHALL 注入桥但**只挂第 ③ 类应用工具**（交卷工具没有单聊语义，MUST NOT 挂）。

第 ③ 类工具的 `tools/list` SHALL 按该成员（或单聊会话）实时模板的 `tools` 勾选、成员覆盖层的 `toolsSubset` 与实时活跃 MCP 绑定静态宣告配置允许的应用工具（含宿主按现有契约无条件注入到 `live.names` 的 `load_skill`；未勾选工具、模板已撤销工具、失效 MCP 绑定与非当前角色控制工具如非群主 `group_route` MUST NOT 出现在 `tools/list`）；仅在群成员非收尾（`closing`）、非派工挂起/终止且非未知结果（`outcome_unknown`，无论正式工作或自动直做）限制态下，对于当前实时配置允许但尚未获得正式工作授权的应用工具，`tools/list` SHALL 保留宣告并将描述前缀规范为单一 `【需先通过 group_work(claim) 认领工单授权】`（剥离既有免认领/任务授权前缀，避免双前缀叠加）。**实际执行权限 MUST 100% 由服务端 `tools/call` 按实时 `offered()` 硬校验**：在认领工作前、释放/完成/撤回工作后，或实时模板/MCP 绑定撤销后调用未获本次工作授权的工具，服务端 SHALL 拒绝执行并返回 `execution_permission_required`（外部替换执行句柄返回执行授权已变更错误）；在成员于当前轮内成功调用 `group_work(claim)` 后，服务端即时刷新有效授权快照，使外部客户端在同一轮内无需重拉 `tools/list` 或重连即可直接执行新解锁工具。`generate_image` SHALL 经绑定了调用身份的宿主 HTTP 执行器处理；其余由 sidecar 承载的 `tools/call` SHALL 转发 sidecar 既有工具执行路径（按成员/会话句柄的工具执行专用上下文，工作区与 runner 对齐路径同源）；结果文本与截断标记 SHALL 原样透传；执行错误 SHALL 回 `isError: true` 的极简一行（可纠正错误给出原因与重调提示；生图结果未知时返回不可自动重试的状态，说明可能已计费），MUST NOT 复述 schema、MUST NOT 静默吞错。

`group_react` 的语义 SHALL 与内置完全一致：`pass=true` ⇒ 本轮沉默、不写公开行、工具本身不写 tool 行；`pass=false` 且正文或合法附件非空 ⇒ 公开交卷正文与指定图片或视频；`pass=false` 且两者均空 ⇒ `empty`（强制轮 `forced_empty`）；强制轮 `pass=true` ⇒ `forced_pass`。合法调用 SHALL 闩锁，后续调用仅回已交卷。非法调用回一行 isError 并消耗步骤纠正预算；仍负有显式答复或路由义务却未交卷的完成 turn 在剩余预算内用「请以 group_react 收尾。」私下提醒。宿主 SHALL 按群聊步骤预算停止继续发起请求，在当前 turn 内连续非法调用耗尽时阻止后续副作用并中断该 turn。MUST NOT 以文本标记判定 PASS。宿主确认已交付、确实只需等待或允许正常静默时，SHALL 沿用群聊自动等待和收尾规则，不再请求提醒轮。

#### Scenario: 工具调用按令牌归属成员

- **WHEN** 外部成员「甲」的进程调用 `group_react {pass:false, message:"我补充一点"}`
- **THEN** MCP server 用令牌解析出 `(groupId, 甲)`，在本轮记录该决定；`group.chain` 该步为 `replied`，公开行作者是「甲」

#### Scenario: 未知令牌被拒

- **WHEN** 一个带随机 token 的请求调用 `group_react`
- **THEN** 返回 MCP 错误；没有任何群状态变化、没有消息行；日志不包含该 token

#### Scenario: PASS 不写公开行

- **WHEN** 外部成员调用 `group_react {pass:true, message:"我这轮不发言"}`
- **THEN** 不写公开行、不发公开事件，该步为 `passed`；MUST NOT 出现任何「我 PASS」文本

#### Scenario: 非法 group_react 经 MCP 纠正

- **WHEN** 外部成员连续 3 次调用非法 `group_react`（如 `pass=false` 缺 `message`），第 4 次合法
- **THEN** 前三次各回一行 isError 并各用一次纠正机会，第四次合法调用正常闩锁收尾

#### Scenario: turn 结束未交卷收到提醒 turn

- **WHEN** 外部成员一个 turn 完成但没有任何合法 `group_react` 交卷，且答复义务仍未完成
- **THEN** 在预算内追加输入恰为「请以 group_react 收尾。」的私有提醒 turn；耗尽则停在可重试的步骤结果

#### Scenario: 合法交卷后再调被忽略

- **WHEN** 外部成员合法调用 `group_react {pass:false, message:"A"}` 后，同一 turn 又调用 `group_react {pass:false, message:"B"}`
- **THEN** 以首个合法调用为准（公开行为「A」）；第二次调用回 `isError`「本轮已交卷，后续调用被忽略。」

#### Scenario: 单聊注入应用工具、无交卷工具

- **WHEN** 一个 provider 为 Codex 的单聊会话起跑，其模板勾选了 browser 四件套，且当前执行已获授权
- **THEN** 它的进程配置里注入 MCP server，`tools/list` 含四个 browser 工具、不含 `group_react` / `group_route`；调用 `browser_navigate` 经桥在 sidecar 执行并原样返回页面文字

#### Scenario: 群主轮的 group_route 交卷

- **WHEN** 外部成员被设为群主并触发群主合并轮，它经桥调用 `group_route {pass:false, message:"先让甲说", members:["甲"]}`
- **THEN** 桥闩锁该路由决定，`group.chain` 记录与内置群主同形状的路由结果，「甲」按波次起跑；该轮若调用 `group_react` 则回 `isError` 一行点名本轮该用 `group_route`

#### Scenario: 未勾选工具与失效绑定不暴露，已勾选待认领工具按服务端硬鉴权

- **WHEN** 外部群成员模板勾选了 `read_file` 与 `write_file`、未勾选 `run_command`，且当前尚未认领工单，客户端请求 `tools/list` 后依次尝试在认领前调用 `write_file`、调用 `group_work(claim)`、不重拉 `tools/list` 直接调用 `write_file`、以及调用 `group_work(release)` 后再次调用 `write_file`
- **THEN** `tools/list` 包含 `read_file` 与带 `【需先通过 group_work(claim) 认领工单授权】` 描述前缀的 `write_file`，不含未勾选的 `run_command` 与非群主 `group_route`；认领前调用 `write_file` 返回 `execution_permission_required`；调用 `group_work(claim)` 后无需重拉 `tools/list` 即可在同一轮直接执行 `write_file`；`release` 后再次调用 `write_file` 返回 `execution_permission_required`；若模板随后撤销某工具或 MCP 绑定失效，该工具立即从 `tools/list` 消失且调用被拒

#### Scenario: 工作授权变化时保持一致

- **WHEN** 同一外部成员认领后结束本次执行，跨轮续做时工具桥刷新，旧调用在撤权或执行句柄被外部替换后到达
- **THEN** 无需重新认领，按本次执行身份与现行权限重算授权，撤权或替换句柄后的旧调用均不得执行；无法实施等价限制时明确拒绝相关操作，不更换账号或放开权限

### Requirement: 可观察性与可归因

Codex provider 的启动、握手、thread 创建/恢复、turn 开始/结束、取消、thread 丢失恢复、进程退出 SHALL 各写一行日志，含成员/会话标识、thread id、turn id 与原因；日志 MUST NOT 含 MCP 令牌、provider 密钥或 Codex 登录态。进程退出 SHALL 记录退出码与 stderr 尾部（脱敏后）。`group.chain` 的步骤状态 SHALL 沿用既有封闭取值，不新增第二套状态；外部成员失败 SHALL 在 `steps[].error` 里带可归因文本。

#### Scenario: 日志能串起一轮

- **WHEN** 一个外部成员完成一轮
- **THEN** 日志里能按成员标识找到「进程启动 / 握手 / thread / turn 开始 / turn 完成」这几行，且这些行不含令牌或密钥

#### Scenario: 失败在链里可归因

- **WHEN** 外部成员一轮失败（进程崩溃或 turn failed）
- **THEN** `group.chain` 对应步骤 `status=failed` 且 `error` 非空点名原因；MUST NOT 只有 `failed` 而没有原因

### Requirement: 启动与执行各阶段的取消必须释放本轮
系统 SHALL 在用户点击停止后回收本轮资源、完成整轮 Future、退出流式状态，并允许同一实例再次发送。中断握手失败沿用现有中断与进程收尾策略；进程退出、通知流关闭也必须能解除等待。

#### Scenario: 首次启动与已有 turn
- **WHEN** 在进程启动、thread 创建、turn 建立和工具执行中分别请求取消
- **THEN** 各自都能结束；同一会话下一条正常消息可执行，迟到事件不能生成旧轮正文或结束新轮

### Requirement: 外部调用的开始参数贯穿完成和历史
系统 SHALL 将真实工具名、ID、开始参数与同 ID 的完成状态合并到同一活动，保持在实时、历史和相应成员私有区可查。旧历史缺少参数时 SHALL 给出信息不可用提示。

#### Scenario: 参数不同的同名工具
- **WHEN** Codex 先读 note.txt 再读 result.txt
- **THEN** 实时、刷新后及持久记录能分别核对两个路径，真正无参数的工具显示无参数

### Requirement: 已启动 Codex 成员换任后的工具目录与角色一致

群主变更成功后，外部运行时 SHALL 在下一次依赖角色的模型轮开始前同步受影响连接的有效工具目录，使新群主可实际调用 `group_route`，卸任者的普通轮不再暴露该工具。桥端 SHALL 在每次调用时按现任群主校验。同步 SHALL 保留成员已有且可恢复的原生线程及其投递进度；用户无需重建成员、群或登录状态。

#### Scenario: 先当普通成员再升任

- **WHEN** Codex 作为普通成员已在同一线程发过言，群空闲后用户将其设为群主并立即发送下一条任务
- **THEN** 新群主沿用原线程收到主持指令和当前名单，在首次群主轮可实际调用 `group_route`；桥收到合法交卷，选中的成员按既有调度执行，同一触发只投递一次

#### Scenario: 卸任或撤销群主后使用旧工具

- **WHEN** 已主持过的 Codex 成员被换下或本群撤销群主，它在下一轮以普通成员继续发言，或旧连接仍尝试调用 `group_route`
- **THEN** 普通轮有原有上下文与普通成员工具；旧路由调用被桥拒绝，不产生路由决定、调度或公开发言

#### Scenario: 目录缺失与模型漏调分别收尾

- **WHEN** 客户端在同步后仍缺少 `group_route`，或同步在有界等待内失败
- **THEN** 运行时把工具不可用或同步失败作为本次群主步骤的可归因错误；不再为本次触发启动收尾提醒 turn。若目录就绪、模型仅漏调或参数非法，则仍走已有交卷纪律

### Requirement: 群成员的工具与例行 Codex 通知分别展示

Codex 适配器 SHALL 识别已知、无需用户处理的生命周期通知（包括 `thread/goal/cleared`），仅保留必要诊断，不将这类通知作为聊天文本、工具或分组边界。工具名称、首次出现及真实成败 SHALL 可映射到群聊统一活动投影。未知类型与失败事件继续遵守现有翻译及诊断要求。

#### Scenario: 两次工具之间收到例行通知

- **WHEN** 外部成员依次执行命令、收到 thread/goal/cleared、调用 MCP 搜索，期间没有正文或轮次边界
- **THEN** 操作者看到一组两次调用，通知不会额外占行或打断分组；真正未知的 item 在现有私有诊断中仍可查

#### Scenario: 失败与正常清理相邻

- **WHEN** 命令返回非零退出码或 MCP 返回工具错误，随后 Codex 发出例行清理通知
- **THEN** 群聊摘要保留失败计数，成员视图可查看真实错误，清理通知不将其覆写为成功

### Requirement: Codex 单聊保留展示段落和调用顺序

适配器 SHALL 为单聊保留一轮内各个可见助手文本项与工具的身份和出现位置，并使成功轮的持久记录足以复现该顺序。增量与同一项的完整文本 SHALL 合为同一内容；最终答复、模型上下文与群成员可见性继续遵守原有语义。失败或取消 SHALL 结束运行态，且不得制造公开成功回复。

#### Scenario: 先说明再执行并给出结论
- **WHEN** Codex 先完成助手文本 A，再调用工具，随后流式输出并完成助手文本 B
- **THEN** 单聊实时和 SQLite 重开后均可依序读取 A、工具和 B；B 作为最终回复出现一次，中途说明不会覆盖最终答复

#### Scenario: 重叠执行与终态更新
- **WHEN** T1、T2 依次开始，在出现 B 后按 T2、T1 顺序结束，且一次完成通知重复
- **THEN** 两次调用按 T1、T2 保持在 B 前，原活动更新结果，计数保持为二

#### Scenario: 只有完成项或只有工具结果
- **WHEN** 文本项只有完整文本通知，或工具首次可见时只收到结果
- **THEN** 仍显示该内容一次并保留首次可确定的位置；缺失的工具输入沿用参数不可用的显示语义

### Requirement: 群主工具连接故障的诊断与恢复

系统 SHALL 在模型轮开始前按 Codex 当前线程与 AliasAgent 工具服务的实际状态检查群主工具，按成员与失败阶段向群聊报告错误。在可恢复的连接故障后，用户 SHALL 能在原群继续触发派工。

#### Scenario: 初始化失败或无法验证目录

- **WHEN** 已任命的 Codex 群主建立线程后，本地桥握手失败、服务目录读取出错、响应无效或超时
- **THEN** 群步骤显示有证据支持的失败阶段和恢复操作，未成功读取有效目录时不得断言缺少某个工具。本次触发在有界时间内结束，保留群主，无交卷提醒 turn、路由决定或成员派发。

#### Scenario: 目录确实缺少群主工具

- **WHEN** 同一线程中目标服务的有效完整目录可读，现任群主应有的 group_route 缺席
- **THEN** 步骤报告群主工具目录不完整并指出所缺工具。目录齐备且模型漏调时继续使用既有交卷纪律。

#### Scenario: 连接恢复后从原群派工

- **WHEN** 本地连接恢复，用户在原群发送新的非定向任务，Codex 仍是群主
- **THEN** 系统在现有身份和可恢复的成员线程上完成工具检查，群主可调用 group_route 选人，被选成员按该决定执行；旧失败触发不被重放。

### Requirement: 成员工具服务地址在诊断中的脱敏

应用 SHALL 在记录或显示成员本地工具连接诊断前遮盖地址中的 MCP 身份令牌，并保留能够区分初始化、读目录及超时的信息。

#### Scenario: Codex 在错误的多个字段重复输出同一地址

- **WHEN** Codex 错误行在路径字段和内嵌 URL 中均带成员令牌
- **THEN** 新产生的应用日志、错误尾部、群聊提示和轻量连接诊断都不包含该令牌，仍能定位失败服务、阶段和端口。

### Requirement: Antigravity 发现、身份与执行隔离
系统 SHALL 优先使用显式命令，默认按 PATH、Windows 用户安装目录发现官方 agy，通过版本探测及 ACP 握手确定能力。沿用 CLI 登录身份、上下文与压缩，每次执行独占受管进程并使用指定工作区。Codex 专属方法、配置及事件不作为 ACP 前提。

#### Scenario: 仅有桌面 App 或 CLI 需要登录
- **WHEN** 用户只安装桌面 App，或选择未登录的 CLI
- **THEN** 区分缺少 CLI、协议不可用与需要登录，给出恢复入口，不启动桌面端、不复制令牌、不影响其他目标

#### Scenario: 单聊自主执行
- **WHEN** 已登录用户在指定工作区下达需要读取、写文件、执行命令并核对结果的任务
- **THEN** 同一轮可自主完成并展示真实结果，无额外逐项审批或无人接收的等待。账号强制策略导致无法执行时如实报告受影响的动作，不声称已验收

### Requirement: Antigravity 原生恢复和投递
Antigravity SHALL 遵守首轮情境和成功水位语义，按会话或成员隔离原生 ID。新建及恢复均应用人格、所属工作区、当前模型和本轮工具。不得写入用户指令文件或用普通聊天文本冒充系统级人格。

#### Scenario: 跨进程恢复
- **WHEN** 首轮成功，应用重启后同一成员再次执行，公告或名册已有变化
- **THEN** 恢复同一 CLI 会话，注入当前情境，只投递未送达的可见增量，恢复重放不产生新气泡、工具执行、重复计量或交卷

#### Scenario: 连接暂时失败与确实丢失
- **WHEN** 恢复因登录或通信失败，或 CLI 确认该账号对应的会话已丢失
- **THEN** 前者保留 ID 和水位供恢复，后者告知历史边界并用当前触发情境重建。失败和取消不推进水位，不自动重放可能已执行的副作用

### Requirement: Antigravity 事件、计量与停止
系统 SHALL 保持正文与工具首次出现顺序，关联同一调用的开始、参数、增量、完成和错误。思考、用量和结束原因按实际返回记录，缺失计量不阻塞回复，不推算虚构值。每轮只有一个终态。

#### Scenario: 交错通知与重开
- **WHEN** 先说明、并行调用两个同名工具、逆序完成、输出结论，伴随重复完成和未知通知
- **THEN** 实时及重开历史保留顺序、各自参数和成败，正文与计量不重复，未知通知可诊断且不致中断，群内私有内容不可公开

#### Scenario: 取消后立即再发
- **WHEN** 在启动、恢复、工具执行或等待权限期间取消，随后再次发送
- **THEN** 结束待答请求和旧轮，必要时在关闭时限后回收自有进程树，取消无成功行，旧通知不污染新轮，新轮可继续

### Requirement: Antigravity 工具桥与图片交付
Antigravity SHALL 在新建和恢复时连接当前成员专属的应用 MCP，保留勾选语义、身份、错误、附件可见性和既有生图防重复提交规则。原生输出和应用生图分别记载。诊断不得包含可复用令牌或凭据。

#### Scenario: 同名服务并发
- **WHEN** 两名成员并行执行，选择不同工具，随后旧连接再次调用
- **THEN** 各自只可调用获授权工具，旧连接无副作用，错误和活动不串人。单聊无群工具，懒加载也能完成实际调用

#### Scenario: 看图与出图
- **WHEN** 用户发送图片、成员按需读取公开附件、调用应用生图，或原生运行器报告生成产物
- **THEN** 沿用 Codex 的附件未直传提示和显式读图。可读的真实图片按来源导入，同一生成只提交一次，结果未知不自动补单。重开可读，未交卷私图不公开，不以应用工具结果证明原生导入已验证

### Requirement: Codex 运行环境拥有独立会话存储

系统 SHALL 将 AliasAgent 发起的 Codex 会话和状态保存在当前数据根的专用目录。运行中、退出后和重启后均不得在桌面用户的会话目录或索引中新增线程。每位成员及旧单聊 SHALL 使用自己的线程绑定和水位。

#### Scenario: 两名成员与模型发现

- **WHEN** 两位成员先后发起对话并刷新可用模型
- **THEN** 版本检查、协议检查、模型查询和对话均使用隔离目录，成员的状态索引互不覆盖，桌面用户会话没有新增记录

#### Scenario: 恢复原线程

- **WHEN** 重启后同一成员继续聊天
- **THEN** 系统按原线程 ID 续聊，沿用增量投递与当前工具权限，生成的图片可从独立目录读取

#### Scenario: 账号和路径边界

- **WHEN** 本环境已有 Codex 登录或使用普通测试环境
- **THEN** 同一环境可复用自己的登录，普通测试不得自动继承真实凭据。系统不得复制、链接或改写桌面登录文件，目录重定向不得造成向桌面回写

### Requirement: 旧 Codex 线程的迁移与归档受归属校验保护

系统 SHALL 只按已保存的线程 ID 验证历史来源，仅在独立存储中续聊。系统 MUST NOT 将用户自己的对话与未验证记录当作归档候选。

#### Scenario: 历史线程可以延续

- **WHEN** 成员绑定、旧索引和会话元数据一致且复制成功
- **THEN** 在隔离目录恢复同一 ID。成功完成下一次投递并保存水位后，只有来源未变化且再次核对归属成功时才可归档对应原记录

#### Scenario: 原件不可信或续聊中断

- **WHEN** 来源越界、创建方不符、线程 ID 不符、续聊失败或原件有新内容
- **THEN** 保留原件，不改写其它会话，不将未验证迁移报告为成功，不向原目录回退写入

### Requirement: Codex 目录发现按页等待

Codex 适配器 SHALL 将启动握手与多页发现分开。每页推进后允许继续读取下一页，外层 MUST NOT 以一次启动超时终止仍在正常翻页的目录。

#### Scenario: 多页读取总耗时超过启动等待

- **WHEN** 连接已就绪且各页按时返回新游标，读取总时长超过一次启动等待
- **THEN** 最终目录包含所有页面且顺序正确，不重复启动进程

#### Scenario: 目录无法继续

- **WHEN** 游标重复、连接停滞、授权失效或发现被取消
- **THEN** 结束本次发现并说明原因，不覆盖此前完整目录或混入另一个身份的缓存

### Requirement: 外部成员的视频阅读结果

外部桥 SHALL 在模板和工作授权内按工具结果通道的实际图片能力交付概览与精读，保留时间映射和续读位置。MUST NOT 静默丢图或把能力未知的桥视作支持图片。

#### Scenario: 外部成员继承视频工具但没有本地文件读取权限

- **WHEN** 外部成员的模板继承了精读工具，成员子集允许该工具，但本地文件读取未获准
- **THEN** 列表与内部成员使用同一工具解析规则。有权读取的已发布视频可按引用精读，传入本机路径不能扩大访问范围，桥也不得把路径当成用户粘贴动作

#### Scenario: 外部桥只接收单图

- **WHEN** 外部成员经只允许单图结果的桥查看概览并精读多帧
- **THEN** 概览可用一张拼图，精读每页一帧并提供正确的下一位置。无图片通道时仅按授权提供视觉委托或明确限制

#### Scenario: 外部成员使用视频

- **WHEN** 外部成员在有效权限内读取视频片段并提交本人可公开的视频
- **THEN** 工具结果遵守同一帧顺序与预算，公开消息只包含显式提交的附件，重放不泄露私有帧或重复提交

### Requirement: 外部成员的普通工具拒绝与发言纠正分离

宿主 SHALL 在已认证的外部成员桥上区分应用工具结果与发言决定。内置、插件和 MCP 工具遵循相同的身份、工作、资源及副作用限制。不得依赖外部运行器遵守提示词。

#### Scenario: 外部成员使用过期目录

- **WHEN** 当前绑定仍有效，先前列出的普通工具已被撤销或参数不合法
- **THEN** 桥拒绝执行，返回可归因的私有错误，允许重新列举和合法答复。重复失败不扣交卷预算，重复传输不造成额外执行，已经交付的发言不重发。无进展时宿主按成员步骤限制后续操作并允许合法收尾

#### Scenario: 失效身份与非法交卷

- **WHEN** 请求来自无效绑定，或合法成员提交非法发言或路由
- **THEN** 无效绑定不得进入成员上下文或写入任何消息。非法交卷按原规则纠正和去重，工具纠错不能规避交卷限制或暴露令牌

### Requirement: 外部工具桥支持 `tools/list_changed` SSE 实时推送以配合同轮授权刷新

`/mcp/codex` 本地工具桥（含 Codex 与 Antigravity 外部成员共享的 MCP HTTP 桥）SHALL 在 `initialize` 响应中声明 `capabilities.tools.listChanged = true` 并返回独立的随机非敏感 `mcp-session-id` 响应头（MUST NOT 复用 Bearer 令牌，同时继续兼容不携带该头的 `GET`/`POST` 请求），并在 `GET /mcp/codex` 暴露由当前成员绑定生命周期驱动的真实服务端推送 SSE 流（空闲时维持既有 15 秒心跳且绝不因短请求读超时断开，轮次结束 `Guard::drop` 或客户端断连时立即收尾并释放资源，且不占用常规请求槽位）。

每当一次 `tools/call` 及其后置恢复观察（包括 `group_work` 的 `claim`、`release`、`complete`、`withdraw`、自动认领 `automatic_work` 与 `closing` 状态转换）导致当前成员的实时有效执行授权集合 `offered()` 发生变化时，桥端 SHALL 立即刷新其内部授权快照并向该绑定的活跃 SSE 订阅者推送标准的 JSON-RPC 2.0 `notifications/tools/list_changed` 事件（若订阅者发生背压滞后 `Lagged`，MUST 合并补发一条 `notifications/tools/list_changed` 而非断开流），使支持该协议的外部客户端可及时同步更新工具描述与状态；同时配合「作为 MCP server 的通用工具桥」的静态全量配置宣告与服务端硬鉴权，即使外部客户端未消费轮中 `listChanged`（不重拉 `tools/list`），在 `group_work(claim)` 后同一轮内仍可直接执行新解锁工具，而在未认领或撤权后一律被服务端拒绝。

#### Scenario: 认领工单后同轮推送 `notifications/tools/list_changed` 并支持零重拉直接执行

- **WHEN** 外部成员模板已勾选 `write_file`/`edit_file`/`run_command`，外部客户端完成 `initialize`、建立 `GET /mcp/codex` SSE 连接并完成轮初 `tools/list`，成员先在未认领前调用 `write_file`，随后在同一轮调用 `group_work(action="claim")` 并直接调用已勾选工具
- **THEN** `initialize` 响应包含 `capabilities.tools.listChanged = true` 与非敏感 `mcp-session-id` 响应头；认领前调用 `write_file` 返回 `execution_permission_required`；`group_work(claim)` 成功后 `GET /mcp/codex` SSE 流立即收到 `{"jsonrpc":"2.0","method":"notifications/tools/list_changed"}` 事件，且客户端无论是否重拉 `tools/list`，在同一轮内均可直接执行已解锁的写盘/命令工具（若重拉 `tools/list`，对应描述前缀同步切换为已授权）

#### Scenario: 释放、撤回或自动认领导致有效授权变化时推送通知并拒绝旧写调用

- **WHEN** 外部成员释放工单、工单被撤回或自动认领引起实时 `offered()` 授权集合变化
- **THEN** 桥端向活跃 `GET /mcp/codex` SSE 订阅者推送 `notifications/tools/list_changed`，任何滞后的已撤权工具调用均被桥端以 `execution_permission_required` 拒绝，且重新请求 `tools/list` 时对应工具描述恢复为待认领标注（或于 `closing` 态下不再宣告）

#### Scenario: 轮次结束或客户端断连时安全回收 SSE 流与槽位

- **WHEN** 外部成员当前轮结束（`Guard` 释放）或外部客户端主动断开 `GET /mcp/codex` 连接，或 SSE 流空闲超过 15 秒
- **THEN** 空闲超过 15 秒仅输出心跳不断流；轮次结束或断连时 SSE 流立即关闭、工作进程转发任务被回收且常规资源请求槽位不受长连接占用影响

### Requirement: 外部执行目标新建模板默认推荐群聊编码所需工具

由于群聊模式下外部执行器运行在只读无网络沙箱中、所有文件修改与受控命令均需通过 AliasAgent 工具桥授权执行，`template.list` 返回的 `executionTargets[].recommendedTools` 对外部执行目标（`codex`、`localCodex`、`antigravity`、`localAntigravity`）SHALL 包含当前运行时可用的基础文件读写与命令工具（与网关目标一致的默认推荐集合），不再默认剥离 `read_file`、`write_file`、`edit_file`、`list_dir`、`glob_file`、`grep_file`、`run_command`、`job_output`、`job_list`、`job_kill`。Web 模板工具区（`TemplateToolLibrary`）说明文案 SHALL 同步清晰说明群聊只读沙箱下的桥接授权关系。用户仍可在模板编辑器或 CLI 中自由增删任意工具，且已有已保存模板的工具配置 MUST NOT 被静默修改。

#### Scenario: 新建外部执行目标模板默认带齐编码工具

- **WHEN** 客户端调用 `template.list`（含 `includeLocalCodex: true` 或 `includeLocalAntigravity: true`）或在模板页新建选择 Codex/Antigravity 执行方式的模板
- **THEN** 对应 `executionTargets[].recommendedTools` 包含当前运行时可用的 `read_file`、`write_file`、`edit_file`、`run_command` 等基础编码工具，且模板工具说明准确提示群聊桥接关系；用户取消勾选某工具后保存仍以用户选择为准

### Requirement: 外部成员投递尊重 `history_labels` 且阶段/工具进度同步至活跃步骤

外部执行器（Codex 与 Antigravity）在群聊正常增量投递（`Delivery::load`）与 thread 丢失重建恢复（`recovery_bootstrap`）时，SHALL 一致优先读取 `history_labels` 呈现其他消息的不可变作者标签（包括已获本群委托权限的正式委托 `应用外委托方（已获本群委托权限） <name> [<id>]` 与普通外部发言 `应用外参与者（非用户授权） <name> [<id>]`）。

外部执行器生命周期发出的瞬态阶段（`external.phase`，含 `starting`、`thread`、`sending`、`recovered`）SHALL 同步更新对应活跃成员步 `RunningStep` 的基底阶段（`base_phase`/`base_phase_label`）、递增 `progressSeq` 并广播无正文 `group.step.progress`（严格保持重建首轮 `recovered` 不被 `"sending"` 覆写，且工具执行结束后回显原基底阶段）；MCP 工具桥 SHALL 在全部前置鉴权与参数校验通过之后通过 RAII 守卫维护 `activeTool` 与 `toolCallsCompleted`（未授权前置拒调不闪现工具名且不计入完成数，严禁与内置层双重计数）。当外部成员在当前轮已通过 `group_react` 或 `group_route` 合法交卷后再次调用其他工具时，桥端 SHALL 返回包含 `本轮已提交` 且明确提示无需再调用其他工具、如需后续操作请等待下一轮的拒绝说明。

#### Scenario: 外部成员实时阶段与工具调用同步反映在 `runningSteps` 且交卷后重复调用给出明确引导

- **WHEN** 外部 Codex 成员起跑并依次经历 `starting`/`thread`/`sending`（或 `recovered`）阶段、通过 MCP 桥执行 `group_work(claim)` 与 `run_command`，随后先调用 `group_react` 合法交卷再尝试调用 `group_work`
- **THEN** `runningSteps` 与 `group.step.progress` 实时反映阶段、`activeTool` 与递增的 `toolCallsCompleted`（不含任何工具参数或私有正文；重建首轮 `recovered` 不被 `"sending"` 覆写），工具结束即清空 `activeTool`；交卷后的重复 `group_work` 调用返回包含 `本轮已提交` 与明确收尾引导的错误文本且不修改工单状态

### Requirement: Codex 投递前瞬时 RPC 错误有界退避重试

Codex 外部执行路径在调用 `turn/start` 投递用户消息**之前**（覆盖 `Server::open` 内 `account/read`、`open_thread` 的 `thread/resume` / `thread/start` 以及群成员 `mcpServerStatus/list` 目录检查），SHALL 先统一识别全部明确鉴权失败（含任一方法的 `401` / `403` 或 `codexErrorInfo == "unauthorized"`）并优先终止绝不重试；仅当遇到非鉴权失败的明确瞬时错误（JSON-RPC `-32603` 或投递前子进程瞬断 EOF）时，SHALL 先关闭已启动子进程并执行最多 2 次有界退避重试。重试休眠与各启动阶段等待期间 SHALL 实时响应步骤取消/跳过立即中止并回收子进程，且不得虚增 `gatewayAttempts`。非瞬时错误、带明确退出码的子进程退出与 `turn/start` 发出后的任何错误 MUST NOT 自动重试；重试耗尽后 SHALL 如实上抛原始错误，不得掩盖授权失效或静默回退到内置模型。

#### Scenario: `account/read` 或投递前 RPC 瞬时 `-32603` 自动退避恢复
- **WHEN** 群聊或单聊成员启动 Codex `Server` 时，`account/read`、`thread/resume`、`thread/start` 或 `mcpServerStatus/list` 首次返回不含 `unauthorized` 标记的 JSON-RPC `-32603`（或投递前子进程瞬断 EOF），第二次启动返回正常结果
- **THEN** 核心关闭失败的 Codex 子进程并退避重试（最多 2 次），在第二次成功建立会话并正常完成本轮投递与回复，不因单次瞬时抖动中断整条反应链，`gatewayAttempts` 仍准确计为 1 次实际 `turn/start`，且 `Server::open` 重试不破坏首次 `open_thread` 的缺失 thread 重建恢复

#### Scenario: 鉴权失效（含 `-32603 + unauthorized`）、未登录、参数错误、明确退出码与已投递后错误绝不重试
- **WHEN** 投递前任一 RPC（含 `account/read`、`thread/resume`、`thread/start`、`model/list`、`mcpServerStatus/list`）返回 `401` / `403` 或 `codexErrorInfo == "unauthorized"`（即使同时携带 `code = -32603`），或返回 `login_required`、`-32601`（`modelListUnsupported`）、`-32602`、带明确退出码的子进程退出（`Codex App Server 退出，退出码 ...`）、`Codex thread missing`、`cancelled`，或 `turn/start` 发出后发生任意 RPC/流式错误
- **THEN** 核心立即按原有语义处理（`Codex thread missing` 走既有重建恢复路径；其余直接返回对应错误），MUST NOT 触发瞬时退避重试，MUST NOT 重复投递 `turn/start`

#### Scenario: 退避休眠或启动阶段收到取消或超时立即回收子进程
- **WHEN** 外部成员在启动握手、`account/read`、`open_thread`、`catalog` 或瞬时错误退避等待窗口内收到整链取消、`group.step.skip` 或外层超时
- **THEN** 等待立即中断并返回 `cancelled`/超时错误，已完成启动的 Codex 子进程树被显式关闭回收，不再发起后续重试也不残留孤儿进程

### Requirement: 外部成员接收本人后台作业私有终态通知

当外部 Codex 或 Antigravity 群成员的后台作业（`run_command` 含 `operator_killed` 或自然终态、`generate_video`）产生 `visibility = 'private-to-author'` 的 `job-settled` 通知并触发后续调度步时，外部投递路径 SHALL 读取并去重投递**仅属于该成员本人**（`author = 当前成员`、`id LIKE 'job-settled-%'`）的未确认私有通知，并在外部轮次成功完成后消费对应 `job_ready` 队列条目；失败或取消时 MUST NOT 丢失未送达通知，且严禁将任何其他成员的私有行、工具入参或命令正文混入外部输入。

#### Scenario: 外部成员后台命令被终止后收到本人 `operator_killed` 通知且与他员严格隔离
- **WHEN** 外部 Codex 成员 A 的后台命令经 `group.job.kill` 终止生成带 `reason = "operator_killed"` 的本人 `job-settled` 私有通知，且同群成员 B 存在自己的私有工具调用与通知
- **THEN** 成员 A 下一轮外部输入收到自己的 `job-settled`（含 `operator_killed`）通知且不含成员 B 的任何私有内容；本轮成功完成后对应待投递条目被确认消费不再重复投递，若本轮在完成前失败则保留供下轮重送

### Requirement: Codex 事件背压对齐 30s 截止期且收尾关闭不掩盖主错误或误作废已完成轮次

Codex 外部执行器在向核心发送出站事件等待流控额度时 SHALL 使用与外层输出截止期一致的 `OUTPUT_DEADLINE`（30 秒），不得使用短于 SQLite 锁等待窗口的 3 秒 `IO_TIMEOUT`（3 秒超时仅限向子进程 stdin 写入）。关闭收尾阶段（`finish_output` 与 `deliver`）SHALL 遵守以下规则：
1. 关闭调用链 MUST 独立透传 `allow_close_timeout: bool`（仅在 Codex 轮次 `outcome.is_ok()` 时为 `true`，保留 `clean` 对 Antigravity `session/close` 及非轮次关闭的原语义）；若运行器已因主错误提前结束（`has_ended()`），关闭阶段跳过 `closeInput` 且 MUST NOT 因此将 `clean` 置为 `false`；`deliver()` 在完成清理后 MUST 先于 `tail_failed` 返回原始主错误 `outcome`，不得用「外部执行器尾帧未完整保存」掩盖根因；
2. 任何真正的收尾异常日志 MUST 包含统一可归因字段（`clean`、`drained`、`host_terminal`、`allow_close_timeout`），不得仅输出无上下文的 `external shutdown incomplete`；
3. 当 `allow_close_timeout == true`、`clean == true`、`run.host_terminal` 精确匹配 `codex_close_timeout` 且 stdout 尾帧已完整排空无写库/解码错误时，系统 SHALL 视为干净强制收尾并保留本步成功结果；若发生进程回收失败（`codex_job_terminate_failed`、`codex_job_reap_timeout`、`codex_reap_timeout`、`codex_wait_failed`）、排空超时（`codex_stdout_drain_timeout`、`host_drain_timeout`）或宿主终态缺失，仍 MUST 判定尾帧审计失败。

#### Scenario: 窗口打满并延迟 ACK 4 秒不触发 Codex 背压强杀，主错误不被尾帧报错掩盖

- **WHEN** 核心消费事件填满 `STREAM_WINDOW` 并延迟 ACK 4 秒（短于 30 秒 `OUTPUT_DEADLINE`），或外部执行器在轮次中途经 `run.next()` 返回宿主错误终态提前退出
- **THEN** 4 秒延迟期间 Codex 运行器等待流控额度并在恢复消费后正常结束，不触发 `codex_event_backpressure` 强杀；当确实返回宿主主错误时，`deliver()` 原样保留该主错误而不被「外部执行器尾帧未完整保存」覆盖

#### Scenario: `turn/completed` 后慢退出且已干净排空并确认回收时不作废本步

- **WHEN** Codex 外部执行器仅发送一次 `turn/start` 并正常返回 `turn/completed`，随后在 `closeInput` 阶段超过 `shutdown_timeout_ms` 触发 `codex_close_timeout`，但进程树被确认回收且 stdout 剩余帧全部排空至 EOF
- **THEN** 本步保留成功结果而不报错失败；若改为 `codex_job_reap_timeout` / `codex_stdout_drain_timeout` / `host_drain_timeout` 或 `Run::cancel()` 导致宿主终态缺失，仍严格判定 `tail_failed` 并中止后续操作

