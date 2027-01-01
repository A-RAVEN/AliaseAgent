## Context

`group_workspaces` 表（`session_id`, `mode`, `source_root`, `workspace_path`, `branch`, `base_ref`, `state`, `created_at`, `reclaimed_at`）已设计为后端中立，当前 `parse_request` 与 `sessions.rs` 仅放行 `git_worktree` 与 Git 仓库。本设计在零破坏既有 `git_worktree` 语义的前提下补齐 `isolated_dir` 全闭环。

## Goals / Non-Goals

- **Goals**：
  1. 放宽 `workspaceIsolationEnabled` 至任意有效绝对目录（仅 `git_worktree` 子群要求 Git 仓库），支持在音乐/美术/文档等非 Git 目录开启统筹群并拉起 `isolated_dir` 子群；
  2. 不复制源目录大资产，L4 注入只读 `sourceRoot` 说明并在 `model.rs` 程序层强制写路径限于 `workspace_path` 内；
  3. 提供产物扫描（`group.workspace.status`）、结构化冲突保护推广（`group.workspace.promote`）与无死锁安全回收（推广成功后统筹群主无需 `force` 即可 `reclaim`）；
  4. 做最小 Web 兼容适配，彻底避免 `GroupWorkspaceSettings` 读取 `dirtyFiles.length` 崩溃。
- **Non-Goals**：
  - 不做文件系统 OverlayFS / 虚拟挂载；不替代代码仓的 `git_worktree`；不接入 Perforce / LFS。

## Decisions

### 1. 放宽 `workspaceIsolationEnabled` 与泛化准备层

- `sessions.rs`（`create_in` / `update_group`）：`workspaceIsolationEnabled == true` 仅校验 `workspace` 为已存在的绝对目录（不再强制 `resolve_source_root` 要求 `.git`）；
- `workspace_isolation.rs`：将 `PreparedWorktree` 泛化为 `PreparedWorkspace`（`branch: Option<String>`、`base_ref: Option<String>`），按 `mode` 分发准备与失败回滚；新增可选 `promoted_at INTEGER` 列（`ALTER TABLE` 幂等迁移，或记录在 `group_workspaces` 中，旧库无缝升级）；
- `chat/cross.rs`：`verify_workspace_manage_auth` 按子群 `rec.mode` 分发校验（`git_worktree` 校验 Git 源仓、`isolated_dir` 校验规范化目录匹配 `rec.source_root`）；`group_create_child` 参数保持 `workspaceMode`（枚举支持 `"git_worktree"` | `"isolated_dir"`）；对 `isolated_dir` 子群若显式指定 `templateName` 且未传 `rolePreset`，使用目标模板自身生效工具（不强制覆盖为 `coordinator-owner` 无写权限的 `toolsSubset`）。

### 2. 只读 `sourceRoot` 注入与程序级写边界守卫

- `chat/model.rs` L4：活跃 `isolated_dir` 群在工作区提示中附加只读参考目录 `sourceRoot`（明确提示只读参考、产物写入当前隔离目录）；
- `chat/model.rs:1807`：对活跃 `isolated_dir` 群成员执行 `write_file` / `edit_file` 时，即便 `overrides.writablePaths` 为空，程序层也默认强制 `store::check_writable_path(&cfg.workspace, target_path, &["**"])`（若有更窄的 `writablePaths` 则沿用更窄白名单），从根上杜绝模型拿着 `sourceRoot` 路径直接写穿源目录。

### 3. `status`、`promote` 结构化返回与无死锁 `reclaim` 闭环

- `group.workspace.status`（`mode == "isolated_dir"`）：返回 `mode: "isolated_dir"`, `state`, `artifacts[]`（`path`/`bytes`/`modifiedAt`/`conflictsWithSource`）, `artifactCount`, `totalBytes`, `conflictCount`, `promotedAt`, `dirtyFiles: []`（向后兼容旧读取点）；移动端照常由 `redact_mobile_value` 剥离 `sourceRoot`/`workspacePath`。
- `group.workspace.promote`（不入 `check_mobile` 白名单，配对移动端统一返回 `-32601`；统筹群主通过 `group_workspace_promote` 调用）：
  - 要求 `mode == "isolated_dir"`、`state == "active"` 且子群空闲；跨模式（对 `git_worktree` 调 `promote` 或对 `isolated_dir` 调 `merge`）直接报错指引正确方法；
  - 逐项校验相对路径防 `..`/绝对路径/符号链接/Junction 逃逸，复用 `source_merge_gate` 串行保护同一源目录写操作；
  - 若目标已存在同名文件且 `overwrite != true`，对齐 `merge_into_source` 返回 **`Ok({ promoted: false, conflicted: true, conflictFiles: [...], bytesCopied: 0 })`**（零部分写入）；
  - 全部校验通过后复制文件至 `source_root`，更新 `group_workspaces.promoted_at = now_ms()`，返回 `Ok({ promoted: true, conflicted: false, promotedFiles: [...], bytesCopied })`。
- `group.workspace.reclaim`（`mode == "isolated_dir"`）：
  - 若 `artifactCount > 0` 且 `promoted_at IS NULL` 且 `force != true` → 拒绝回收并提示存在尚未推广的产物（防止误删作品）；
  - 若 `artifactCount == 0` 或 **`promoted_at IS NOT NULL`**（或人类显式 `force: true`，Agent 工具仍禁 `force`）→ 安全删除 `workspace_path`、置 `state = 'reclaimed'` 并可选 `archiveGroup: true`，完整闭环统筹群主无 `force` 回收。

### 4. CLI 与最小 Web 兼容适配

- CLI `dev_group.rs`：`--isolate isolated-dir`（兼容 `isolated_dir`），显式拒绝 `--base-ref`/`--branch` 与 `--isolate isolated-dir` 同传；新增 `dev-group workspace-promote --group G [--file 相对路径]... [--overwrite]`；
- Web 最小适配：
  - `web/src/group/GroupEditors.tsx`（`GroupWorkspaceSettings`）：按 `mode === 'isolated_dir'` 展示产物计数/冲突摘要、隐藏「删除已合并分支」，安全读取 `status.dirtyFiles ?? []` 杜绝崩溃；
  - `web/src/group/ChildWorktreeBadges.tsx`、`web/src/components/SessionList.tsx`、`web/src/group/GroupView.tsx` 与 `web/src/protocol.ts`：兼容展示 `isolated_dir` 的 `隔离目录` / `已回收` 状态徽标与非 Git 统筹群提示文案，同步更新对应 Vitest 单测。

## Risks / Trade-offs

- **推广后再新增未推广产物**：若推广后子群再次编辑生成新产物，`reclaim` 在 `promoted_at` 之后发现存在更新于 `promoted_at` 的产物文件时可继续拦截（或以 `latestArtifactModifiedAt > promotedAt` 判定），兼顾防误删与闭环流畅。
