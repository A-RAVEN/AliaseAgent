## MODIFIED Requirements

### Requirement: 群级隔离工作区元数据与创建

`group_workspaces` SHALL 支持 `mode = "git_worktree"` 与 `mode = "isolated_dir"` 两种已实现后端（对未知 `mode` 仍返回 `unsupported_isolation_mode`）。当 `mode = "isolated_dir"` 时无需源目录为 Git 仓库，系统 SHALL 在源目录同级 `<source_name>-isolated/<slug>` 创建独立空工作目录并记录只读 `source_root`，绝不整份复制源目录素材；同时在成员运行时 L4 注入只读参考源说明，并在程序层强制成员写工具（`write_file`/`edit_file`）不得写穿 `workspace_path` 边界。

#### Scenario: 非 Git 目录下创建隔离目录并守住只读源边界

- **WHEN** 用户在非 Git 目录下创建 `workspaceIsolation = { mode: "isolated_dir" }` 的群并由成员在隔离目录写入产出文件或尝试向 `source_root` 写入
- **THEN** 隔离目录产出正常写入，向 `source_root` 的写入被程序层确定性拒绝，源目录保持完全未修改

## ADDED Requirements

### Requirement: `isolated_dir` 产物状态检查、受控推广与已推广安全回收

系统 SHALL 为 `mode = "isolated_dir"` 提供产物状态扫描（`group.workspace.status` 返回 `artifacts[]`、`artifactCount`、`totalBytes`、`conflictCount`、`promotedAt` 与兼容空 `dirtyFiles`）、受控定稿推广（`group.workspace.promote` 与 CLI `dev-group workspace-promote`）及安全回收。`promote` MUST 拦截 `..`、绝对路径及符号链接/Junction 逃逸；目标存在同名文件且 `overwrite != true` 时 MUST 对齐 `merge` 返回结构化 `Ok({ promoted: false, conflicted: true, conflictFiles, bytesCopied: 0 })` 且零部分写入；推广成功后记录 `promoted_at`，使后续 `reclaim` 在无新未推广产物时无需 `force: true` 即可安全移除隔离目录并保留聊天历史；`group.workspace.promote` 不入 `check_mobile` 白名单，配对移动端调用统一返回 `-32601`。

#### Scenario: 同名冲突保护、显式覆盖推广与无 force 回收闭环

- **WHEN** 隔离目录包含与 `source_root` 同名的产出文件，先默认 `overwrite: false` 推广，再以 `overwrite: true` 推广，随后以 `force: false` 回收
- **THEN** 首次推广返回 `promoted: false, conflicted: true, conflictFiles` 且源目录不变；第二次推广成功写回并标记 `promoted_at`；随后 `reclaim(force: false)` 移除隔离目录并切为只读历史态，聊天原件完整保留
