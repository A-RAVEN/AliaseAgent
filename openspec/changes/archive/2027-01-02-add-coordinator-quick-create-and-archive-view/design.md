## Context

后端已完整提供：
- `group.create` 的 `workspaceIsolationEnabled` 与 `workspace`（Git 仓库目录，或配合 `add-isolated-dir-workspace-backend` 后的任意有效目录）及成员 `overrides`（`toolsSubset`、`systemPromptAppend`、`writablePaths`）；
- `template.list` 的只读 `rolePresets`（含 `coordinator-owner`、`coordinator-planner`、`coordinator-reviewer` 及各自的 `tools`/`systemPrompt`/`writablePaths`）；
- 桌面端 `session.list({ archivedOnly: true })` 返回已软归档会话（携带 `parentGroupId`、`archivedAt`、`workspaceIsolation`）与 `group.restore`；
- 配对移动端按既有主规格 `independent-agent-access` 在 `rpc.rs` 硬性拒绝 `archivedOnly`/`includeArchived` 与 `group.restore`，仅展示活跃列表。

本设计严格保持 **Rust 零修改**，在 Web 前端补齐这两项高频交互入口。

## Goals / Non-Goals

- **Goals**：
  1. 在真实新建群组件 `ConfiguredCreation`（`web/src/components/PromptLibrary.tsx`）新增桌面独占、默认关闭的「开启统筹群模式」选项，开启后通过既有 `FolderPickerDialog` 选择工作区并提交真实 RPC 字段 `workspaceIsolationEnabled: true` + `workspace`，同时支持按 `template.list` `rolePresets` 套用 `coordinator-*` 预设（含 `toolsSubset`、`systemPromptAppend`、`writablePaths`）；
  2. 在桌面端左侧会话列表（`web/src/components/SessionList.tsx`）按 `parentGroupId` 将已归档子群以默认折叠行挂到对应活跃父群子列表末尾（融入 `@tanstack/react-virtual` 虚拟行数组），不干扰活跃列表未读红点与状态聚合；
  3. 严格守住配对移动端既有只读/活跃列表边界（不发起 `archivedOnly` 请求、不渲染统筹群建群控件与恢复按钮）。
- **Non-Goals**：
  - 不修改任何 Rust 代码、RPC 协议或既有移动端归档禁令；
  - 不新增删除/清空聊天记录操作。

## Decisions

### 1. 桌面新建群表单（`ConfiguredCreation`）契约补齐

- 在 `web/src/protocol.ts` 的 `TemplateListResult` 补充 `rolePresets?: RolePreset[]` 类型；
- 在 `web/src/App.tsx` 保存 `template.list` 返回的 `rolePresets`，并向 `ConfiguredCreation` 透传 `rolePresets`、`remote={remoteMobile}` 与 `listWorkspaceDirs`；
- 在 `web/src/components/PromptLibrary.tsx`（`ConfiguredCreation`）：
  - 仅在 `!remote` 时展示默认关闭的「开启统筹群模式」勾选框；
  - 勾选后展示复用 `FolderPickerDialog` 的工作区选择栏（未选工作区时禁用提交或提示选择工作区目录），并在提交载荷中写入 `workspaceIsolationEnabled: true` 与 `workspace`；
  - 成员行提供统筹角色预设下拉（`coordinator-owner` / `coordinator-planner` / `coordinator-reviewer` / 无预设），选中后按 `preset.tools ∩ template.tools` 仅收紧不越权地组装 `overrides.toolsSubset`、`overrides.systemPromptAppend` 与 `overrides.writablePaths`（与 CLI `dev_group.rs` 完全同源）。

### 2. 桌面端侧栏按父群折叠已归档子群

- 沿用 `App.tsx` 既有桌面端 `session.list({ archivedOnly: true })` 数据源（配对移动端保持不拉取）：当 `!remoteMobile && archivedCount > 0` 时加载一次轻量归档列表（并在归档/恢复事件后刷新）；
- 在 `SessionList.tsx` 的扁平虚拟行构建中：
  - 对每个在活跃列表中的父群，若存在 `parentGroupId === parent.id` 的已归档子群，在展开父群子列表末尾追加一条固定行高的折叠触发行「已归档子群 (N)」（默认折叠），展开后紧随其后插入对应已归档子群只读行（带「已归档」徽标及桌面端恢复按钮）；
  - 不属于任何活跃父群的已归档群继续留在列表底部「已归档群 (N)」折叠区；
  - 为 `SessionList.tsx` 的 `archived-restore` 按钮补 `{onRestoreArchived && ...}` 条件，在 `App.tsx` 传给 `GroupView` 的 `onRestore` 补 `!remoteMobile ? ... : undefined`，确保移动端绝不渲染恢复写控件。

## Risks / Trade-offs

- **虚拟滚动高度稳定**：父群下折叠/展开行与现有会话行共用 `@tanstack/react-virtual` 行列表与固定高度估算，避免展开大量历史子群时卡顿。
