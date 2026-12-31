## 1. 统筹群开关与成员写路径白名单（Rust Core）

- [x] 1.1 `[主 Agent]` 在 `rust/core-host/src/native/store/database.rs`、`store/sessions.rs` 与 `native/rpc.rs` 增量补列并持久化群级显式开关 `workspace_isolation_enabled`（默认 `0`），接入 `group.create`、`group.update`（仅绑定合法 Git 仓库的活跃群允许设为 `true`，`rpc.rs` 对配对移动端只读拒绝修改）及 `group.list` / `group.view` 输出。
- [x] 1.2 `[主 Agent]` 在 `store/templates.rs`（`templates::overrides()`）、`store/members.rs`、`chat/independent.rs`（`prepare_member()`）与 `native/rpc.rs` 补齐 `writablePaths: string[] | null` 三态解析、持久化、预设默认应用与保存校验（拒绝绝对路径、`..` 路径穿越段与非法通配模式，沿用编辑后重建实例生效语义，移动端只读拦截）。
- [x] 1.3 `[主 Agent]` 在 Rust 统一工具执行入口（覆盖内置网关成员与外部 Codex/ACP 工具桥）对 `write_file` 与 `edit_file` 落盘前实施 `writablePaths` 物理路径校验（基于 `canonicalize` 阻断目录穿越及符号链接/Junction 逃逸，拦截时返回 `writable_paths_denied` 且零落盘写入）。

## 2. 受控跨群工作区工具与统筹群角色预设（Rust Core）

- [x] 2.1 `[主 Agent]` 在 `rust/core-host/src/native/store/workspace_isolation.rs` 新增受控合并 `merge_into_source`（校验活跃 Worktree、子群空闲干净、实际 `currentBranch` 与登记 `branch` 一致、主仓干净、`git merge --no-ff <branch>`、冲突自动 `git merge --abort` 并返回 `conflictFiles`、已并入幂等返回 `alreadyMerged: true`），暴露本机管理 RPC `group.workspace.merge`（`native/rpc.rs` 对配对移动端拒绝）。
- [x] 2.2 `[主 Agent]` 在 `rust/core-host/src/native/chat/cross.rs` 与 `chat/model.rs`（显式跨群工具分派名单）扩展 `group_create_child` 支持 `workspaceMode`（`default` | `shared` | `git_worktree`，兼容 `shareWorkspace`，受父群 `workspaceIsolationEnabled == true` 硬门禁控制；`git_worktree` 子群支持 `members[].rolePreset`/`templateName` 装配正常开发权限并为同父群其余活跃成员自动登记只读 `can_read` 参与权限），并注册分派 `group_workspace_status`、`group_workspace_merge`、`group_workspace_reclaim`（严格基于未撤销成员级 `external_participants` + 有效工作授权鉴权，绝不单凭 `parent_group_id` 放行；Agent 侧硬编码 `force = false`）及 `delegation_audit` 审计记录。
- [x] 2.3 `[主 Agent]` 更新 `tool_definitions.json`、`store/templates.rs`、`store/video_tools.rs`：登记新工具并保持普通默认模板不自动勾选 `group_workspace_merge` / `group_workspace_reclaim`；在 `role_presets()` 按已注册可用工具目录生成 `coordinator-owner`、`coordinator-planner`（默认附带 `writablePaths: ["openspec/**", "Docs/**", "docs/**", "*.md"]`）、`coordinator-reviewer` 三套物理无 `run_command` 预设，并同步更新 `store/tests.rs` 与 `chat/independent/tests.rs` 既有预设断言（完整保留 3 个 `dev-*` 原断言，独立校验 3 个 `coordinator-*` 预设）。

## 3. 纯 CLI 与极简 Web 入口

- [x] 3.1 `[主 Agent]` 在 `rust/core-host/src/bin/aliasagent/dev_group.rs` 扩展 `dev-group open` 支持 `--allow-worktree-children`、三套 `coordinator-*` 角色预设（含默认 `writablePaths` 应用）与可重复参数 `--member-writable-paths "<memberName>:<pattern1>,<pattern2>"`，新增 `dev-group workspace-merge --group <id> [--message "<msg>"]`；在 `methods.json`、`route_contract.rs` 及测试夹具登记 `group.workspace.merge` 与新参数。
- [x] 3.2 `[主 Agent]` 更新 `web/src/protocol.ts`、`web/src/group/GroupEditors.tsx` 与 `web/src/group/GroupView.tsx`：桌面本机群设置增加“允许拉起隔离工作区子群（统筹群模式）”开关及成员 `writablePaths` 摘要/编辑入口；在 `GroupView.tsx` 的 `saveOverrides()` 完整回填并提交 `writablePaths`（编辑其他覆盖字段绝不丢失写白名单，移动端只读）；聊天栏不增加 Git 命令按钮。

## 4. 离线单测、协议回归与文档同步

- [x] 4.1 `[主 Agent]` 补充 Rust Core 与 CLI 单元/集成测试（独立临时 Git 仓），覆盖 `workspaceIsolationEnabled` 默认关闭门禁、`writablePaths` 白名单放行/源码拦截/穿越与符号链接逃逸拦截/显式空数组/内外工具桥一致生效/`participant create` 预设白名单继承、`group_create_child(git_worktree)` 开发子群 `rolePreset` 权限装配与同父群只读参与授权、撤权或仅改 `parent_group_id` 拒绝合并回收、`group_workspace_merge` 正常合并/脏树与分支漂移拒绝/冲突自动 `merge --abort`/已合并幂等、`group_workspace_reclaim` Agent 侧禁止 `force`、以及三套 `coordinator-*` 与既有 `dev-*` 预设契约，并通过 `cargo test --locked --manifest-path rust/core-host/Cargo.toml -- --test-threads=1`（零 warnings）。
- [x] 4.2 `[主 Agent]` 补充 Web Vitest 组件测试覆盖统筹群开关、成员 `writablePaths` 展示与编辑、`GroupView.tsx` 编辑其他覆盖字段不清空 `writablePaths` 及移动端只读限制，并通过 `npm --prefix web run build` 与 `npm --prefix web test`。
- [x] 4.3 `[主 Agent]` 更新 `Docs/user-guide/web-core-shim.md`、`Docs/user-guide/agent-management-cli.md` 与 `Docs/Regression/`，执行 `python scripts/sync_regression_cases.py`、`python scripts/sync_regression_cases.py --check` 与 `python scripts/check_native_sources.py` 全部通过。

## 5. 唯一开发版真实多角色统筹群端到端验收（独立本地 Git 仓）

- [x] 5.1 `[主 Agent]` 确认前置变更 `add-group-workspace-isolation`（G1a）已落地并原地构建唯一开发版（`E:\Projects\AliasAgent\shell\dist\AliasAgent.Desktop.exe`、`%USERPROFILE%\.aliasagent-dev`，端口 `16706`，不触碰日常正式版 `16705`），核对版本与 `core.ping` 身份，全程监控 `desktop.alert == 0`。
- [x] 5.2 `[主 Agent]` **真实多角色统筹群闭环验收**：在独立本地 Git 仓用 CLI 创建 3 人统筹群（`coordinator-owner` + `coordinator-planner` + `coordinator-reviewer`，所用模板已显式勾选所需跨群工作区工具，均使用获准已登录真实模型，开启 `--allow-worktree-children`）→ ① 验证 `coordinator-planner` 写入 `Docs/` 成功而尝试写源码文件被 `writable_paths_denied` 拦截，并验证主仓脏树时 `group_workspace_merge` 被 `source_repo_dirty` 拒绝；② 由获准外部 CLI 提交已审查的 `Docs/` 主仓工件恢复干净态，随后由 `coordinator-owner` 调用 `group_create_child(workspaceMode="git_worktree", members=[...rolePreset:"dev-coder"...])` 拉起 2 个隔离开发子群并行修改不同源码文件、跑测试并提交到各自子群分支；③ 由 `coordinator-reviewer` 只读调用 `group_workspace_status` 核查非空 `branchDiffStat` 完成复审；④ 由 `coordinator-owner` 调用 `group_workspace_merge` 干净合回主仓并调用 `group_workspace_reclaim` 回收两处 Worktree，主仓全量测试通过、原群与子群真实上下文与历史记录完整保留、零 `desktop.alert`，并采集同根可见桌面窗口只读截图（注：Android 真机未获本次用户确认，移动端仅由 4.1/4.2 协议与组件测试覆盖）。
- [x] 5.3 `[主 Agent]` 关闭本轮启动的开发版进程并核对端口 `16706` 释放（保留开发版真实群聊原件与日常正式版 `16705`），提交独立子 Agent 复审通过后再推进归档。
