# user-documentation

[全测说明](../README.md) · [规格目录](../specs.md)。禁止额外采集对话数据。以下为用例合同，旧版或在途合同不授权执行与当前规则冲突的操作。

### S-178c60565e46cbd7.d31e71435f2e7adc Every user-facing feature has a usage document

**User-facing documentation exists for every user-facing feature** · 主规格

- **WHEN** the set of features reachable in the application is compared against the documents under `Docs/user-guide/`
- **THEN** each feature SHALL have exactly one document, and the document SHALL cover the six items listed above (what it is, where, how, parameters, failure symptoms, limits)

### S-d9834a52d918cfe8.0e6fadd3b5f84b20 Tools are documented as model-invoked, not user-clicked

**User-facing documentation exists for every user-facing feature** · 主规格

- **WHEN** a usage document describes a tool the model calls (`read_file`, `write_file`, `edit_file`, `list_dir`, `glob_file`, `grep_file`, `get_current_time`, `web_search`, `web_fetch`, `browser_navigate`, `browser_click`, `browser_type`, `browser_snapshot`, `run_command`)
- **THEN** the document SHALL state, before describing the tool, that the model invokes it on the user's behalf and the user does not call it directly

### S-9b3f56f1f5c557f0.84e3b210d2b87678 The file tools' workspace boundary is stated

**User-facing documentation exists for every user-facing feature** · 主规格

- **WHEN** a usage document describes a file tool
- **THEN** it SHALL state that paths are resolved inside the workspace, that the workspace is **the user's home directory by default**, that a single chat or a group may switch its workspace to another existing directory, and that a path outside the current workspace is refused with an error rather than silently accepted. It MUST NOT state that the workspace is always the home directory (that is no longer true once a session or group has switched).

### S-49878ed4d8a8c9f0.d73c0f92a8acf84f The workspace switch and its browser limit are documented

**User-facing documentation exists for every user-facing feature** · 主规格

- **WHEN** a usage document describes how to see or switch the workspace
- **THEN** it SHALL state where the control is for a single chat (near the session title) and for a group (the top of the group's right column / member drawer), that the switch opens an **in-app folder picker** (subfolder list, up / breadcrumb, "select this folder", cancel) backed by the core's `workspace.listDirs`; the user browses and **picks** a directory, and the picker also has an editable path address bar that stays in sync with the shown folder (a typed path is validated by `workspace.listDirs`; an invalid one is reported in place and does not navigate), what error appears when the chosen directory is refused (inside the picker, which stays open), that the picker height is fixed at about 70% of the viewport so it does not jump when navigating, and that this is not the OS folder dialog because the browser cannot hand a local absolute path to the page

### S-a6faf16bcee8faa5.174c2b2aae0b70c3 The command tool's real effects are stated

**User-facing documentation exists for every user-facing feature** · 主规格

- **WHEN** a usage document describes `run_command`
- **THEN** it SHALL state that the command really runs on this machine with the user's own permissions, that it can modify files under the workspace, that it is not sandboxed, and that a running command cannot be approved or undone after the fact; the workspace MUST NOT be described as a sandbox or a permission boundary for commands

### S-b95158789eed98c4.9a982f5198ba704d The index and the directory agree in both directions

**The README indexes the usage documents** · 主规格

- **WHEN** `README.md` and the contents of `Docs/user-guide/` are compared
- **THEN** every document file SHALL be linked from the README index, and every file linked from the README index SHALL exist — a document present in the directory but absent from the index, or an index entry pointing at a missing file, SHALL be a failure

### S-9e999f24b0a8b945.cf195ba397ed7197 Configuration keys exist in the parsing path

**Names used in the documentation are checkable against the code** · 主规格

- **WHEN** a usage document mentions a key of `~/.aliasagent/config.json` (for example `api_key`, `base_url`, `provider`, `model`, `system_prompt`, `tools`, `max_context_tokens`, `thinking_effort`, `standing_requirements`, `compaction_threshold_percent`, `command_timeout_ms`, `command_max_timeout_ms`, `command_max_output_chars`, `command_output_full_chars`)
- **THEN** that key SHALL be found in the product code's configuration parsing path (`AgentTypeConfig` / `ProviderConfig` / `ConfigService`), and a key that cannot be found there SHALL be a failure

### S-14347b1a2e4ae814.a6a07eb96f936c84 Tool names exist in the registered tool list

**Names used in the documentation are checkable against the code** · 主规格

- **WHEN** a usage document names a tool
- **THEN** that name SHALL be found in the tool definitions the application registers, and a name that cannot be found there SHALL be a failure

### S-9d647b3c84fc31b9.f03509a6b6ac95ad 文档存在且被索引

**MCP 接入的用户文档** · 主规格

- **WHEN** 读 `README.md` 的功能文档索引与 `Docs/user-guide/` 目录
- **THEN** `mcp.md` 存在且被索引链接，反向也没有指向不存在文件的条目（既有守卫的双向一致断言全绿）

### S-a78a0d54bc658dd9.dd6ef7f343f0536b 配置键双向一致

**MCP 接入的用户文档** · 主规格

- **WHEN** 跑 `test/unit/user_docs_test`
- **THEN** `mcp` 块的每个键都出现在 `configuration.md` 的 JSON 示例里，且文档里出现的这些键都能在产品代码的配置解析路径里找到；代码解析了而文档没写的键 SHALL 让该用例失败

### S-75f5b0bdfe108cc3.241ee61dc4936b81 不声称固定工具清单与管理界面

**MCP 接入的用户文档** · 主规格

- **WHEN** 通读 `mcp.md`
- **THEN** 它把工具名描述成运行时发现（`mcp__<服务器>__<工具>` 形状），MUST NOT 列出任何具体的 MCP 工具名并当成产品自带工具，MUST NOT 描述一个并不存在的 MCP 管理页面

### S-4e186f4522990c52.4dde01800cfbc702 失败症状与已知限制写清

**MCP 接入的用户文档** · 主规格

- **WHEN** 检查 `mcp.md` 的失败与限制段落
- **THEN** 其中写明「启动日志点名服务器与原因」「调用失败时可归因错误」「没有沙箱 / 没有审批 / 不可撤销」与 §「已知限制」列出的各项（HTTP+SSE、MRTR、resources/prompts、instructions、重启生效、不截断、旧版本丢块）

### S-1a8d08847d7d5b42.b796924a4d16190c 文档更新到 headless 且被索引

**浏览器 headless 与按需小窗的用户文档** · 主规格

- **WHEN** 读 `Docs/user-guide/tools-browser.md` 与 `README.md` 索引
- **THEN** 文档把浏览器描述成默认全隐 headless、可见性靠工具卡「看页面」入口开应用内浮窗，MUST NOT 声称默认 headed 可见窗口；`tools-browser.md` 仍被索引链接，双向一致断言全绿

### S-488e010846e71e34.8c38eac255b3ba58 截图配置键双向一致

**浏览器 headless 与按需小窗的用户文档** · 主规格

- **WHEN** 跑 `test/unit/user_docs_test`
- **THEN** `browser.screenshot.*` 每个键都出现在 `configuration.md` 的键表/示例里，且文档里这些键都能在产品代码配置解析路径里找到；代码解析了而文档没写的键 SHALL 让该用例失败

### S-82f7846348a95c68.c686e0ba59033a13 浮窗操作与限制写清

**浏览器 headless 与按需小窗的用户文档** · 主规格

- **WHEN** 通读 `tools-browser.md` 的浮窗与限制段落
- **THEN** 写明入口在浏览器工具卡、开/关浮窗的行为（关浮窗停拉但浏览器继续）、只看不操作，以及已知限制（headless 反爬差异、轮询预览非实时、**只截视口非全页**、不做接管/screencast/OS 小窗）

### S-da657c5c18401a98.bb35c4e6bf0316e5 配置键双向一致

**核心健康监控的配置与排障文档** · 主规格

- **WHEN** 跑 `CoreHealthDocumentationTests`
- **THEN** `core.health.*` / `core.debug_hooks` 每个键都在 configuration.md 键表与代码解析路径双向存在

### S-ca54c38f943fec21.a01ba99fb61bd4c0 假死排障条目可操作

**核心健康监控的配置与排障文档** · 主规格

- **WHEN** 通读 troubleshooting.md 的「核心假死」条目
- **THEN** 读者能区分四种恢复结果、该去哪里确认回复、如何手动重启、如何在本地查找诊断和保护敏感信息

### S-9b77233ea6e7f837.d208e6b81226cabc 诚实边界写明

**核心健康监控的配置与排障文档** · 主规格

- **WHEN** 检查该条目的覆盖范围说明
- **THEN** 明确写出整机断电/蓝屏/OS 杀进程不在覆盖范围，MUST NOT 暗示「任何崩溃都能自动定位」

### S-470d245fcd61e05e.62002a111a3fe73f 文档与界面一致

**群聊并行模式的用户文档** · 主规格

- **WHEN** 对照 `group-chat.md` 与组设置区实际文案
- **THEN** 「允许多名成员同时处理任务」开关名、默认状态、已知限制（run_command 不排队）在文档与代码/界面文案一致，守卫测试通过

### S-e187dd681f7546d2.8b2a419e1d19f467 catch-up 语义说人话

**群聊并行模式的用户文档** · 主规格

- **WHEN** 通读文档的并行行为差异段
- **THEN** 读者能回答：独立工作能否并行（可以）、同伴刚发的回复我什么时候看到（下一轮起跑时）、上限到了正在跑的任务会不会被打断（不会）

### S-383da1aa507b5072.ca905ebfd951e33b 文档与界面一致

**群主与发言路由的用户文档** · 主规格

- **WHEN** 对照 `group-chat.md` 与成员卡/组设置区实际文案
- **THEN** 「设为群主」「群主」徽标和路由文案与实际界面一致，不再引导用户清空群主

### S-8ae43d35e8501642.5c6a33e088b25f3c 概念说人话

**群主与发言路由的用户文档** · 主规格

- **WHEN** 通读文档的群主节
- **THEN** 读者能说明谁能主持和发布任务、如何转让、点名和等待成员、怎样处理未交付工作及如何修复旧群

### S-304e090565febbf1.e53966dba9cf086e 文档不再声称旧口径

**群主与发言路由的用户文档** · 主规格

- **WHEN** 在 `Docs/user-guide/group-chat.md` 里搜「私有决策行」「幕后调用」「不占」「最近 5 条」「最近几条公开行」
- **THEN** 一处都搜不到；群主节改用「主持人循环 / 等代表说完 / 占反应轮数上限 / 公开时间线是记忆」描述；守卫测试对这条断言能失败

### S-c4b8d4c47777e578.5ad7f65d7e3966b4 首次阅读接入指南

**外部 harness agent 的用户文档** · 主规格

- **WHEN** 用户查看两种外部执行方式
- **THEN** `Docs/user-guide/` SHALL 提供 `external-harness-agent.md`，用中文写给没读过代码的人，覆盖：① 这是什么（把外部 agent harness 当成一种**特殊 provider**：用 Codex provider 建普通模板；它在自己的进程里跑、带自己的工具与上下文；支持 Codex 和 Antigravity；Claude Code 明确不支持；Gemini CLI 后续）；② 在哪里配置（Providers 页的「类型」选择 Codex，或 `~/.aliasagent/config.json` 的 `providers.<名字>.kind = "codex"`；模板仍按 provider 名字引用）；③ 前置条件（本机有 Codex CLI 并完成登录；CLI 不一定在 PATH——应用按自动发现链探测 PATH → MSIX 商店包 → npm 全局 → 版本管理器，逐个 `--version` 验证；MSIX 的安装路径随商店更新变化，文档 MUST NOT 写死版本路径；可在 **Codex provider 条目**的 `command` 显式指定）；④ 怎么创建与使用（先在 Providers 页建 Codex provider，再用它建模板；模型/思考强度在模板编辑器里从 Codex 模型目录下拉选择；单聊、群聊、@mention、群主路由、串/并行都照常；执行中的每个外部成员独占进程）；⑤ 行为与成本（Codex 自带工具、自带压缩；本产品不画占用环、不做层级压缩；进程数与成员数同阶；token 计量来自 Codex 返回的 usage，该版本提供时才有）；⑥ 沉默/发言怎么表达（`group_react` 结构化 PASS，不是文本 `[PASS]`）；⑦ 失败时看到什么（命令发现链全部落空、模型发现两路都失败退回自由文本、握手失败、登录失效、非 git 工作区、thread 丢失恢复、turn 失败的可归因文案）；⑧ 已知限制。

### S-cec0eecb1e084dc2.23c09760063415ee 判断风险与恢复范围

**外部 harness agent 的用户文档** · 主规格

- **WHEN** 用户核对执行成本、工作区影响与失败恢复
- **THEN** 已知限制 SHALL 如实写出：外部 harness **自带**的工具由外部程序执行（经 MCP 桥转发的应用工具仍由本产品 sidecar 执行）、工作区边界对自带工具无效、Codex 单聊没有沙箱也没有审批提示且操作可能不可撤销，群聊受正式工作授权约束，Antigravity 单聊应注明实际权限与外部策略；不转发图片附件（界面提示「图片未发送」）；turn 失败后下一轮可能重复投递同一批公开行；thread 丢失后更早的 native 历史不可恢复；仅保存模板不重建实例不会热更新运行中的外部成员；每个执行中的外部成员独占相应运行器进程，执行结束回收（内存/句柄成本随成员数增长）；MCP 令牌走 loopback、本机其它进程若拿到令牌可冒充该成员；Codex 版本/协议变化可能导致适配失败；`model/list` 依赖登录/网络，失败时会回退 `<当前数据根>/codex/models_cache.json`，两者都失败只能手填模型。文档 SHALL 写明外部成员**可担任群主**、可经桥使用模板勾选的全部应用工具（2026-12-05 用户裁定），MUST NOT 再出现「外部成员暂不能担任群主」「工具对 Codex provider 不适用」的旧口径。文档 MUST NOT 声称支持 Claude Code、MUST NOT 声称本产品对外部成员做压缩或画占用环、MUST NOT 发明「最近 N 条」历史窗口、MUST NOT 再写模板级 `kind` 或 `external_harness` 顶层块。

### S-5b5a0be2a21b6c4e.637197762263f9b1 查找外部目标配置示例

**外部 harness agent 的用户文档** · 主规格

- **WHEN** 用户查找字段和默认值
- **THEN** `Docs/user-guide/configuration.md` SHALL 写出 **provider 条目**的 `kind` / `command` / `startup_timeout_ms` / `shutdown_timeout_ms` 键表（`kind` 在 `providers.<名>` 下，缺省 = HTTP；两种外部类型使用后三个键；含含义、缺省值与范围）和一段可照抄的 JSON 示例；Codex 的 `command` 说明 SHALL 与自动发现链一致（显式优先、缺省按 PATH → MSIX → npm → 版本管理器探测、每个候选 `--version` 验证、MSIX 路径每次现解析）；这些键 SHALL 与 当前 Rust 核心配置 的解析路径双向一致（代码解析了而文档没写 ⇒ 守卫失败；文档当成配置键写而代码没有 ⇒ 守卫失败）。

### S-3027742438fe5143.5cfdc0f2fa9336b4 从管理和群聊指南进入

**外部 harness agent 的用户文档** · 主规格

- **WHEN** 查找模板或群成员的外部目标说明
- **THEN** `README.md` 的功能文档索引 SHALL 链接 `external-harness-agent.md`（索引与目录双向一致）；`Docs/user-guide/group-chat.md` SHALL 增加外部成员一节（模板引用 Codex provider、如何参与反应/mention/路由、无占用环、成员视图外部占位），`Docs/user-guide/agent-templates.md` 与 `Docs/user-guide/web-management.md` SHALL 说明 Providers 页的 Codex 类型、模板编辑器的 provider 驱动模型/档位下拉与条件字段（MUST NOT 再写「种类」下拉）。

### S-4a719b5f6bf3178d.842091d9f524aa6c 文档存在且被索引

**外部 harness agent 的用户文档** · 主规格

- **WHEN** 读 `README.md` 的功能文档索引与 `Docs/user-guide/` 目录
- **THEN** `external-harness-agent.md` 存在且被索引链接，反向没有指向不存在文件的条目（既有 `test/unit/user_docs_test` 双向一致断言全绿）

### S-7fc09262be718424.c5aaeb100e8973cc 配置键双向一致

**外部 harness agent 的用户文档** · 主规格

- **WHEN** 跑 `test/unit/user_docs_test`
- **THEN** provider 条目的 `kind` / `command` / `startup_timeout_ms` / `shutdown_timeout_ms` 都在 `configuration.md` 的 JSON 示例/键表里，且都能在 `rust/core-host/src/native/store/config.rs` 的解析路径找到；代码解析了而文档没写的键 SHALL 让该用例失败

### S-0fe4ce61c5f4677d.888a674322dede81 不声称未实现的能力

**外部 harness agent 的用户文档** · 主规格

- **WHEN** 通读 `external-harness-agent.md`
- **THEN** 它写明支持 Codex 和 Antigravity、Claude Code 不支持、Gemini 后续；MUST NOT 描述 Claude Code 适配器、MUST NOT 描述本产品对外部成员做压缩或画环、MUST NOT 写模板级 `kind` 或 `external_harness` 块

### S-448d32405d8e3822.b8bc611d6eb0e7bc 失败症状与限制可操作

**外部 harness agent 的用户文档** · 主规格

- **WHEN** 检查文档的失败与限制段落
- **THEN** 读者能回答：发现链找不到 CLI 时看到什么、怎么在 Codex provider 条目上配 `command`、模型发现两路都失败时看到什么、登录失效看到什么、非 git 工作区看到什么、thread 丢失后什么可恢复什么不可恢复、为什么成员卡没有占用环、turn 失败后为什么会重复看到公开行

### S-6957456ec528c976.206c4b08732b9ad5 只有桌面版的用户开始使用

**外部 harness agent 的用户文档** · 主规格

- **WHEN** 用户按指南从 Antigravity App 环境配置 CLI
- **THEN** 可查到官方 CLI 获取方式、发现顺序、登录与验证、内置与已登记示例、目录回退、账号和额度边界、原生历史恢复范围、取消、权限风险及换任与认领流程。明确不能接管 App 旧会话，不披露令牌或承诺未经验证的能力

### S-e8025f0de543c7c4.dd1d62dec27045f8 User guide matches implemented fields and UI behavior

**User guides document structured command spill behavior, UTF-8 spill continuation, and group Markdown tables** · 主规格

- **WHEN** the user-documentation consistency check verifies `tools-command.md`, `tools-file.md`, and `group-chat.md`
- **THEN** the documented field names (`os_error`, `os_error_message`, `next_offset`, `nearest_valid_offset`, `pairs`) and table/linebreak rendering behavior match the implemented C++/Web code

### S-c93eae0719ff66bb.b30d66cb7729ceea Documentation matches implemented preset names and claim result field

**User guides document dev role presets and post-claim tool unlock handoff** · 主规格

- **WHEN** documentation verification inspects `agent-templates.md` and `group-chat.md`
- **THEN** the documented `rolePresets` (`dev-owner`, `dev-coder`, `dev-reviewer`) and `unlockedTools` field match `templates.rs` and `work.rs`

### S-86cb67f576c13056.7bf3e078a1532177 External dev workflow guide matches pure CLI subcommands and omits removed `mcp-server`

**User documentation covers the external coding-agent dev workflow** · 主规格

- **WHEN** documentation checks inspect `Docs/user-guide/external-dev-workflow.md`, `Docs/user-guide/agent-management-cli.md`, and `README.md`
- **THEN** every documented `dev-group` and `participant` subcommand matches `aliasagent --help` and `rust/core-host/src/bin/aliasagent/`, no `aliasagent mcp-server` configuration or tool list remains, and `Docs/user-guide/mcp.md` remains indexed and intact

### S-e6fa47539d693d94.d8eeabd30d2d0587 文档与纯 CLI 入口及 RPC 目录双向一致

**用户文档覆盖多外部 Agent 独立建群隔离、策略授权与软归档恢复** · 主规格

- **WHEN** 核对 `external-dev-workflow.md`、`agent-management-cli.md`、`group-chat.md` 与 `web-core-shim.md`
- **THEN** 新增 RPC（`caller.policy.set`、`group.archive`、`group.restore`）与受限 CLI 动作（`participant templates` / `create` / `archive`）全部与实现、`methods.json` 及 `aliasagent --help` 一致，且通过 `python scripts/check_native_sources.py`

### S-6390bb79c22a0faf.9456729bd98bd609 文档可按代码核对新方法与分层规则

**用户文档覆盖五层提示词加载、群级数据库片段组装与气泡卡片用法** · 主规格

- **WHEN** 运行仓库文档与原生源检查脚本核对 `Docs/user-guide/`
- **THEN** `web-core-shim.md` 包含 `prompt.layers.inspect` 条目，且群聊、管理界面、CLI 与外部协作文档准确描述五层规则、群级片段组装与卡片气泡界面，无过时 `mcp-server` 引用。

### S-730790ead27d71d6.794e0f0c327ee9cb 核心方法文档与群聊/CLI 指南同步 `group.step.skip`

**用户文档覆盖运行中成员重试观察与单成员跳过出口** · 主规格

- **WHEN** 检查 `Docs/user-guide/{web-core-shim.md,group-chat.md,external-dev-workflow.md,agent-management-cli.md}`
- **THEN** 四份文档均准确记录 `group.step.skip` 与 `runningSteps` 字段及适用范围，并通过 `check_native_sources.py` 检查。
