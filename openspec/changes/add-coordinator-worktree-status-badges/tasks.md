# Tasks: `add-coordinator-worktree-status-badges`

> **并行归属**：本 change 仅修改 Web 前端文件（`web/src/protocol.ts`、`web/src/group/{ChildWorktreeBadges.tsx, ChildWorktreeBadges.test.tsx, GroupLinks.tsx}`、`web/src/components/SessionList.{tsx,test.tsx}`），零 Rust 改动，与 `fix-coordinator-child-survival-and-owner-recovery` 及 `add-github-device-flow-auth` 文件零交集，可由独立 `git_worktree` 子群完整并行开发。

## 1. 类型定义与纯只读状态组件

- [ ] 1.1 `[AliasAgent 隔离子群 C]` 在 `web/src/protocol.ts` 的 `Session` 接口补充可选 `workspaceIsolation?: GroupWorkspaceIsolation | null`（与既有 `GroupSummary` 及核心 `session.list` 契约一致）。
- [ ] 1.2 `[AliasAgent 隔离子群 C]` 新建 `web/src/group/ChildWorktreeBadges.tsx`（含 `formatBranchShort`、`summarizeWorktreeStatus`、取消安全的有界 `useChildWorktreeStatuses` Hook 与 `<ChildWorktreeBadge />`），严格仅使用语义样式 token，不渲染任何写操作按钮且绝不拼接 `sourceRoot`/`workspacePath`。

## 2. 集成父群顶栏与侧栏并补齐前端单测

- [ ] 2.1 `[AliasAgent 隔离子群 C]` 在 `web/src/group/GroupLinks.tsx` 为隔离子群渲染只读 `<ChildWorktreeBadge />` 与只读「刷新分支状态」按钮；在 `web/src/components/SessionList.tsx` 为隔离子群补充极简只读 `隔离` / `已回收` 标记与 `title` 提示。
- [ ] 2.2 `[AliasAgent 隔离子群 C]` 新建 `web/src/group/ChildWorktreeBadges.test.tsx` 并在 `web/src/components/SessionList.test.tsx` 补充用例：覆盖活跃领先 `+N`、脏树 `未提交 K`、干净、目录缺失、`reclaimed` 零额外 RPC、单子群查询失败静默降级、手动刷新、桌面与 `remote=true` 移动端只读无写按钮及零路径泄漏；确保 `tokens.test.ts` 0 违规。

## 3. 离线门禁、唯一开发版桌面实窗 + Android 15 `rustmobile` 模拟器双端验收

- [ ] 3.1 `[主 Agent / 子群自检]` 运行 `npm --prefix web test -- src/group/ChildWorktreeBadges.test.tsx src/components/SessionList.test.tsx src/group/GroupWorkspaceIsolation.test.tsx src/tokens.test.ts`、`npm --prefix web run build`、`openspec validate add-coordinator-worktree-status-badges --strict`、`python scripts/sync_regression_cases.py --check` 与 `python scripts/check_native_sources.py`。
- [ ] 3.2 `[主 Agent：桌面 + Android 模拟器双端实窗验收]` 原地执行 `.\run.bat -BuildOnly` 构建唯一开发版（`16706`），在 `desktop_alerts.ps1` 监听下启动 `--profile dev`：
  - 在唯一开发版中查看含活跃与已回收隔离子群的真实统筹群，采集桌面端非交互只读截图验证顶栏徽标、刷新按钮与侧栏标签；
  - **必测本机 Android 15 模拟器 `rustmobile`**（`E:/Projects/AliasAgent/build/rust-android-emulator-37.3.10/emulator/emulator.exe` + `ANDROID_AVD_HOME=E:/Projects/AliasAgent/build/mobile-transport-avd-546fa393/`）：连接唯一开发版（`16706`），核验移动端统筹群顶栏与侧栏只读 Worktree 状态徽标正常渲染、零写按钮、零 `sourceRoot`/`workspacePath` 本机路径泄漏，并交付非交互只读 Android 截图；
  - 确认 `desktop.alert == 0`，礼停 `dev`（`PORT_16706=0`、`PORT_16705=1`）并关闭本组模拟器，派独立只读子 Agent 后审 `VERDICT: PASS` 后归档。
