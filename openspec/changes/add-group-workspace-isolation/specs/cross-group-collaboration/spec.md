## ADDED Requirements

### Requirement: 子群创建支持基于父群仓库一键隔离工作区

`group.child.create` SHALL 支持可选参数 `workspaceIsolation`（一期 `{ mode: "git_worktree", baseRef?, branch? }`）。当调用方传入 `workspaceIsolation` 且未显式指定 `workspace` 时，核心 SHALL 自动继承父群的 `source_root`（若父群本身是隔离工作区）或父群的 `sessions.workspace` 作为源仓库并切出新的独立同级 Worktree（严禁嵌套在父群 Worktree 目录内部），保证子群与父群物理隔离且独立跟踪各自的 `group_workspaces` 生命周期。Web 端 `GroupLinks` 建子群表单在父群工作区可用时 SHALL 将共享勾选升级为清晰三选一（应用默认目录 / 共享父群目录 / 新建隔离工作区），不暴露底层 Git 参数输入框。

#### Scenario: 父群创建独立 Worktree 子群且嵌套子群仍平铺到同级目录

- **WHEN** 父群（自身绑定主仓或已绑定一个 Worktree）通过 `group.child.create` 传入 `workspaceIsolation: { mode: "git_worktree" }` 创建子群
- **THEN** 新子群自动基于源仓库根在同级 `<repo>-worktrees/<slug>` 获得独立分支与 Worktree，父群与子群的 `workspace` 互不重叠、互不为父子目录，且子群在 `group.list` 中带有独立的 `workspaceIsolation` 摘要；Web `GroupLinks` 选择“新建隔离工作区”提交时发送对应的 `workspaceIsolation` 参数。
