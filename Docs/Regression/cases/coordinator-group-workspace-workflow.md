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

### S-a70956fe18e56177.59457f535120e966 统筹群主交棒审查员先审子群 A 或续签父工单合并子群 A 时，仍在执行的子群 B 持续存活不被取消

**父群正常交棒期间保持在途隔离子群委托存活** · 主规格

- **WHEN** 统筹群主在持有活跃父工单 `W1` 的同一步内并行向子群 A 与子群 B 发起委托，子群 A 先交付后群主正常交棒给审查员（`work_grants.ended = 'step_ended'`）并随后经 `continueWork` 同认领续签 `W1`（新执行号、同 `claim_seq`），随后分别测试父工单释放/完成、释放后重领、成员变更（`same_instance = 0`）、参与撤销、父授权异常结束与父群任务结束六种终止情形
- **THEN** 正常交棒及同认领续签期间子群 B 的委托持续存活并可继续完成交付；上述六种异常或终态情形触发时，子群委托均被及时判定为不可继续并中止。

### S-d08048b7d6d38be3.88cc3edc36422424 桌面端与配对 Android 移动端在统筹群查看并行隔离子群只读状态

**统筹群顶栏与侧栏提供隔离子群 Worktree 只读状态徽标** · 主规格

- **WHEN** 某统筹群下同时存在活跃隔离子群（含领先提交或未提交改动）与已回收隔离子群，用户分别在桌面端与配对 Android 移动端打开该统筹群并点击「刷新分支状态」
- **THEN** 桌面端与移动端均在父群顶栏清晰呈现分支短名、`+N` / `未提交 K` / `已回收` 等只读状态胶囊，侧栏显示对应 `隔离` / `已回收` 标记，且均无合并/回收写按钮、无本机绝对路径泄漏。

### S-0de68d5de4eb5405.9a191462c5cce694 统筹群主派发两个并行子群后休眠、终态自动唤醒并二次路由同一审查员

**在途跨群委托一等休眠等待、自动唤醒、撤权收敛与在途外部提醒注入** · 主规格

- **WHEN** 统筹群主通过 `group_external_send` 并行派发两个 Worktree 子群后结束当前步，随后子群 A、子群 B 先后完成委托
- **THEN** 父任务在途期间休眠保持 `running` 且两子群授权持续有效；子群 A 终态时调度器以 `mode: "owner"` 新波次并精确续签原工单同 `claim_seq` 唤醒群主路由给审查员与合并，子群 B 终态时不覆盖未完成派工并在可切换波次时再次唤醒群主二次路由给同一审查员，全部结清后父任务自然结算

### S-58e749fcde3f6dd0.d820bb0ab8b28e72 休眠期间取消父任务或撤销参与权限均无死锁永挂

**在途跨群委托一等休眠等待、自动唤醒、撤权收敛与在途外部提醒注入** · 主规格

- **WHEN** 父任务正休眠等待在途跨群委托时，用户取消父任务或撤销该成员的跨群参与权限
- **THEN** 取消父任务立即退出休眠并结算为 `cancelled`、触发子群终止；撤销参与权限使子群终止后活跃父链收到重算信号并自然收敛结算，绝不永久休眠或重新授权

### S-2df534975d744001.91b7029176462ad8 非 Git 目录开启统筹群并并行拉起两个资产隔离子群

**统筹群显式开关与子群隔离创建** · add-isolated-dir-workspace-backend (MODIFIED)

- **WHEN** 用户在非 Git 资产目录创建 `workspaceIsolationEnabled: true` 的统筹群，由统筹群主调用 `group_create_child(workspaceMode: "isolated_dir")` 并行拉起两个子群
- **THEN** 统筹群与两个 `isolated_dir` 子群均正常创建，子群成员具备在各自隔离目录产出文件的写权限，且互不污染源目录

### S-2b99157ed4d676d3.e6107a49f1a1e79c 统筹群选版推广定稿并回收归档子群

**统筹群主受控推广工具（`group_workspace_promote`）** · add-isolated-dir-workspace-backend (ADDED)

- **WHEN** 两个 `isolated_dir` 子群分别产出候选文件并空闲后，统筹群主调用 `group_workspace_promote` 仅推广选定定稿文件，再调用 `group_workspace_reclaim(archiveGroup: true)`
- **THEN** 仅选中定稿文件汇入父群源目录，两个子群隔离目录均被安全回收并软归档，聊天与工单历史完整保留

### S-016a83654abac297.034afbb5f954a194 只读统筹群主省略 templateName 建 dev-coder 子群被硬拒绝并获得候选可写模板名

**`group_create_child` 对 `git_worktree` 子群开发预设执行必需工具硬校验并提示候选模板名** · harden-child-preset-tools-and-delegate-timeout-exit (ADDED)

- **WHEN** 使用只读底层模板（不含 `write_file`/`edit_file`/`run_command`）的统筹群主调用 `group_create_child(workspaceMode="git_worktree")` 创建含 `rolePreset: "dev-coder"` 成员的子群且省略 `templateName`（或显式传入只读模板）
- **THEN** 核心在建群前拒绝请求，不创建任何子群或工作树，错误信息点名缺失 `write_file`/`edit_file`/`run_command` 并列出配置中具备这些工具的候选模板名；统筹群主改传合法可写 `templateName`（网关或具备对应工具的 `@local/codex` 模板）后建群成功且成员生效工具集包含全部必需工具
