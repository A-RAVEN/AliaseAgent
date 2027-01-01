## Context

当前外部调用者架构分布在 5 个文件：
1. `rust/core-host/src/native/store/database.rs`：`independent_callers`、`caller_group_policies`、`external_participants`、`external_direct_rooms`；
2. `rust/core-host/src/native/chat/independent.rs`：`admin()`（`caller.register`/`list`/`revoke`/`policy.set`/`direct.open`）、`access()`、`listen()`、`caller_workspace()`；
3. `rust/core-host/src/native/store/cross.rs`：`group.participant.grant`（允许把任意未撤销 `callerId` 授予任意群，当前不检查工作区）；
4. `rust/core-host/src/native/mod.rs`：`Presence`（`peers: HashMap<String, HashMap<u64, Arc<Notify>>>`，允许同 `callerId` 挂任意数量并发 `listen` 并广播给所有人）；
5. `rust/core-host/src/bin/aliasagent/{dev_group.rs,participant.rs,usage.txt,methods.json}` 与 `rust/core-host/src/external_guide.rs`。

## Goals / Non-Goals

**Goals:**
- 程序层 100% 确定性防止不同项目/会话误用同一 `callerId`，无需任何提示词约束；
- 覆盖三个缺口：按工作区确定性绑定（`caller.ensure` + `dev-group` 自动解析）、服务端跨工作区硬拒（`grant` + `access`）、并发监听防抢答硬拒（`register_caller_listener` + `--takeover`）；
- 保持既有无 `allowedWorkspaces` 限制的老账号和单连接/不同单群监听向后兼容（仅按规格显式收紧同 `callerId` 冲突全局/同群重复监听，并同步更新对应单测与指南断言）。

**Non-Goals:**
- 不为应用外 Agent 的本地进程提供 OS 级文件系统沙箱；
- 不改变 `?chat=participant` 受限外部通道禁止调用管理 RPC 的隔离边界（`participant` 子命令仍必须显式提供 `--caller-id` 或 `ALIASAGENT_CALLER`）；
- 不修改 Web 前端与 C++ Sidecar。

## Decisions

### 1. 工作区绑定表与 `caller.ensure` 幂等语义
- 在 `database.rs` 增加（并同步镜像到 `rust/core-host/src/native/store/schema.sql`）：
  ```sql
  CREATE TABLE IF NOT EXISTS caller_workspace_bindings (
    workspace_key TEXT PRIMARY KEY,
    workspace_path TEXT NOT NULL,
    caller_id TEXT NOT NULL UNIQUE REFERENCES independent_callers(id) ON DELETE CASCADE,
    created_at INTEGER NOT NULL
  );
  ```
- `workspace_key` 为 `canonical_dir(workspace)` 的小写标准化路径（Windows 路径大小写不敏感，避免 `E:\Projects\Repo` 与 `e:\projects\repo` 产生双份绑定）。
- `caller.ensure`（仅 `device.is_none()` 本机桌面/CLI 可调用）：
  1. 校验参数仅允许 `workspace`（必填绝对目录）与可选 `name`（若传入则修剪后非空且无控制字符，纯空白直接拒绝）；
  2. 查询 `caller_workspace_bindings JOIN independent_callers`：若存在未撤销记录，直接幂等返回既有 `{ callerId, name, workspace, created: false, policy }`（忽略本次新传 `name`，不修改既有策略，允许管理员事后用 `caller.policy.set` 增补关联工作区如 `AliasAgent-Work`）；
  3. 若原绑定对应调用者已撤销，清理该失效绑定行；
  4. 自动派生唯一名称：若传入 `name` 且未重名则用之（重名报明确错误）；未传 `name` 时取目录末段名（若遇盘符根如 `E:\` 使 `Path::file_name()` 为空则回退盘符/目录归一化标识，如 `drive-e`）生成 `Agent-<basename>`，若与既有未撤销调用者重名则先追加 `-<4位sha256短后缀>`，仍碰撞时按递增数字后缀循环去重确保必定唯一；
  5. 在同一事务内**先完成全部 SQL `INSERT`**（`independent_callers`、`caller_workspace_bindings`、`caller_group_policies(can_create_group=0, can_archive_own_group=0, max_active_groups=20, allowed_workspaces_json=[canonical_dir], allowed_templates_json=[])`），**随后在 `tx.commit()` 之前调用 `caller_key::create(&core.profile, &id)`**（若凭据创建失败直接回滚事务，绝不在 Windows 凭据管理器留下孤儿凭据）；
  6. 广播 `session.list.changed { participantsChanged: true }`，返回 `{ callerId, name, workspace, created: true, policy }`。
- `caller.list` 顺手在每项返回可选 `boundWorkspace: Option<String>`，方便诊断与 GUI 后续展示。

### 2. 统一服务端跨工作区硬校验（`enforce_caller_workspace_scope`）与防饥饿事件扫描
- 抽取公共纯校验函数 `independent::enforce_caller_workspace_scope(c: &Connection, caller_id: &str, group_id: &str) -> Result<(), RpcError>`：
  1. 读取 `policy(c, caller_id)["allowedWorkspaces"]`；若为空数组 `[]`（老账号/未限制的通用账号），直接 `Ok(())` 放行；
  2. 查询 `external_direct_rooms` **同时限定 `WHERE session_id = ?1 AND caller_id = ?2`**：仅当 `group_id` 是该 `caller_id` 自己的 1 对 1 直聊房时直接 `Ok(())` 放行；
  3. 查询目标群的 `sessions.workspace` 以及 `group_workspaces.source_root`（若是隔离子群）；若两者均为空，拒绝 `caller_workspace_mismatch: 该调用者仅限指定工作区，不能访问无工作区的群`；
  4. 路径规范化容错函数 `normalize_workspace_for_check(raw: &str)`：若目录当前存在于磁盘，走 `canonical_dir(raw)`（消除 Windows 8.3 短路径如 `%TEMP%` 与符号链接差异）；若目录已被回收/删除（例如 `group.workspace.reclaim` 删除了 `<repo>-worktrees/<slug>` 但保留了 `group_workspaces.source_root`），走词法规范化（剥离 `\\?\` / `\\?\UNC\` 与解析 `.` / `..`）；
  5. 对目标群的 `sessions.workspace` 与 `group_workspaces.source_root` 任一非空路径经 `normalize_workspace_for_check` 后，复用 `path_parts` 逐段前缀比对（防 `Repo2` 前缀逃逸）；任一命中 `allowedWorkspaces` 即放行（确保活跃或已回收的 `git_worktree` 子群均正常属于源仓库白名单），否则明确返回 `caller_workspace_mismatch` 并指出调用者绑定工作区与目标群工作区。
- **双点硬拦截与严格防信息泄露顺序**：
  - `store/cross.rs::grant()`（当 `source == "@caller"`）：在确认调用者未撤销后调用 `enforce_caller_workspace_scope`，拒绝跨项目加群；
  - `chat/independent.rs::access()`：**严格先执行 `caller(c, id)?` 与 `participation::access(c, SOURCE, id, gid, right).map_err(|_| invalid(DENIED))?`**，仅在确认该调用者确实已持有目标群有效授权之后，再调用 `enforce_caller_workspace_scope(c, id, gid)?`（确保未授权探测他人群始终返回统一 `DENIED`，绝不泄露群存在性或工作区路径）；
  - `chat/independent.rs::query_caller_events()`：为防止 `after` 之后出现 ≥ 100 条已失配群事件导致单次 `LIMIT 100` 过滤后结果为空、`next == after` 进而永久饿死后续合法群事件，**必须在循环中以原始扫描批次的最大 `raw_last_seq` 持续翻页推进**（单次查询内用 `HashMap<String, bool>` 缓存 `group_id -> allowed` 判定），直到收集满 100 条合法事件或数据库无更多行为止，返回的 `next` 若收集到合法事件取最后一条合法事件的 `seq`（若全批被过滤且数据库已扫完则返回扫描到的最大 `raw_last_seq` 推进游标防重复空扫）。

### 3. 并发监听冲突硬拒与 `--takeover` 显式接管
- 在 `native/mod.rs` 将 `Presence.peers` 升级为 `HashMap<String, HashMap<u64, ListenerEntry>>`，其中 `ListenerEntry { scope: Option<String>, cancel: Arc<Notify> }`：
  - `scope = None` 表示全局无过滤监听（覆盖直聊房及全部授权群）；
  - `scope = Some(participant_id)` 表示仅监听单个指定群。
- 冲突判定 `scopes_conflict(a: &Option<String>, b: &Option<String>) -> bool`：
  - `a.is_none() || b.is_none() || a == b`（即任一方为全局监听，或双方监听同一群即冲突；双方分别监听两个不同显式群不冲突）。
- `register_caller_listener(caller_id, peer_id, scope, takeover) -> Result<ListenerRegistration, RpcError>`:
  - 保留前置 `if guard.by_peer.contains_key(&peer_id)` 检查，防止同一 WebSocket 连接带 `takeover: true` 自踢；
  - 若存在冲突的旧连接且 `!takeover`：直接返回 `Err(RpcError::invalid("caller_listener_conflict: 该外部调用者已有活跃监听连接（防止并发抢答），请为不同 Agent 分配独立 callerId 或显式传入 --takeover 接管"))`；
  - 若存在冲突旧连接且 `takeover == true`：在同一把 `presence` 锁内原子移除冲突旧连接的 `entry` **并同步执行 `guard.by_peer.remove(&old_peer)`**、触发其 `cancel.notify_waiters()`、插入新连接 `peer_id`，返回 `evicted_peers: Vec<u64>` 由调用方关闭旧 WS 连接（`close_peer(core, old_peer, 4008, "taken_over")`）；同时 `became_online` 仅在接管前该调用者连接表确实为空时为 `true`，接管时**不产生假离线抖动**；
  - `listen()` 的 `only(&p, "cursor group groupId maxWaitMs takeover")` 对 `takeover` 严格校验布尔类型（`None`/`Null` 为 `false`，`Bool(b)` 为 `b`，其余类型返回 `-32602` 参数无效）；
  - `participant listen` 新增 `--takeover` 布尔开关并写入 `input["takeover"] = true`；收到 WS 关闭帧 `code == 4008` 时向 stderr 输出清晰的接管退出提示。
- 注意：`unregister_caller_listener` 在被接管旧连接退出 `Drop` 时，因其 `peer_id` 已在接管阶段同时移出 `peers` 与 `by_peer`，不会误移除新连接，也不会误广播离线！

### 4. `dev-group` CLI 确定性自动解析 `callerId`
- `dev-group open`（`run_open`）：
  - 若 `args.caller_id` 为 `None` 且 `args.workspace` 为 `Some(ws)`：**先执行 `group.create`**，再以返回对象中的 `workspaceIsolation.sourceRoot`（非隔离群回退 `args.workspace`）调用 `caller.ensure { workspace }` 获取专属 `callerId`，随后执行 `group.participant.grant`（避免对 Git 仓子目录传 `--isolate git-worktree` 时 `sourceRoot` 落到仓库根而自拒；在输出 JSON 中如实返回解析到的 `callerId`、`participantId` 以及 `callerEnsured: true`）；
  - 若 `args.caller_id` 为 `None` 且 `args.workspace` 也为 `None`：保持原有行为（`callerId: null`）。
- `dev-group delegate-wait` / `wait` / `resume`：
  - 若 `args.caller_id` 为 `Some(id)`（来自 `--caller-id` 或 `ALIASAGENT_CALLER`），直接使用；
  - 若为 `None`：经本机管理 RPC 查询 `group.list {}` 定位目标群（对 `dev-group wait` 未命中时额外回退一次 `group.list {"includeArchived": true}` 以兼容已归档群），筛选该群 `externalParticipants` 中未撤销且 `sourceKind == "independent"` 且 `delegate == true` 的外部参与者：
    - 若恰好有 1 位活跃外部委托方 → 确定性自动使用其 `callerId`；
    - 若有多位活跃外部委托方 → 同步调用 `caller.list {}` 获取 `callerId -> boundWorkspace` 映射，按目标群的 `workspaceIsolation.sourceRoot` 与 `workspace` 做路径包含比对；若恰好 1 位匹配 → 使用该唯一匹配者；
    - 否则（0 位或仍有多位歧义）→ 返回退出码 `2` 并列出候选 `callerId` 与名称提示显式传入 `--caller-id`。

## Risks / Trade-offs

- **风险**：工作区路径存在符号链接或大小写差异导致 `caller.ensure` 或 `enforce_caller_workspace_scope` 误判。
  - **缓解**：统一走 `canonical_dir()` 规范化（剥离 `\\?\`）+ `path_parts()` 全小写按段比对；且对 `git_worktree` 子群同步检查 `group_workspaces.source_root`，避免 `<repo>-worktrees/` 被误拦截。
- **风险**：被 `--takeover` 踢掉的旧连接执行 `PresenceGuard::drop` 时把新连接标成离线。
  - **缓解**：`register_caller_listener` 在同一把 `presence` 互斥锁内移除冲突 `old_peer_id` 并插入 `new_peer_id`，旧连接 `Drop` 看到 `entry.remove(&old_peer_id)` 未命中且 `entry` 非空，绝不触发 `became_offline`。
- **风险**：`caller.ensure` 在测试环境（无 Windows Credential Manager 写权限或使用隔离测试根）的行为。
  - **缓解**：完全复用既有 `caller_key::create(&core.profile, &id)` 路径（既有 `independent::tests` 已覆盖并支持测试凭据存储），并在 Rust 单元/集成测试中按既有隔离夹具实测。
