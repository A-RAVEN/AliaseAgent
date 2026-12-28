## Context

1. 当前左侧侧栏 [SessionList.tsx](../../../web/src/components/SessionList.tsx) 仅接收 `Session[]`（来自 `session.list`）并展示标题与树形缩进（`ROW_HEIGHT = 36`），没有任何运行中/未读/需关注视觉提示；且 [sessions.rs](../../../rust/core-host/src/native/store/sessions.rs#L465-L486) 的 `session.list` 直接提前返回，不含 `busy` / `runningCount` / `latestPublicSeq` / `needsAttention` / `attentionKey`。
2. [App.tsx](../../../web/src/App.tsx#L952) 的 `onEvent` 在入口处直接 `if (event.sessionId !== currentSessionIdRef.current) return;`，导致所有非当前选中会话/群的实时运行态、新消息与完成事件全部被前端丢弃。
3. 本变更按 **L1 → L2** 串行排在 [add-background-tray-and-delegation-notifications](../add-background-tray-and-delegation-notifications/design.md)（L1）之后实施：L1 将在桌面壳建立 `CoreDelegationWatcher`（带 `compactEvents: true` 与超大帧安全排空）、`DelegationBalloonPolicy` 与点击气泡直达目标群链路（热窗 `workspace.show` + 冷窗 `?openGroup=<groupId>`），L2 直接在其之上扩展通用群对话/任务完成提示，不重复造轮子。

## Goals / Non-Goals

- **Goals**：
  - 让用户在左侧会话/群聊列表一眼分辨：哪些群/会话正在工作（Working）、哪些需要优先处理（Needs Attention：失败/自动纠正暂停）、哪些有未读新消息/刚完成（Unread），且父群折叠时自动汇总子群状态；
  - 首次升级到本版本时，既有几十个历史群不出现假未读红点或旧失败刷屏，但此后任何新产生的公开回复、新建群的回复或新的失败立即可见，打开对应群后自动消退（且若后续再次失败即使未产出新公开消息也能凭新 `attentionKey` 立即重亮）；
  - 任何群的对话轮次完成/失败或正式 `group_work` 完成时，若窗口不在前台或前台正在看**别的群**，在右下角弹轻量托盘提示并支持点击直达对应群，与 L1 `@caller` 外部委托通知严格去重；
  - 零 SQLite schema 迁移（不碰 `database.rs`）、零 N+1 查询、保持 36px 虚拟滚动行高、`tokens.test.ts` 间距合规与既有 `TrayMenuModel` 契约不变。
- **Non-Goals**：
  - 不在侧栏展示内部过程事件流水、工具名、任务编号或聊天正文预览（遵守第一原则）；
  - 不修改 `web/src/protocol.ts` 的 `[code] message` RPC 错误格式，不改动 `compaction_plan.rs` 或 `database.rs`；
  - 不新增破坏既有 `TrayMenuModel` 测试契约的托盘菜单项（通过「同群前台抑制 + L1 去重 + 按群节流」保证克制不扰民）；
  - 不为单聊普通一问一答、静默 `[PASS]` 且无公开回复的空轮次，或 `cancelled` / `superseded` 轮次乱弹托盘气泡。

## Decisions

### 1. Rust 核心：`session.list` 轻量聚合状态 + 顶级会话瞬态 `session.activity` 广播
- **`session.list` 批量聚合（`rust/core-host/src/native/store/sessions.rs`）**：
  - 在 `list(...)` 中，对 `sessions` 列表（`!groups` 路径，同步兼容 `group.list`）补充只读可选字段（旧客户端忽略未知字段，完全向后兼容）：
    - `busy: bool`：取自 `core.is_busy(&id)`；
    - `runningCount: usize`：群会话取 `chat::running(&id).len()`（非零时优先，否则若 `busy` 为真取 `1`），单聊取 `usize::from(core.is_busy(&id))`；
    - `latestPublicSeq: i64`：通过**单条聚合 SQL** `SELECT session_id, MAX(seq) FROM messages WHERE visibility='public' AND seq IS NOT NULL AND (trim(content) != '' OR attachments IS NOT NULL) GROUP BY session_id` 一次查出（无消息时为 `0`，零 N+1 查询）；
    - `needsAttention: bool` 与 `attentionKey: Option<String>`：因 `group_tasks` 表仅含 `(group_id, client_send_id, status, stop_reason)`（无 `created_at` 列），通过**单条聚合 SQL** 按 `MAX(rowid)` 取每个群最新一笔 `group_tasks` 行，仅当 `status = 'failed'` 时（`protocol_corrections_exhausted` 暂停态同样落为 `'failed'`，而 `'interrupted'` / `'cancelled'` / `'superseded'` 不计入）返回 `needsAttention = true` 与 `attentionKey = Some(client_send_id)`（其余返回 `false` / `null`）。
- **瞬态 `session.activity` 广播与锁安全（`native/mod.rs`、`chat.rs`、`chat/ledger.rs`、`chat/group.rs`、`chat/work.rs`）**：
  - **仅限顶级会话/群**：严格跳过 `parent_session_id IS NOT NULL` 的委托子会话（与 `session.list` 范围一致，防止前端因收到未知子会话 ID 反复触发 `reloadSessions()`）；
  - **零正文、零持久化、防背压与配对端剥离（`native/mod.rs`）**：
    - 绝不写 `messages` 表，绝不携带正文、工具入参/输出、附件路径或凭据；
    - 将 `"session.activity"` 加入 `terminal` 不丢弃集合；
    - 在 `notify_checked` 中按连接区分：对 `peer.device.is_some()` 的配对手机连接（无论 `compact` 与否）**剥离 `data.completionNotice`** 仅保留侧栏状态字段；对本机非配对连接（`peer.device.is_none()`）保留 `data.completionNotice` 并实时从非配对桌面 `peers` 计算 `viewedInActiveDesktop`（防 `mobile-fixture` 冒充桌面焦点）；
  - **4 个精确触发点（严格解耦锁顺序，绝不持 `core.busy` / `core.db` 锁调用 `notify`）**：
    1. **权威忙碌态与并行计数**：`core.set_busy(sid, busy)` 先更新 `self.busy` 并**释放 `MutexGuard`** 后，若为顶级会话则广播 `session.activity { sessionId, busy, runningCount }`；群内 `Turn::begin` / `Turn::finish` 在并发成员数变化（如 `1 → 2 → 1`）时同步广播更新后的 `runningCount`；
    2. **新公开消息落库（覆盖全部 3 条路径）**：`ledger::accept`、`ledger::store_reply` 与 `work::notify`（含 `work::claim_note`）在公开消息提交并释放 DB 锁后，广播 `session.activity { sessionId, latestPublicSeq }`；
    3. **群对话轮次终态（`group.rs::settle`）**：
       - **不硬编码 `busy: false, runningCount: 0`**（避免多请求链中 Request 1 结算而 Request 2 仍在跑、或 `settle()` 先于 `chain.close()` 导致侧栏过早闪烁）；读取实时 `core.is_busy(sid)` / `running(sid)`，把权威的 `busy: false, runningCount: 0` 留给 `chain.close()` / `chain.fail()` 中的 `core.set_busy(sid, false)` 发出；
       - 在 `settle` 事务内同时查询：① 是否为真正的 `@caller` 外部委托（`SELECT id FROM delegations WHERE id = ?1 AND source = '@caller'`，仅命中时填充 `delegationRequestId`，绝不直接拿通用 `request_id` 避免误抑制普通群完成通知）；② 群标题 `sessions.title` 与当前 `latestPublicSeq`；③ 本轮是否产生公开回复：`request.had_public_reply || request.final_text.is_some()`（在 `group.rs` 收到任意 `step["publicSeq"].is_i64()` 时置 `had_public_reply = true`）或当 `client.is_some()` 时查 `EXISTS(SELECT 1 FROM group_task_evidence WHERE group_id=?1 AND client_send_id=?2 AND kind='publicMessages')`（完整覆盖纯图片/视频附件回复与 `group_send` / `claim_note`）；
       - 仅当 `task_status == "completed"` 且产生公开回复，或 `task_status == "failed"` 时附带 `completionNotice`（`cancelled` / `superseded` / 全员 `[PASS]` 空轮次不附 `completionNotice` 且不置 `needsAttention`）：
         ```json
         {
           "kind": "group_completed" | "group_failed",
           "groupId": "<sid>",
           "groupTitle": "<title>",
           "dedupeKey": "send:<clientSendId_or_requestId>:<task_status>",
           "delegationRequestId": "<matched_@caller_delegation_id_or_null>"
         }
         ```
         其中 `dedupeKey` 在 `clientSendId` 为 `None` 时回退唯一 `request_id`（`id`），杜绝碰撞；失败时同步附 `needsAttention: true, attentionKey: client.unwrap_or(id)`，成功时附 `needsAttention: false, attentionKey: null`。
    4. **正式群任务完成（`work.rs` `action == "complete"`）**：
       - 在 `work.rs` 事务提交前直接查 SQLite 取出 `(w.title, w.request_id, s.title, EXISTS(SELECT 1 FROM automatic_work WHERE work = w.id))` 及 `SELECT id FROM delegations WHERE id = ?1 AND source = '@caller'`；
       - 跳过幂等空重放（`msg.is_empty()`）与自动工单（`automatic_work`）；事务提交并释放 DB 锁后广播 `session.activity` 附 `completionNotice`：
         ```json
         {
           "kind": "work_completed",
           "groupId": "<sid>",
           "groupTitle": "<title>",
           "workId": "<work_id>",
           "workTitle": "<truncated_safe_title>",
           "dedupeKey": "work:<work_id>:done",
           "delegationRequestId": "<matched_@caller_delegation_id_or_null>"
         }
         ```
- **桌面当前查看群的向后兼容同步（`workspace.rs`、`web/src/App.tsx`）**：
  - 在 `workspace.rs::from_window` 中专门匹配 `if method == "workspace.attach"`（绝不跌落到 `workspace.report`）：校验参数键仅允许 `activeSessionId`（值为 `null` 或非空字符串）；当收到空 `{}`（不含 `activeSessionId` 键）时保持既有 `window.active_session_id` 不被清空，当携带 `activeSessionId` 键时更新 `window.active_session_id`；
  - 在 `web/src/App.tsx:1241`：先按原样调用 `client.request('workspace.attach')`（空 `{}`，确保连接**旧版核心**时永远能成功 attach 而不被旧核心 `p == &json!({})` 拒绝），再紧接着发送 `client.request('workspace.attach', { activeSessionId: currentSessionIdRef.current }).catch(() => {})`（并在每次 `activateSession` 时同步一次），既 100% 兼容旧核心，又修复了首启 `loadSessions` 早于 `workspace.attach` 导致的初始群漏报问题。

### 2. Web 侧栏状态模型、已读水位、`attentionKey` 与折叠子群聚合（`sidebarStatus.ts`、`App.tsx`、`SessionList.tsx`）
- **纯函数状态与已读水位模块（`web/src/components/sidebarStatus.ts`）**：
  - 持久化键：`aliasagent:session-read:${scope}`（复用 `coreChatStorageScope`，按数据根隔离，无 `localStorage` 环境内存降级）；
  - 数据结构：`{ baselineInitialized: true, readSeq: Record<string, number>, dismissedAttention: Record<string, string> }`；
  - **升级防刷屏基线**：
    - 当 `baselineInitialized` 尚未设置时（用户首次升到 L2），用首次 `session.list` 返回的每个会话 `latestPublicSeq` 初始化 `readSeq`，并同时把既有历史失败群的 `attentionKey` 记入 `dismissedAttention`（确保升级瞬间不出现历史假未读与旧失败红点）；
    - 基线建立后，任何新建群初始 `readSeq = 0`（一有新回复即亮 `unread`）；任何**新**失败产生新 `attentionKey`（与已确认键不同，即使未产出新公开消息也立即亮 `attention`）；
  - **消退规则**：
    - 用户切换到某会话/群（`activateSession`），或正在该群内且 `document.visibilityState === 'visible'` 收到新公开消息时，推进 `readSeq[id] = max(readSeq[id], latestPublicSeq)` 并记录 `dismissedAttention[id] = attentionKey`（如有）；
    - 标签页/窗口不可见期间当前选中群收到更新暂不消退，待 `visibilitychange` 回到 `visible` 时再消退；
  - **单行与折叠子群聚合优先级**：
    - `SidebarVisualState = 'working' | 'attention' | 'unread' | 'idle'`，严格按 `working > attention > unread > idle` 判定；
    - 折叠父群经 `aggregateSessionVisualStates` 将所有隐藏后代的最高优先级状态上卷合并到父群行，并在 `title` / `aria-label` 说明（如「含子群正在工作」「含子群有新消息」）。
- **实时更新与视觉合规（`App.tsx`、`SessionList.tsx`）**：
  - `App.tsx` 在 `onEvent` 的 `if (event.sessionId !== currentSessionIdRef.current) return;` **之前**消费 `session.activity`，O(1) 合并 `busy` / `runningCount` / `latestPublicSeq` / `needsAttention` / `attentionKey`（若为未知顶级 `sessionId` 再轻量触发 `reloadSessions`）；并在 `reloadSessions` 合并回包时保留更高 `latestPublicSeq` 防旧快照回退；
  - `SessionList.tsx` 严守 `ROW_HEIGHT = 36`（触屏 48）与 `tokens.test.ts` 间距白名单（仅用 `-0/-1/-2/-3/-4/-6/-8/-12/-16`，绝不使用 `gap-1.5` 或任意值 `w-[...]`）；将 `data-testid="session-status-indicator"`（`data-status="working|attention|unread"`）置于会话行标题右侧、`.session-action` 按钮左侧（避免悬停菜单遮挡），未读行标题提亮为 `text-fg font-medium`，`idle` 不渲染多余 DOM。

### 3. 桌面壳通用群完成提示（承接 L1 `CoreDelegationWatcher.cs` & `ShellApplication.cs`）
- **统一监听与策略扩展（`CoreDelegationWatcher.cs`、`DelegationBalloonPolicy`）**：
  - 复用 L1 已建立的 `CoreDelegationWatcher`（`compactEvents: true` + 安全排空超大非通知帧），消费 `session.activity` 中的 `completionNotice`；
  - **与 L1 严格零竞态去重**：因服务端仅在真正命中 `@caller` 委托时才填充 `delegationRequestId`，策略层遇到 `delegationRequestId` 非空即无条件跳过（即使 `session.activity` 比 `delegation.notice` 先到也绝不连弹两条）；
  - **按 `(groupId, dedupeKey)` 有界去重（上限 256）+ 同群 `work_completed` 3 秒冷却（`group_completed`/`group_failed` 终态不受前序任务冷却抑制）**；
  - **精准前台免打扰**：仅当 `isWindowForeground && notice.ViewedInActiveDesktop` 时抑制；窗口在托盘、失焦或前台正在看**别的群**时直接调 `PresentBalloon(...)`（**绝不走 `DesktopAlert.Report`**），复用 L1 `_pendingBalloonGroupId` 与 `BalloonTipClicked` → `OpenWindowAsync(groupId)`。

## Risks / Trade-offs

- **与 L1 的代码共享**：本变更扩展 L1 的 `CoreDelegationWatcher.cs`、`ShellApplication.cs` 及 `group.rs`，严格按 **L1 → L2** 串行实施与归档。
- **既有测试兼容性**：`session.list` 仅增补向后兼容可选字段；`workspace.attach` 保持 `{}` 零破坏；`SessionList.tsx` 严格遵守 `tokens.test.ts` 令牌检查与既有 `SessionList.test.tsx` 断言；不改动 `TrayMenuModel` 菜单项与 `methods.json`。

## Acceptance & User Path

- **用户看到什么**：
  1. 左侧会话/群聊列表中，正在工作的群实时显示动态「工作中」指示，有新回复/刚完成的群显示「有新消息」标记与提亮标题，执行失败的群显示「需关注」醒目标记；折叠父群时，隐藏子群的忙碌/关注/未读状态自动上卷到父群；点进该群后未读标记立即消退；
  2. 群内普通对话或正式任务完成时，若应用缩在托盘、处于后台、或前台正看其他群，右下角弹出简洁气泡，点击气泡直接切到对应群；若前台正盯着这个群则不打扰；外部委托与普通完成不重复弹两条。
- **验证路径**：
  - **Rust 单测**：覆盖 `session.list` 单次聚合（含 `group_tasks` 按 `MAX(rowid)` 与 `attentionKey`）、`workspace.attach`（`{}` 保活与 `{ activeSessionId }` 更新及 `viewedInActiveDesktop` 仅计非配对桌面端）、`session.activity`（跳过子会话、3 条公开消息写路径、`settle` 不提前覆写 `busy`、纯附件公开回复、无 `clientSendId` 去重键、`delegationRequestId` 仅限 `@caller`、正式 `work` 完成跳过 `automatic_work` 与空重放、配对手机剥离 `completionNotice`、`terminal` 不丢弃）；
  - **C# xUnit 单测**：覆盖 L2 扩展通知策略（`group_completed`/`group_failed`/`work_completed` 文案、无条件跳过非空 `delegationRequestId`、同群前台抑制 vs 异群前台提醒、短冷却与终态优先级、超大非通知帧排空不断连、零 `desktop.alert`、点击直达目标群）；
  - **Web Vitest 单测**：覆盖 `sidebarStatus.ts`（首升基线同时基线化 `readSeq` 与历史 `attentionKey`、新建群从 0 计未读、二次无新公开消息失败凭新 `attentionKey` 重亮、后台标签页暂不消退、折叠子群上卷）、`SessionList.test.tsx` 4 态渲染/无障碍/不与 `.session-action` 重叠、`tokens.test.ts` 全绿、`App` 非选中群 O(1) 更新不触发 `loadGroup` 且先发空 `workspace.attach` 兼容旧核心；
  - **唯一开发版真实路径验收（Task `4.1`）**：原地构建唯一开发版（`%USERPROFILE%/.aliasagent-dev`，持续监控 stderr `ALERTS=0`）：
    1. 打开可见实窗，经 CLI `workspace.show {"target":"group","id":"<groupA>"}` 让实窗停留在 A 群；
    2. 经 CLI 向 B 群发送真实网关提问，核实 `session.list` 反映 B 群运行态与递增 `latestPublicSeq`，壳日志收到 B 群 `completionNotice` 并因前台在看 A 群触发右下角气泡（零 `desktop.alert`）；
    3. 切走前通过 Windows PowerShell 5.1 `scripts/capture_windows_release_window.ps1` 截存同根实窗截图 `stage-l2-unread.png`（确认左侧列表 B 群呈现未读标识）；
    4. 经 CLI `workspace.show {"target":"group","id":"<groupB>"}` 切到 B 群并截存切换后截图 `stage-l2-cleared.png`（确认未读标识消退），同时经 `group.view` + `message.query` 核对原群真实上下文；
    5. 礼停 `core.shutdown` 释放端口 `16706` 并完整保留所有原群聊天不删。
- **失败判据**：侧栏出现历史群升级假未读或旧失败刷屏、普通群任务被通用 `request_id` 误抑制气泡、多请求链中途 `busy` 误闪停、非选中群触发全群重拉、子会话触发无限 `reloadSessions`、同群前台仍乱弹气泡、外部委托与群完成连弹两条、`completionNotice` 泄露正文或推给配对手机或误报 `desktop.alert`、违反 `tokens.test.ts`、改动 `compaction_plan.rs`/`database.rs`、或任一全量测试集失败，均判整体失败。
