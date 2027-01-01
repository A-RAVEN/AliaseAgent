# coordinator-group-workspace-workflow Specification

## Purpose
TBD - created by archiving change add-coordinator-group-workspace-workflow. Update Purpose after archive.
## Requirements
### Requirement: 统筹群隔离能力显式开关（默认关闭）

系统 SHALL 为群会话持久化显式配置项 `workspaceIsolationEnabled`（布尔值，默认 `false`），可通过 `group.create` 与 `group.update` 设置（仅绑定合法 Git 仓库的活跃群允许开启，配对移动端只读拒绝修改），并在 `group.list` 与 `group.view` 返回该字段。未显式开启时，群行为与普通群完全一致，任何成员均 MUST NOT 通过 Agent 工具自动创建隔离 Worktree 子群。

#### Scenario: 默认关闭阻止自动拉起 Worktree，显式开启后放行

- **WHEN** 在默认建好的 Git 仓库群（`workspaceIsolationEnabled == false`）中尝试通过 `group_create_child` 传入 `workspaceMode: "git_worktree"`，随后通过 `group.update` 将该群 `workspaceIsolationEnabled` 设为 `true` 后重试
- **THEN** 首次调用被确定性拒绝并记录审计拒绝码，未在磁盘创建任何 Worktree 目录；开启后调用成功在同级 `<repo>-worktrees/<slug>` 创建独立 Worktree 子群；对非 Git 仓库群尝试开启 `workspaceIsolationEnabled: true` 时被明确拒绝。

### Requirement: 受控跨群工作区合并与安全回收（统筹群零通用命令闭环）

系统 SHALL 提供核心 RPC `group.workspace.merge`（参数 `groupId`, `commitMessage?`，`rpc.rs` 对配对移动端拒绝）及对应统筹群 Agent 工具 `group_workspace_status`、`group_workspace_merge` 与 `group_workspace_reclaim`。所有 Agent 侧调用 MUST 严格基于调用成员身份、有效工作授权（`authority`）及未撤销的 `external_participants` 参与关系鉴权，MUST NOT 仅凭 `parent_group_id` 放行管理操作，并将结果写入 `delegation_audit`：
1. `group_workspace_status` 为只读工具，要求调用成员对目标隔离子群持有未撤销的 `can_read` 参与权限，返回分支、`currentBranch`、`ahead`/`behind`、已提交分支差异 `branchDiffStat`（`git diff --stat <baseRef>...HEAD`）、脏文件清单与未提交 `diffStat`；
2. `group_workspace_merge` / `group.workspace.merge`：Agent 侧要求调用成员持有目标隔离子群未撤销的 `can_read && can_send && can_delegate` 参与权限，且来源群已开启 `workspaceIsolationEnabled` 并与目标子群共享同一 `source_root`；在执行 `git merge --no-ff <branch>` 前 MUST 依次校验目标群存在活跃 `git_worktree`、目标群空闲且工作树干净、实际当前分支 `currentBranch` 与登记 `branch` 一致、源主仓工作树干净；任一不满足即拒绝且不修改仓库状态；若发生合并冲突，系统 MUST 立即执行 `git merge --abort` 将主仓恢复干净态并返回 `merged: false`、`conflicted: true` 与冲突文件清单；若目标分支已完全并入则幂等返回 `alreadyMerged: true`；
3. `group_workspace_reclaim` Agent 工具沿用与 `group_workspace_merge` 同等的成员级未撤销授权校验，仅允许在目标隔离子群空闲且工作树干净时回收 Worktree，MUST NOT 允许模型传 `force: true` 丢弃未提交改动。

#### Scenario: 受控合并正常合入、分支漂移/撤权/脏树拦截、遇冲突自动回滚以及 Agent 禁止强制删脏树

- **WHEN** 统筹群主依次执行：① 对有未提交改动或已切换为其他分支的隔离子群调用 `group_workspace_merge` / `group_workspace_reclaim`，或撤权后再尝试调用；② 子群提交无冲突改动后调用 `group_workspace_merge`；③ 另一子群提交存在同文件冲突的改动后调用 `group_workspace_merge`；④ 对已合入且干净的子群调用 `group_workspace_reclaim`
- **THEN** ① 合并、回收与撤权后的调用均被确定性拒绝（仅调整 `parent_group_id` 不会获得授权）且目录与未提交文件完好；② 成功以 `--no-ff` 合入主仓并返回 `mergeCommit` 与 `diffStat`；③ 检测到冲突后自动执行 `git merge --abort`，主仓保持 `git status --porcelain` 为空并返回冲突文件列表；④ 成功回收已合入子群的 Worktree 且完整保留该子群全部聊天与工单历史。

### Requirement: 内置多职能统筹群角色预设（全员物理无 `run_command`）

系统 SHALL 在 `role_presets()` 中新增三套统筹群内置角色预设（与现有 `dev-owner`/`dev-coder`/`dev-reviewer` 并存；按已注册可用工具目录生成而非受 `DEFAULTS` 过滤，普通默认模板仍不自动勾选 `group_workspace_merge` / `group_workspace_reclaim`，CLI 与 `participant create` 仍沿用与目标模板生效工具求交及 `omittedTools` 提示），且三套预设均 MUST 物理排除 `run_command` 与后台作业工具：
1. `coordinator-owner`（统筹群主）：含只读文件/检索工具、`group_create_child`、`group_external_*`、`group_workspace_status`、`group_workspace_merge`、`group_workspace_reclaim`，不含 `write_file` 与 `edit_file`；
2. `coordinator-planner`（规划与工件员）：含只读文件/检索工具与 `write_file`/`edit_file`，默认附带覆盖层 `writablePaths: ["openspec/**", "Docs/**", "docs/**", "*.md"]`；
3. `coordinator-reviewer`（统筹审查员）：仅含只读文件/检索工具、`group_external_read` 与 `group_workspace_status`，不含任何写工具、命令工具或派工工具。
普通默认模板 MUST NOT 默认启用 `group_workspace_merge` 与 `group_workspace_reclaim`。

#### Scenario: 统筹群三角色权限物理隔离并互相制衡

- **WHEN** 使用 `coordinator-owner`、`coordinator-planner`、`coordinator-reviewer` 三套预设创建统筹群并检查各成员的生效工具集与覆盖层
- **THEN** 三名成员均不包含 `run_command`；`coordinator-owner` 不包含 `write_file`/`edit_file`；`coordinator-planner` 仅能写入匹配 `openspec/**`、`Docs/**`、`docs/**` 或 `*.md` 的路径而写入 `src/` 被硬拒绝；`coordinator-reviewer` 零写工具且仅能只读审查代码与子群分支状态。

### Requirement: 同父群只读成员按委托 `requestId` 定向读取子群交付

系统 SHALL 在 `group_external_read(groupId, requestId)` 的只读路径中，对持有目标子群有效未撤销 `read` 参与权限的调用方放行两类 `requestId` 查询：① 该委托由调用方本人（`d.participant = caller.id`）发起；② 调用方为群成员参与者（`caller.source <> '@caller'`），且该委托指向同一目标子群（`d.target = groupId`）并由**同一父群**内未撤销的参与者（`d.source = caller.source` 且发起方 `external_participants.revoked IS NULL`）发起。查询结果 MUST 继续严格遵守调用方的 `historyAfterSeq` 与公开可见性边界，且 MUST NOT 向无 `delegate` 权限或非子群外部群主的只读成员暴露工单管理列表或授予验收权。跨父群、独立调用者（`@caller`）之间、无有效 `read` 权限、或发起方/调用方已撤销的请求 MUST 返回 `invalid_reference` 或权限拒绝。

#### Scenario: 统筹群只读审查员按统筹群主的委托 `requestId` 读取子群公开交付

- **WHEN** 统筹群主向已开启隔离的同父群子群派发委托并获得 `requestId`，同父群持有只读参与权限的审查员调用 `group_external_read(groupId=<子群ID>, requestId=<委托requestId>)`；另由无权限成员、跨父群成员、独立 `@caller` 参与者或已撤销参与者以同一 `requestId` 调用
- **THEN** 同父群只读审查员成功获得该委托的 `status` 与对应公开交付消息（`work` 数组仍为空、不暴露私有过程与授权前消息）；跨父群、独立 `@caller`、无 `read` 权限及已撤销调用方均被拒绝（`invalid_reference` / `permission_denied` / `participant_unavailable`）。

### Requirement: 父群正常交棒期间保持在途隔离子群委托存活

当统筹群（或任意父群）成员在持有活跃父工单（`group_work.state = 'active'`）的执行步内向子群发起跨群委托（`delegations.operation = 'send'` 且 `status IN ('accepted', 'running')`）后，若该执行步因正常交棒其他本群成员而结束（`work_grants.ended = 'step_ended'`），或该成员随后在同一次认领（同 `claim_seq`）下经 `continueWork`/`continueWorks` 续签同一父工单，且参与关系未被撤销（`external_participants.revoked IS NULL`）、原授权与当前授权均 `same_instance = 1` 且无异常中止或清理阻塞、父工单仍为 `active`、且父群本次发送任务（`group_tasks`）仍处于 `accepted` 或 `running` 状态，系统 SHALL 保持在途子群委托继续执行，MUST NOT 因单步 `usable_work_grants` 回收或同认领续签更换执行号而提前取消并发子群。若发生参与撤销、成员变更/移除（`same_instance = 0`）、父工单脱离 `active` 或释放重领（新 `claim_seq`）、父授权异常终止（`ended <> 'step_ended'`，含取消或核心重启）或父群任务脱离 `accepted`/`running`，系统 MUST 立即终止在途子群委托。

#### Scenario: 统筹群主交棒审查员先审子群 A 或续签父工单合并子群 A 时，仍在执行的子群 B 持续存活不被取消

- **WHEN** 统筹群主在持有活跃父工单 `W1` 的同一步内并行向子群 A 与子群 B 发起委托，子群 A 先交付后群主正常交棒给审查员（`work_grants.ended = 'step_ended'`）并随后经 `continueWork` 同认领续签 `W1`（新执行号、同 `claim_seq`），随后分别测试父工单释放/完成、释放后重领、成员变更（`same_instance = 0`）、参与撤销、父授权异常结束与父群任务结束六种终止情形
- **THEN** 正常交棒及同认领续签期间子群 B 的委托持续存活并可继续完成交付；上述六种异常或终态情形触发时，子群委托均被及时判定为不可继续并中止。

### Requirement: 统筹群顶栏与侧栏提供隔离子群 Worktree 只读状态徽标

Web 界面（含桌面端与配对移动端）SHALL 对携带 `workspaceIsolation`（`mode === 'git_worktree'`）的隔离子群提供轻量、只读的状态可视化，无需逐个打开子群设置即可掌握并行进度：
1. **父群顶栏子群条**：紧随隔离子群链接展示精简分支名与状态胶囊——`reclaimed` 态首帧直接展示「已回收」且不发额外查询；`active` 态通过既有只读 RPC `group.workspace.status` 轻量拉取并展示领先提交（`+N`）、落后（`落后 M`）、脏树（`未提交 K`）、干净或目录缺失状态，并提供只读「刷新分支状态」触发入口；单子群查询失败时静默回退基础分支名，不打断父群使用。
2. **侧栏子群行**：对隔离子群展示极简只读标签（`隔离` / `已回收`），不挤压既有 `working / attention / unread` 指示点与单行高度。
3. **只读与脱敏边界**：父群顶栏与侧栏 MUST NOT 渲染合并、回收或强制删脏树等写操作按钮，且在桌面端与配对移动端均 MUST NOT 在徽标文本或提示中暴露 `sourceRoot`、`workspacePath` 等本机绝对路径。

#### Scenario: 桌面端与配对 Android 移动端在统筹群查看并行隔离子群只读状态

- **WHEN** 某统筹群下同时存在活跃隔离子群（含领先提交或未提交改动）与已回收隔离子群，用户分别在桌面端与配对 Android 移动端打开该统筹群并点击「刷新分支状态」
- **THEN** 桌面端与移动端均在父群顶栏清晰呈现分支短名、`+N` / `未提交 K` / `已回收` 等只读状态胶囊，侧栏显示对应 `隔离` / `已回收` 标记，且均无合并/回收写按钮、无本机绝对路径泄漏。

