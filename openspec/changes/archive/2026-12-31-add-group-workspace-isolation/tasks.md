## 1. 核心数据模型与隔离工作区后端（Rust Core）

- [x] 1.1 `[主 Agent]` 在 `rust/core-host/src/native/store/database.rs` 新增幂等建表 `group_workspaces`（`session_id`, `mode`, `source_root`, `workspace_path`, `branch`, `base_ref`, `state`, `created_at`, `reclaimed_at`），保持既有非隔离群零迁移、零影响。
- [x] 1.2 `[主 Agent]` 新增隔离工作区模块 `rust/core-host/src/native/store/workspace_isolation.rs`，实现 Git 仓库校验（要求 Git ≥ 2.17、`git rev-parse --show-toplevel`）、同级 `<repo>-worktrees/<slug>` 目录与 `aliasagent/<slug>` 分支创建、`git worktree add` 中途失败及数据库事务失败自动回滚清理（清理失败明确报残留路径）、只读状态采集（`exists`、`currentBranch`、`ahead`/`behind`、已提交分支差异 `branchDiffStat` (`git diff --stat <baseRef>...HEAD`)、`dirty`、`dirtyFiles`、`diffStat`）及安全回收（前置 `archive_ready` 预检、脏树拒绝、`worktree remove`/`prune` 后立即落盘 `reclaimed`、可选 `-d` 分支删除失败保留分支并返 `branchDeleteWarning`）。
- [x] 1.3 `[主 Agent]` 在 `store/sessions.rs`、`store/cross.rs`、`store.rs`、`native/mod.rs`、`native/rpc.rs` 接入 `group.create` / `group.child.create` 的可选 `workspaceIsolation`（先做 `clientRequestId` 幂等检查再建 Worktree；子群继承父群 `source_root` 或 `workspace` 平铺到同级目录不嵌套），并在 `group.list` / `group.view` 返回脱敏感知的 `workspaceIsolation` 摘要字段及 `rpc.rs` 移动端准入限制。
- [x] 1.4 `[主 Agent]` 实现 `group.workspace.status` 与 `group.workspace.reclaim` RPC（含群空闲校验、幂等回收、回收发送 `group.settings.changed` 与联动归档发送 `session.list.changed`、绝不删改任何聊天历史与工单原件、移动端路径剥离与写拒绝），并补齐 `reclaimed` 态群聊/委托写保护、活跃群 `group.setWorkspace`/`session.setWorkspace` 换绑拦截、`reclaimed` 群 `setWorkspace` 同事务解锁恢复、以及共用删除入口对活跃群 `group.delete`/`session.delete` 统一先回收拦截。
- [x] 1.5 `[主 Agent]` 修复 `rust/core-host/src/native/chat/model.rs` 的 `Config::load` / `load_with` / `load_from` 与 `chat.rs::prompt_layers_for`：区分运行期严格校验与只读诊断模式，保留外部执行器与关闭工作区规则的既有 L1 原因优先级，确保内部成员且开启工作区规则时在已回收/缺失目录下 `prompt.layers.inspect` 与 `group.view` 优雅降级返回 `L1: skipped (workspace_unavailable)` 并保留 L0/L2/L3/L4 层信息，不再抛 `-32602`。

## 2. 纯 CLI 能力与方法目录（Rust CLI）

- [x] 2.1 `[主 Agent]` 在 `rust/core-host/src/bin/aliasagent/dev_group.rs` 扩展 `dev-group open` 支持 `--isolate git-worktree`（及可选 `--base-ref`、`--branch`；缺 `--workspace` 时返回退出码 `2`），并新增 `dev-group workspace-status --group <id>` 与 `dev-group workspace-reclaim --group <id> [--force] [--delete-branch] [--archive]`。
- [x] 2.2 `[主 Agent]` 在 `rust/core-host/src/bin/aliasagent/methods.json`、`route_contract.rs` 及测试夹具 `rust/core-host/tests/fixtures/` 登记 `group.workspace.status`、`group.workspace.reclaim` 与 `workspaceIsolation` 参数契约，并更新 `dev-group` 帮助/指南文本。

## 3. 极简 Web 界面（Web UI）

- [x] 3.1 `[AliasAgent 开发群]` 更新 `web/src/protocol.ts` 补齐 `GroupWorkspaceIsolation` 与 `GroupWorkspaceStatus` 类型定义。
- [x] 3.2 `[AliasAgent 开发群]` 更新 `web/src/group/GroupLinks.tsx`：建子群表单在父群工作区可用时提供清晰三选一（应用默认目录 / 共享父群目录 / 新建隔离工作区），不暴露底层 Git 参数表单。
- [x] 3.3 `[AliasAgent 开发群]` 更新 `web/src/group/GroupView.tsx` 与 `web/src/group/GroupEditors.tsx`：群头部展示紧凑的分支名 / “工作区已回收（只读历史）”标识；桌面本机在群设置/工作区区提供只读分支状态查看与安全回收确认（脏树二次确认强制回收、可选同时归档）；聊天栏不新增 Git 按钮；配对移动端保持只读提示。

## 4. 离线单测、协议回归与文档同步

- [x] 4.1 `[主 Agent]` 补充 Rust Core 与 CLI 单元/集成测试（独立临时 Git 仓），覆盖 Worktree 创建、幂等重放、`worktree add` 及 DB 失败回滚、非 Git 拒绝、只读状态（含已提交 `branchDiffStat`）、脏树/运行中/归档条件不满足拒删、安全/强制回收（含未合并分支 `branchDeleteWarning` 与 `reclaimed` 持久化）、活跃群 `group.delete`/`session.delete`/`setWorkspace` 拦截、回收后写保护与 `setWorkspace` 同事务恢复、`prompt.layers.inspect`/`group.view` 回收后按成员类型优雅降级、`rpc.rs` 移动端路径剥离与写拒绝，并通过 `cargo test --locked --manifest-path rust/core-host/Cargo.toml -- --test-threads=1`（零 warnings）。
- [x] 4.2 `[AliasAgent 开发群]` 补充 Web Vitest 组件测试覆盖 `GroupLinks` 三选一、`GroupView` 头部标识、`GroupEditors` 状态与回收二次确认及移动端只读边界，并通过 `npm --prefix web run build` 与 `npm --prefix web test`。
- [x] 4.3 `[主 Agent]` 更新 `Docs/user-guide/web-core-shim.md`、`Docs/user-guide/agent-management-cli.md` 与 `Docs/Regression/`，执行 `python scripts/sync_regression_cases.py`、`python scripts/sync_regression_cases.py --check` 与 `python scripts/check_native_sources.py` 全部通过。

## 5. 唯一开发版真实用户路径验收（独立本地 Git 仓）

- [x] 5.1 `[主 Agent]` 原地构建唯一开发版（`E:\Projects\AliasAgent\shell\dist\AliasAgent.Desktop.exe`、`%USERPROFILE%\.aliasagent-dev`，端口 `16706`，不触碰日常正式版 `16705`），核对版本与 `core.ping` 身份，全程监控 `desktop.alert == 0`。
- [x] 5.2 `[主 Agent]` **真实用户路径闭环验收**：在独立本地 Git 仓执行 `aliasagent --profile dev dev-group open --isolate git-worktree` 建群 → 由已获准真实模型执行修改与测试（并在原群 `group.view`/`message.query`/`prompt.layers.inspect` 核对真实上下文与 Worktree 根 L1 加载）→ 运行 `dev-group workspace-status` 核对脏树与分支摘要 → 验证脏树未加 `--force` 拒删 → 提交合并后在开发版运行中执行 `dev-group workspace-reclaim` → 核对 Worktree 目录消失、原群聊天与工单原件完整保留、`prompt.layers.inspect` 优雅降级返回 `L1: skipped (workspace_unavailable)`、向已回收群发消息被确定性拦截，并采集同一可见桌面窗口在活跃分支态与已回收态的只读截图（注：Android 真机未获本次用户确认，不列入可执行真机项，移动端仅由 4.1/4.2 协议脱敏与只读组件测试覆盖）。
- [x] 5.3 `[主 Agent]` 关闭本轮启动的开发版进程并核对端口 `16706` 释放（保留开发版真实群聊原件与日常正式版 `16705`），提交独立子 Agent 复审通过后再推进归档。
