## Why

统筹群多 Worktree 并行工作流及「回收即自主软归档旧子群」已在 `1.9.2` 跑通，但在桌面 GUI 中仍有两处明显的日常交互摩擦：
1. 用户想在桌面端新建一个统筹群时，仍需手动逐一配置成员工具、工作区开关与统筹群预设，不如 CLI 的 `--allow-worktree-children` + `coordinator-*` 预设顺手；
2. 统筹群回收并软归档旧隔离子群后，现有底部的「已归档（N）」是扁平展示的，缺少按对应活跃父群折叠归组的一键只读回看入口。

## What Changes

- **桌面建群表单增加「统筹群快捷模式」开关（纯 Web，复用既有 RPC）**：在 `web/src/components/PromptLibrary.tsx` 的 `ConfiguredCreation` 新建群组件（由 `App.tsx` 挂载）中增加默认关闭的「开启统筹群模式（多子群并行）」勾选开关；开启后复用既有 `FolderPickerDialog`（`workspace.listDirs`）选定工作区目录，提交 `group.create` 时携带真实后端字段 `workspaceIsolationEnabled: true` 与所选 `workspace`，并允许为成员直接选择既有 `template.list` 返回的 `coordinator-owner` / `coordinator-planner` / `coordinator-reviewer` 角色预设（按 `preset.tools ∩ template.tools` 仅收紧不越权地生成 `overrides.{toolsSubset, systemPromptAppend, writablePaths}`）。
- **桌面侧栏按父群折叠展示「已归档子群」（纯 Web，零 Rust 修改）**：在 `web/src/components/SessionList.tsx` 与 `web/src/App.tsx` 中复用既有桌面端 `session.list({ archivedOnly: true })`（当 `archivedCount > 0` 时加载），将归属于活跃父群的已归档子群按 `parentGroupId` 折叠挂在对应父群子列表末尾（「已归档子群 (N)」），其余独立已归档群留在底部「已归档群 (N)」；展开后点击直接进入原群只读回看，桌面端保留 `group.restore` 恢复操作。严格遵守既定主规格 `independent-agent-access`：**配对移动端维持仅展示活跃列表、不发起归档查询、不展示归档区/恢复按钮/统筹群建群写控件**（顺手补齐 `onRestoreArchived` / `onRestore` 前端条件显隐守卫）。

## Capabilities

### New Capabilities

- 无（纯前端体验增量，零 Rust/协议改动）。

### Modified Capabilities

- `unified-group-sessions`：桌面端左侧群列表支持按活跃父群折叠展示已归档子群并点击只读回看与恢复，配对移动端保持活跃列表只读边界不变。
- `web-chat-screen`：桌面端新建群表单（`ConfiguredCreation`）支持勾选开启统筹群模式（选定工作区并提交 `workspaceIsolationEnabled: true`）与套用既有 `coordinator-*` 角色预设。

## Impact

- **Web**：`web/src/protocol.ts`、`web/src/App.tsx`、`web/src/components/PromptLibrary.tsx`、`web/src/components/SessionList.tsx` 及对应 Vitest 单测。
- **Rust**：**零修改**（100% 复用既有 `group.create(workspaceIsolationEnabled, workspace)`、`template.list` `rolePresets`、`session.list({ archivedOnly: true })`、`group.restore`、`workspace.listDirs`）。
- **与并行变更边界**：纯 Web 改动，与全部 Rust / C++ Sidecar 变更 100% 零文件重叠。
