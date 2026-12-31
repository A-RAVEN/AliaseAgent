## ADDED Requirements

### Requirement: 统筹群工作流与受控合并纯 CLI 支持

`aliasagent` CLI SHALL 补齐与统筹群多职能隔离开发工作流等价的纯 CLI 能力：
1. `dev-group open` 支持 `--allow-worktree-children`（将新群 `workspaceIsolationEnabled` 设为 `true`）、新内置角色预设 `coordinator-owner`、`coordinator-planner`、`coordinator-reviewer`，以及可重复传入的 `--member-writable-paths "<memberName>:<pattern1>,<pattern2>"`（用于按任意外部工作流目录习惯为指定成员设置或覆盖 `writablePaths`）；
2. 新增 `dev-group workspace-merge --group <id> [--message "<commitMessage>"]`，调用核心 RPC `group.workspace.merge` 并输出 JSON（冲突时清晰输出 `conflicted: true` 与 `conflictFiles`）；
3. `aliasagent methods` 目录、`Docs/user-guide/web-core-shim.md` 与 `Docs/user-guide/agent-management-cli.md` 同步登记 `group.workspace.merge`、`workspaceIsolationEnabled`、`writablePaths` 与统筹群角色预设。

#### Scenario: 纯 CLI 创建多职能统筹群并执行受控合并

- **WHEN** 外部调用方运行 `aliasagent dev-group open --title "<t>" --workspace "<repo>" --allow-worktree-children --owner "统筹群主:<模板>:coordinator-owner" --member "规划员:<模板>:coordinator-planner" --member "审查员:<模板>:coordinator-reviewer" --member-writable-paths "规划员:rfc/**,docs/**"`，并在隔离子群提交改动后运行 `aliasagent dev-group workspace-merge --group <childId>`
- **THEN** 统筹群正确启用 `workspaceIsolationEnabled: true`，三名成员各自应用无 `run_command` 权限且「规划员」应用指定的 `writablePaths`（未传该选项时采用默认白名单）；`workspace-merge` 干净合入分支并返回 `merged: true` 与 `mergeCommit`，遇冲突时自动回滚主仓并返回冲突文件清单。
