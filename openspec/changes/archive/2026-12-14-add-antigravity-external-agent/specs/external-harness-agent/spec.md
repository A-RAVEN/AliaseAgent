## MODIFIED Requirements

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
- **THEN** Codex provider 的进程发现与超时 SHALL 是 **provider 条目字段**：`providers.<名字>.command`（字符串；显式配置优先，缺省/`codex` 走自动发现链：PATH → MSIX 商店包（`Get-AppxPackage -Name OpenAI.Codex` 或 `C:\Program Files\WindowsApps\OpenAI.Codex_*` 前缀匹配 → `<InstallLocation>\app\resources\codex.exe`，**每次启动现解析，MUST NOT 写死版本路径**）→ npm 全局 → 版本管理器 shim（volta / fnm / scoop）；每个候选 SHALL 跑 `--version` 验证可用才采纳，全部落空 SHALL 给可归因错误并列出该 provider 名、试过的位置与结果）、`startup_timeout_ms`（整数，缺省 60000，范围 1000..600000）、`shutdown_timeout_ms`（整数，缺省 5000，范围 100..60000）。后两者的缺省与范围**复用** `lib/models/mcp_config` 的 MCP 连接/关闭超时常量（`kMcpDefaultConnectTimeoutMs` 等），不另编数字。配置结构不拒绝多个 Codex provider 条目，但语义按单个 Codex provider 走（见 `agent-config` 的 Provider definition）；每个条目的 `command` 各自解析；非法值 SHALL 回落缺省并逐键打一行日志；三键 SHALL 写回该 provider 的配置并登记进 `Docs/user-guide/configuration.md` 的键表。进程启动 SHALL 允许使用 `-c, --config <key=value>`（本机 help 已核实 app-server 接受 dotted path）作为备选注入面。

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

## ADDED Requirements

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
