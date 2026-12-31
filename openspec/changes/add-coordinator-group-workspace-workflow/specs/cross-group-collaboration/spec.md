## ADDED Requirements

### Requirement: `group_create_child` Agent 工具支持显式拉起隔离 Worktree 子群

`group_create_child` Agent 工具 SHALL 扩展支持可选参数 `workspaceMode`（`"default"` | `"shared"` | `"git_worktree"`，向后兼容旧参数 `shareWorkspace: boolean`；若两者同时传入且语义冲突则拒绝）以及 `git_worktree` 模式下的可选 `baseRef` 与 `branch`。当传入 `workspaceMode: "git_worktree"` 时，核心 MUST 校验来源父群已显式开启 `workspaceIsolationEnabled == true`，并复用群级隔离工作区创建逻辑在源仓库同级 `<repo>-worktrees/<slug>` 创建独立分支与 Worktree（父群自身已是 Worktree 时仍平铺至源仓库同级目录），返回新建子群 ID、工作区路径与分支名，并将放行或拒绝结果写入 `delegation_audit`。

#### Scenario: 统筹群成员调用 `group_create_child` 拉起独立 Worktree 子群并留痕

- **WHEN** 已开启 `workspaceIsolationEnabled` 的统筹群成员调用 `group_create_child`，传入 `workspaceMode: "git_worktree"` 与子群成员配置
- **THEN** 核心在源仓库同级目录创建独立分支与 Git Worktree 并返回 `groupId`、`workspace` 与 `branch`，`delegation_audit` 记为 `allowed`；若传入与 `shareWorkspace: true` 冲突的 `workspaceMode: "git_worktree"` 或父群未开启开关，则调用被拒且不创建目录。
