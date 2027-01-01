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

### S-d08048b7d6d38be3.88cc3edc36422424 桌面端与配对 Android 移动端在统筹群查看并行隔离子群只读状态

**统筹群顶栏与侧栏提供隔离子群 Worktree 只读状态徽标** · add-coordinator-worktree-status-badges (ADDED)

- **WHEN** 某统筹群下同时存在活跃隔离子群（含领先提交或未提交改动）与已回收隔离子群，用户分别在桌面端与配对 Android 移动端打开该统筹群并点击「刷新分支状态」
- **THEN** 桌面端与移动端均在父群顶栏清晰呈现分支短名、`+N` / `未提交 K` / `已回收` 等只读状态胶囊，侧栏显示对应 `隔离` / `已回收` 标记，且均无合并/回收写按钮、无本机绝对路径泄漏。

### S-a70956fe18e56177.59457f535120e966 统筹群主交棒审查员先审子群 A 或续签父工单合并子群 A 时，仍在执行的子群 B 持续存活不被取消

**父群正常交棒期间保持在途隔离子群委托存活** · fix-coordinator-child-survival-and-owner-recovery (ADDED)

- **WHEN** 统筹群主在持有活跃父工单 `W1` 的同一步内并行向子群 A 与子群 B 发起委托，子群 A 先交付后群主正常交棒给审查员（`work_grants.ended = 'step_ended'`）并随后经 `continueWork` 同认领续签 `W1`（新执行号、同 `claim_seq`），随后分别测试父工单释放/完成、释放后重领、成员变更（`same_instance = 0`）、参与撤销、父授权异常结束与父群任务结束六种终止情形
- **THEN** 正常交棒及同认领续签期间子群 B 的委托持续存活并可继续完成交付；上述六种异常或终态情形触发时，子群委托均被及时判定为不可继续并中止。
