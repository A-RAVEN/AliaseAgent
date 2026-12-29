## Context

- 当前 `independent-agent-access`（`rust/core-host/src/native/chat/independent.rs` + `rust/core-host/src/bin/aliasagent/participant.rs`）通过 `?chat=participant` 通道与 Windows 本机凭据 HMAC 验签，只允许应用外调用者在管理员已建好的群内执行 6 个动作（`whoami` / `read` / `post` / `delegate` / `receipt` / `events`），不能独自建群也不能整理自己建的群。
- 当多个外部编程 Agent（Antigravity、Codex、Claude Code 等）共用同一本机 AliasAgent 时，如果都走全权管理 CLI（`aliasagent dev-group open` / `call group.create`），它们都能列出并操作用户的日常群以及其他外部 Agent 的群，缺乏按调用者隔离的最小权限边界。
- 2026-12-28 用户明确裁定清理策略采用**方案 A（软归档/收起）**：外部 Agent 仅能软归档自己创建的空闲群（从主侧栏收起并释放其活跃群配额，同时无损保留全部对话与历史原件，用户随时可回看并一键恢复），绝不允许外部 Agent 物理删除群或触碰用户群/其他 Agent 的群。

## Goals / Non-Goals

**Goals:**
- **显式最小授权**：`caller.register` 保持零默认权限；新增仅本机管理端可用的 `caller.policy.set`（部分更新语义，省略字段保留现值，支持 `canCreateGroup`、`canArchiveOwnGroup`、`maxActiveGroups` 默认 `20` 范围 `1..=200`、`allowedWorkspaces`、`allowedTemplates`），`caller.list` 返回每个调用者的 `policy` 与 `activeOwnedGroups`。
- **不可伪造归属与严格多调用者隔离**：服务端以增量表 `session_ownership`（配 `BEFORE UPDATE` 触发器防篡改）记录 `created_by_caller_id`；`participant create` 采用严格字段白名单，在隔离幂等域 `caller/<callerId>` 下原子建群，仅授予当前调用者本群 `read`/`send`/`delegate`，不同外部 Agent 彼此完全隔离。
- **方案 A 软归档与无损恢复**：以增量表 `session_archives` 实现软归档（`participant archive` 仅接受 `groupId`、仅限归属本人的空闲无暂停无活跃工单无未归档子群，`group.archive` / `group.restore` 供本机用户/管理 CLI 使用）；归档不删除任何消息、摘要、工作或历史原件，归档群从活跃列表与配额计数移出且全面封堵写入/拉起入口，恢复后立即可继续使用。
- **窄范围模板发现与纯 CLI 入口**：在 `?chat=participant` 与纯 CLI `aliasagent participant` 新增 `templates`、`create`、`archive` 三个动作（延续阶段 M 纯 CLI 路线，零 `mcp-server`）。
- **极简用户优先 Web 界面与纯 CLI 可导航闭环**：`SessionList` 仅在 `archivedCount > 0` 时在虚拟滚动容器外底部展示紧凑「已归档（N）」折叠区，选中已归档群（含 `workspace.show { target: "group", id }`）时自动展开并高亮，支持无损只读回看与一键「恢复到列表」；`GroupView` 对外部创建群展示「由 `<名称>`（应用外）创建」。

**Non-Goals:**
- **不开放外部 Agent 物理真删除**：方案 B（物理删除）已由用户否决，本变更不提供任何外部 Agent 删除群接口。
- **不改动核心压缩、重启安全核销或历史表结构**：`compaction_plan.rs`、`database.rs` 既有重启核销语义、`sessions` / `independent_callers` 既有列布局（防破坏存量 positional `INSERT` 单测）、`native/mcp/*`、`native/chat/external*`、`sidecar/`、`shell/`、`android/` 均不改动。
- **不新增设置菜单第三项或繁杂管理屏**：严守 `web-management-ui` 既有规格「全局设置菜单恰好两项」及 `AGENTS.md` 第一原则，调用者策略授权通过管理 CLI `caller.policy.set` 提供，不把 Agent 工具搬进聊天附件菜单。
- **不向配对移动端开放调用者策略修改或归档管理**：`caller.policy.set`、`group.archive`、`group.restore` 仅限本机桌面/CLI（`device.is_none()`）；配对端禁止传 `includeArchived: true` / `archivedOnly: true`，且剥离内部 `createdByCallerId` / `archivedById`。

## Decisions

### 1. 增量三表与 v37 无条件触发器安装（零 `ALTER TABLE`，零 v37 兼容风险）
- **选择**：在 `rust/core-host/src/native/store/database.rs` 的 `initialize` **v37 无条件执行段**（`version == 37` 跳过 `SCHEMA` 之后，与 `automatic_work`、`tool_deliveries` 同位置）与 `schema.sql` 中同步执行 `CREATE TABLE IF NOT EXISTS` 与 `CREATE TRIGGER IF NOT EXISTS`，新增三张增量表及触发器，保持 `VERSION = 37` 与存量 `sessions`/`independent_callers` 列布局不变：
  1. `caller_group_policies(caller TEXT PRIMARY KEY REFERENCES independent_callers(id) ON DELETE CASCADE, can_create_group INTEGER NOT NULL DEFAULT 0, can_archive_own_group INTEGER NOT NULL DEFAULT 0, max_active_groups INTEGER NOT NULL DEFAULT 20 CHECK(max_active_groups BETWEEN 1 AND 200), allowed_workspaces_json TEXT NOT NULL DEFAULT '[]', allowed_templates_json TEXT NOT NULL DEFAULT '[]', updated_at INTEGER NOT NULL)`
  2. `session_ownership(session_id TEXT PRIMARY KEY REFERENCES sessions(id) ON DELETE CASCADE, created_by_caller_id TEXT NOT NULL REFERENCES independent_callers(id), created_at INTEGER NOT NULL)`，并**在 `initialize` 无条件段**创建触发器 `CREATE TRIGGER IF NOT EXISTS immutable_session_owner BEFORE UPDATE ON session_ownership BEGIN SELECT RAISE(ABORT, 'immutable session owner'); END;`（确保既有 v37 dev/daily 库重开升级后同样装齐该触发器）。
  3. `session_archives(session_id TEXT PRIMARY KEY REFERENCES sessions(id) ON DELETE CASCADE, archived_at INTEGER NOT NULL, archived_by_kind TEXT NOT NULL CHECK(archived_by_kind IN ('user', 'caller')), archived_by_id TEXT)`。
- **理由**：现有 Rust 测试中有多处对 `independent_callers` 执行无列名的 `INSERT INTO independent_callers VALUES(..., ..., ..., ...)`；新增外键独立表既能做到数据库级强制约束与不可篡改归属，又 100% 兼容现有 dev/daily v37 库与全部历史单测，无需触发昂贵的 `VACUUM INTO` 迁移拷贝。
- **备选方案**：升 v38 并在 `sessions` 和 `independent_callers` 上 `ALTER TABLE ADD COLUMN`。
  - **否决理由**：会破坏既有 positional `INSERT` 测试，且与 `database.rs` 增量表模式不一致。

### 2. `caller.policy.set` 部分更新语义、白名单校验与配额规则
- **部分更新与边界校验（`caller.policy.set`，仅 `device.is_none()`）**：
  - 拒绝不存在或已撤销（`revoked IS NOT NULL`）的 `callerId`；
  - 采用**部分更新语义**：省略的可选字段保留该调用者现有策略值（首次配置时落默认值：`canCreateGroup=false`、`canArchiveOwnGroup=false`、`maxActiveGroups=20`、`allowedWorkspaces=[]`、`allowedTemplates=[]`）；只有显式传入空数组 `[]` 才清空对应白名单；
  - 允许将 `maxActiveGroups`（范围 `1..=200`）调小到低于当前 `activeOwnedGroups`：此举立即生效并阻断后续新建，**绝不自动归档或删除已有群**；
  - `allowedWorkspaces` 每条非空路径验证为已存在本机目录并 `fs::canonicalize` 去重保存；`allowedTemplates` 每条非空模板名验证存在于当前配置并去重保存（若后续某模板从配置中被删除，`participant templates` 与 `participant create` 自动按当前配置实时过滤/拒绝）。
- **工作区防逃逸与模板/角色预设收敛**：
  - `participant create` 必填 `workspace`；经 `sessions::workspace` 校验存在并 `fs::canonicalize`，统一剥离 Windows `\\?\` 前缀并按**路径组件**做大小写不敏感前缀比对（杜绝字符串 `starts_with` 导致 `E:\Projects\Repo2` 误匹配 `E:\Projects\Repo`，杜绝 `..` 逃逸与联接点越界）。`allowedWorkspaces` 为空时一律拒绝建群；
  - `participant templates` 仅返回 `name ∈ allowedTemplates` 且仍在当前配置中的窄摘要（`name`、`tools`、`external`，零密钥/URL/Provider/提示词泄漏）与只读 `rolePresets`、`allowedWorkspaces`、`maxActiveGroups`、`activeOwnedGroups`；
  - `participant create` 要求 `owner.templateName` 与 `members[].templateName` 全部命中 `allowedTemplates` 且存在于当前配置。
- **活跃自建群配额（`maxActiveGroups`）**：
  - `activeOwnedGroups` 统计 `session_ownership o JOIN sessions s ON s.id=o.session_id LEFT JOIN session_archives a ON a.session_id=o.session_id WHERE o.created_by_caller_id=?1 AND a.session_id IS NULL`；
  - `participant create` 先核对 `caller(&tx, caller_id)?` 未撤销与 `group_create_receipts(scope = "caller/<callerId>", request_id = clientRequestId)` 幂等重放，**幂等重放不消耗新配额**；真正新建时若 `activeOwnedGroups >= maxActiveGroups` 返回明确配额超限错误。

### 3. `participant create` 严格白名单、重名守卫与重放安全
- **严格字段白名单（`only(...)`）**：
  - 顶层仅允许：`clientRequestId`、`title`、`workspace`、`owner`、`members`、`commonNotes`、`reactionsEnabled`、`parallelEnabled`、`maxRounds`（拒绝一切额外字段含 `_createScope`、`parentGroupId`、`sourceGroupId`、`sourceMemberId`、`participantId`、`ownerKind`、`externalParticipants`、`parentSessionId`、`callerId`、`author` 等）；
  - `owner` 与每个 `members[]` 对象仅允许：`name`、`templateName`、`rolePreset`、`overrides`；
  - 当成员同时传 `rolePreset` 与 `overrides` 时：`rolePreset` 先按 `preset.tools ∩ template.tools` 收紧，若 `overrides.toolsSubset` 也存在则再求交集（只收紧不越权）；`overrides.systemPromptAppend` 追加在 `preset.systemPrompt` 之后；`overrides` 仍由既有 `templates::overrides` 校验禁止替换 `model`/`provider` 等字段。
- **重名冲突拦截**：
  - 建群前检查 `owner` 与全部 `members[]` 解析后的最终成员名称均不得与当前 `caller.name` 相同（也不得内部重名），避免触发 `external_participants` 同名冲突或作者混淆。
- **单事务原子建群与重放边界**：
  - 事务内原子完成：① `sessions::create_in` 建群；② 写入 `session_ownership`；③ 写入 `group_create_receipts(scope = "caller/<callerId>")`；④ 为当前 `callerId` 写入唯一一条 `external_participants`（`read=1, send=1, delegate=1, after_seq=0`）。任意一步失败整笔回滚；
  - 幂等重放边界：① 先过 `caller(&tx, caller_id)?`（已撤销调用者直接 `DENIED`）；② 同 `clientRequestId` 载荷摘要不一致报 `request_conflict`；③ 原群已被用户物理删除报 `group_deleted`（不重建）；④ 原群仍在但该调用者在本群的 `external_participants` 已被管理员撤销报统一 `DENIED`（不重新授权）。

### 4. 归档/恢复完整权限矩阵、前置检查与写保护封堵
- **归档前置检查（`participant archive` 与 `group.archive` 共用）**：
  - 必须同时满足全部 7 项：① `!core.is_busy(id)`；② `chat::running(id).is_empty()`；③ `chat::idle(id)` 获取空闲锁；④ `chain.pauses.is_empty()`（非暂停等待重试态）；⑤ `sessions::check_stopping(&tx, id)` 通过（无 live/started/unknown 活跃工作或待核销操作）；⑥ 不存在处于 `('accepted','running','stopping')` 的活跃 `delegations`；⑦ 不存在未归档子群（`parent_group_id = id` 且未在 `session_archives` 中）。
- **`participant archive` 归属与幂等**：
  - 强制**仅接受 `groupId`**（经 `only(&p, "groupId")`，不走按名称查找活跃群），先校验 `caller` 未撤销、`can_archive_own_group == 1` 且 `session_ownership.created_by_caller_id == caller_id`（任一不满足——含群不存在、用户群、他人群——均返回统一 `DENIED` 不泄存在性）；
  - 若该群已归档且 `archived_by_kind == 'caller' && archived_by_id == caller_id`，幂等返回 `{"groupId": id, "archived": true, "archivedAt": ..., "alreadyArchived": true}`；若已由用户归档也幂等返回 `archived: true, alreadyArchived: true`。
- **已归档群的完整权限矩阵**：
  - **全部写与模型拉起路径一律拒绝**（报错「该群已归档，恢复后方可继续操作」）：
    - `group::send` 入口（一并拦截 `group.send`、`agent.send` 单成员群兼容路径、`participant delegate`、`group_external_send` 跨群委托）；
    - `group::independent_send`（拦截 `participant post`）；
    - `group.step.retry` / `group.step.end`；
    - `group.child.create`（父群已归档时拒绝新建子群）与 `group.parent.set`（目标父群已归档时拒绝挂载）。
  - **外部调用者对已归档群的只读访问**：
    - `participant whoami` 的 `groups` 仅列出未归档活跃群（附 `createdBySelf: bool`），顶层附 `capabilities: { canCreateGroup, canArchiveOwnGroup, maxActiveGroups, activeOwnedGroups }`；按 `group` 名称查找仅匹配活跃群；
    - 持有未撤销授权的调用者仍可**显式传入 `groupId`** 调用只读 `participant read` 与 `participant receipt`（供调用者归档后核对最终交付），但不可再 `post`/`delegate`；对已归档群调用 `participant events` 仅返回既有已产生事件且不新增委托事件。
  - **本机用户与管理端只读/恢复**：
    - `group.view`、`message.query`、`context.history`、`group.work.list`、`group.task.get` 对已归档群完全放行；
    - `group.restore`（仅 `device.is_none()`）删除 `session_archives` 行并广播 `session.list.changed`；**不自动复权已撤销调用者**；用户显式恢复不受调用者 `maxActiveGroups` 拦截。

### 5. `sessions::list`、路由契约与配对移动端隔离
- **`sessions::list` 扩展**：改为 `list(core: &Core, db: &Connection, cfg: &Value, groups: bool, p: &Value)`，严格校验可选布尔字段 `includeArchived` 与 `archivedOnly`（非布尔或两者同为 `true` 返回 `-32602`）；始终计算顶层 `archivedCount`（`parent_session_id IS NULL`，`group.list` 限定 `kind='group'`）；每条返回记录附加可选 `archivedAt`、`archivedByKind`、`archivedById`、`createdByCallerId`、`createdByCallerName`。
- **配对移动端隔离（`device.is_some()`）**：
  - `check_mobile` 拒绝 `caller.policy.set`、`group.archive`、`group.restore`，并在 `session.list`/`group.list` 传入 `includeArchived: true` 或 `archivedOnly: true` 时返回 `-32602`；
  - `filter_group_links` 剥离返回项中的 `createdByCallerId` 与 `archivedById`（避免向配对端泄露内部 callerId，仅保留可读展示名或默认活跃列表）。
- **冻结契约与路由契约对齐**：
  - `caller.policy.set` 在 `rpc.rs`（`if device.is_none()`）直接分发给 `chat::independent::admin`；`group.archive` / `group.restore` 在 `rpc.rs`（`if device.is_none()`）交由 `store::handle` → `sessions::handle`（并按 `route_contract.rs` 静态扫描规则在 `store.rs` / `sessions.rs` 的 `match method` 显式列出）；
  - 同步更新 `rust/core-host/src/bin/aliasagent/methods.json`、`rust/core-host/tests/fixtures/public_extensions_v1.json`、`Docs/user-guide/web-core-shim.md`、`web/src/protocol.ts`（`GROUP_RPC_METHODS` 30 → 32）与 `web/src/protocol.test.ts`。

### 6. Web 端已归档群打开、自动展开与 `workspace.show` 闭环
- **`App.tsx` 统一状态与导航**：
  - 维护活跃列表 `sessions`、`archivedCount` 与按需/缓存加载的 `archivedSessions`；`currentSession` 在 `sessions` 与 `archivedSessions` 中统一解析；
  - `loadGroup` 改用 `group.list({ includeArchived: true })`（或在默认未命中时回退 `archivedOnly: true`），确保点击已归档群可完整加载群信息与无损消息历史，不报 `当前群已不可见`；
  - `refreshAfterReconnect` 与 `session.list.changed`：若当前选中的群移入已归档列表，不误判为已删除也不强制跳走，而是刷新 `archivedSessions` / `archivedCount` 并在当前群无缝展示归档横幅；
  - `workspace.show { target: "group", id }` 在活跃 `session.list` 未命中时回退查询 `session.list({ archivedOnly: true })`，命中后选中该已归档群；
  - `session.activity` 收到不在活跃列表中的 `sid` 时，若该 `sid` 属于已知 `archivedSessions` 则忽略，避免触发无谓重载或假未读点。
- **`SessionList.tsx` 虚拟滚动与设计 token 合规**：
  - 底部「已归档（N）」折叠区放在 `scrollRef`（`useVirtualizer` 容器）**外部下方**（`shrink-0 border-t border-line`），绝不混入虚拟行数组，保持主列表 36px/48px 行高、`sessionTree` 与 `sidebarStatus` 子群上卷完全不受影响；
  - 当 `archivedCount === 0` 时完全不渲染该区块；当 `currentSessionId` 属于已归档群时（包括通过 `workspace.show` 跳转）**自动展开**「已归档（N）」折叠区并高亮当前项；
  - 全部样式严守 `tokens.test.ts`（禁止裸 hex、禁止任意值如 `max-h-[200px]`、禁止非 `spacingScale` 间距如 `p-2.5`/`py-1.5`/`gap-1.5`）。
- **`GroupView.tsx` 归档横幅与归属标识**：
  - 外部创建群展示柔和归属标注「由 `<名称>`（应用外）创建」；
  - 已归档群顶部展示归档横幅（「该群已归档（由 `<来源>` 归档），历史记录完整保留」+「恢复到列表」按钮调用 `group.restore`），并禁用消息输入发送及成员/设置/工作区写操作，同时完整保留只读历史与过程查看入口；
  - 左栏底部「设置」菜单保持「Provider 配置」「模板配置」两项零改动。

## Risks / Trade-offs

- **[Risk] Windows 路径白名单存在盘符大小写、`\`/`/`、`\\?\` 前缀及符号链接逃逸** → Mitigation：保存与校验两处均执行 `fs::canonicalize`、剥离 `\\?\`、按路径组件大小写不敏感比对，并补专项单测覆盖 `..`、前缀撞名（`Repo` vs `Repo2`）与越界目录。
- **[Risk] 归档后绕过入口（`agent.send` / `group.step.retry` / `group_external_send` / `group.child.create`）重新激活已归档群** → Mitigation：在核心 `group::send`、`independent_send`、`group.step.retry`、`group.child.create`、`group.parent.set` 统一拦截 `session_archives`，归档前置同步校验 `chain.pauses`、`check_stopping` 与活跃 `delegations`。
- **[Risk] 归档测试群违反 `AGENTS.md`「开发版验收聊天不得隐藏留存」红线** → Mitigation：Task 4.1 经纯 CLI `workspace.show` 截存已归档态实窗图 `stage-l3-archived.png` 后，立即经 `group.restore` 恢复该测试群并截存 `stage-l3-restored.png`，收尾时验收群完好留在开发版主列表。

## Verification Plan

1. **模拟与协议回归（工程层）**：
   - Rust 6-crate `cargo test --workspace`（0 失败、0 警告）：覆盖 v37 旧库 reopen 触发器生效、`caller.register` 零默认权、`caller.policy.set` 部分更新/已撤销拒斥/下调配额、`participant templates` 零密钥泄漏、`participant create` 严格白名单/重名拒斥/路径防逃逸/模板越界/`rolePreset+overrides` 收紧/配额上限/隔离域幂等重放/删群与撤权后重放、双调用者跨群全动作严拒、`participant archive` 7 项前置检查/仅 `groupId` 幂等/配额释放、归档后 5 类写绕过入口拦截与 `groupId` 只读可查、`group.restore` 不复权已撤调用者、配对移动端拒斥与脱敏、`route_contract` 与 `public_extensions_v1.json` 冻结契约；
   - Web `tsc --noEmit && npm run build && npm test`（含 `tokens.test.ts`、`protocol.test.ts`、`SessionList.test.tsx`、`GroupView.test.tsx`、`App.workspace.test.tsx`）；
   - `openspec validate --strict`、`python scripts/sync_regression_cases.py --check`、`python scripts/check_native_sources.py`，并人工核对 `Docs/user-guide/web-core-shim.md` 包含 3 个新扩展方法行。
2. **真实用户路径验收（唯一开发版 + 双独立调用者 + 真实网关模型 + 纯 CLI 驱动）**：
   - 原地更新唯一开发版 `aliasagent-core.exe`、`aliasagent.exe` 与 `web/dist`（严禁碰日常正式版、严禁删聊天），在 `DesktopMonitor` 实时 stderr 监听（`ALERTS=0`）下可见启动 `E:/Projects/AliasAgent/shell/dist/AliasAgent.Desktop.exe --profile dev`；
   - 使用两名独立调用者（Caller A 与 Caller B，复用既有已获准网关模型，零登录弹窗）：经 `caller.policy.set` 授予 Caller A 建群/归档权限与白名单目录/模板；
   - Caller A 纯 CLI 跑 `participant templates` → `participant create` 建群 `阶段L3·多外部Agent隔离与归档实测群`（附越界目录负例）→ 验证 Caller B 对该群 `read`/`post`/`delegate`/`archive` 全被拒 → Caller A `participant delegate` 触发真实网关回复并经 `group.view` / `message.query` 核对原件 → Caller A `participant archive` 软归档该群并核对配额释放与拒发 → 经纯 CLI `call workspace.show`（`{"target":"group","id":"<gid>"}`）在唯一开发版可见窗口自动展开「已归档」区并打开该群查看归档横幅与完整原件，只读截存 `build/history-review/stage-l3-archived.png` → 经 `call group.restore` 恢复该群并核对主列表重新可见且历史完好，截存 `build/history-review/stage-l3-restored.png`，礼停释放 `16706`。
