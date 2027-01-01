# Design: `add-coordinator-worktree-status-badges`

## 1. 数据流与零 Rust 改动复核

经核查现有代码，核心层已具备全部只读数据与移动端脱敏能力，本 change 无需改动任何 Rust 文件：
- `rust/core-host/src/native/store/sessions.rs:813`：`session.list` 已对每条会话调用 `workspace_isolation::decorate`，返回 `workspaceIsolation: { mode, state, branch, baseRef, createdAt, reclaimedAt, ... }`，且移动端路径由 `redact_mobile_value` 剥离 `sourceRoot` 与 `workspacePath`。
- `rust/core-host/src/native/rpc.rs:199,429`：`group.workspace.status` 已对桌面端和配对移动端均开放只读访问（移动端 `device.is_some()` 自动脱敏 `sourceRoot` 与 `workspacePath`）。

## 2. 组件与状态设计

### 2.1 `web/src/group/ChildWorktreeBadges.tsx`

抽成独立轻量组件与纯格式化函数，保持 `GroupLinks.tsx` 简洁、易测：
- **纯函数 `formatBranchShort(branch?: string | null): string | null`**：去掉常见前缀 `aliasagent/`，保留紧凑分支名用于胶囊展示；完整分支名写入 `title`。
- **纯函数 `summarizeWorktreeStatus(isolation, liveStatus)`**：
  - `isolation.state === 'reclaimed'` → `{ tone: 'muted', text: '已回收' }`（不发起 `group.workspace.status` RPC）。
  - `liveStatus == null` → `{ tone: 'muted', text: branchShort ?? '隔离' }`（首帧即渲染，无闪烁）。
  - `liveStatus.exists === false` → `{ tone: 'warn', text: '目录缺失' }`。
  - `liveStatus.dirty === true` → 展示 `未提交 ${dirtyCount}`（`tone: 'warn'`），若同时 `ahead > 0` 追加 `+${ahead}`。
  - `liveStatus.ahead > 0` 且干净 → 展示 `+${ahead}`（`tone: 'accent'`），若 `behind > 0` 追加 `落后 ${behind}`。
  - `liveStatus.ahead === 0 && !liveStatus.dirty` → 展示 `干净`（`tone: 'ok'`，若 `behind > 0` 追加 `落后 ${behind}`）。
- **轻量有界拉取 Hook**：
  - 仅针对 `children.filter(c => c.workspaceIsolation?.mode === 'git_worktree' && c.workspaceIsolation.state === 'active')` 发起 `group.workspace.status`（取消安全：切换父群或卸载时丢弃过期响应；单次最多并发 4 个请求；按父群切换或点击「刷新状态」触发，不设高频轮询避免给盘 IO 施压）。
  - 任一子群调用失败时只记录该项为不可用并回退展示 `branchShort`，绝不触发全局报错条。
- **零本机路径展示**：渲染文本与 `title` 属性均严格仅使用 `branch` / `currentBranch` / `ahead` / `behind` / `dirtyCount` / `state`，永不拼接 `sourceRoot` 或 `workspacePath`。
- **语义样式合规**：全部样式仅使用既有语义 token 类（`bg-surface`、`border-line`、`text-muted`、`text-accent`、`text-ok`、`text-warn`），满足 `web/src/tokens.test.ts` 0 违规。

### 2.2 `web/src/group/GroupLinks.tsx`

- 将第 79 行 `{children.map(g => go(g.id, '子群 · ' + g.title))}` 升级为：对普通子群保持原链接不变；对携带 `workspaceIsolation` 的隔离子群在链接后紧跟 `<ChildWorktreeBadge />`；若存在至少 1 个活跃隔离子群，在子群条尾部追加一个极简只读图标/文字按钮「刷新分支状态」（`data-testid="refresh-child-worktrees"`，桌面与移动端均仅触发只读刷新，不展示任何合并/回收按钮）。

### 2.3 `web/src/components/SessionList.tsx`

- 在侧栏子群行中，若 `session.workspaceIsolation?.mode === 'git_worktree'`：
  - 在 `title` 提示中追加 ` · 隔离分支 <branch>` 或 ` · 工作区已回收`；
  - 在标题右侧（状态指示点前）渲染极简只读标签 `data-testid="session-worktree-badge"`：`active` 显示 `隔离`，`reclaimed` 显示 `已回收`，保持单行截断不撑高行高。
