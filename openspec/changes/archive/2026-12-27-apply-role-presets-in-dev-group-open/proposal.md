## Why

Stage F2 已在 `template.list` 中提供只读 `rolePresets`（`dev-owner`、`dev-coder`、`dev-reviewer`），Stage F3 也已提供 `aliasagent dev-group open` 与本地 MCP 工具 `aliasagent_dev_group_open`，但当前 `dev-group open` 只能为成员指定 `<名称>:<模板>`，无法直接套用 `rolePresets` 的职责提示词与工具白名单（例如给只读审查员自动剥离 `write_file` / `edit_file`）。外部编程 Agent 每次用单条命令开开发群时，要么手工派生多个模板，要么建完群再逐个调用 `group.member.update`，既繁琐又容易漏配只读边界。

## What Changes

- 扩展 `aliasagent dev-group open` 的 `--owner` 与 `--member` 语法为向后兼容的 `<名称>:<模板>[:<角色预设>]`（例如 `--owner 群主:general:dev-owner`、`--member 编码员:general:dev-coder`、`--member 审查员:general:dev-reviewer`），不传第三段时行为与现有调用完全一致。
- 扩展本地 MCP 工具 `aliasagent_dev_group_open` 的 `owner` 与 `members[]` 对象输入 schema，增加可选字符串字段 `rolePreset`；`--participant-only` 模式仍严格只暴露 6 个受限 `aliasagent_participant_*` 工具，不变更任何权限边界。
- 当任一成员指定了角色预设时，CLI 在 `group.create` 之前向核心查询一次 `template.list`，校验预设名和模板名，将预设的 `systemPrompt` 作为 `overrides.systemPromptAppend`、将 `preset.tools ∩ template.tools`（保持预设顺序、只收紧不越权）作为 `overrides.toolsSubset`，随 `group.create` 原子写入成员实例覆盖（完整保留 `clientRequestId` 幂等语义，不新增额外写 RPC）。
- 在 `dev-group open` 返回 JSON 中补充 `appliedPresets`（按成员记录生效的 `rolePreset`、`toolsSubset` 与因原模板未开放而跳过的 `omittedTools`），当未指定任何预设时零额外 RPC、保持既有输出兼容。
- 同步更新 CLI `--help` 说明与 `Docs/user-guide/external-dev-workflow.md` 示例，并补齐 Rust CLI 单元/契约测试及真实开发版 GUI/CLI 验收。

## User-Facing Workflow & Acceptance Boundary

- **用户 / 外部 Agent 要完成的事**：外部编程 Agent 用单条 `aliasagent dev-group open`（或 MCP `aliasagent_dev_group_open`）直接拉起包含群主、编码员、只读审查员的开发群，无需预先手工维护三套角色模板，也无需二次改成员配置。
- **用户默认看到什么**：打开开发版 GUI 进入该开发群的成员配置面板或成员视图时，群主与审查员已生效只读+命令工具子集（不含 `write_file`/`edit_file`）并附带对应角色说明，编码员具备完整编码与命令工具；普通聊天界面无新增按钮或弹窗。
- **真实依赖与前置**：仅依赖本机已运行的 AliasAgent 唯一开发版（`shell/dist/AliasAgent.Desktop.exe` + `%USERPROFILE%\.aliasagent-dev`）及已有可用网关模板（如 `general`），不涉及登录、真机或付费外部 API。
- **怎样算失败**：未知预设名或不存在的模板未在建群前拦截（导致建出半成品群或错误码模糊）；预设试图把原模板没有的工具写进 `toolsSubset` 导致越权或建群报错；审查员仍保留 `write_file`/`edit_file`；未传预设的旧命令被破坏；或 `mcp-server --participant-only` 暴露出管理型工具。

## Capabilities

### New Capabilities

（无）

### Modified Capabilities

- `agent-management-cli`: 扩展 `dev-group open` 命令行语法与 `aliasagent_dev_group_open` MCP schema，支持可选 `rolePreset` 解析、基于 `template.list` 的只收紧原子覆盖组装与 `appliedPresets` 结构化回报。

## Impact

- **代码范围（纯 Rust CLI 客户端组合，不改 SQLite schema、不改核心 RPC 协议）**：
  - `rust/core-host/src/bin/aliasagent/dev_group.rs`
  - `rust/core-host/src/bin/aliasagent/mcp_server.rs`
  - `rust/core-host/src/bin/aliasagent/usage.txt`（`dev-group` 帮助文案）
- **测试与文档**：
  - `rust/core-host/src/bin/aliasagent/dev_group.rs` & `mcp_server.rs` 单元测试
  - `Docs/user-guide/external-dev-workflow.md`
  - `openspec/specs/agent-management-cli/spec.md`（归档时合并增量）与 `Docs/Regression/README.md`（同步回归用例）
