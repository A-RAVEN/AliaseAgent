## ADDED Requirements

### Requirement: 桌面新建群表单支持统筹群快捷模式与预设套用

桌面端新建群组件 `ConfiguredCreation`（仅 `!remote` 渲染）SHALL 提供默认关闭的「开启统筹群模式」勾选开关；开启后 SHALL 复用 `FolderPickerDialog` 选择工作区目录，提交 `group.create` 时 MUST 携带真实字段 `workspaceIsolationEnabled: true` 与所选 `workspace`，并允许为成员选择 `template.list` 返回的统筹群角色预设（`coordinator-owner`、`coordinator-planner`、`coordinator-reviewer`），按 `preset.tools ∩ template.tools` 仅收紧不越权地组装 `overrides.{toolsSubset, systemPromptAppend, writablePaths}`。未开启时普通建群流程与交互次数保持不变。

#### Scenario: 桌面端勾选统筹群模式、选定工作区并套用预设建群

- **WHEN** 桌面用户在新建群表单勾选「开启统筹群模式」、选择有效工作区目录、为成员选择 `coordinator-owner` 与 `coordinator-planner` 并提交
- **THEN** `group.create` 请求携带 `workspaceIsolationEnabled: true`、`workspace` 及含 `toolsSubset`/`systemPromptAppend`/`writablePaths` 的 `overrides`；未勾选时表单与提交载荷与既有行为完全一致；配对移动端不渲染统筹群建群控件
