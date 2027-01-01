# Change: `add-coordinator-worktree-status-badges`

## Why

G1a/G1b 上线后，统筹群可以同时拉起多个 `git_worktree` 隔离子群并行推进，但用户当前在父群界面里只能看到普通的 `子群 · <标题>` 文本链接，必须逐个点进每个子群并展开「群设置 → 隔离工作区 → 查看分支状态」或切到终端跑 `dev-group workspace-status`，才能知道各个并行子群的分支名、领先提交数（`+N`）、工作树是否干净、或是否已经回收。

本变更在不新增任何 Rust RPC、不新增任何按钮表单（遵循「第一原则：先让人看懂、用得顺手」与管理入口留在子群设置/CLI）、且严格守住移动端只读与本机路径脱敏边界的前提下，为父群顶栏子群条与左侧会话列表补充轻量只读的 Worktree 状态徽标。

## What Changes

1. **类型补充（`web/src/protocol.ts`）**：
   - 在 `Session` 接口补充已由核心 `session.list` 实际下发的可选字段 `workspaceIsolation?: GroupWorkspaceIsolation | null`（移动端由核心剥离 `sourceRoot` / `workspacePath`，前端不假定其存在）。
2. **父群顶栏子群只读 Worktree 状态徽标（`web/src/group/ChildWorktreeBadges.tsx` + `web/src/group/GroupLinks.tsx`）**：
   - 对 `GroupLinks` 中带有 `workspaceIsolation`（`mode === 'git_worktree'`）的每个子群链接，紧随子群标题渲染紧凑只读状态胶囊：
     - **首帧零额外 RPC**：直接由 `workspaceIsolation` 元数据渲染精简分支名（去掉 `aliasagent/` 前缀展示短名，完整分支名放 `title`）及 `已回收` 状态（`state === 'reclaimed'`）；
     - **按需/自动轻量只读状态拉取**：针对活跃隔离工作区子群（`state === 'active'`），复用既有只读 RPC `group.workspace.status`（桌面与配对移动端均已支持且移动端已脱敏）拉取实时 Git 状态（支持并发限流与手动「刷新分支状态」轻量按钮），展示：`+N`（`ahead > 0`）、`落后 M`（`behind > 0`）、`未提交 K`（`dirty === true`）、`干净`（`ahead === 0 && !dirty`）或 `目录缺失`（`!exists`）；单子群查询失败时静默降级为仅展示基础分支名，不阻塞父群对话；
     - **严格只读且零路径泄漏**：父群顶栏绝不渲染合并/回收/强删等写按钮，也不展示 `sourceRoot` 或 `workspacePath` 本机绝对路径（桌面与配对 Android 移动端一致展示脱敏只读状态）。
3. **侧栏子群轻量隔离标记（`web/src/components/SessionList.tsx`）**：
   - 对侧栏中带有 `workspaceIsolation` 的子群，在行内 `title` 提示与极简只读胶囊中标注 `隔离`（活跃）或 `已回收`（回收只读态），不增加行高也不挤占既有 `working / attention / unread` 状态指示。

## Impact

- **受影响规格**：`coordinator-group-workspace-workflow`
- **文件归属（与并行 Change A / B 零交集，零 Rust 改动）**：
  - `web/src/protocol.ts`
  - `web/src/group/ChildWorktreeBadges.tsx`（新建）
  - `web/src/group/ChildWorktreeBadges.test.tsx`（新建）
  - `web/src/group/GroupLinks.tsx`
  - `web/src/components/SessionList.tsx`
  - `web/src/components/SessionList.test.tsx`
- **移动端与 Android 模拟器要求**：涉及 Web 界面与移动端只读展示，验收阶段**必须**同时交付桌面端与本机 Android 15 模拟器 `rustmobile` 连接唯一开发版（`16706`）的非交互只读截图，核验移动端只读展示与零本机路径泄漏。
