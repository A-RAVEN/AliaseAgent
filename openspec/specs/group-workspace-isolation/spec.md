# group-workspace-isolation Specification

## Purpose
TBD - created by archiving change add-group-workspace-isolation. Update Purpose after archive.
## Requirements
### Requirement: 群级隔离工作区元数据与 Git Worktree 创建

系统 SHALL 在核心数据库中持久化群级隔离工作区元数据（`group_workspaces`，以 `session_id` 唯一关联群会话，包含后端中性字段 `mode`、`source_root`、`workspace_path`、`branch`、`base_ref`、`state`、`created_at`、`reclaimed_at`）。一期 MUST 支持 `mode = "git_worktree"`（依赖 Git ≥ 2.17），普通未隔离群保持无记录（默认 `shared`）。通过 `group.create` 或 `group.child.create` 指定 `workspaceIsolation: { mode: "git_worktree", baseRef?, branch? }` 时，核心 SHALL 在源 Git 仓库同级 `<repo>-worktrees/<slug>` 下原子创建新分支与 Git Worktree，并将新目录绑定为该群的 `sessions.workspace`；在调用 Git 前 MUST 先完成 `clientRequestId` 幂等检查；若 `git worktree add` 中途失败或后续数据库建群事务失败，核心 MUST 检查并清理本次已创建的 Worktree 与分支（若清理失败则明确报告残留位置），不静默留下孤儿目录。

#### Scenario: 建群时创建 Git Worktree 并保证幂等与失败回滚

- **WHEN** 调用方对合法 Git 仓库调用 `group.create` 并传入 `workspaceIsolation: { mode: "git_worktree" }` 及固定 `clientRequestId`
- **THEN** 核心在仓库同级 `<repo>-worktrees/<slug>` 创建独立分支 `aliasagent/<slug>` 与 Git Worktree，写入 `group_workspaces`（`state = "active"`）并将群 `workspace` 设为该 Worktree 绝对路径；以相同 `clientRequestId` 重放时直接返回原群而不重复创建 Worktree；若入参校验或建群事务失败，则不留任何残留 Worktree 目录或分支；若目标目录不是 Git 仓库或传入未实现的 `mode`（如 `isolated_dir`），返回清晰可操作错误。

### Requirement: 隔离工作区只读状态摘要与显式汇合边界

系统 SHALL 提供只读 RPC `group.workspace.status`（参数 `groupId`），返回该群隔离工作区的元数据状态（`mode`、`state`、`branch`、`baseRef`、`sourceRoot`、`workspacePath`、`reclaimedAt`）以及实时 Git 只读状态（目录是否存在 `exists`、当前分支 `currentBranch`、相对 `baseRef` 的 `ahead`/`behind` 提交数、已提交分支差异 `branchDiffStat`（`git diff --stat <baseRef>...HEAD`）、未提交状态 `dirty`/`dirtyFiles` 与未提交 `diffStat`）。系统 MUST NOT 静默执行 `git merge`、`git rebase` 或 `git push`，汇合动作始终由用户或父群显式决策。配对移动端在 `rpc.rs` 白名单中仅只读放行此方法，且 MUST 剥离本机绝对路径（`sourceRoot`、`workspacePath`）。

#### Scenario: 查询活跃与已手工删目录的隔离工作区只读状态

- **WHEN** 本机调用 `group.workspace.status` 查询存在已提交领先分支改动或未提交改动的活跃 Worktree 群，以及查询 Worktree 目录已被外部手工删除的群
- **THEN** 活跃群返回 `exists: true`、准确的 `branchDiffStat`（即使工作树干净已提交亦非空）、`dirty`/`dirtyFiles` 与 `ahead`/`behind` 计数且不修改仓库任何状态；目录已手工删除的群正常返回 `exists: false` 而不报错崩溃；配对移动端调用时返回值不包含本机绝对路径。

### Requirement: 隔离工作区安全回收、写保护与聊天历史永久保留

系统 SHALL 提供 RPC `group.workspace.reclaim`（参数 `groupId`、`force?: bool`、`deleteBranch?: bool`、`archiveGroup?: bool`），严格满足：
1. 群正在执行或存在未收敛后台作业时 MUST 拒绝回收；若传 `archiveGroup: true` 且群尚未归档，MUST 在移除 Worktree 目录前先执行既有归档条件预检（如存在未归档子群或在途委托则直接拒绝且不删目录）；
2. 工作树存在未提交或未跟踪改动且未传 `force: true` 时 MUST 拒绝回收并返回脏文件数量与提示；
3. 干净状态或显式 `force: true` 时执行 `git worktree remove`（目录已不存在时执行 `git worktree prune`），目录移除成功后 MUST 立即持久化 `group_workspaces.state = "reclaimed"` 与 `reclaimed_at`（联动 `archiveGroup: true` 时同事务归档，重复调用幂等成功），随后发送 `group.settings.changed`（联动归档同步发 `session.list.changed`）；仅当传 `deleteBranch: true` 时在状态落盘后尝试删除分支（非 `force` 仅用安全删除 `-d`，未合并删除失败时保留分支、不回滚 `reclaimed` 并返回明确 `branchDeleteWarning`）；
4. 回收工作区 MUST NOT 删除、清空或隐藏任何群消息、成员私有工具记录、摘要或工单原件；
5. 对 `state = "reclaimed"` 的群发起新聊天发送或委托时，系统 MUST 确定性拒绝并提示先重新绑定可用工作区；对 `state = "active"` 的活跃隔离群调用 `group.setWorkspace` 或单成员兼容入口 `session.setWorkspace` 切换目录时 MUST 拒绝并提示先安全回收；对 `reclaimed` 群通过 `group.setWorkspace` 绑定新目录时 MUST 在同一事务中更新工作路径并清除旧的 `reclaimed` 限制以恢复可写；
6. 对仍处于 `state = "active"` 隔离工作区的群调用 `group.delete` 或兼容入口 `session.delete` 时，系统 MUST 在共用删除入口统一拒绝并提示先安全回收工作区，避免 `ON DELETE CASCADE` 留下孤儿目录或丢失代码；配对移动端 MUST 拒绝调用 `group.workspace.reclaim` 及创建隔离工作区。

#### Scenario: 拦截脏树、活跃换绑与删除、成功安全回收后保留全部历史并阻止继续运行

- **WHEN** 依次对隔离工作区群尝试：① 在活跃态调用 `group.setWorkspace`、`session.setWorkspace`、`group.delete` 或 `session.delete`；② 在脏树状态未传 `force` 调用 `group.workspace.reclaim`；③ 清理或提交后调用 `group.workspace.reclaim`（含未合并分支加 `deleteBranch: true` 的告警验证）；④ 回收后查询 `group.view` 与 `message.query` 并尝试向该群发送新消息
- **THEN** ① 与 ② 均被确定性拒绝且 Worktree 目录与数据库记录完好；③ 成功移除 Worktree 目录并将状态落盘为 `reclaimed`（分支未合并时保留分支并返回 `branchDeleteWarning`，再次调用幂等返回）且推送 `group.settings.changed`；④ `group.view` 与 `message.query` 完整读回回收前全部消息与工单原件，而新消息发送被确定性拒绝并给出“工作区已回收，请重新绑定工作区”提示。

### Requirement: Web 端隔离工作区极简展示与安全回收入口

Web 端群视图与设置界面 SHALL 遵循最小界面原则展示群级隔离工作区状态：
1. 活跃隔离群头部显示紧凑的分支标识；已回收隔离群显示“工作区已回收（只读历史）”标识；
2. 桌面本机在群设置/工作区区域为活跃隔离群提供一处只读分支状态摘要与“安全回收工作区”操作，若存在未提交改动须先展示脏文件摘要并要求用户显式确认强制回收；
3. 聊天输入框与附件菜单 MUST NOT 新增 Git 命令按钮或底层工作区参数表单；配对移动端仅只读展示分支/回收状态，提示仅电脑端可管理。

#### Scenario: 桌面端查看分支状态并安全回收与移动端只读展示

- **WHEN** 桌面用户在隔离工作区群打开工作区管理入口查看状态并确认回收，随后在移动端查看同一群
- **THEN** 桌面端先展示实时改动与提交摘要，回收完成后群头部更新为已回收只读标识且历史聊天正常浏览；移动端不显示回收按钮并仅展示脱敏后的只读状态。

