## ADDED Requirements

### Requirement: `dev-group` 群级隔离工作区纯 CLI 创建、状态查询与回收

`aliasagent` CLI SHALL 在 `dev-group` 与 RPC 方法目录中提供与桌面端等价的群级隔离工作区完整纯 CLI 能力：
1. `dev-group open` 支持可选 `--isolate git-worktree`（配合可选 `--base-ref <ref>` 与 `--branch <name>`）；当指定 `--isolate git-worktree` 但未提供 `--workspace` 时 MUST 以输入错误（退出码 `2`）拒绝；成功时透传 `workspaceIsolation` 给 `group.create` 并在输出 JSON 中包含实际创建的 `workspace` 与 `workspaceIsolation` 元数据；
2. 新增 `dev-group workspace-status --group <id>`，调用 `group.workspace.status` 并输出 JSON；
3. 新增 `dev-group workspace-reclaim --group <id> [--force] [--delete-branch] [--archive]`，调用 `group.workspace.reclaim` 并输出 JSON；
4. `aliasagent methods` 目录与 `Docs/user-guide/web-core-shim.md` 同步登记 `group.workspace.status` 与 `group.workspace.reclaim`，以及 `group.create` / `group.child.create` 的 `workspaceIsolation` 参数说明。

#### Scenario: 纯 CLI 端到端创建、查看并安全回收隔离开发群

- **WHEN** 外部 Agent 运行 `aliasagent dev-group open --title "<t>" --workspace "<repo>" --isolate git-worktree ...`，随后运行 `dev-group workspace-status --group <id>` 与 `dev-group workspace-reclaim --group <id>`
- **THEN** `dev-group open` 返回新群 ID、同级 Worktree 目录路径与新建分支名；`workspace-status` 返回准确的分支、领先提交与脏文件摘要；`workspace-reclaim` 在干净态成功移除 Worktree 并返回 `state: "reclaimed"`；缺失 `--workspace` 调用 `--isolate git-worktree` 时直接以退出码 `2` 报错。
