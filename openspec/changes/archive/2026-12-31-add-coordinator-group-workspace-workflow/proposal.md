## Why

前置变更 `add-group-workspace-isolation`（G1a）提供了群级 Git Worktree 底座、CLI 与极简 Web 生命周期，但仍仅支持由用户或外部 Agent 手工拉起隔离子群。实际多 Agent 协作中，用户更希望在 AliasAgent 内部直接组建**多职能「统筹群」**（如统筹/项目经理、规划/工件员、独立审查员互相制衡、避免单一统筹者独裁），由统筹群按需拉起多个隔离 Worktree 子群并行开发、独立审查分支 diff、再安全合回主仓并回收工作区。若缺乏程序级硬边界，仅靠提示词无法防止统筹群成员越界直接修改主仓业务源码或破坏未提交代码。

## What Changes

1. **显式开启统筹群隔离能力（默认关闭）**：
   - 在群级配置新增显式开关 `workspaceIsolationEnabled`（默认 `false`，通过 `group.create` / `group.update` 配置；仅绑定合法 Git 仓库的活跃群允许开启；移动端只读）。普通群默认行为零变化，不会意外创建任何 Worktree 目录。
2. **扩展 `group_create_child` Agent 工具支持拉起隔离 Worktree 开发子群**：
   - `group_create_child` 新增可选参数 `workspaceMode`（`"default"` | `"shared"` | `"git_worktree"`，向后兼容既有 `shareWorkspace: boolean`），可选 `baseRef`、`branch`。
   - 仅当来源父群显式开启 `workspaceIsolationEnabled == true` 时才放行 `workspaceMode = "git_worktree"`；自动继承父群源仓库根并在同级 `<repo>-worktrees/<slug>` 创建独立分支与 Worktree（嵌套子群亦平铺，不嵌套），全部调用与拒绝原因记入既有 `delegation_audit`。
   - **子群开发权限装配（解决零写继承冲突）**：普通非隔离 `group_create_child` 保持既有 `name_only` 与继承创建者 `toolsSubset` 语义不变；仅当开启 `workspaceIsolationEnabled` 的父群创建 `workspaceMode = "git_worktree"` 子群时，允许 `members[]` 条目指定可选 `rolePreset`（仅限 `"dev-owner"` / `"dev-coder"` / `"dev-reviewer"`）与可选 `templateName`（须为已配置模板，省略时继承创建者模板），由核心按 `role_presets()` 与目标模板生效工具求交装配开发权限，避免无写权限的 `coordinator-owner` 建出无法改代码/跑测的空壳子群。
   - **同统筹群审查员只读参与授权**：在开启 `workspaceIsolationEnabled` 的统筹群创建 `git_worktree` 子群时，除创建者自动获得 `read+send+delegate` 参与权限外，核心按成员级 `external_participants` 机制为同父群其余活跃成员自动授予只读参与权限（`can_read: true, can_send: false, can_delegate: false`），使 `coordinator-reviewer` 可直接只读查看状态且支持独立撤权。
3. **程序级防越界硬防线（100% 物理防越界，不靠提示词）**：
   - **成员级写路径白名单（`writablePaths`）**：在成员覆盖层 `overrides` 中新增可选 `writablePaths: string[] | null`（遵循既有三态语义：缺席/`null` 不额外收紧；显式 `[]` 为零可写路径；非空列表如 `["openspec/**", "Docs/**", "*.md"]` 仅允许写入匹配的工作区内相对路径）。由 Rust 工具执行层在 `write_file` / `edit_file` 落盘前对规范化真实路径（拦截 `..` 与指向工作区外或白名单外的符号链接）执行硬校验，同时覆及内置网关成员与外部 Codex/ACP 工具桥。
   - **统筹群受控工作区工具（全员零通用 `run_command`，严格基于成员级未撤销授权而非单纯 `parent_group_id`）**：
     - `group_workspace_status`（只读）：要求调用成员对目标隔离子群持有未撤销的 `can_read` 外部参与权限，返回分支、ahead/behind、已提交分支差异（`branchDiffStat`）、脏文件清单与未提交 `diffStat` 摘要。
     - `group_workspace_merge`（受控合并，同步暴露核心 RPC `group.workspace.merge`）：Agent 侧要求调用成员持有目标隔离子群未撤销的 `read+send+delegate` 参与权限、有效工作授权，且来源群已开启 `workspaceIsolationEnabled` 并与目标子群共享同一 `source_root`；程序强制核查 ① 来源主仓干净、② 目标隔离子群为空闲态、工作树干净且实际当前分支 `currentBranch` 与登记 `branch` 一致、③ 存在未合并提交，随后在主仓执行 `git merge --no-ff <branch>`；一旦冲突立刻执行 `git merge --abort` 恢复主仓干净态并返回冲突文件列表，绝不留半截冲突脏树。
     - `group_workspace_reclaim`（受控安全回收）：沿用与 `group_workspace_merge` 同等的成员级未撤销授权校验，仅允许在子群空闲且工作树干净时回收子群 Worktree（Agent 工具侧硬编码 `force = false`，不允许模型强删未提交代码）。
4. **内置统筹群多职能角色预设（与现有 `dev-*` 并存）**：
   - 在 `role_presets()` 新增三套统筹群预设（全员**物理不含通用 `run_command`**）：
     - `coordinator-owner`（统筹群主）：只读代码 + `group_create_child` + `group_external_*` + `group_workspace_status` + `group_workspace_merge` + `group_workspace_reclaim`，物理无 `write_file` / `edit_file` / `run_command`。
     - `coordinator-planner`（规划与工件员）：只读代码 + `write_file` / `edit_file`（默认附带文档/工件写白名单 `["openspec/**", "Docs/**", "docs/**", "*.md"]`，按需可在群配置或 CLI 覆盖调整），物理无 `run_command`，写不动任何业务源码。
     - `coordinator-reviewer`（独立审查员）：纯只读代码 + `group_workspace_status` + `group_external_read`，零写工具、零命令工具、零派工权，制衡统筹者不独裁。
5. **CLI 与极简 Web 入口**：
   - `dev-group open` 支持 `--allow-worktree-children`（开启 `workspaceIsolationEnabled`）、新内置角色预设与可重复传入的 `--member-writable-paths "<memberName>:<pattern1>,<pattern2>"`；新增 `dev-group workspace-merge --group <id>` 纯 CLI 入口；Web 群设置页增加一处“允许拉起隔离工作区子群”开关与成员写白名单只读展示/编辑。

### 用户实际看到与省掉的操作
- **默认看到**：在主仓开一个多职能「统筹群」并显式开启隔离开发子群；规划员写提案/规格、审查员挑刺把关、统筹群主按需并行拉出多个独立 Worktree 子群派活开发；子群交付后，统筹群的审查员直接看分支状态摘要复审，通过后由统筹群主调用受控合并把分支干净合回主仓并回收子群目录——全程用户只在需要拍板或遇到合并冲突时介入。
- **省掉的操作**：不再靠人肉在多个子群间复制粘贴任务与验收结论、不再反复盯梢怕统筹群主偷偷改了主仓业务代码、不再手动敲每条子群的 `git merge` 与 `git worktree remove`。
- **真实依赖与前置**：强依赖前置变更 `add-group-workspace-isolation`（G1a）已落地，以及本机已安装 `git`（≥ 2.17）和已登录的真实模型账号；不做自动解合并冲突、不做自动 `git push`、不给统筹群开放自由 shell 后门。

## Capabilities

### New Capabilities
- `coordinator-group-workspace-workflow`: 统筹群显式启用开关（默认关闭）、受控跨群工作区 Agent 工具（`group_workspace_status`、`group_workspace_merge`、`group_workspace_reclaim`）与核心 RPC `group.workspace.merge`、以及多职能无 `run_command` 统筹群角色预设（`coordinator-owner`、`coordinator-planner`、`coordinator-reviewer`）。

### Modified Capabilities
- `agent-instance-overrides`: 为成员覆盖层增加可选 `writablePaths` 写路径白名单及 Rust 工具层落盘前硬校验（拦截越界路径、路径穿越与符号链接逃逸）。
- `cross-group-collaboration`: 扩展 `group_create_child` Agent 工具支持 `workspaceMode: "default" | "shared" | "git_worktree"`（受父群显式开关 `workspaceIsolationEnabled` 门禁控制并记入 `delegation_audit`）。
- `agent-management-cli`: 扩展 `dev-group open` 支持 `--allow-worktree-children` 与统筹群角色预设，新增 `dev-group workspace-merge` 纯 CLI 命令并更新 `methods` 目录与文档。

## Impact

- **前置依赖**：依赖 `add-group-workspace-isolation`（G1a）提供的 `group_workspaces` 表、`workspace_isolation.rs` 与 `group.workspace.status`/`reclaim` 基础能力。
- **Rust Core (`rust/core-host/src/native/`)**：
  - `store/database.rs` / `store/sessions.rs`：群级配置持久化 `workspace_isolation_enabled`（默认 `0`）。
  - `store/members.rs` / `store/templates.rs` / `chat/independent.rs`：`templates::overrides()` 正式解析持久化 `writablePaths`；`role_presets()` 新增 3 个统筹群预设（按已注册工具目录生成而非受 `DEFAULTS` 过滤）；`participant create`（`independent.rs`）同步应用预设默认 `writablePaths`。
  - `store/workspace_isolation.rs`：新增受控合并 `merge_into_source`（干净主仓 + 空闲干净子群 + 实际分支一致性校验 + `--no-ff` + 冲突自动 `merge --abort`）。
  - `chat/cross.rs`、`chat/model.rs`、`native/rpc.rs` & 工具执行层：扩展 `group_create_child` 参数（支持 `git_worktree` 子群 `rolePreset`/`templateName`）与门禁；在 `model.rs` 与 `cross.rs` 注册并分派 `group_workspace_status` / `group_workspace_merge` / `group_workspace_reclaim`；在 `rpc.rs` 补齐移动端准入限制；在 `write_file`/`edit_file` 统一执行入口实施 `writablePaths` 真实路径硬拦截。
  - `tool_definitions.json` / `store/video_tools.rs` / `store/templates.rs`：登记新工具并保持普通默认模板不自动启用 `group_workspace_merge` / `group_workspace_reclaim`（仅统筹群预设或显式勾选启用）。
- **Rust CLI (`rust/core-host/src/bin/aliasagent/`)**：更新 `dev_group.rs`、`methods.json`、`route_contract.rs` 及测试夹具。
- **Web UI (`web/src/`)**：更新 `protocol.ts`、`group/GroupEditors.tsx` 与 `group/GroupView.tsx`（含 `saveOverrides()` 完整回填与提交 `writablePaths`，避免编辑其他成员字段时意外清空写白名单）及 Vitest 组件测试。
- **文档与全量测试手册**：更新 `Docs/user-guide/web-core-shim.md`、`Docs/user-guide/agent-management-cli.md` 与 `Docs/Regression/`（经 `sync_regression_cases.py` 同步）。
