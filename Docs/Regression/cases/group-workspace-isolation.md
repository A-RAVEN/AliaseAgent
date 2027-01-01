# group-workspace-isolation

[全测说明](../README.md) · [规格目录](../specs.md)。禁止额外采集对话数据。以下为用例合同，旧版或在途合同不授权执行与当前规则冲突的操作。

### S-2cab24b92b3f8a78.654246a703cb0ecd 建群时创建 Git Worktree 并保证幂等与失败回滚

**群级隔离工作区元数据与 Git Worktree 创建** · 主规格

- **WHEN** 调用方对合法 Git 仓库调用 `group.create` 并传入 `workspaceIsolation: { mode: "git_worktree" }` 及固定 `clientRequestId`
- **THEN** 核心在仓库同级 `<repo>-worktrees/<slug>` 创建独立分支 `aliasagent/<slug>` 与 Git Worktree，写入 `group_workspaces`（`state = "active"`）并将群 `workspace` 设为该 Worktree 绝对路径；以相同 `clientRequestId` 重放时直接返回原群而不重复创建 Worktree；若入参校验或建群事务失败，则不留任何残留 Worktree 目录或分支；若目标目录不是 Git 仓库或传入未实现的 `mode`（如 `isolated_dir`），返回清晰可操作错误。

### S-d70b13cad8e9bb6f.2f59c224ce3ad34e 查询活跃与已手工删目录的隔离工作区只读状态

**隔离工作区只读状态摘要与显式汇合边界** · 主规格

- **WHEN** 本机调用 `group.workspace.status` 查询存在已提交领先分支改动或未提交改动的活跃 Worktree 群，以及查询 Worktree 目录已被外部手工删除的群
- **THEN** 活跃群返回 `exists: true`、准确的 `branchDiffStat`（即使工作树干净已提交亦非空）、`dirty`/`dirtyFiles` 与 `ahead`/`behind` 计数且不修改仓库任何状态；目录已手工删除的群正常返回 `exists: false` 而不报错崩溃；配对移动端调用时返回值不包含本机绝对路径。

### S-4098f96cada957f8.51c6f3ebf9995c46 拦截脏树、活跃换绑与删除、成功安全回收后保留全部历史并阻止继续运行

**隔离工作区安全回收、写保护与聊天历史永久保留** · 主规格

- **WHEN** 依次对隔离工作区群尝试：① 在活跃态调用 `group.setWorkspace`、`session.setWorkspace`、`group.delete` 或 `session.delete`；② 在脏树状态未传 `force` 调用 `group.workspace.reclaim`；③ 清理或提交后调用 `group.workspace.reclaim`（含未合并分支加 `deleteBranch: true` 的告警验证）；④ 回收后查询 `group.view` 与 `message.query` 并尝试向该群发送新消息
- **THEN** ① 与 ② 均被确定性拒绝且 Worktree 目录与数据库记录完好；③ 成功移除 Worktree 目录并将状态落盘为 `reclaimed`（分支未合并时保留分支并返回 `branchDeleteWarning`，再次调用幂等返回）且推送 `group.settings.changed`；④ `group.view` 与 `message.query` 完整读回回收前全部消息与工单原件，而新消息发送被确定性拒绝并给出“工作区已回收，请重新绑定工作区”提示。

### S-4d097147648ec863.484a3489cff7a169 桌面端查看分支状态并安全回收与移动端只读展示

**Web 端隔离工作区极简展示与安全回收入口** · 主规格

- **WHEN** 桌面用户在隔离工作区群打开工作区管理入口查看状态并确认回收，随后在移动端查看同一群
- **THEN** 桌面端先展示实时改动与提交摘要，回收完成后群头部更新为已回收只读标识且历史聊天正常浏览；移动端不显示回收按钮并仅展示脱敏后的只读状态。

### S-8c3da141a7a62597.011200314798509e 非 Git 目录下创建隔离目录并守住只读源边界

**群级隔离工作区元数据与创建** · add-isolated-dir-workspace-backend (MODIFIED)

- **WHEN** 用户在非 Git 目录下创建 `workspaceIsolation = { mode: "isolated_dir" }` 的群并由成员在隔离目录写入产出文件或尝试向 `source_root` 写入
- **THEN** 隔离目录产出正常写入，向 `source_root` 的写入被程序层确定性拒绝，源目录保持完全未修改

### S-5a22613f71c074e3.f6a42b7316c9fd8b 同名冲突保护、显式覆盖推广与无 force 回收闭环

**`isolated_dir` 产物状态检查、受控推广与已推广安全回收** · add-isolated-dir-workspace-backend (ADDED)

- **WHEN** 隔离目录包含与 `source_root` 同名的产出文件，先默认 `overwrite: false` 推广，再以 `overwrite: true` 推广，随后以 `force: false` 回收
- **THEN** 首次推广返回 `promoted: false, conflicted: true, conflictFiles` 且源目录不变；第二次推广成功写回并标记 `promoted_at`；随后 `reclaim(force: false)` 移除隔离目录并切为只读历史态，聊天原件完整保留
