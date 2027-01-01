## MODIFIED Requirements

### Requirement: 统筹群显式开关与子群隔离创建

开启统筹群模式的开关 `workspaceIsolationEnabled` SHALL 接受任意已存在的有效绝对工作目录（仅在拉起 `workspaceMode = "git_worktree"` 子群时校验 Git 仓库），支持统筹群通过 `group_create_child(workspaceMode: "isolated_dir")` 在非 Git 目录下并行拉起资产隔离子群；对显式指定 `templateName` 且未传 `rolePreset` 的 `isolated_dir` 子群，子群成员 SHALL 沿用目标模板自身生效工具而不强制继承 `coordinator-owner` 的无写权限工具子集。

#### Scenario: 非 Git 目录开启统筹群并并行拉起两个资产隔离子群

- **WHEN** 用户在非 Git 资产目录创建 `workspaceIsolationEnabled: true` 的统筹群，由统筹群主调用 `group_create_child(workspaceMode: "isolated_dir")` 并行拉起两个子群
- **THEN** 统筹群与两个 `isolated_dir` 子群均正常创建，子群成员具备在各自隔离目录产出文件的写权限，且互不污染源目录

## ADDED Requirements

### Requirement: 统筹群主受控推广工具（`group_workspace_promote`）

统筹群主预设（`coordinator-owner`）SHALL 包含受控工具 `group_workspace_promote`，允许在直属 `isolated_dir` 子群空闲定稿后将选定相对路径产物推广至父群 `source_root`，并在推广成功后经 `group_workspace_reclaim(archiveGroup: true)` 无 `force` 闭环回收旧子群。

#### Scenario: 统筹群选版推广定稿并回收归档子群

- **WHEN** 两个 `isolated_dir` 子群分别产出候选文件并空闲后，统筹群主调用 `group_workspace_promote` 仅推广选定定稿文件，再调用 `group_workspace_reclaim(archiveGroup: true)`
- **THEN** 仅选中定稿文件汇入父群源目录，两个子群隔离目录均被安全回收并软归档，聊天与工单历史完整保留
