## Context

现状（已读代码核实）：

- 模板配置在 `lib/models/agent_type_config.dart`：`fromJson` 把 `provider` 当**必填字符串**（`json['provider'] as String`），`toJson` 总是写 `provider`；`lib/models/app_config.dart` 的 `agentTypes` 逐项解析。
- 创建路径在 `lib/services/agent_factory.dart`：`resolveCandidate` 要求模板存在、provider 已定义、窗口正整数、工具名都在 `ToolCatalog`；`create` / `createMember` 都返回具体的 `Agent`（`lib/services/agent.dart`），注册表 `AgentRegistry` 也按 `Agent` 存。
- 群聊执行在 `lib/services/group_service.dart`：`ensureMemberAgent` 调 `factory.createMember`，`_runMemberRound` 调 `instance.send(...)` / `assembleMemberView()` / `contextSnapshot`；`lastReactedSeq` 只存在**单条链的内存里**（`_executorLoop` / `_executorLoopParallel` 局部变量），链结束即丢。
- 逐成员投影在 `lib/services/group_view_loader.dart`（只读 `seq > 高水位`、`visibility` 过滤、他人公开行加「Y 说：」前缀），隐私边界是现成可复用的。
- 持久化：`lib/services/database_service.dart` 当前 `_schemaVersion = 14`；`sessions` 有 `workspace` / `owner_member_id`，`group_members` 有 `overrides_json` / `removed_at`，没有任何外部线程字段。
- 无头核心在 `lib/core/headless_core.dart`：`HttpServer.bind(loopbackIPv4, port)` + `_handleHttpRequest` 分发 `/ws` 与静态文件；`kCoreRpcMethodNames` 与 `_registerMethods` 一一对应；`group.view` 返回本次运行内最近一次 `ContextSnapshot`。
- 产品已有 MCP **客户端**（`lib/models/mcp_config.dart`、`lib/services/mcp/`、spec `mcp-client`）；本次要反向当 **MCP server**。

外部事实（本地副本快照：`E:\Temp\codex-docs\`（2026-12-03 应用户要求从 `%TEMP%` 迁至 E 盘），抓取时间 2026-12-01；引用处标注文件与行段）：

- `codex app-server` 默认 stdio 传输，消息是 newline-delimited JSON，JSON-RPC 2.0 **省略 `"jsonrpc":"2.0"` 头**；连接后必须先 `initialize`、再发 `initialized` 通知，否则其它方法被拒（`app-server.txt` 4619–4650、11968–12052、5023–5046）。
- 生命周期 API：`thread/start`（新 thread，参数含 `model` / `cwd` / `approvalPolicy` / `sandbox`，返回 `thread.id`）、`thread/resume`、`thread/fork`、`thread/inject_items`、`thread/revert`、`turn/start`、`turn/steer`、`turn/interrupt`、分页历史 `thread/turns/list` / `thread/items/list`（`app-server.txt` 12486–12715、13975–13990）。
- `turn/interrupt` 的原文：「request cancellation of an in-flight turn; success is `{}` and the turn ends with status: `"interrupted"`」（`app-server.txt` 12711–12713）。
- `turn/start` 支持逐轮覆盖 `model` / `effort` / `cwd` / sandbox policy / `summary`，并成为该 thread 后续轮的默认值；`turn/start.collaborationMode.settings.developer_instructions: null` 表示「用该模式内置指令」（`app-server.txt` 17857–17860、17875–17880）。
- 配置键（`config-reference.txt`）：`developer_instructions` = "string Additional developer instructions injected into the session (optional)."（5900–5913）；`approval_policy` 接受 `never`（5185–5196）；`sandbox_mode` 取值 `read-only | workspace-write | danger-full-access`（9599–9611）；`model_reasoning_effort` 取值含 `low` / `medium` / `high` / `xhigh` / `max` / `ultra`（8463–8467）；`mcp_servers.<id>.url` 是 Streamable HTTP MCP 端点，另有 `http_headers` / `bearer_token_env_var` / `startup_timeout_sec`（7270–7300、7545–7552、7110–7114）。
- `codex exec` 的事件流（`noninteractive.txt` 4532–4543、4705–4760）：默认把 session rollout 落盘，`--ephemeral` 关闭；`--json` 的 stdout 是 JSONL，事件类型含 `thread.started` / `turn.started` / `turn.completed` / `turn.failed` / `item.*` / `error`；`codex exec resume` 复用 session 的 cwd / workspace roots / sandbox，Git 仓库要求可用 `codex exec --skip-git-repo-check` 跳过。
- SDK README（`sdk-readme.md` 100–116、135–160）：thread 持久化在 `~/.codex/sessions`，`resumeThread()` 可重建；`skipGitRepoCheck` 是 **SDK 选项**；SDK 把 `config` 对象压成点路径并用重复的 `--config key=value` 传给 CLI。

本机实测（2026-12-02，主循环；本机有 MSIX 商店版 Codex 桌面应用）：

- 包 `OpenAI.Codex_2p2nqsd0c76g0`（`Get-AppxPackage -Name OpenAI.Codex` 可查，版本 26.1120.6357.0），CLI 在 `<InstallLocation>\app\resources\codex.exe`；实测 `codex.exe --version` → `codex-cli 0.171.0-alpha.13.2`，`~/.codex/auth.json` 存在。`InstallLocation` 含版本号，商店更新会变——**禁止写死全路径**。
- 该 CLI 支持 `codex app-server`（help 实测）：子命令含 `daemon`（start/stop/restart/version 等，本地 app-server 守护进程管理）与 `proxy`（stdio 桥到运行中的 control socket）；`-c, --config <key=value>` 被 app-server 接受，help 原文：「Override a configuration value that would otherwise be loaded from `~/.codex/config.toml`. Use a dotted path」。
- 协议 schema 可本机生成：`codex app-server generate-json-schema --out <DIR>` 实测生成 714 个定义（含 `codex_app_server_protocol.v2.schemas.json`）。从 v2 schema 核实：`ThreadStartParams` 含 `approvalPolicy` / `approvalsReviewer` / `baseInstructions` / `config`（自由对象，additionalProperties:true）/ `cwd` / `developerInstructions`（string|null）/ `ephemeral` / `model` / `modelProvider` / `personality` / `sandbox` / `serviceName` / `serviceTier` / `sessionStartSource` / `threadSource`；`ThreadResumeParams` 含 `threadId` + `approvalPolicy` / `baseInstructions` / `config` / `cwd` / `developerInstructions` / `excludeTurns` / `model` / `modelProvider` / `personality` / `sandbox` / `serviceTier`；`TurnStartParams` **没有** `developerInstructions`（人格是 thread 级参数）；`TurnInterruptParams` / `TurnInterruptResponse` 定义存在；`ThreadTokenUsage` = `{last, total, modelContextWindow}`，另有 `ThreadTokenUsageUpdatedNotification`；`SandboxPolicy` 含 `DangerFullAccess` / `ReadOnly(networkAccess)` / `ExternalSandbox` 等 oneOf 分支；`ThreadStartParams` **没有** `skipGitRepoCheck` 类字段。
- v2 schema 另有 `ModelListParams` / `ModelListResponse`（`model/list`：参数 `cursor` / `limit` / `modelProvider` / `includeHidden`；响应 `data` / `nextCursor`）；`Model` 定义含 `id` / `model` / `displayName` / `description` / `supportedReasoningEfforts` / `defaultReasoningEffort` / `inputModalities` / `isDefault` / `hidden` / `serviceTiers` 等——**推理强度档位按模型给出**。
- 本机 `~/.codex/models_cache.json` 印证（RPC 不可用时的回退数据源）：顶层 `{fetched_at, etag, client_version, identity, models}`；`models` 12 项，每项 `{slug, display_name, description, default_reasoning_level, supported_reasoning_levels:[{effort, description}...]}`——例：`gpt-6.2-sol` 六档 `low` / `medium` / `high` / `xhigh` / `max` / `ultra`。
- PATH 上仍无 `codex`（`where.exe codex` 无结果）；由 D12 的自动发现链解决，不依赖用户手工改 PATH。

## Goals / Non-Goals

**Goals:**

- 把外部 agent harness 变成 **provider 的一种特殊类型**：provider 加 `kind`，用户用该 provider 创建普通模板；模板侧零新字段，`provider` 必填/已定义的不变量不破。首接 Codex，后续 Gemini CLI 只加 provider 类型/适配器，不改上层。
- 单聊与群聊都能用：群聊的候选选择、`@mention`、群主路由、串/并行、链步骤、成员身份与头像等既有机制照常。
- 上下文走 **native-thread 增量**：Codex 自己的 thread 持有历史与压缩，我们只发增量并保留逐成员投影的隐私过滤。
- 结构化 PASS 不退化：外部成员也通过 `group_react` 工具表达沉默/发言，不回到文本哨兵（台账 #29）。
- 零审批全权限：外部 harness 的工具由 Codex 自己执行，本产品不加审批弹窗/沙箱开关（`CLAUDE.md` 的既有硬规则）。
- 不引入未溯源的数字：超时只用既有 MCP 常量派生的配置项；不写重试次数/并发上限/历史窗口等魔数。

**Non-Goals:**

- 不做 Claude Code（用户明确不做），也不留半成品 stub。
- 不实现 Gemini CLI 适配器（只定义接口与配置命名空间，留后续）。
- 不做 Codex 专用分支/专用 UI；所有差异都落在适配器与 kind 判定里。
- 不改群聊调度、群主路由、MCP 客户端、压缩算法、占用环算法。
- 不把外部成员纳入我们的层级压缩/占用环；不写 `AGENTS.md`；不做外部进程的自动重启退避/重试。
- 不做外部 harness 的图片输入（本 change 不含附件转发；UI 按既有「图片未发送」提示，不静默丢图）。
- 不做 MCP 管理界面，也不改 `mcp-client` 的客户端行为。

## Decisions

**D1 — 配置形态：Provider 加可选 `kind`；模板零新字段。**

- `providers.<名字>.kind` 是可选字符串：缺席 / 空串 / `null` ⇒ HTTP provider（`api_key` / `base_url` / `models` / `discovered_at` 全部照旧，现有行为逐字不变）；`"codex"` ⇒ 外部 Codex harness provider；其它非空值 ⇒ **可归因拒绝**并列出支持值。拒绝发生在 provider 保存 / 配置校验 / 候选预检，**不在 `AppConfig.fromJson` 抛错**：一个手误的 kind 不该让整个应用启动失败，但也不能被静默当 HTTP。
- Codex provider **没有** `api_key` / `base_url`；带 `command`（可选，缺省走 D12 发现链）、`startup_timeout_ms`、`shutdown_timeout_ms`（缺省/范围仍复用 MCP 常量）；`models` / `discovered_at` 复用为 Codex 模型目录（D13）。配置结构是 map、写多条 Codex 条目不会被拒，语义、文档与测试按单个 Codex provider 走——多条目没有设计用途（账号隔离挂在成员的 `CODEX_HOME`（D5）而不是 provider；「不同安装」改 `command` 即可）；将来若要 per-provider 账号（如 provider 级 `codex_home` 字段）再单独立项。
- 模板侧**零新字段**：`provider` / `model` / `thinking_effort` / `system_prompt` 全是既有字段；`provider` 仍必填且必须已定义（既有不变量不破）。模板不再有 kind。
- 分流：`resolveCandidate` 查 `template.provider` → provider 条目的 kind；codex ⇒ `ExternalCandidate`（D10）；HTTP ⇒ 现有 provider / 窗口 / `ToolCatalog` 全套。
- 字段映射：`model` → Codex 的模型选择（`thread/start.model` / `turn/start.model`）；`thinking_effort` → Codex 的 effort（`turn/start.effort`）；**不再使用本产品的五档白名单映射**，档位集合遵守 Codex 模型规范（D13 的 `supportedReasoningEfforts`）；`system_prompt` → 人格（D4）；`avatar_path` 照旧只影响界面。
- 模板的 `tools` 在 provider `kind=codex` 下**与内置同语义**（经 MCP 桥暴露，2026-12-05 用户裁定）；`input_modalities` / `max_context_tokens` / 压缩参数是内置管线概念、在 `kind=codex` 下**不参与执行**（窗口/压缩由 Codex 管）；这些键若存在 SHALL 保留不删，实例创建时打一行日志点名「对 Codex provider 不适用」——静默丢用户配置比忽略更糟。
- 备选「kind 在模板上（本 change 第一版）」：**被否**（用户 2026-12-02 拍板 provider 抽象）。理由：会破坏 `resolveCandidate` 的「provider 必填且已定义」不变量、模型只能自由文本、kind 在每个模板重复声明；provider 抽象让「用哪个 harness」跟着供应商走，模板仍是纯模板。
- 更早的备选「独立顶层 `external_agents` 表」：仍否决——模板/会话/成员都按 provider 名引用，另起一张表会让同一件事有两个引用体系。
- 上一版草案的 `agent_types.<名字>.kind` 与顶层 `external_harness.codex.*` 取消；草案未实现，无用户配置迁移。

**D2 — 集成路径 = App Server；每个外部成员一个独立进程。**

- 每家外部 harness 一个长驻进程；Codex 用 `codex app-server`（默认 stdio JSONL）。**每个外部成员/单聊会话一个独立 App Server 进程**：隔离理由是 per-member 的 `cwd`、MCP 服务器令牌、生命周期与崩溃域；schema 已核实 `ThreadStartParams` 有 `developerInstructions`（thread 级人格）与 `config`（自由对象，per-thread 覆盖能力存在），所以人格不必依赖进程级 HOME；`config` 能覆盖哪些键（尤其 `mcp_servers`）仍待 live（见待实测 #3），不把隔离押在未核实覆盖面上。
- 进程首次用到时**懒启动**（不在应用启动时拉起 N 个进程）；一个 runner 同时最多一个在途 turn（与内置 `Agent` 的「同实例单轮」一致）。进程死亡后该轮失败并给可归因错误；**下一次用户轮**重新启动（这是用户动作触发的重试，不是自动重试）。
- 备选「`codex exec --json` + `codex exec resume`（每轮起进程）」：否决。控制面不足：没有 `thread/revert`、没有 `thread/inject_items`、没有分页历史；每轮冷启动、无法在途 `turn/interrupt`。这些正是群聊/长任务需要的。
- 备选「所有外部成员共用一个 App Server 进程」：否决。cwd、MCP 令牌、生命周期与崩溃域都是进程级，共用会让 A 成员的令牌/工作目录/崩溃影响 B；人格虽然是 thread 级，但不构成共用进程的理由。
- 进程启动命令与超时走配置（D12），不写死在代码里。
- **Windows 启动形态**：MSIX 商店版是包内原生 `codex.exe`（`<InstallLocation>\app\resources\codex.exe`），没有 `.cmd` 包装问题；但 `InstallLocation` 含版本号，**每次启动必须现解析**，禁止写死。npm 安装才可能遇到 `codex.cmd` / `codex.ps1`，遇到时用 `cmd.exe /c` 启动（不是 shell 拼串，参数仍按列表传）。magpie 先例（其二进制字符串实证）：内置已知安装位置目录表逐个探测（含 `\WindowsApps\OpenAI.Codex` 前缀、`/usr/lib/deepseek-harness-desktop`、各 `.app` 包），并驱动 Codex 桌面应用自己的 app-server（多条 "restarting the Codex app's app-server" 字符串）——证明「按已知位置目录探测 + `--version` 验证」可行；本 change 采用同一先例并加 PATH/npm/版本管理器候选。
- **stdout 只当 JSONL**：非 JSON 行（例如外部程序往 stdout 打日志）SHALL 记一行日志并继续读下一行，MUST NOT 因一行坏数据把整轮判死；stderr 逐行进日志但 MUST NOT 被当成失败信号（与 `mcp-client` 的 stdio 口径一致）。
- 进程生命周期管理参考在途 change `add-background-command-jobs` 的模式（懒启动、显式终止、完成等待、可观察状态），但本 change **不依赖它先落地**：外部 harness 进程全在 Dart 侧用 `dart:io` 管理，不改 C++ 异步 subprocess / job 登记处。

**D3 — 上下文 = native-thread 增量特例（2026-12-02 用户拍板，推翻旧的「无状态每轮」）。**

- 每个外部成员（单聊会话同理）一条 Codex 持久 thread；`thread_id` 落库（D8）。重启/进程替换后用 `thread/resume` 续上。
- **首轮 bootstrap**：新 thread 在 `thread/start` 带人格（D4 的 `developerInstructions`）；第一条 turn 输入包含情境（单聊/群名、当前工作区路径）、**群名册**（群聊时；只含显示名）、以及当前触发它的公开消息（若有）。**不设「最近 N 条」窗口**——设计里没有可溯源的 N；更早的公开上下文由共享工作区的文件与后续增量承担，bootstrap 文本明确说「更早的历史不在本 thread 里」。
- **之后只发增量**：
  - 单聊：自 `external_last_seq` 之后的**新用户消息**（助手自己的回复已在 Codex thread 里，不回灌）。
  - 群聊：该成员自 `external_last_seq` 之后的**新公开行**，经现成的逐成员投影规则过滤（`GroupViewProjection` / `GroupViewLoader` 的同一套：他人私有行剔除；他人公开行加「Y 说：」；用户消息原样），再**去掉本人作者的行**（Codex thread 已有），最后把这一批按 seq 顺序拼成一条 user 输入（每条带归属前缀）。
- **压缩主权让渡**：外部成员不建 `summary_nodes`、不产出 `ContextBreakdown`、不画占用环；Codex 自己的 auto-compact 负责它的 thread 窗口。我们的数据库历史只服务 UI 时间线与群聊投影。
- **投递语义是 at-least-once**：`external_last_seq` 只在 `turn/completed` 成功后推进；turn 失败/被杀时水位不动，下一轮会重发同一批增量（宁可重复，不可丢）。重复的公开行对 Codex 是「又说了一遍」，可接受；这一点写进用户文档的已知限制。
- 备选「每轮无状态、发全量投影」：否决（用户 2026-12-02 拍板推翻）。会重复发送历史、成本随对话线性增长，且与 Codex 的 thread 机制打架。
- **外部成员可担任群主（2026-12-05 用户裁定）**：群主合并轮在外部 runner 上执行——turn 输入带路由纪律段与群名册（与内置 `kGroupRouteInstruction` 同语义），`group_route` 经 MCP 桥交卷（三字段 `{pass, message, members}`，schema 与内置逐字一致）。桥对群主成员同时挂 `group_react` 与 `group_route`，**按轮类型校验**：反应轮只收 `group_react`、群主轮只收 `group_route`，交错调用回 `isError` 一行点名本轮该用哪个；闩锁 / `isError` 一行 / 提醒 turn 无上限的纪律与 `group_react` 完全相同（提醒句相应为「请以 group_route 收尾。」）。波次屏障、预算计次、自我提名过滤、空白不敏感名单匹配全在 `group_service` 侧、与 runner 无关，零特判复用。**历史**：旧「v1 不能当群主」限制是用户早已否决、助手口头同意却未落盘、之后又复活过两次的废案——2026-12-05 用户第三次否决并定性「这不是新需求，是原始需求未交齐」；已记入 `Docs/rejected-approaches.md`，永不重提。

**D4 — 人格注入：thread 级 `developerInstructions`；不写 `AGENTS.md`。**

- 值 = 模板 `system_prompt` +（群聊时）`kGroupMemberIdentityPrompt(成员显示名)` + `kGroupMemberRolePrompt` 的等价内容；**模板名不进模型可见处**（沿用群聊 spec 的身份锚禁入规则）。
- **主通道（本机 schema 已核实，2026-12-02）**：`thread/start` 与 `thread/resume` 的 **`developerInstructions`** 参数（`ThreadStartParams` / `ThreadResumeParams` 均含该字段，string|null）。人格是 **thread 级**参数：新 thread 在 `thread/start` 传；进程重启 / resume 时在 `thread/resume` **重新供给同一值**；模板或成员重建后新 thread 用新值。`TurnStartParams` **没有** `developerInstructions`（本机 v2 schema 核实），所以不存在「每轮现传」字段——原待实测 #1 的字段位置已核销；resume 时重新供给是否覆盖旧值仍要 live 确认（见待实测 #1）。
- **进程级 `config.toml` 的 `developer_instructions` 降为备选**：只在 live 发现 thread 级参数不生效、或某版本不认该字段时用；不作为默认路径。
- **每轮情境头保留**：把本轮纪律（自愿反应 / 必应）、当前群名册、身份提醒写进 turn 输入的第一段；它是每轮会变的部分，不是人格的替代。
- **不写 `AGENTS.md`**（不污染用户工作区）；**不用** `model_instructions_file`（它会替换内置指令，语义不同）；`instructions` 键是「Reserved for future use」，不用。
- 模板改动对运行中的外部成员**不热更新**：单聊切模板/群成员改模板都会重建实例（沿用现有路径），重建后新 thread 用新人格；仅保存模板不重建（文档写清）。

**D5 — MCP 桥 = 通用工具面（我们当 server；2026-12-05 用户裁定扩面）。**

- 无头核心在既有 loopback HTTP 监听器上挂一个 **Streamable HTTP MCP server**（`_handleHttpRequest` 增加路由，例如 `/mcp/<token>`）。工具分三类：① `group_react`（群成员反应轮交卷，`input_schema {pass: boolean, message: string}` 与内置逐字一致）；② `group_route`（仅群主成员挂，群主合并轮交卷，三字段 schema 与内置逐字一致）；③ **模板勾选的全部应用工具**（browser 四件套 / 文件 / 命令 / `spawn_subagent` 等，与内置同一 `ToolCatalog` 目录、同一份勾选语义）——`tools/list` 按该成员（或单聊会话）模板的 `tools` 勾选生成，`tools/call` 经桥转发 sidecar 既有工具执行路径，结果文本与截断标记**原样透传**，执行错误回 `isError: true` 一行（原因 + 重调提示，不复述 schema）。**单聊会话同样注入桥**（只挂第 ③ 类应用工具；交卷工具没有单聊语义，不挂）。
- **调用者身份 = 每成员令牌**：token 用 `uuid` 生成的 v4 UUID（既有依赖），在内存里映射到 `(groupId, memberId)`；URL 路径携带 token，不把成员 id 作为工具参数（模型无法伪造别人的身份）。未知/失效 token ⇒ MCP 错误，不改任何群状态、不写任何行。token 只在成员进程的配置里出现，**日志与错误文本一律脱敏**。
- 令牌传递方案（依赖待实测：`CODEX_HOME`/auth 复用、`config` 可覆盖键范围）：
  - **方案 A（推荐）**：每成员一个独立 `CODEX_HOME`（应用数据目录下按成员/会话 id **稳定命名**，重启复用同一目录——不能用随机临时目录，否则 `thread/resume` 找不到 rollout），启动前写入该成员的 `config.toml`：`[mcp_servers.aliasagent]` + `url = "http://127.0.0.1:<corePort>/mcp/<token>"`。配置键 `mcp_servers.<id>.url` 是已核实的 Streamable HTTP 端点；进程级隔离，不依赖 per-thread 覆盖；人格已走 thread 级 `developerInstructions`，独立 HOME 主要承担 MCP 注入 / auth / sessions 隔离。登录态复用**已落地（13.4）**：`prepare()` 从用户真实 Codex home 同步 `auth.json`（目标缺失或源较新才覆盖，成员自己刷新过的副本不回滚；源缺失打可归因日志不阻断）——不同步则成员进程对 api.openai.com 全部 401（真实 GUI 验收抓到）。
  - **方案 B（备选）**：共用用户 `CODEX_HOME`，启动参数用 `--config mcp_servers.aliasagent.url=...` 注入。本机 `codex app-server --help` 已核实接受 `-c, --config <key=value>`（help 原文：「Override a configuration value that would otherwise be loaded from `~/.codex/config.toml`. Use a dotted path」），所以该注入面可用；优点：登录态/rollout 沿用用户目录；缺点：每个成员进程仍要各自带自己的 `--config`，且 `~/.codex/sessions` 会混入外部成员的 rollout。
  - **方案 C（不作为首选）**：`ThreadStartParams.config` 自由对象字段已核实存在（per-thread 覆盖能力存在），能覆盖哪些键（尤其 `mcp_servers`）待 live；即使覆盖面足够，进程级隔离的其余理由（cwd、令牌、生命周期、崩溃域）不消失，因此仍保留「每成员一进程」，per-thread config 作为后续优化。
- **PASS 语义原样保留**：`pass=true` ⇒ 不写公开行、`group_react` 本身不写 tool 行；`pass=false` + 非空 `message` ⇒ 公开行；空 `message` ⇒ `empty` / `forced_empty`；强制轮 `pass=true` ⇒ `forced_pass`。**绝不回退文本 `[PASS]` 匹配**（台账 #29）。
- **交卷纪律 = 内置现行口径**（2026-12-04 随 persistent-group-owner 落地的「交卷普通工具化」：错误走返回值、无上限；旧的 `kMaxGroupReactRetries` 纠正轮/超限 failed 机制已从内置删除，本设计同步废除，不再引用该常量）。轮只在**有效交卷**或**用户取消**时结束。MCP 桥上的映射：
  - **调用合法** ⇒ 桥闩锁该决定并回正常 MCP 结果（如「已记录：本轮发言。」）；**首个合法调用即闩锁**（内置在有效交卷处结束本轮、其后的调用不可能存在，闩锁是它的外部等价），同 turn 后续 `group_react` 调用回 `isError` 结果「本轮已交卷，后续调用被忽略。」；
  - **调用非法**（`pass` 非布尔 / `pass=false` 时 `message` 缺失或非字符串）⇒ 回 `isError: true` 的 MCP 结果，文本与内置同款极简一行：原因 + 「修正后重新调用 group_react。」（措辞对齐 `groupReactErrorResult`）；不计数、不另加纠正提示词文本块、不复述 schema；
  - **turn 完成仍无合法交卷** ⇒ runner 追加一个输入**恰为** `kGroupReactReminder`（「请以 group_react 收尾。」）的新 turn，无次数上限，直到合法交卷或用户取消；MUST NOT 因「一直没交卷」把该步记 `failed`（`missing_group_react` / `invalid_group_react` 不再作为终态 step 错误，只可能作为一行错误返回文本里的原因出现）。
- 备选「解析 Codex 输出文本里的 `[PASS]`」：否决，台账 #29 已证伪（模型会说话术，纯文本哨兵不可靠）。
- 备选「让 Codex 通过 shell 调我们的 CLI」：否决——权限面更大、结构化更差、Windows 引号/转义更脆。

**D6 — 工具与沙箱：应用工具经桥全面对齐 + Codex 自带工具并存；零审批全权限。**

- **应用工具（2026-12-05 用户裁定，废除旧的「不注入」条款）**：模板 `tools` 勾选与内置成员**同语义**——勾选什么，桥上就暴露什么（D5 第 ③ 类），包括 browser 四件套、文件、命令、`spawn_subagent`；「Codex 自带等价物」不构成排除理由（用户原话：「codex 有自己的工具不是你从设计上不给它暴露工具的理由」「这事不归你管」），配不配重复工具是用户在模板设置里的自由。旧条款「不走 ToolCatalog、不注入」是助手自造缩水，废除。
- **工具执行上下文**：应用工具在 sidecar 执行需要上下文——按成员句柄（或单聊会话句柄）`ensureContext` 一个**工具执行专用** sidecar 上下文（工作区 = 会话/群工作区，随 13.3 的对齐路径与 runner 的 `_workspace` 同源同步）；它只承载工具执行，不做消息投影、不建 LLM 上下文（「外部成员不建 sidecar 上下文」的旧表述精确化为「不建投影/压缩语义上的上下文」）。浏览器会话按同一句柄隔离，与内置成员同语义。
- 沙箱/审批对齐本产品的「零审批全权限」设计：`thread/start` 的 `approvalPolicy = "never"`、`sandbox = "danger-full-access"`（配置键取值已核实：`approval_policy` 接受 `never`，`sandbox_mode` 允许 `danger-full-access`；`thread/start` 示例用 `approvalPolicy` / `sandbox`，`app-server.txt` 13975–13990）。**不加**审批弹窗、权限模式或危险命令拦截。
- 工作目录 = 会话/群工作区（复用 `custom-workspace` 已归档的 `sessions.workspace`；单聊取该行、群成员取组共享工作区；NULL 时用既有缺省 `ConfigService.homeDir`）。进程 `cwd` 与 `thread/start.cwd` 都设成它，成员没有私有工作区。
- **Git 仓库要求**：`codex exec` 的「Git repository required」与 `--skip-git-repo-check` 已核实（`noninteractive.txt` 5340–5351），SDK 的 `skipGitRepoCheck` 也已核实（`sdk-readme.md` 110–116）；本机 v2 schema 的 `ThreadStartParams` **没有** `skipGitRepoCheck` 类字段（2026-12-02 核销「没有该字段」），app-server 模式是否仍检查 git 仓库待 live（#6）。我们**不**在用户工作区里 `git init`（污染用户目录，用户没同意）。若 App Server 真的拒绝非 git 工作区：该轮失败并给可归因错误（点名工作区路径与「Codex 要求 git 仓库」），文档写明；若找到等价配置键，则按配置键关闭检查。
- 不支持附件：本 change 不向 Codex 传图片；`acceptsImages=false`，UI 走既有「图片未发送」提示（不静默丢图）。

**D7 — 事件翻译：Codex 事件流 → 我们的历史行。**

- 适配器消费 App Server 的通知（`item/started`、`item/completed`、`item/agentMessage/delta`、`turn/completed`、`turn/failed`、`error` 等；`app-server.txt` 12004–12026、20659–20690），翻译成现有 `AgentCallbacks` 与历史行：
  - `thread/started`（或 `thread/start` 结果）⇒ 持久化 `thread_id`。
  - `turn/started` ⇒ `onStreamingChanged(true)`。
  - 思考项（reasoning）⇒ 群成员 `private-to-author` 的 thinking 行；单聊按内置中间行形态（public assistant 行）。
  - 工具项（command execution / file change / MCP tool call / web search / plan）⇒ `ToolCallActivity` + `onToolCall` / `onToolResult`；落库形状沿用内置：群成员写 private 行（`tool_calls` JSON，`thinking_json` 视情况），单聊写 public 中间 assistant 行。**`group_react` 自身的调用不写 tool 行**（与内置一致，它是结构化终态，不是普通工具）。
  - `item/agentMessage/delta` ⇒ `onChunk`；`item/completed`（agent message）⇒ 候选最终文本。
  - `turn/completed` ⇒ 写最终公开/助手行（群成员：`author=memberId`、`public`、**只存正文**，**除非本轮 `group_react` 判定为沉默**；单聊：assistant 行，聚合 `tool_calls` / `thinking_json` 与内置一致），`usage` → `AgentMetering`（本机 schema 已核实 `ThreadTokenUsage` = `{last, total, modelContextWindow}`；`last`/`total` 如何映射到我们的 input/output 计待 live #8，缺字段按 0 并打一行日志，不编造）。
  - `turn/failed` / `error` ⇒ `AgentRunResult.failed`，错误文本含 turn id 与原因；**不写公开行、不伪造成功**。
- **未知 item/notification 类型不许静默丢**：写一条 private 文本行注明类型名（UI 可见），并每类型只打一次日志（避免刷屏）。
- 复用现有 `MessageRepository` / `SessionRepository.touch` 写库路径；不新造第二套历史表。
- 群聊的公开回复纪律（自包含、第一人称、系统自动署名）由 D4 的 thread 级 `developerInstructions` + 每轮情境头承载；群聊的最终公开内容以 `group_react.message` 为唯一来源（D5），单聊以最终 agent message 为准。

**D8 — 持久化：schema v14→v15，thread_id + 增量水位。**

- 加四列（全部可空、无回填）：
  - `sessions.external_thread_id TEXT`
  - `sessions.external_last_seq INTEGER`
  - `group_members.external_thread_id TEXT`
  - `group_members.external_last_seq INTEGER`
- **为什么在简报的 `external_thread_id` 之外加 `external_last_seq`**：增量投递需要跨重启的**持久水位**。简报 D3 说的 `lastReactedSeq` 是 `_executorLoop` 的局部变量、链结束即丢；只存 thread_id 会导致重启后要么重发全量公开行、要么漏发。水位是 thread 的配套事实，和 thread_id 同一张行、同一迁移最自然。
- `Session` / `GroupMember` 模型暴露字段；`SessionRepository` / `GroupMemberRepository` 各加「原地写 external 状态」的方法，**必须核对恰好一行被更新**（沿用 `updateWorkspace` 的 `updatedRows` 先例：0 行显式失败，不静默 no-op）。
- 清理规则：单聊切模板（`session.switchTemplate`）与群成员改模板/覆盖层（`group.member.update` 重建实例）⇒ 清空该行 external 字段（新人格/新进程 ⇒ 新 thread + bootstrap）；同一模板的普通轮不清。内置模板行的 external 字段恒为 NULL。
- 迁移只 `ALTER TABLE ADD COLUMN`，不删行、不改既有列；新建库 `_onCreate` 与 `openAt` 测试路径镜像同一份 schema；重复打开幂等。
- 不在 `group_members` 上加外键指向 thread（thread 是外部进程的字符串，不是本库实体）。

**D9 — 取消与恢复。**

- **取消**：优先 `turn/interrupt`。本机 `codex-cli 0.171.0-alpha.13.2` 的 v2 schema 含 `TurnInterruptParams` / `TurnInterruptResponse`（2026-12-02 已核实）；文档语义是「request cancellation of an in-flight turn; success is `{}` and the turn ends with status: `interrupted`」。发出后在 `shutdown_timeout_ms` 内等 `turn/completed` 的 `interrupted` 状态收尾（等待上界复用同一个配置键，不另造数）；超时/无响应 ⇒ **兜底杀进程树**（Windows `taskkill /PID <pid> /T /F`，沿用 MCP stdio 关闭的既有做法）。取消返回 `AgentRunResult.cancelled`，不写公开行；已产生的私有行保留。
- **杀进程留半个 turn**：rollout 里可能留下未完成 turn，`thread/resume` 后的行为待实测 #4。恢复策略：先 `thread/resume`；若成功，下一轮只发水位之后的增量（半个 turn 的内容可能已在 thread 里，重复可接受）；若 resume 报错/thread 不存在，走下一行。
- **thread 丢失恢复**：`thread/resume` 失败（rollout 被删/损坏/thread_id 失效）⇒ 开新 thread（`thread/start` 带当前人格）+ bootstrap 情境（群名册 + 当前触发消息），把 `external_thread_id` 换成新的、水位重置到「bootstrap 覆盖到的最新 seq」，并写一行可归因日志（点名旧 thread id 与失败原因）。**不静默假装历史还在**；成员视图/用户文档说明「更早的 native 历史不可恢复」。
- 不做自动重试计数、不做指数退避：每次恢复都由一次用户轮触发；失败就如实失败，下一轮再试。

**D10 — 执行缝：抽最小接口，推荐「接口 + 工厂分流」，不做 Codex 专用分支。**

- **推荐形状**：抽出 `AgentRunner` 最小运行接口，`Agent` 实现它（行为逐字不变），新的 `ExternalHarnessRunner` 也实现它；`AgentRegistry` / `AgentSessionController` / `GroupService` / `HeadlessCore` 只依赖接口。接口面（按现有真实调用点收敛，不多给）：
  - 身份/状态：`handle`、`sessionId`、`agentTypeName`、`member`（`GroupMemberContext?`）、`callbacks`（可写）、`isStreaming`、`isRetiring`、`metering`、`contextSnapshot`、`compactionStatus`；
  - 生命周期：`ensureContext({defaultWorkspace, validateWorkspace})`、`restore()`、`assembleMemberView()`、`memberViewForRound()`、`setWorkspace()`、`waitForRounds()`、`cancel()`、`dispose()`、`retire()`、`waitForRetirement()`；
  - 执行：`send(text, {attachments, writeUserMessage, reaction, mustRespond, groupRoute}) → AgentRunResult`（`groupRoute` 是 persistent-group-owner 落地的群主合并轮参数。**2026-12-05 裁定后**：外部群主合法 ⇒ `ExternalHarnessRunner.send` 收到 `groupRoute: true` SHALL 正常执行群主合并轮（D3：路由纪律段 + 名册进 turn 输入、`group_route` 经桥交卷）；「必须搭配 `reaction`」的参数校验与内置一致）。
- 工厂：`resolveCandidate` 先解析 `template.provider`（provider 必须存在/已定义，既有不变量保留）；provider kind 缺席/HTTP ⇒ 现有 provider/窗口/`ToolCatalog` 校验；provider kind=codex ⇒ 新的 `validateExternalCandidate(provider, template)`（provider kind 合法、model 非空、适配器可用、附件不支持），返回一个 `ExternalCandidate`；`create` / `createMember` / `ensure` 返回 `AgentRunner`。
- `ExternalHarnessRunner` 的实现要点：`ensureContext` 不建 sidecar 上下文（只记录工作区）；`restore` 不读全量历史；`assembleMemberView` 对它是空操作（增量由 D3 的投递源提供）；`contextSnapshot` 恒 `null`（成员视图给外部占位）；`send` 组装 bootstrap/增量、跑一个 App Server turn、翻译事件、返回 `AgentRunResult`；`cancel` 走 D9；`dispose` 停进程。
- **备选「只在工厂里分支、上层继续用 `Agent`」**：否决。`GroupService.ensureMemberAgent`、`_runMemberRound`、`AgentRegistry`、`AgentSessionController`、`HeadlessCore._handleAgentSend` 全都写死了 `Agent`；不抽接口就得在每一处插 `if (isExternal)`，分支会扩散到取消/销毁/开关/快照/模板切换。
- **备选「让 `ExternalHarnessRunner` 继承 `Agent`、把无关字段塞空」**：否决。`Agent` 是数千行的实现，有大量不变量（sidecar 句柄、压缩、历史、工具循环），子类要伪造一大片状态，必然出现「看起来是 Agent、实际不能压缩」的半对象。
- **备选「另起 `ExternalMemberService` 绕过工厂/注册表」**：否决。单聊 `agent.send` 也要外部种类；绕过注册表会让取消/销毁/切换模板各有一套路径。
- 命名保留 `AgentRegistry`（历史上叫这个），只把元素类型改成 `AgentRunner`；若嫌名不副实可在实现时加注释，不做大范围重命名（减少 diff）。

**D11 — 界面范围：最小包含，不拆后续 change。**

- **web Providers 页**：可添加/编辑 **Codex 型 provider**——名称、类型选择（HTTP / Codex）、Codex 时可选的 `command` 与两个超时；Codex 时隐藏网关地址与密钥控件（不写 `base_url` / `api_key`），保留「探测」入口（走 D13：`model/list` → `models_cache` 回退），显示模型条目数/档位与失败原因。HTTP provider 的现有表单与行为逐字不变。
- **web 模板编辑器**：provider 下拉照常列出全部 provider（含 Codex）；选中 Codex provider 时，模型与思考强度改为下拉——模型来自该 provider 的 `models`（为空则先触发一次 D13 探测），effort 来自所选模型的 `supportedReasoningEfforts`、缺省预选 `defaultReasoningEffort`；**工具勾选保留**（与内置同语义，决定桥上暴露哪些应用工具——2026-12-05 用户裁定）；隐藏模态/窗口/压缩阈值控件（这些对 Codex provider 不适用）；保留系统提示词（人格）与头像。探测与缓存都失败时退回模型自由文本并给**可见提示**（MUST NOT 静默）；HTTP provider 的编辑器逐字不变；**不再有「种类」下拉**。
- **外部成员卡**：不画占用环，显示可读「外部」徽标（文本，非仅颜色）；工作状态徽标照旧（`group.list` 的 busy 仍来自链/服务）。
- **成员视图**：外部成员不返回假的 `ContextSnapshot`，`group.view` 给 `{external: true, notice}` 形状；界面显示「上下文由 Codex 原生 thread 管理，本视图不显示占用环；更早的 native 历史在 thread 丢失后不可恢复」，MUST NOT 复用「本次运行内没发过言」的文案。
- **Flutter 桌面模板编辑器**：本期不提供 provider 类型选择；打开一个 `provider` 指向 Codex 型 provider 的模板时只读展示并提示「Codex provider 的模板请在 web 管理屏编辑」，禁用保存——避免 Flutter 侧仍按 HTTP 目录/密钥校验而误判。
- **不拆分的理由**：没有 Providers 页的 Codex 类型，用户只能手改 `config.json` 才能创建 Codex provider（产品已有 Providers 页，这等于功能不可达）；模板编辑器没有 provider 驱动的模型/档位下拉，用户只能盲填 Codex 模型名；不画「无环」会让成员卡永久显示「没有快照」占位，等于说谎。三处都小、都局部，拆出去只会留下半可用的功能。
- 群聊成员卡的齿轮面板：外部成员的「工具子集」覆盖**与内置同语义**（收窄桥上暴露面——2026-12-05 用户裁定，废除旧的「隐藏+忽略」条款）；提示词追加与思考强度照常生效。群主选择入口对外部成员**不再禁用**（外部可任群主，见 D3）。

**D12 — Codex provider 的进程发现与超时：字段在 provider 条目上。**

- Codex 型 provider 条目（`providers.<名字>.kind = "codex"`）承载 harness 安装配置；**原 `external_harness` 顶层块取消**，字段搬到 provider 条目：
  - `command`：字符串；**显式配置优先**（可执行文件/绝对路径；用户装了 CLI 但自动发现不到时改这里）。缺省（`"codex"` 或缺席）走**自动发现链**，按顺序逐个候选并跑 `--version` 验证可用才采纳：① PATH（`Get-Command codex` / `where codex` 等价）；② MSIX 商店包：`Get-AppxPackage -Name OpenAI.Codex`（或 glob `C:\Program Files\WindowsApps\OpenAI.Codex_*` 前缀匹配）→ `<InstallLocation>\app\resources\codex.exe`，**每次启动现解析，禁止写死版本路径**；③ npm 全局（`%APPDATA%\npm\codex.cmd` 与 `node_modules\@openai\codex`）；④ 版本管理器 shim（volta / fnm / scoop）。全部落空 ⇒ 可归因错误，列出试过的位置与各自的 `--version` 结果；发现逻辑 SHALL 有单测（假目录布局），MUST NOT 依赖真实安装。
  - `startup_timeout_ms`：整数毫秒；缺省 `60000`、范围 `1000..600000`——**直接复用** `lib/models/mcp_config.dart` 的 `kMcpDefaultConnectTimeoutMs` / `kMcpMinConnectTimeoutMs` / `kMcpMaxConnectTimeoutMs`（同一产品里既有的启动等待常量，不另编数）。
  - `shutdown_timeout_ms`：整数毫秒；缺省 `5000`、范围 `100..60000`——复用 `kMcpDefaultShutdownTimeoutMs` / `kMcpMinShutdownTimeoutMs` / `kMcpMaxShutdownTimeoutMs`（MCP stdio 关闭的既有常量）；同时用作**取消中断的等待上界**（同一个键，不另造数）。
- **`command` 在 provider 条目上解析**（按单个 Codex provider 语义走，见 D1）；HTTP provider 上出现这三个键 SHALL 被忽略并打一行日志（不是 HTTP provider 的配置面），MUST NOT 影响 HTTP 行为。
- 非法值一律回落缺省并逐键打一行日志（与 `core.port` / `mcp.*` 的回落口径一致）；三个键只在 Codex provider 的 `toJson` 中写回（可在 `config.json` 里发现），并**必须**进 `Docs/user-guide/configuration.md` 的键表（守卫见 tasks）。
- **不设**：重试次数、并发上限、空闲回收时间、bootstrap 历史条数、turn 超时——这些没有可溯源依据；进程数由「每个外部成员一个进程」这条结构决定，不是可调参数。turn 没有超时：长任务是外部 agent 的本职，用户可随时取消（D9）。

**D13 — Codex 模型与档位发现（`provider-model-discovery` 扩展）。**

- 数据源优先级：① 短生命周期 app-server 连接的 **`model/list` RPC**（`ModelListParams`：`cursor` / `limit` / `modelProvider` / `includeHidden`；响应 `data` / `nextCursor`，按 `nextCursor` 取完）→ 把 `Model` 映射成现有 `ModelCatalogEntry`（`id`、`displayName`、`inputModalities`、`supportedReasoningEfforts` → `reasoningEfforts`、`defaultReasoningEffort` → 新增可选字段 `defaultReasoningEffort`），写回 `providers.<名>.models` + `discovered_at`；② RPC 不可用（离线 / 未登录 / 版本不支持）⇒ 解析 `~/.codex/models_cache.json`（顶层 `{fetched_at, etag, client_version, identity, models}`；每项 `{slug, display_name, description, default_reasoning_level, supported_reasoning_levels:[{effort,description}]}`）→ 同一映射写回；③ 两者都失败 ⇒ 保留旧目录；若连旧目录都没有，模板编辑器退回模型自由文本并给**可见提示**（不静默），effort 也允许自由文本/留空。
- 模板编辑器选中 Codex provider 时：模型下拉 = 该 provider 的 `models`（为空则先触发一次 D13 探测）；effort 下拉 = 所选模型的 `reasoningEfforts`，缺省预选 `defaultReasoningEffort`；运行时经 `turn/start.effort` 投递。**不再用我们的五档白名单**过滤/映射 Codex 档位。
- Provider 页「探测」对 Codex provider SHALL 走 D13；`provider.probeFetch` 向导仍只服务 HTTP provider。
- 短生命周期连接 SHALL 在查询后关闭进程；不得为发现而长期保留一个 App Server 进程。`model/list` 的分页不设自造上限，按 `nextCursor` 取完。

## Spec Delta 落点（每份 delta 的理由）

- `external-harness-agent`（全新，全 ADDED）：这是**新的执行形态**，不属于任何既有能力——进程/thread/增量/事件翻译/MCP server 桥/零审批工作目录/取消恢复都收在这里。入口是 **provider kind=codex**（模板零新字段）。新能力在归档时才建主 spec，故现在只写 delta。
- `agent-config`（MODIFIED「Provider definition」）：`kind` 是 **provider** 的配置属性；既有要求写着 `api_key` 必填、`base_url` 可选，Codex provider 必须豁免，所以 MODIFIED 那一条。模板的「provider 必填且已定义」不变量保持不变，因此**不再**改 `Agent Type definition`。
- `provider-model-discovery`（ADDED「Codex 型 Provider 的模型与档位发现」）：Codex provider 的模型目录不来自 `GET /v1/models`，而来自 `model/list` RPC / `models_cache.json` 回退；这是该能力内的新发现机制，必须独立成条。
- `agent-runtime`（MODIFIED「统一创建、注册与销毁 Agent」+ ADDED「Codex provider 的执行分流」）：工厂/注册表/`AgentSessionController` 的静态类型必须从具体 `Agent` 变成运行接口，这是既有要求的真实行为变化（MODIFIED）；`resolveCandidate` 按 provider kind 分流、外部种类不建 sidecar 上下文 / 不走 ToolCatalog / 不参与压缩/占用环，是新行为（ADDED）。
- `agent-group-chat`（ADDED「外部 harness 成员」）：外部成员如何进候选/mention/群主路由/串并行、增量投递、PASS 桥、成员卡/成员视图的外部呈现，全部是组聊能力内的新增语义；其中「成员卡无环」「成员视图外部占位」用显式适用范围条款覆盖既有要求，避免第二重 MODIFIED；「外部成员可任群主」为 2026-12-05 用户裁定后的正面条款。
- `session-persistence`（ADDED「外部线程列」）：四列是新的持久化约定，必须独立成条；v15 迁移语义（无回填、唯一行、清空规则）也在这里。没有改任何既有列/既有表。
- `agent-template-management`（MODIFIED「模板字段在保存前校验」+ ADDED「Codex provider 模板的桌面端只读呈现」）：保存校验必须按 **provider kind** 分支（provider 仍必填、已定义；Codex provider 下工具/窗口/档位白名单不再按内置规则校验）；Flutter 桌面编辑器对 Codex provider 的模板只读是新的界面行为（ADDED）。
- `web-management-ui`（ADDED「Codex 型 Provider 的管理与探测」+「模板编辑器的 provider 驱动模型/档位」）：Providers 页需要 Codex 类型与探测；模板编辑器要在既有 provider 下拉基础上按 kind 切换模型/档位数据源。HTTP provider 的既有行为不变，故用 ADDED 而不是改既有整段。
- `user-documentation`（ADDED「外部 harness agent 的用户文档」）：新用户文档、README 索引、`configuration.md` 的 provider 字段与可失败守卫；这是既有用户文档能力的增量。
- 不改 `mcp-client`：那份规范规定 AliasAgent 作为 MCP **客户端**的行为；本 change 是**服务端**，放在新能力里，避免把两种方向混成一份规范。
- 不改 `context-compaction` / `context-occupancy-ring`：外部成员根本不产生本产品的 `summary_nodes` / `ContextBreakdown` / `ContextSnapshot`，既有「没有快照就不画环」已经覆盖；组聊 delta 里的「成员卡无环」是外部特例，不需要改环算法规范。
- 不改 `agent-instance-overrides`：外部成员的覆盖层只应用提示词追加与思考强度，这条差异写在组聊 ADDED 里；解析器的既有格式不变。

## Risks / Trade-offs

- **[Codex 协议随版本漂移]** → 适配器只依赖本地文档快照（2026-12-01）与本机生成的 v2 schema（2026-12-02，714 定义）里核实过的方法/字段；未核实字段不写成硬依赖；每次 live 先跑「握手 + thread/start + turn/start」最小探针，失败按可归因错误停；apply 时重新生成 schema 作对照源（tasks 3.3）。
- **[每成员一个进程：内存/句柄成本随成员数线性增长]** → 这是隔离换来的代价（cwd/令牌/生命周期都是进程级）；文档写明「N 人组 = N 个 Codex 进程」；不做进程池（会重新引入隔离问题）。
- **[at-least-once 增量在失败后重复投递]** → 重复比丢失安全；水位只在 `turn/completed` 后推进；文档写明「turn 失败后可能重复看到同一批公开行」。
- **[MCP 令牌泄漏面]** → 核心只绑回环地址（`kCoreBindHost`），token 是 v4 UUID、只出现在该成员进程配置里、日志脱敏；不写进任何消息行或 RPC 返回。本机其它进程若拿到 token 可冒充该成员调 `group_react`——这是本机信任边界内的已知限制，文档写明。
- **[PATH 上没有 codex（MSIX 商店包可用）]** → 本机实测有 MSIX 商店版 CLI（`OpenAI.Codex_2p2nqsd0c76g0` 26.1120.6357.0，`codex.exe --version` → `codex-cli 0.171.0-alpha.13.2`，`~/.codex/auth.json` 存在）；D12 的自动发现链按 MSIX/ PATH/npm/版本管理器顺序定位，每次 `--version` 验证。发现链仍找不到时 live 测试跳过并留证据；用户可显式配 **Codex provider 条目**的 `command`。
- **[App Server 可能要求 git 仓库]** → 本机 v2 schema 的 `ThreadStartParams` 没有 `skipGitRepoCheck` 类字段；app-server 模式是否仍检查 git 仓库待 live。不擅自 `git init`；若拒绝，按可归因错误 + 文档处理，不让它变成静默不工作。
- **[模型/档位发现依赖登录或网络]** → `model/list` 失败时回退 `~/.codex/models_cache.json`；两者都失败保留旧目录、编辑器自由文本 + 可见提示；发现失败 MUST NOT 阻断模板保存或聊天发送。
- **[原生 thread 的压缩不可见]** → 我们的 UI 不显示外部成员的窗口/占用；用户要看上下文只能看 Codex 自己的界面或 rollout；文档写明「压缩由 Codex 管，本产品不画环」。
- **[模板改动不热更新]** → 与内置「模型/工具/提示词创建时冻结」同一口径；外部成员额外要求进程重建（单聊切模板 / 成员编辑）；文档写清「只保存模板不重建 = 下一条消息不变」。
- **[群聊隐私失守]** → 增量投递只读 `visibility=public` 的行，并去掉本人作者行；测试抓实际发给 App Server 的 turn 文本断言无他人私有内容（沿用群聊 spec 的输入通道判据）。
- **[Windows 孤儿进程]** → stdin 关闭 → 等 `shutdown_timeout_ms` → `taskkill /T /F`；应用停机、删成员、删组、删会话都走同一回收路径；测试检查 pid。
- **[开发者工具链差异]** → 不新增 Dart 依赖；`dart:io` 的 `Process.start` 在 Windows 上可用；测试夹具用 Dart 脚本模拟 App Server（`Process.start(Platform.resolvedExecutable, [script])`），不依赖外部 npm 包。
- **[Trade-off] Codex provider 不参与我们的压缩/环** → 失去统一的上下文可视化；换来不把两套压缩机制叠在一起（叠加会重复压缩、口径互相污染）。
- **[Trade-off] 首接只有 Codex** → 通用路径已经存在，但 Gemini 适配器未实现；用户文档必须写明「当前只有 Codex」。

## Migration Plan

1. **配置兼容**：`kind` 缺席的旧 provider 逐字不变；Codex provider 的 `api_key` / `base_url` 可缺席，模板的 `provider` 必填且已定义不变量不变。第一版草案的模板 `kind` 与顶层 `external_harness` 块取消（草案未实现，无用户配置迁移）。
2. **schema v14→v15**：四处 `ADD COLUMN`（D8），无回填；`_schemaVersion` 14→15；`_onCreate` 镜像。旧库升级后旧行 external 字段全 NULL = 内置/未启动，行为不变。降级不保证（沿用现有 schema 版本策略）。
3. **落地顺序**：配置层（provider `kind` + provider 字段 + 模板校验）→ v15 持久化 → App Server 客户端/进程管理 → 模型/档位发现 → 增量与 bootstrap → 事件翻译 → MCP server 桥 → 接口抽取/工厂分流 → 单聊打通 → 群聊打通 → UI → 文档 → 全层测试与 live。与 `add-background-command-jobs` 无落地依赖（只参考其进程管理模式），与 `add-agent-mcp-registration` 无交集。
4. **回退**：把 provider 的 `kind` 改回 HTTP（或删掉 Codex provider 并让模板换 HTTP provider）即回内置路径；external 列留存无害；进程随实例销毁。已产生的 Codex rollout 不会被删除（在 `CODEX_HOME`/`~/.codex/sessions` 下），回退后不再被引用。
5. **验证分层**：`test/unit`（provider kind/provider 字段/命令发现链/模型发现与缓存回退/增量/翻译/`group_react`/文档守卫）、`test/widget`（Flutter Codex-provider 模板只读）、`test/integration`（假 App Server 进程 + 假 MCP 调用 + 单聊/群聊/取消/线程丢失）、web vitest + e2e、`integration_test --tags live`（发现链定位 MSIX CLI 后跑真探针 + `read_image` 视觉验收；发现链找不到 CLI 才跳过留证据）。

## 待实测 / Open Questions（已核销的注明依据；未核销的不许编造答案）

1. **thread 级 `developerInstructions` 的实际生效**：本机 v2 schema 已核实 `ThreadStartParams` / `ThreadResumeParams` 有 `developerInstructions`，`TurnStartParams` 没有（2026-12-02 核销「字段位置」）。**仍需 live**：resume 时重新供给同一值是否覆盖旧人格、模板重建后新 thread 是否按新值生效。
2. **App Server 的启动、认证、传输细节**：本机 help 已核实 `codex app-server` 存在且接受 `-c, --config <key=value>`（核销「`--config` 是否被接受」）；**仍需 live**：`~/.codex/auth.json` 如何被 app-server 复用、自定义 `CODEX_HOME` 能否沿用登录态、Windows 上 `taskkill` 的进程树行为、`daemon`/`proxy` 形态是否影响「每成员直接起 stdio 子进程」的选择。
3. **`ThreadStartParams.config` 的覆盖范围**：本机 v2 schema 已核实该字段存在（自由对象，per-thread 覆盖能力存在；核销「是否有 per-thread config」）；**仍需 live**：能否覆盖 `mcp_servers` 等键。D5 仍按每成员一进程设计，不依赖该覆盖面。
4. **杀进程留半个 turn 后 `thread/resume` 的行为**：仍需 live；可能续上、可能报 turn 未完成、可能留下半截 rollout；恢复路径按 D9 兜底，实测后回填「resume 成功/失败各看到什么」。
5. **中断 RPC**：本机 `codex-cli 0.171.0-alpha.13.2` 的 v2 schema 含 `TurnInterruptParams` / `TurnInterruptResponse`（2026-12-02 核销）；**仍需 live**：实际调用后的 `turn/completed` 状态与错误形状。
6. **App Server 模式是否要求 git 仓库**：本机 v2 schema 的 `ThreadStartParams` 没有 `skipGitRepoCheck` 类字段（已核销「没有该字段」）；`codex exec --skip-git-repo-check` 与 SDK `skipGitRepoCheck` 只适用于 exec/SDK。**仍需 live**：app-server 对非 git cwd 是否拒绝；若拒绝，按 D6 给可归因错误 + 文档。
7. **本机 CLI 与认证**：已核销（2026-12-02）：MSIX 包 `OpenAI.Codex_2p2nqsd0c76g0` 26.1120.6357.0，`codex.exe --version` → `codex-cli 0.171.0-alpha.13.2`，`~/.codex/auth.json` 存在；PATH 上没有 codex。**仍需 live**：发现链定位后跑最小探针（握手 / thread/start / turn/start / turn/interrupt）。
8. **token usage**：本机 v2 schema 已核实 `ThreadTokenUsage` = `{last, total, modelContextWindow}`，另有 `ThreadTokenUsageUpdatedNotification`（核销「形状」）；**仍需 live**：该通知在 turn 流里的实际到达、`last`/`total` 与我们 input/output 计的映射。
9. **item/notification 的 `type` 判别值**：对照源改为**本机生成的 schema bundle**（`codex app-server generate-json-schema --out <DIR>`，714 定义，含 `codex_app_server_protocol.v2.schemas.json`）；适配器按 bundle 里的 item/notification 定义匹配，未知类型仍可见保留；生成命令进 apply 任务（tasks 3.3），不再依赖「文档按类别描述」猜。
10. **`thread/resume` 在 rollout 被删/损坏时的错误形状**：仍需 live；按「任何 resume 失败 ⇒ 新 thread + bootstrap」处理，错误码与文本 live 后回填。
11. **每成员独立 `CODEX_HOME` 与登录态复用**：**已核销（2026-12-05，任务 13.4）**——独立 HOME 成立，登录态靠 `prepare()` 从用户真实 Codex home 同步 `auth.json`（不同步则 401，真实 GUI 验收抓到并修复；复制/新旧刷新/源缺失三态均有测试）。
12. **Codex 的 MCP Streamable HTTP 客户端与我们的 server 的协议细节**：仍需 live；是否要求 `Mcp-Session-Id`、是否接受纯 POST JSON 响应、是否校验 `Accept`；按 `Docs/MCPDoc.md` 与 App Server 客户端行为实测后回填。
13. **`daemon` / `proxy` 与我们的 stdio 子进程**：本机 help 有 `daemon`（本地 app-server 守护进程管理）与 `proxy`（stdio 桥到运行中的 control socket）；magpie 先例是驱动 Codex 桌面应用自己的 app-server。本 change 仍选择**每成员直接起 `codex app-server` stdio 子进程**；是否需要/能否复用一个 daemon 待 live/后续，不作为本 change 前提。
14. **`model/list` 在无网络 / 未登录时的行为**：仍需 live；需要确认 RPC 失败/空结果时的错误形状，以及回退到 `~/.codex/models_cache.json` 的触发条件（缓存是否过期、字段缺失怎么办）；两者都失败时编辑器必须走「模型自由文本 + 可见提示」，MUST NOT 静默给空下拉。

## live 实测回填（2026-12-05，Windows / MSIX Codex CLI 0.171.0-alpha.13.2）

跑法：`flutter test --tags live --run-skipped integration_test/live_external_harness_test.dart -d windows`。
实测环境：`C:\Program Files\WindowsApps\OpenAI.Codex_26.1120.6357.0_x64__2p2nqsd0c76g0\app\resources\codex.exe`（`source=msix`），登录态为 ChatGPT；产物截图 `test/live_visual/external-harness-live.png`。

逐条对应上面的编号（只写实测到的，没跑到的不冒充）：

1. **thread 级 `developerInstructions`（部分核实）**：`thread/start` 与 `thread/resume` 都接受该字段且不报错；真实 thread 可创建、可 resume。**仍未知**：`thread_settings_applied` 里看到的 `developer_instructions` 为 `null`，没有单独证明它进入了模型系统提示；「resume 重新供给会覆盖旧人格」未用行为实验证明。人格注入的字段位置成立，生效强度不宣称已验证。
2. **App Server 启动/认证/传输（部分核实）**：MSIX 路径与 `--version` 已核实；用真实 `CODEX_HOME/%USERPROFILE%\.codex`（方案 B 的 `-c` 注入）可正常握手、跑 turn、resume。**仍未知**：`taskkill /T` 的真实进程树行为只用假子进程验证过（见 8.6），没有在真实 Codex 子进程树上做孤儿检查；`daemon`/`proxy` 未测。
3. **`ThreadStartParams.config`（未测）**：本 change 不依赖 per-thread config，未实测其覆盖范围。
4. **杀进程留半个 turn 后 resume（未测）**：本轮只做了「turn 已完成 → dispose → resume」；半 turn 的 rollout 行为仍未知。
5. **中断 RPC（已核实）**：真实 `turn/interrupt` 返回后收到 `turn/completed`，`turn.status = "interrupted"`；取消路径的状态为 `cancelled`。
6. **App Server 是否要求 git 仓库（已核实：不要求）**：`thread/start` 对非 git 临时目录返回成功（`thread=01a241e1-d47f-7290-b89f-740a7aabfbc6`），没有出现「Git repository required」。
7. **本机 CLI 与认证（已核实）**：发现链命中 MSIX `source=msix`，版本 `codex-cli 0.171.0-alpha.13.2`；真实 `model/list` 返回 8 个模型（含 `gpt-6.2-sol` 与 low/medium/high/xhigh/max/ultra 档），真实 turn 可在工作区创建 `live_external_probe.txt` 并写入 `EXTERNAL_HARNESS_OK`。
8. **token usage（部分核实）**：真实 turn 流里收到 `thread/tokenUsage/updated`（一次 5 条、一次 4 条）；**仍未知**：`last`/`total` 到本产品 input/output 计数的映射未逐字段断言。
9. **item/notification 判别值（部分核实）**：真实版本额外发了 `mcpServer/startupStatus/updated`、`thread/status/changed`、`account/updated`、`account/rateLimits/updated`、`warning`、`thread/goal/cleared`——适配器按「未知类型记录一次」处理，不崩；schema bundle 里的已识别类型仍按定义工作。
10. **resume 在 rollout 被删/损坏时的错误形状（未测）**：本轮 resume 均成功，没有制造删除/损坏 rollout。
11. **每成员独立 `CODEX_HOME` 与登录态复用（已核实可行）**：把真实 `~/.codex/auth.json` **只读复制**到临时 `CODEX_HOME` 后，真实 Codex 能登录、创建文件、resume；说明方案 A 的登录态复用路径可行。**边界**：产品默认目录是 `~/.aliasagent/external/<id>`，不是临时目录；本轮用临时目录避免写用户数据。
12. **MCP Streamable HTTP 协议细节（已核实关键点，修正设计假设）**：真实 Codex 的 rmcp 客户端一开始把 `initialize` 打回 `HTTP 502`——根因不是协议形状，而是**本机代理环境变量**（未设 `NO_PROXY` 时连 127.0.0.1 也走代理）。给子进程加 `NO_PROXY=127.0.0.1,localhost,::1`（沿用户已有值合并）后，`mcpServerStatus/list` 显示 `aliasagent` 的 `tools=[group_react]`、`toolsError=null`；真实群聊轮成功经 MCP 交卷并落公开行「外部 live 回复」。服务端同时支持 GET SSE（心跳）与 POST JSON；是否强制需要 `Mcp-Session-Id` 未单独隔离验证（本轮客户端未带、服务端未要求也能工作）。
13. **`daemon` / `proxy`（未测）**：仍按每成员直接起 stdio 子进程，未用 daemon/proxy。
14. **`model/list` 无网络/未登录（未测）**：本轮有登录与网络，`model/list` 成功；失败/空结果与缓存回退触发条件仍按既有实现与集成测试（假 App Server）覆盖，真实失败路径未测。

### 新增/修正的产品行为（由 live 发现，已落代码与测试）

- **环回 MCP 必须绕过代理**：`ExternalMcpInjection.environment` 现在总是给子进程注入 `NO_PROXY` / `no_proxy`（合并用户已有值 + 环回地址），方案 A/B 都生效。测试：`test/integration/external_mcp_injection_test.dart`。
- **MCP server 支持 GET SSE**：真实 rmcp 客户端会开事件流；`ExternalMcpServer.handle` 对合法令牌的 GET 返回 `200 text/event-stream` 并周期心跳，DELETE 仍 405，未知令牌 GET 返回 401。测试：`test/integration/external_mcp_server_test.dart`。
- **方案 B 的 `-c` 值加引号**：`-c mcp_servers.aliasagent.url="http://..."`（TOML 字符串），避免 URL 里的 `:` 被配置解析误判；测试同上 injection。