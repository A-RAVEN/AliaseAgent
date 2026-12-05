## Why

AliasAgent 现在只有一种执行形态——**内置 agent**：模型请求由我们的 `Agent` 拼装（provider、上下文窗口、工具目录、层级压缩、占用环），工具经 sidecar 执行。用户要把外部 agent harness（首接 Codex）当成一种特殊 agent：**它在自己的长驻进程里跑，带自己的工具、沙箱、会话历史与压缩**，但对外仍要能单聊、能进群聊（@mention / 工作区 / 头像 / 群主路由等既有机制照常）。用户 2026-12-02 拍板：**把 Codex 抽象成一种特殊 provider**——用户用这个 provider 创建普通 agent 模板，模板侧零新字段；这比「模板加 kind」更贴合产品的引用体系（模板本来就引用 provider），也不破坏「provider 必填且已定义」的不变量。

把外部 harness 硬塞进内置 HTTP provider 路径会同时违背两套纪律：我们的「逐成员视图投影 + 层级压缩 + 占用环」与 Codex 的「原生 thread + auto-compact + 自带工具」互不兼容。因此本 change 按**通用 provider 类型**做：一条执行路径 + 每家一个薄适配器（首接 Codex；Gemini CLI 只留适配器接口、本 change 不实现；Claude Code 明确不做），而不是做成 Codex 专用捷径。

现在做的条件已具备：本地 `codex` 文档副本（2026-12-01 抓取）核实了 App Server 的长驻进程形态（stdio JSONL、`initialize` / `thread/start` / `turn/start` / `turn/interrupt` / `thread/resume`、分页历史）；本机 2026-12-02 实测又有可用的 MSIX 商店版 Codex CLI（`codex.exe --version` → `codex-cli 0.171.0-alpha.13.2`，`~/.codex/auth.json` 存在）并可生成 v2 协议 schema（714 个定义，含 `model/list` 与 `Model` 定义）；产品已有 `providers` 配置面、模板按 provider 名字引用、群聊调度/成员身份机制，也已有 MCP **客户端**先例（本 change 反向当 MCP server）。

## What Changes

- **配置（`providers.<名字>.kind`）**：provider 条目加可选判别字段；**缺席/空串 = 现有 HTTP provider，行为逐字不变**；`kind: "codex"` = 外部 Codex harness；其它非空值 = 可归因拒绝并列出支持值（不许静默当 HTTP）。Codex provider 没有 `api_key` / `base_url`，带可选的 `command`、`startup_timeout_ms`、`shutdown_timeout_ms`（缺省与范围复用既有 MCP 常量；`command` 缺省走自动发现链：PATH → MSIX 商店包 → npm 全局 → 版本管理器，每个候选 `--version` 验证，MSIX 路径每次现解析）。**模板侧零新字段**：`provider` / `model` / `thinking_effort` / `system_prompt` 全是既有字段，`provider` 仍必填且已定义；模板的 `tools` 与内置成员**同语义**（2026-12-05 用户裁定：外部成员拥有全部工具调用权限，勾选什么桥上就暴露什么；「Codex 自带等价物」不构成砍工具的理由，配不配重复工具是用户在模板设置里的自由）；`input_modalities` / `max_context_tokens` / 压缩阈值是内置管线概念、对 Codex provider 不适用（保留并打一行日志）。多个 Codex provider 条目结构不拒绝、按各自 `command` 生效（账号隔离在成员的 `CODEX_HOME`，不在 provider）。
- **模型与档位发现（provider-model-discovery 扩展）**：Provider 页「探测」或模板编辑器选中 Codex provider 时，起短生命周期 app-server 调 `model/list`（`ModelListParams`：`cursor`/`limit`/`modelProvider`/`includeHidden`；响应 `data`/`nextCursor`），把 `Model` 的 `id` / `displayName` / `inputModalities` / `supportedReasoningEfforts` / `defaultReasoningEffort` 映射进该 provider 的 `models` 并写 `discovered_at`；RPC 不可用回退解析 `~/.codex/models_cache.json`（`slug` / `display_name` / `default_reasoning_level` / `supported_reasoning_levels`）；两者都失败保留旧目录，编辑器退回模型自由文本 + 可见提示。effort 下拉 = 所选模型的 `supportedReasoningEfforts`、默认 `defaultReasoningEffort`，运行时经 `turn/start.effort` 投递，**不再用我们的五档白名单**。
- **执行路径（App Server，每成员一进程）**：每家外部 harness 一个薄适配器；Codex 走 `codex app-server`（默认 stdio JSONL、JSON-RPC 2.0）。**每个外部成员/单聊会话各起一个独立 App Server 进程**——per-member 的 cwd、MCP 令牌、生命周期与崩溃域需要进程级隔离；人格走 thread 级 `developerInstructions`（schema 已核实）。被否备选：`codex exec --json` + `codex exec resume`（每轮起进程），控制面不足（无 thread/revert、无 thread/inject_items、无分页历史）。
- **上下文（native-thread 增量）**：每个外部成员一条 Codex 持久 thread。`thread/start` 带人格；首轮 turn 发 **bootstrap 情境**（单聊/群名、工作区、群名册、触发消息）；之后**只发增量**：单聊 = 自上一轮以来的新用户消息；群聊 = 该成员自上次已投递 seq 以来的新公开行 + `@我`，**仍走逐成员投影过滤**（他人私有行永不进入）。压缩主权让渡给 Codex 自己的 auto-compact：外部成员不参与我们的层级压缩/占用环。
- **人格注入**：用 `thread/start` / `thread/resume` 的 thread 级 `developerInstructions` 承载模板 `system_prompt` + 群成员身份锚（本机 v2 schema 已核实；`TurnStartParams` 没有该字段）；**不写 `AGENTS.md`**、不污染用户工作区。每轮会变的名册/纪律放 turn 输入情境头；进程级 `config.toml` 的 `developer_instructions` 降为备选。
- **MCP 桥 = 通用工具面（我们当 MCP server）**：无头核心在既有 loopback HTTP 服务上挂一个 **Streamable HTTP MCP server**（每成员/每单聊会话 UUID 令牌区分调用者），向外部进程注入：① `group_react`（群成员反应轮交卷，结构化 PASS 语义原样保留，不违反台账 #29）；② `group_route`（群主成员的群主合并轮交卷，三字段 schema，群主能力对全部成员开放）；③ **模板勾选的全部应用工具**（browser 四件套、文件、命令、`spawn_subagent` 等，与内置同一 `ToolCatalog` 目录），调用经桥转发 sidecar 执行、结果文本与截断标记透传。单聊会话也注入桥（只挂应用工具，无交卷工具）。产品本来就是 MCP **客户端**（`mcp-client`），这次是反向；不新增 MCP 管理界面。
- **事件翻译**：Codex 的 `thread.started` / `turn.*` / `item.*` / `error` 翻译成我们的历史行：思考/工具调用 → 私有行（群成员 `private-to-author`；单聊按内置既有中间行形态），最终 agent message → 单聊助手消息 / 群成员公开回复，`turn.completed` 的 usage → 计量记录。
- **持久化（schema v14→v15）**：`sessions` 与 `group_members` 各加 `external_thread_id` 与 `external_last_seq`（可空；NULL = 未启动过 / 内置）。thread 丢失时开新 thread + bootstrap 恢复。
- **执行缝**：抽出最小运行接口，`Agent` 与新的 `ExternalHarnessRunner` 对 `group_service` / `headless_core` 暴露同一套生命周期与 `send`；`AgentFactory.resolveCandidate/create/createMember` 按 `template.provider` → provider kind 分流（provider 仍必填/已定义）。缝的具体形状见 design D10。
- **取消/恢复**：优先 App Server 的 `turn/interrupt`（本机 0.171.0-alpha.13.2 的 v2 schema 含 `TurnInterruptParams` / `TurnInterruptResponse`），兜底杀进程树；thread 丢失（rollout 被删/损坏/thread_id 失效）⇒ 新 thread + bootstrap（带当前群名册与触发消息）。
- **UI（最小）**：web Providers 页可添加/编辑 Codex 型 provider（类型选择、可选 command/超时；Codex 时隐藏地址/密钥；探测走 `model/list`/缓存）；模板编辑器 provider 下拉照常，选中 Codex provider 时模型/effort 变下拉（数据来自 provider 目录），**工具勾选保留**（决定桥上暴露哪些应用工具），隐藏模态/窗口/压缩控件；不再有「种类」下拉。群成员卡片对外部成员不画占用环、显示可读「外部」徽标；成员视图给外部占位说明（不伪造快照）。Flutter 桌面模板编辑器对 provider 为 Codex 的模板只读并提示到 web 编辑。
- **文档**：新增 `Docs/user-guide/external-harness-agent.md`；`README.md` 功能索引；`configuration.md` 的 provider 键表（`kind` / `command` / `startup_timeout_ms` / `shutdown_timeout_ms`）；`group-chat.md` / `agent-templates.md` / `web-management.md` 同步。

不做：Claude Code（明确不做）；Gemini CLI 的具体适配器（只留适配器接口）；Codex 专用分支；不新增审批/沙箱弹窗（本产品零审批全权限）；不改群聊调度、群主路由算法、MCP 客户端与压缩算法。**外部成员与内置成员权限完全对齐（2026-12-05 用户裁定）**：可担任群主（群主合并轮经 runner 执行、`group_route` 经桥交卷）、可用模板勾选的全部应用工具——早期工件里「v1 不能当群主」「工具不参与执行」两条是助手自造的缩水（用户从未授权分期，「不能当群主」更是用户此前已否决的设计），已全部废除并记入 `Docs/rejected-approaches.md`。

## Capabilities

### New Capabilities

- `external-harness-agent`: 外部 harness agent 的通用执行能力——provider kind=codex 的识别与适配器边界、每成员独立 App Server 进程与生命周期、native-thread 增量上下文与 bootstrap、人格注入、事件翻译与计量、零审批全权限与工作目录、取消/线程丢失恢复、作为 MCP server 的 `group_react` 桥、可观察性。

### Modified Capabilities

- `agent-config`: MODIFIED「Provider definition」——provider 加可选 `kind`；Codex 型无需 `api_key`/`base_url`，带 `command`/两个超时；模板侧零新字段，`provider` 必填/已定义不变量不变。
- `provider-model-discovery`: ADDED「Codex 型 Provider 的模型与档位发现」——`model/list` RPC、`models_cache.json` 回退、`Model`/缓存字段映射、档位与默认档、写回 provider 目录、两路都失败时可见降级。
- `agent-runtime`: ADDED「Codex provider 的执行分流」——工厂按 `template.provider` 的 provider kind 分流、运行接口统一、外部 provider 不建 sidecar 上下文 / 不走 ToolCatalog / 不参与层级压缩与占用环。
- `agent-group-chat`: ADDED「外部 harness 成员」——成员模板引用 Codex provider 时照常进候选/mention/群主路由/串并行与链步骤；增量投递与逐成员投影；`group_react` 桥接的 PASS 语义；不参与压缩/占用环；成员卡与成员视图的外部呈现；外部成员可担任群主（合并轮经 runner + 桥上 `group_route`）、可经桥使用模板勾选的全部应用工具。
- `session-persistence`: ADDED「外部线程列（schema v14→v15）」——`sessions` / `group_members` 的 `external_thread_id` 与 `external_last_seq` 迁移、模型暴露与唯一行更新。
- `agent-template-management`: MODIFIED「模板字段在保存前校验」——按 provider kind 分支（Codex provider 下工具/窗口/档位白名单不按内置规则校验，provider 仍必填/已定义）。ADDED「Codex provider 模板的桌面端只读呈现」——Flutter 模板编辑器对这类模板只读并提示到 web 编辑。
- `web-management-ui`: ADDED「Codex 型 Provider 的管理与探测」「模板编辑器的 provider 驱动模型/档位」——Providers 页类型选择与探测、模板编辑器按 provider kind 切换模型/effort 下拉；不再有种类下拉。
- `user-documentation`: ADDED「外部 harness agent 的用户文档」——新用户文档、README 索引与 provider 字段键表，含可失败守卫。

## Impact

- **配置/模型**：`lib/models/provider_config.dart`（`kind` / `command` / 两个超时；Codex 下 `api_key`/`base_url` 可缺席；`toJson` 条件写回）、`lib/models/app_config.dart`（providers 解析，不再有 `external_harness` 顶层块）、`lib/models/model_catalog_entry.dart`（可选的 `defaultReasoningEffort`，承接 Codex 的默认档）、`lib/models/session.dart` 与 `lib/models/group_member.dart`（external 字段）。`agent_type_config.dart` 不需要 kind。
- **执行/服务**：`lib/services/agent_factory.dart`（按 provider kind 分流）、`lib/services/agent.dart`（抽接口，HTTP provider 路径逐字不变）、`lib/services/group_service.dart`（成员实例改走统一接口、外部成员的增量投递与 PASS 桥）、`lib/services/agent_registry.dart`、`lib/services/agent_session_controller.dart`、`lib/services/database_service.dart`（v15）、`lib/services/session_repository.dart` 与 `lib/services/group_member_repository.dart`（新列读写）、新增 `lib/services/external/`（App Server 客户端/进程管理/Codex 适配器/模型发现/事件翻译/增量装配/MCP server）。
- **核心**：`lib/core/headless_core.dart`（HTTP 路由挂 MCP server、工厂与注册表接线、`group.view` 外部占位、`config.save`/`provider.probe` 的 provider kind 分支、`template.list`/`template.save` 不再有 kind 参数、`describeMembers` 的外部生效配置）。
- **web**：`web/src/components/ProvidersPage.tsx`（Codex 类型与探测）、`web/src/components/TemplatesPage.tsx` / `web/src/manage/logic.ts`（provider 驱动模型/档位下拉、条件字段）、`web/src/group/cards.ts` / `GroupView.tsx`（外部成员无环 + 徽标 + 成员视图占位）。
- **Flutter**：`lib/ui/agent_template_editor.dart`（provider 为 Codex 的模板只读提示，避免按 HTTP 目录/密钥误判）。
- **测试**：`test/unit`（provider kind 解析/provider 字段/命令发现链/模型发现与缓存回退/增量装配/事件翻译/`group_react` 处理/文档守卫）、`test/widget`（Flutter 模板编辑器外部 provider 只读）、`test/integration`（假 App Server 进程夹具 + 假 MCP 调用 + 单聊/群聊端到端 + 取消/线程丢失）、web vitest + e2e、`integration_test --tags live`（发现链定位 MSIX CLI 后跑真探针，跑完 `read_image` 视觉验收；发现链找不到 CLI 才跳过并留证据）。
- **文档**：`Docs/user-guide/external-harness-agent.md`（新）、`Docs/user-guide/configuration.md`、`Docs/user-guide/group-chat.md`、`Docs/user-guide/agent-templates.md`、`Docs/user-guide/web-management.md`、`README.md`。
- **外部依赖**：Codex CLI 及其登录态。本机已实测可用：MSIX 包 `OpenAI.Codex_2p2nqsd0c76g0`（26.1120.6357.0），CLI 在 `<InstallLocation>\app\resources\codex.exe`，`--version` → `codex-cli 0.171.0-alpha.13.2`，`~/.codex/auth.json` 存在；PATH 上没有 codex，由自动发现链（PATH → MSIX → npm → 版本管理器）定位，并支持 **provider 条目**的 `command` 显式覆盖。不新增 Dart 依赖；复用 `dart:io` 进程、既有 HTTP 服务、既有 SQLite 与 `uuid`。
- **依赖关系**：进程生命周期参考在途的 `add-background-command-jobs` 的模式，但本 change **不依赖它先落地**；与在途的 `add-agent-mcp-registration`（MCP 客户端注册）互不影响。归档顺序无前置 change。
