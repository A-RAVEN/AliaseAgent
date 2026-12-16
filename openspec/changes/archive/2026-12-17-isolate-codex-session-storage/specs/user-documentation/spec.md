## MODIFIED Requirements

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
- **THEN** provider 条目的 `kind` / `command` / `startup_timeout_ms` / `shutdown_timeout_ms` 都在 `configuration.md` 的 JSON 示例/键表里，且都能在 `lib/models/provider_config` / `lib/models/app_config` 的解析路径找到；代码解析了而文档没写的键 SHALL 让该用例失败

#### Scenario: 不声称未实现的能力

- **WHEN** 通读 `external-harness-agent.md`
- **THEN** 它写明支持 Codex 和 Antigravity、Claude Code 不支持、Gemini 后续；MUST NOT 描述 Claude Code 适配器、MUST NOT 描述本产品对外部成员做压缩或画环、MUST NOT 写模板级 `kind` 或 `external_harness` 块

#### Scenario: 失败症状与限制可操作

- **WHEN** 检查文档的失败与限制段落
- **THEN** 读者能回答：发现链找不到 CLI 时看到什么、怎么在 Codex provider 条目上配 `command`、模型发现两路都失败时看到什么、登录失效看到什么、非 git 工作区看到什么、thread 丢失后什么可恢复什么不可恢复、为什么成员卡没有占用环、turn 失败后为什么会重复看到公开行

#### Scenario: 只有桌面版的用户开始使用
- **WHEN** 用户按指南从 Antigravity App 环境配置 CLI
- **THEN** 可查到官方 CLI 获取方式、发现顺序、登录与验证、内置与已登记示例、目录回退、账号和额度边界、原生历史恢复范围、取消、权限风险及换任与认领流程。明确不能接管 App 旧会话，不披露令牌或承诺未经验证的能力
