## Why

当前 AliasAgent 的多个开发群若指向同一个 Git 仓库目录，并行改代码或跑测试时会互相踩脏工作树、触发锁冲突，只能人工手工切 `git worktree`、拼目录路径、建群、验收后再逐个删目录。我们在独立实验仓 `aliasagent-g1-worktree-exp` 上已完成双 Worktree 并发实战实验（7/8 项通过），证实群级 `sessions.workspace`、L1 根目录精准加载、双群真并发与开发版运行中无句柄占锁回收均可行，同时也暴露出两类必须产品化解决的问题：一是建 Worktree / 查分支状态 / 安全回收全靠手工极易手误；二是 Worktree 被回收后调用 `prompt.layers.inspect` 会直接报 `-32602: 工作路径不可用` 而非优雅降级。

## What Changes

1. **群级隔离工作区元数据与三段生命周期（后端中性，一期落 `git_worktree`）**：
   - 新增 SQLite 表 `group_workspaces`（与 `sessions` 一对一关联），记录 `mode`（`shared` | `git_worktree` | `isolated_dir`）、`source_root`、`workspace_path`、`branch`、`base_ref`、`state`（`active` | `reclaimed`）、`created_at`、`reclaimed_at`。一期实现 `git_worktree` 后端，但核心元数据与接口不锁死 Git，为后续非代码资产目录的 `isolated_dir` 预留平滑扩展。
   - **创建**：支持在 `group.create` / `group.child.create` 传入可选 `workspaceIsolation`（如 `{ "mode": "git_worktree", "baseRef"?: "...", "branch"?: "..." }`），由核心自动在仓库同级 `<repo>-worktrees/<slug>` 创建独立分支与 Git Worktree，并将新路径绑定为该群的 `sessions.workspace`；若建群事务失败自动回滚清理刚创建的 Worktree，不留垃圾目录。
   - **只读状态摘要（绝不静默自动 merge）**：新增只读 RPC `group.workspace.status`，返回该群隔离工作区的存在性、当前分支、相对 `baseRef` 的 ahead/behind 提交数、已提交分支差异（`git diff --stat <baseRef>...HEAD`）、脏文件数与未提交工作区摘要，汇合（merge / cherry-pick / PR）始终由用户或父群显式决定。
   - **安全回收（与聊天历史永久解耦）**：新增 RPC `group.workspace.reclaim`，强制检查群处于空闲态且工作树干净（仅用户显式传 `force: true` 才允许丢弃未提交改动），执行 `git worktree remove`（可选 `deleteBranch: true` 删除已合并分支），并将 `group_workspaces.state` 更新为 `reclaimed`（可选联动 `archiveGroup: true` 软归档群）。**绝不删除或隐藏任何群聊记录、工具记录、摘要或工单原件**。
   - **回收后只读保护与优雅降级**：工作区状态为 `reclaimed` 或目录不存在时，阻止在该群发起新的需要工作区的模型运行并给出清晰提示（引导用户重新绑定工作区或仅浏览历史）；同时修复 `prompt.layers.inspect` 与 `group.view` 的只读诊断路径，优雅降级返回 `L1: skipped (workspace_unavailable)` 并保留 L0/L2/L3/L4 层信息，不再抛出 `-32602`。
2. **纯 CLI 一等支持（`dev-group` 与管理 RPC）**：
   - 扩展 `aliasagent dev-group open` 支持 `--isolate git-worktree`（可选 `--base-ref <ref>`、`--branch <name>`），基于 `--workspace <sourceRepo>` 自动切出同级 Worktree 并绑定建群。
   - 新增纯 CLI 命令 `aliasagent dev-group workspace-status --group <id>` 与 `aliasagent dev-group workspace-reclaim --group <id> [--force] [--delete-branch] [--archive]`，同时通过 `methods` 暴露 `group.workspace.status` 与 `group.workspace.reclaim`。
3. **极简 Web 入口（遵循第一原则，不把 Git 工具菜单搬进聊天栏）**：
   - 群头部与子群列表展示紧凑的隔离工作区标识（如分支名 / `已回收` 只读标记），不展示复杂 Git 命令面板。
   - 建子群表单（`GroupLinks.tsx`）在父群已绑定 Git 工作区时，将原“共享目录”勾选扩展为清晰三选一：**默认目录 / 共享父群目录 / 新建隔离工作区（Git Worktree）**。
   - 群设置/工作区区域为活跃的隔离工作区提供一处“查看分支状态 / 安全回收工作区”入口（先展示脏文件与分支摘要，确认后回收；移动端保持只读提示“仅电脑可管理”）。

### 用户实际看到与省掉的操作
- **默认看到**：开平行任务子群时只需勾选“新建隔离工作区”，立即得到独立分支与工作目录；群顶部一眼可见当前分支名；干完活打开状态摘要看到改了几个文件、领先几个提交、有无未提交改动；合并完点一次“回收工作区”，目录删干净、聊天记录与上下文原封不动留在历史里。
- **省掉的操作**：不再手工执行 `git worktree add`、拼接同级目录路径、手动对照哪个群绑哪个目录、手工检查是否脏树再 `git worktree remove`。
- **真实依赖与范围边界**：依赖本机已安装 `git`（≥ 2.17，支持 `git worktree remove`）；不做静默自动 `git merge`，不做“文件快照 + 一键回滚”，不做 `mcp-server`，一期不实现非 Git 目录的 `isolated_dir` 拷贝/提升逻辑，也不强行接管大型项目的 `CARGO_TARGET_DIR` / `node_modules` 构建缓存共享（保留在后续迭代按项目实测评估）。

## Capabilities

### New Capabilities
- `group-workspace-isolation`: 群级隔离工作区元数据（`group_workspaces`）、一期 `git_worktree` 创建/只读状态摘要/安全回收与事务回滚、回收后写保护及聊天历史永久保留契约。

### Modified Capabilities
- `agent-management-cli`: 扩展 `dev-group open` 支持 `--isolate git-worktree` / `--base-ref` / `--branch`，并新增 `dev-group workspace-status` 与 `dev-group workspace-reclaim` 纯 CLI 子命令及 RPC 目录登记。
- `cross-group-collaboration`: 扩展 `group.child.create`（与 `group.create`）支持可选 `workspaceIsolation` 参数，支持父子群一键创建隔离工作区及 Web `GroupLinks` 极简模式选择。
- `scenario-prompt-library`: 修复已回收或缺失工作区下 `prompt.layers.inspect` 与 `group.view` 的只读诊断行为，改为优雅降级返回 `L1: skipped (workspace_unavailable)` 而非抛 `-32602`。

## Impact

- **Rust Core (`rust/core-host/src/native/`)**：
  - 数据库 schema（`store/database.rs`）新增 `group_workspaces` 表（幂等建表，零破坏既有数据）。
  - 新增隔离工作区执行模块（如 `store/workspace_isolation.rs`）处理 Git 仓校验、同级 Worktree 路径生成、`git worktree add/remove`、只读状态采集与回滚清理。
  - 更新 `store/sessions.rs`、`store/cross.rs`、`store.rs`、`native/mod.rs`、`native/rpc.rs`（接入创建、列表摘要字段、`group.workspace.status`、`group.workspace.reclaim`、活跃群删除与换绑拦截、`reclaimed` 写保护、以及移动端准入与脱敏边界）。
  - 更新 `chat/model.rs`（`Config::load/load_with/load_from` 与 `chat.rs::prompt_layers_for` 允许只读诊断对缺失/已回收工作区走 `workspace_unavailable` 降级，不破坏实际发消息时的工作区可用性校验）。
- **Rust CLI (`rust/core-host/src/bin/aliasagent/`)**：
  - 更新 `dev_group.rs`、`methods.json`、`route_contract.rs` 及测试夹具（`tests/fixtures`）。
- **Web UI (`web/src/`)**：
  - 更新 `protocol.ts`、`group/GroupLinks.tsx`、`group/GroupView.tsx`、`group/GroupEditors.tsx` 及对应 Vitest 单测。
- **文档与全量测试手册**：
  - 更新 `Docs/user-guide/web-core-shim.md`、`Docs/user-guide/agent-management-cli.md` 与 `Docs/Regression/`（经 `sync_regression_cases.py` 同步）。
