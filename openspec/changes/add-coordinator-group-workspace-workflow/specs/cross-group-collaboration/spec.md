## ADDED Requirements

### Requirement: `group_create_child` Agent 工具支持显式拉起隔离 Worktree 子群

`group_create_child` Agent 工具 SHALL 扩展支持可选参数 `workspaceMode`（`"default"` | `"shared"` | `"git_worktree"`，向后兼容旧参数 `shareWorkspace: boolean`；若两者同时传入且语义冲突则拒绝）以及 `git_worktree` 模式下的可选 `baseRef` 与 `branch`。当传入 `workspaceMode: "git_worktree"` 时：
1. 核心 MUST 校验来源父群已显式开启 `workspaceIsolationEnabled == true`，并复用群级隔离工作区创建逻辑在源仓库同级 `<repo>-worktrees/<slug>` 创建独立分支与 Worktree（父群自身已是 Worktree 时仍平铺至源仓库同级目录）；
2. `members[]` 条目允许附带可选 `rolePreset`（仅限 `"dev-owner"` | `"dev-coder"` | `"dev-reviewer"`）与可选 `templateName`（须为已配置模板，省略时继承创建者模板），由核心按 `role_presets()` 与目标模板生效工具求交装配子群成员开发权限（不再被迫继承 `coordinator-owner` 的零写 `toolsSubset`），而普通非隔离 `group_create_child` 保持既有 `name_only` 与继承创建者 `toolsSubset` 语义不变；
3. 核心除授予创建者 `read+send+delegate` 参与权限外，SHALL 为同父群其余活跃成员自动登记只读 `external_participants`（`can_read: true, can_send: false, can_delegate: false`），使同群审查员可直接只读核查且支持独立撤权；
4. 返回新建子群 ID、工作区路径与分支名，并将放行或拒绝结果写入 `delegation_audit`。

#### Scenario: 统筹群成员调用 `group_create_child` 拉起具备开发权限的独立 Worktree 子群并留痕

- **WHEN** 已开启 `workspaceIsolationEnabled` 的统筹群中无写权限的 `coordinator-owner` 调用 `group_create_child`，传入 `workspaceMode: "git_worktree"` 及带 `rolePreset: "dev-coder"` 的子群成员配置
- **THEN** 核心在源仓库同级目录创建独立分支与 Git Worktree，新建子群编码员获得其模板与 `dev-coder` 求交后的正常读写与命令权限（不受统筹群主零写子集限制），同统筹群的审查员自动获得只读 `can_read` 参与权限，返回 `groupId`、`workspace` 与 `branch` 且 `delegation_audit` 记为 `allowed`；若传入与 `shareWorkspace: true` 冲突的 `workspaceMode: "git_worktree"`、普通非隔离建子群传入非 `name` 字段、或父群未开启开关，则调用被拒且不创建目录。
