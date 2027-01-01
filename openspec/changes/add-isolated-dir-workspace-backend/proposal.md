## Why

G1a/G1b 落地了 `group_workspaces` 中性元数据表与 `git_worktree` 隔离后端，实现了代码仓库的多子群并行开发。但音乐工程、美术/音视频资产、文档与策划审校等非 Git 目录场景同样需要「多子群并行制作 + 互不踩踏 + 审查定稿后推广汇入正式目录」。现在依托已有的后端中性 `group_workspaces` 抽象，补齐第二个隔离后端 `isolated_dir`，并将统筹群开关放宽为支持任意有效绝对目录（仅在创建 `git_worktree` 子群时校验 Git 仓库），让非代码资产也能享受同等的统筹群并行协作与安全回收机制。

## What Changes

- **新增 `isolated_dir` 隔离工作区后端**：在 `rust/core-host/src/native/store/workspace_isolation.rs` 扩展 `mode = "isolated_dir"`（泛化 `PreparedWorktree` 支持可空 `branch`/`base_ref`）：
  - 创建隔离目录：在 `<source_root>-isolated/<slug>` 建立独立空工作目录，不整份复制源目录大资产；在 `chat/model.rs` L4 为成员注入只读参考目录说明（`sourceRoot`），并在工具写路径强制 `check_writable_path(&cfg.workspace, target_path, &["**"])` 从程序层确定性防止写穿 `source_root`；
  - 状态检查（`group.workspace.status` / `dev-group workspace-status`）：返回隔离目录产物清单 `artifacts[]`、总字节、`conflictsWithSource` 与 `promoted` 标记（同时保留兼容空数组字段避免前端报错）；
  - 定稿推广（`group.workspace.promote` / `dev-group workspace-promote` / 统筹群主工具 `group_workspace_promote`）：子群空闲时按相对路径白名单（或全部产物）将产物安全复制到 `source_root`（严防 `..`/符号链接/Junction 逃逸；同名冲突且 `overwrite != true` 时对齐 `merge` 返回结构化 `Ok({ promoted: false, conflicted: true, conflictFiles, bytesCopied: 0 })` 零部分写入）；推广成功后记录已推广状态（`promoted_at` 或元数据），使统筹群主后续在无 `force` 权限下可正常完成 `reclaim` 闭环而不死锁；
  - 安全回收（`group.workspace.reclaim` / `dev-group workspace-reclaim`）：从未推广的非空目录未传 `force` 时拒绝误删；已推广定稿（或空目录 / 人类显式 `force: true`）时安全移除隔离目录并切为只读历史态（支持 `archiveGroup: true`），永久保留聊天原件。
- **非 Git 统筹群支持与子群工具权限**：
  - 将 `workspaceIsolationEnabled`（`sessions.rs` / `chat/cross.rs`）从“仅限 Git 仓库”放宽为“任意有效绝对工作目录”（拉起 `git_worktree` 子群时才校验 Git 仓库，`verify_workspace_manage_auth` 按子群 `mode` 分发）；
  - `group_create_child` 参数继续沿用真实字段 `workspaceMode`（枚举新增 `"isolated_dir"`）；当显式指定 `templateName` 且省略 `rolePreset` 创建 `isolated_dir` 子群时，采用目标模板自身生效工具（不强制继承 `coordinator-owner` 无写权限的 `toolsSubset`），避免非代码子群无法写文件；
  - 在 `tool_definitions.json`、`store/templates.rs`（`coordinator-owner` 预设）、`store/template_fields.json`、`chat/work/surface.rs` 注册 `group_workspace_promote`。
- **最小 Web 兼容与移动端边界**：更新 `GroupEditors.tsx`（`GroupWorkspaceSettings` 按 `mode === 'isolated_dir'` 展示产物与冲突并隐藏「删除已合并分支」，消除读取 `dirtyFiles.length` 崩溃）、`ChildWorktreeBadges.tsx`、`SessionList.tsx` 与 `protocol.ts`；`group.workspace.promote` 不入 `check_mobile` 白名单（配对移动端返回 `-32601`）并沿用路径脱敏。

## Capabilities

### New Capabilities

- 无（增量扩展现有 `group-workspace-isolation` 与 `coordinator-group-workspace-workflow`）。

### Modified Capabilities

- `group-workspace-isolation`：解除 `mode = "isolated_dir"` 拒收限制，新增非 Git `isolated_dir` 后端的创建、只读参考写边界、产物状态检查、受控定稿推广（`group.workspace.promote`）与已推广可回收语义。
- `coordinator-group-workspace-workflow`：放宽 `workspaceIsolationEnabled` 至任意有效目录以支持非 Git 统筹群拉起 `isolated_dir` 子群（`workspaceMode: "isolated_dir"`）并使用 `group_workspace_promote` 工具闭环推广与回收。

## Impact

- **Rust**：`rust/core-host/src/native/{store.rs,store/workspace_isolation.rs,store/sessions.rs,store/cross.rs,store/templates.rs,store/template_fields.json,rpc.rs,tool_definitions.json,chat/cross.rs,chat/model.rs,chat/work/surface.rs}`、`rust/core-host/src/bin/aliasagent/{dev_group.rs,usage.txt,methods.json}`、`rust/core-host/tests/fixtures/public_extensions_v1.json`。
- **Web**：最小适配 `web/src/protocol.ts`、`web/src/group/{GroupEditors.tsx,ChildWorktreeBadges.tsx,GroupView.tsx}`、`web/src/components/SessionList.tsx` 及对应 Vitest 单测。
