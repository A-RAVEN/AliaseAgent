## Why

当本机有多个外部编程 Agent（如同时在多个仓库运行的 Antigravity / Codex CLI / Claude Code）接入 AliasAgent 时，如果它们共用同一个 `callerId`（例如从 `caller.list` 随手拿现成的 `Antigravity-Main`），会引发 5 类真实隔离与协作故障：
1. **1 对 1 直聊房与 `@提及` 串台/抢答**：同一个 `callerId` 下挂多个 `participant listen` 连接时，服务端把同一事件广播给所有监听者，导致多个外部 Agent 同时抢答；
2. **跨项目权限混用无拦截**：`caller_group_policies.allowed_workspaces_json` 目前仅在 `participant create` 时检查，对 `group.participant.grant` 和运行时 `participant read/post/delegate/listen/events` 完全不生效；
3. **CLI 缺少按工作区确定性解析专属身份的机制**：`dev-group open` 未传 `--caller-id` 时建出 `callerId: null` 的群，反而逼着外部 Agent 去 `caller.list` 里抓别的项目的现成账号；
4. **在线状态与审计归属混在一起**：界面在线点按 `callerId` 聚合、群内消息作者名相同，无法区分具体哪个项目的外部 Agent 在线或发言；
5. **权限策略与撤权连坐**：调整工作区白名单或撤权会波及另一项目。

按项目第一原则「凡是程序能确定性判断和执行的流程，不得依赖提示词要求模型遵守」，必须从**核心权限校验、并发监听租约与 CLI 工作区确定性绑定**三处用代码硬约束堵死账号混用，不靠提示词自觉。

## What Changes

- **新增本机独占 RPC `caller.ensure`（按工作区确定性绑定专属 `callerId`）**：
  - 新增 SQLite 表 `caller_workspace_bindings(workspace_key, workspace_path, caller_id, created_at)`；
  - `caller.ensure { workspace, name? }` 将目标目录规范化后，若已有绑定且对应调用者未撤销则幂等返回该专属 `callerId`，否则自动创建独立外部调用者、建立 Windows 本机凭据绑定，并默认写入 `caller_group_policies.allowed_workspaces_json = [canonical_workspace]`（其余建群/归档权限维持默认 `false`，零提权）；
  - 不入 `check_mobile` 白名单，配对移动端调用返回 `-32601`。
- **核心层硬校验跨工作区混用（覆盖授权与全部运行时入口）**：
  - 新增统一校验函数 `enforce_caller_workspace_scope`：当调用者的 `allowedWorkspaces` **非空**时，要求目标群的工作区（若是隔离子群则同步核对 `group_workspaces.source_root`）必须位于其 `allowedWorkspaces` 目录树内（按路径段精确匹配，防 `Repo2` vs `Repo` 前缀逃逸），该调用者专属的 1 对 1 直聊房（`external_direct_rooms`）显式放行；
  - 同时接入 `store/cross.rs` 的 `group.participant.grant`（`source == "@caller"`）与 `chat/independent.rs` 的 `access()`（覆盖 `read`/`post`/`delegate`/`receipt`/`events`/`listen` 全部运行时调用），任何跨工作区授权或跨工作区操作一律确定性拒绝并返回 `caller_workspace_mismatch`；
  - 既有 `allowedWorkspaces == []` 的通用旧账号保持 100% 向后兼容。
- **核心层同 `callerId` 并发监听防抢答硬拦 + 显式 `--takeover`**：
  - 扩展 `native/mod.rs` 监听表记录每条连接的监听作用域（全局 `None` vs 单群 `Some(participantId)`）；
  - 同一 `callerId` 下，若新连接与已有活跃连接作用域冲突（任一方为全局监听，或双方监听同一 `participantId`），默认确定性拒绝并返回 `caller_listener_conflict`；仅当新连接显式传 `takeover: true`（CLI 为 `participant listen --takeover`）时才关闭冲突旧连接（WS 关闭码 `4008` `"taken_over"`）并无缝保持在线态接管；同一 `callerId` 监听两个**不同**显式 `--group-id` 群不冲突。
- **`dev-group` CLI 工作区自动解析专属 `callerId`**：
  - `dev-group open` 未传 `--caller-id` 且未设 `ALIASAGENT_CALLER` 时，若传入了 `--workspace`，先执行 `group.create`，再以返回的 `workspaceIsolation.sourceRoot`（非隔离群回退 `--workspace`）调用 `caller.ensure` 拿到该工作区专属 `callerId` 并完成授权（绝不再建出 `callerId: null` 的残缺群，对 Git 仓子目录传 `--isolate git-worktree` 也不会自拒，也无需翻 `caller.list` 误拿他项目账号）；
  - `dev-group delegate-wait` / `wait` / `resume` 未传 `--caller-id` 且未设 `ALIASAGENT_CALLER` 时，从目标群活跃外部委托方中确定性解析（单委托方直接使用；多委托方时同步查 `caller.list` 比对 `boundWorkspace` 与目标群 `workspaceIsolation.sourceRoot`/`workspace` 消歧；0 位或仍存在多位歧义时明确报错退出码 `2` 并列出候选 ID）；
  - 同步更新 `external_guide.rs`、`usage.txt`、`methods.json` 与 `public_extensions_v1.json`。

## Capabilities

### New Capabilities

- 无（增量强化现有 `independent-agent-access` 与 `agent-management-cli` 隔离契约）。

### Modified Capabilities

- `independent-agent-access`：新增 `caller.ensure` 工作区绑定、`allowedWorkspaces` 在 `group.participant.grant` 与全部运行时入口硬校验、同 `callerId` 并发监听冲突硬拒与 `--takeover` 显式接管。
- `agent-management-cli`：`dev-group open`/`delegate-wait`/`wait`/`resume` 支持按工作区与目标群确定性解析专属 `callerId`，`participant listen` 支持 `--takeover`，同步 `methods.json`、`public_extensions_v1.json` 与 `external.guide`。

## Impact

- 纯 Rust 改动（`rust/core-host/`），零 C++ Sidecar 改动、零 Web 前端改动；
- 兼容既有历史调用者（`allowedWorkspaces == []` 仍照常工作）与既有单连接/不同单群并发 `participant listen`；需同步修订主规格 `independent-agent-access` 中关于同 `callerId` 多连接引用的条款，以及对应既有单测（`independent/tests.rs:1862-1870` 两条全局监听断言与 `external_guide.rs:264-279` 指引文案断言）；
- 移动端边界保持严格只读（`caller.ensure` 不入 `check_mobile` 白名单，返回 `-32601`）。
