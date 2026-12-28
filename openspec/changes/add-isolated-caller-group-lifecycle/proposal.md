## Why

当前受限的应用外 Agent 通道（`?chat=participant` / `aliasagent participant`）仅支持在管理员已建好的群内读写、发言和委托（6 个动作），不能独自建群也不能清理自己建的群；外部 Agent 若要建群只能走全权本机管理通道（`aliasagent dev-group open` / `call group.create`）。当未来有多个外部 Agent（如 Antigravity、Codex、Claude Code 等）同时共用同一个 AliasAgent 在不同群里派发任务时，全权通道会暴露用户的日常群和其他外部 Agent 的群，存在越权查看或误操作风险。

用户于 `2026-12-28` 明确拍板采用**方案 A（软归档/收起）**：让获显式授权的外部 Agent 能在受限通道按最小权限独立建群并软归档自己建的空闲群（从主列表收起但无损保留完整聊天与历史原件，用户随时可查看并一键恢复），同时通过不可伪造的群归属实现多外部 Agent 之间的严格隔离。

## What Changes

- **显式最小授权与不可伪造群归属（Rust 核心 `rust/core-host/src/native/`）**：
  - 在数据库初始化中以**增量建表**（不改动 `sessions` / `independent_callers` 既有列布局，零破坏存量单测与 v37 数据根）新增三张受外键/触发器保护的表：`caller_group_policies`、`session_ownership`（配 `BEFORE UPDATE` 触发器强制 `created_by_caller_id` 不可篡改）与 `session_archives`；
  - 登记调用者（`caller.register`）仍**零默认权限**（`canCreateGroup=false`、`canArchiveOwnGroup=false`、白名单为空、默认 `maxActiveGroups=20`）；新增仅本机管理端可用的 `caller.policy.set` 显式授权（建群权、归档自建群权、工作区白名单、模板白名单、活跃自建群上限 `1..=200`），并在 `caller.list` 返回对应 `policy` 与 `activeOwnedGroups`；
  - 新增仅本机管理端可用的 `group.archive` 与 `group.restore`（软归档/恢复，绝不删除任何消息、摘要、工作或无损历史；运行中或存在未归档子群时拒绝归档）；`session.list` / `group.list` 默认继续只返回未归档活跃项并附带 `archivedCount`，传 `archivedOnly: true` 或 `includeArchived: true` 时可读取已归档项及 `archivedAt`/`archivedByKind`/`createdByCallerId`/`createdByCallerName`。
- **受限通道纯 CLI 扩展（`?chat=participant` 与 `aliasagent participant`）**：
  - 保持现有 6 个受限动作（`whoami`、`read`、`post`、`delegate`、`receipt`、`events`）向后兼容，并在 `whoami` 附带 `capabilities` 与每群 `createdBySelf`；
  - 新增 3 个严格隔离的纯 CLI 受限动作：
    1. `participant templates`：仅向持有 `canCreateGroup` 的未撤销调用者返回其 `allowedTemplates` 内的窄范围模板摘要（名称、工具名、是否外部）与 `rolePresets`、获准 `allowedWorkspaces` 及配额，绝不泄露密钥、Provider 配置或未授权模板；
    2. `participant create`：服务端按已验签 `callerId` 强校验 `canCreateGroup`、工作区在 `allowedWorkspaces` 白名单内（规范路径防 `..` 逃逸）、全部成员模板在 `allowedTemplates` 白名单内、可选 `rolePreset` 只收紧不越权、活跃自建群未达 `maxActiveGroups` 上限、`clientRequestId` 按隔离域 `caller/<callerId>` 幂等，原子建群并写入不可篡改 `session_ownership`，仅向当前 `callerId` 授予本群 `read`/`send`/`delegate`；
    3. `participant archive`（方案 A 软归档）：强校验 `canArchiveOwnGroup` 与 `created_by_caller_id == callerId`（跨调用者或用户自建群一律以通用拒绝返回、不泄露群存在性），要求群空闲且无未归档子群，写入 `session_archives` 并释放该调用者的活跃群配额；已归档群从活跃 `whoami.groups` 隐藏且拒绝新的 `post`/`delegate`，但完整无损历史保留供用户随时查看与恢复。
- **极简用户优先的 Web 界面与纯 CLI 文档同步**：
  - **严格遵循 `AGENTS.md` 第一原则**：不把外部 Agent 建群/模板查询/策略表单搬进聊天附件或工具栏；仅在 Web 界面提供用户真正需要查看和决定的两处轻量入口：① `SessionList` 仅在 `archivedCount > 0` 时底部显示紧凑「已归档（N）」折叠区，展开可查看已归档群的无损历史并一键「恢复到列表」（`group.restore`）；② 外部调用者自建群在群视图展示柔和归属标识「由 `<调用者名>`（应用外）创建」；
  - 同步更新 `methods.json`、`usage.txt`、`web/src/protocol.ts`、`Docs/user-guide/{external-dev-workflow.md,agent-management-cli.md,group-chat.md,web-core-shim.md}` 与回归手册。

## User-Facing Outcome & Real Usage Path

- **用户默认看到什么**：无已归档群时主侧栏零额外视觉负担；当多个外部 Agent（如 Agent A / Agent B）分别在受限通道独立建群干活时，用户能在群内看到「由 Agent A（应用外）创建」，任务完成后 Agent 软归档自建群使主列表保持整洁，用户随时可点底部「已归档（N）」回看完整对话原件或一键恢复；普通用户零额外配置或弹窗步骤。
- **实际使用入口与验收依赖**：
  - 唯一开发版 `E:/Projects/AliasAgent/shell/dist/AliasAgent.Desktop.exe --profile dev`（数据根 `%USERPROFILE%\.aliasagent-dev`）+ 同仓编译的 `aliasagent-core.exe`、`aliasagent.exe` 与 `web/dist`；
  - 在唯一开发版上用**两名真实登记的独立调用者**（Caller A 与 Caller B，复用已有已获准网关模型，零登录弹窗、零手机真机依赖）走纯 CLI 实测完整隔离闭环：各自只能看到获准模板与工作区、Caller A 建群后 Caller B 无法 `read`/`post`/`delegate`/`archive`、Caller A 软归档自建群释放配额并在 Web 实窗「已归档」区可见原件、最后经 `group.restore` 恢复使验收群继续留在开发版可见列表（严守不藏/不删开发版聊天红线）。

## Capabilities

### New Capabilities
<!-- 本变更扩展现有独立调用者、管理 CLI、Web 侧栏与用户文档主规格，不另立新能力域 -->

### Modified Capabilities
- `independent-agent-access`: 新增显式最小授权策略（`caller.policy.set` / `caller.list` 扩展）、不可伪造 `created_by_caller_id` 归属、软归档/恢复（`group.archive` / `group.restore`）及受限通道 `participant templates` / `create` / `archive` 多调用者隔离与配额边界。
- `agent-management-cli`: 扩展纯 CLI `aliasagent participant` 支持 `templates` / `create` / `archive`，在 `methods.json` 与帮助中登记 `caller.policy.set`、`group.archive`、`group.restore` 及 `session.list`/`group.list` 归档查询参数，保持 `route_contract` 一致。
- `web-management-ui`: `SessionList` 在 `archivedCount > 0` 时展示紧凑「已归档（N）」折叠区支持只读回看与一键恢复，`GroupView` 展示外部创建者归属标注与已归档横幅。
- `user-documentation`: 更新 `Docs/user-guide/{external-dev-workflow.md,agent-management-cli.md,group-chat.md,web-core-shim.md}` 覆盖多外部 Agent 独立建群隔离、配额白名单与软归档/恢复说明。

## Impact

- **受影响 Rust 核心与 CLI**：`rust/core-host/src/native/store/{database.rs,schema.sql,sessions.rs,templates.rs,cross.rs,mod.rs}`、`rust/core-host/src/native/chat/{independent.rs,independent/tests.rs,group.rs}`、`rust/core-host/src/native/rpc.rs`、`rust/core-host/src/bin/aliasagent/{participant.rs,methods.json,usage.txt,tests.rs}`、`rust/core-host/tests/fixtures/public_extensions_v1.json`。
- **受影响 Web 前端**：`web/src/protocol.ts`、`web/src/protocol.test.ts`、`web/src/App.tsx`、`web/src/App.workspace.test.tsx`、`web/src/components/{SessionList.tsx,SessionList.test.tsx}`、`web/src/group/{GroupView.tsx,GroupView.test.tsx,Participants.tsx}`。
- **受影响文档与回归手册**：`Docs/user-guide/{external-dev-workflow.md,agent-management-cli.md,group-chat.md,web-core-shim.md}`、`Docs/Regression/*`。
- **零影响的保护区域**：`rust/core-host/src/compaction_plan.rs`、`rust/core-host/src/native/mcp/*`、`rust/core-host/src/native/chat/external*`、`database.rs` 既有重启安全核销不变量、`sidecar/`、`android/`、`shell/` 与 `openspec/changes/archive/*` 零改动；绝不引入任何 `mcp-server`。
