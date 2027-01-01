# coordinator-group-workspace-workflow

[全测说明](../README.md) · [规格目录](../specs.md)。禁止额外采集对话数据。以下为用例合同，旧版或在途合同不授权执行与当前规则冲突的操作。

### S-dd3cfb8d8dc67305.c3b7ed54a62c61b3 默认关闭阻止自动拉起 Worktree，显式开启后放行

**统筹群隔离能力显式开关（默认关闭）** · 主规格

- **WHEN** 在默认建好的 Git 仓库群（`workspaceIsolationEnabled == false`）中尝试通过 `group_create_child` 传入 `workspaceMode: "git_worktree"`，随后通过 `group.update` 将该群 `workspaceIsolationEnabled` 设为 `true` 后重试
- **THEN** 首次调用被确定性拒绝并记录审计拒绝码，未在磁盘创建任何 Worktree 目录；开启后调用成功在同级 `<repo>-worktrees/<slug>` 创建独立 Worktree 子群；对非 Git 仓库群尝试开启 `workspaceIsolationEnabled: true` 时被明确拒绝。

### S-595e0b141ae9f20b.3b89bce6e55073d6 受控合并正常合入、分支漂移/撤权/脏树拦截、遇冲突自动回滚以及 Agent 禁止强制删脏树

**受控跨群工作区合并与安全回收（统筹群零通用命令闭环）** · 主规格

- **WHEN** 统筹群主依次执行：① 对有未提交改动或已切换为其他分支的隔离子群调用 `group_workspace_merge` / `group_workspace_reclaim`，或撤权后再尝试调用；② 子群提交无冲突改动后调用 `group_workspace_merge`；③ 另一子群提交存在同文件冲突的改动后调用 `group_workspace_merge`；④ 对已合入且干净的子群调用 `group_workspace_reclaim`
- **THEN** ① 合并、回收与撤权后的调用均被确定性拒绝（仅调整 `parent_group_id` 不会获得授权）且目录与未提交文件完好；② 成功以 `--no-ff` 合入主仓并返回 `mergeCommit` 与 `diffStat`；③ 检测到冲突后自动执行 `git merge --abort`，主仓保持 `git status --porcelain` 为空并返回冲突文件列表；④ 成功回收已合入子群的 Worktree 且完整保留该子群全部聊天与工单历史。

### S-46caf1593b051aa2.11848b46347fbada 统筹群三角色权限物理隔离并互相制衡

**内置多职能统筹群角色预设（全员物理无 `run_command`）** · 主规格

- **WHEN** 使用 `coordinator-owner`、`coordinator-planner`、`coordinator-reviewer` 三套预设创建统筹群并检查各成员的生效工具集与覆盖层
- **THEN** 三名成员均不包含 `run_command`；`coordinator-owner` 不包含 `write_file`/`edit_file`；`coordinator-planner` 仅能写入匹配 `openspec/**`、`Docs/**`、`docs/**` 或 `*.md` 的路径而写入 `src/` 被硬拒绝；`coordinator-reviewer` 零写工具且仅能只读审查代码与子群分支状态。

### S-921a16080b255f80.b29a317fdcb7c6d0 统筹群只读审查员按统筹群主的委托 `requestId` 读取子群公开交付

**同父群只读成员按委托 `requestId` 定向读取子群交付** · 主规格

- **WHEN** 统筹群主向已开启隔离的同父群子群派发委托并获得 `requestId`，同父群持有只读参与权限的审查员调用 `group_external_read(groupId=<子群ID>, requestId=<委托requestId>)`；另由无权限成员、跨父群成员、独立 `@caller` 参与者或已撤销参与者以同一 `requestId` 调用
- **THEN** 同父群只读审查员成功获得该委托的 `status` 与对应公开交付消息（`work` 数组仍为空、不暴露私有过程与授权前消息）；跨父群、独立 `@caller`、无 `read` 权限及已撤销调用方均被拒绝（`invalid_reference` / `permission_denied` / `participant_unavailable`）。
