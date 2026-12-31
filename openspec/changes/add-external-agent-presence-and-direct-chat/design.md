## Context

AliasAgent 已具备应用外独立调用者基础设施（`independent_callers`、`external_participants`、`participation_events`、`?chat=participant` 受限通道、`caller_key` 本机 DPAPI 凭据校验、`session.activity` 的无正文 `completionNotice` 桌面托盘气泡），但尚缺少面向「人 ↔ 外部 Agent 双向实时聊天」的三块拼图：
1. 外部 Agent 只能按单个 `groupId` 短连接轮询 `participant events`（`participant.rs` 每 500ms 重连一次），核心既无法感知外部 Agent 是否在线，也无法用一条连接监听该调用者全部已授权房间。
2. `sessions` + `group.send` 当前硬性要求至少 1 名内部 `group_members` 与非空 `owner_member_id`（`group.rs:1501-1507`），且 `mentions(text, &members)` 只匹配内部成员，导致用户无法建立零内部成员的 1 对 1 外部直聊房，在普通多人群里 `@外部Agent` 也无法唤醒对方或在仅点名外部时避免内部模型回复。
3. `participant post` 写完消息后只调用 `ledger::accept` 与 `participation::dispatch`，不会发出桌面 `completionNotice` 提醒；`cross::public_read` 的 `m.content<>''` 条件还会跳过仅附件无正文的公开消息且未返回附件元数据；同时既有 `attachment.upload`、`model::validate_attachment`、`GroupComposerBar.tsx` 与 `GroupView.tsx` 均只面向单聊图片，未打通直聊房图片/通用文件附件上传与群时间线渲染。

## Goals / Non-Goals

**Goals:**
- **零弹窗在线状态与调用者级统一监听**：复用既有 `ALIASAGENT_CALLER` 与本机 challenge-response 校验，提供 `participant listen`（流式 NDJSON + 单次 `--once`/`--wait-ms` 阻塞等待，不读 stdin）与调用者级单调游标；核心内存中精确维护活跃监听连接，宿主 `bridge.rs` 负责 `?chat=participant` Ping/Pong 心跳探活，状态变化时实时广播 `caller.presence`（移动端剥离 `callerId`）。
- **零内部成员 1 对 1 外部直聊房**：以增量表 `external_direct_rooms` 复用 `sessions(kind='group')`、`external_participants`、`messages`、`group.send`、`group.list` 与桌面/移动端聊天主链路，0 个内部成员、不触发任何本地/网关模型、支持文本与图片/通用文件附件、支持 `caller.direct.open` 幂等打开或创建。
- **普通群 `@外部Agent` 双向唤醒与零误触内部模型**：`group.send` 同步识别用户正文中的 `@<外部参与者名>` 并写入 `participation_events(kind='mention')` + 即时唤醒；当仅点名外部参与者且未点名内部成员/未指定 `speaker` 时前置短路跳过 `Chain`。
- **外部 Agent 主动发消息桌面提醒**：`participant post` 复用 `session.activity` 的无正文 `completionNotice(kind="external_message")` 接入 `CoreDelegationWatcher.cs`，仅窗口不在前台或正查看其他会话时弹出，点击直达目标房间。
- **纯 CLI 闭环**：不引入 `mcp-server`，所有用户界面操作保留等价管理 CLI。

**Non-Goals:**
- 不新增独立账号体系、浏览器 OAuth/扫码登录弹窗或跨主机网络登录协议（外部 Agent 仅复用本机已登记 `independent_callers` 与 `caller_key`）。
- 不允许未获用户授权的外部 Agent 在 `?chat=participant` 通道自行创建或加入直聊房（坚持 `Binding proves identity, never group access` 安全边界）。
- 不改造内部多人群的 `Chain` 调度、工单验收、委托状态机或摘要投影逻辑，也不放宽跨群内部成员工具 `group_external_read` 的只读无路径边界。
- 不支持向外部直聊房添加内部成员、转让群主、挂接父子群关系或叠加多名外部参与者（保持 1 对 1 直聊语义纯净；需要多人协作时使用普通群）。

## Decisions

### 1. 零内部成员直聊房的数据建模与边界守卫
- **方案**：在 `schema.sql` 与 `database.rs` 同步增量建表（与 `session_ownership`、`session_archives`、`prompt_group_fragments` 同模式，现有 v37 数据根打开即生效，不做全库重写/备份）：
  ```sql
  CREATE TABLE IF NOT EXISTS external_direct_rooms (
    session_id TEXT PRIMARY KEY REFERENCES sessions(id) ON DELETE CASCADE,
    caller_id TEXT NOT NULL REFERENCES independent_callers(id),
    participant_id TEXT NOT NULL UNIQUE REFERENCES external_participants(id) ON DELETE CASCADE,
    created_at INTEGER NOT NULL
  );
  CREATE INDEX IF NOT EXISTS idx_external_direct_caller ON external_direct_rooms(caller_id);
  ```
- **房间结构**：
  - `sessions` 写入 `kind = 'group'`、`owner_member_id = NULL`、`reactions_enabled = 0`、`parallel_enabled = 0`、`title = coalesce(input.title, caller.name)`；`group_members` 为 `0` 行。
  - `external_participants` 写入 1 行：`source = '@caller'`、`member = caller_id`、`name = caller.name`、`can_read = 1`、`can_send = 1`、`can_delegate = 0`、`after_seq = 0`。
  - `external_direct_rooms` 绑定 `(session_id, caller_id, participant_id)`。
- **幂等入口 `caller.direct.open`（管理通道，仅桌面/本地 CLI，禁止已配对移动端调用）**：
  - 入参 `{ callerId, title? }`（`title` 仅在新建时生效）。
  - 校验 `callerId` 存在且未撤销（`revoked IS NULL`）。
  - 若该 `callerId` 已存在未归档且对应 `external_participants.revoked IS NULL` 的直聊房，直接返回该房间的完整摘要（`created: false`）；否则在同一事务中创建新直聊房并返回（`created: true`），广播 `session.list.changed`。
  - 若既有直聊房已被软归档（`session_archives` 中存在记录），允许为同一未撤销调用者开启新直聊房，旧归档房保持只读可追溯。
- **固定边界守卫**：
  - 对 `external_direct_rooms` 中的房间，拒绝 `group.member.add`、`group.member.remove`、`group.member.update`、`group.owner.transfer`、`group.update`、`group.participant.grant`、`group.participant.revoke`、`group.parent.set`、`group.child.create` 与 `participant delegate`（返回明确错误码 `direct_room_fixed_participants` 或既有权限拒绝）；允许 `group.send`、`participant read`、`participant post`、`session.rename`（改名统一走 `session.rename`）、`group.archive`、`group.restore`、`group.delete`。
  - `store::cross::decorate` 为直聊房写入 `"directExternal": true`、`"ownerRequired": false`、`"ownerKind": "none"` 与 `"directParticipant": { id, name, revokedAt, callerId }`；在 `rpc.rs` 响应汇总层（持有 `&Core`）为 `externalParticipants`、`directParticipant` 与 `availableCallers` 填充实时 `"online": core.is_caller_online(...)`，并对 `directExternal == true` 的会话跳过 `availableCallers` 拼装。
  - **移动端 `callerId` 全深度剥离**：更新 `rpc.rs::strip_internal` 递归移除所有对象中的 `"callerId"` 字段（`avatarSeed` 已在 `store/cross.rs` 中生成，不依赖 `filter_group_links`），确保无论是列表接口还是 `session.rename` 等单会话接口均不会向已配对移动端泄漏 `callerId`，同时保留 `id`、`name`、`online`、`revokedAt`。

### 2. 实时在线状态、流式 `participant listen` 接线与宿主层心跳
- **认证与连接模型（解决 `rpc.rs` 回包与 `PresenceGuard` 生命周期冲突）**：
  - 复用 `?chat=participant` 受限 WebSocket 通道与 `participant.hello` → `participant.invoke { action: "listen", input, proof }` 校验；连接验签通过后直接在当前 `rpc.rs` 异步请求任务内执行监听，禁止同一 `peer` 重复进入 `listen`。
  - `input` 允许字段：`cursor?: string`、`groupId?: string`、`group?: string`、`maxWaitMs?: u64`（可选；`0` 或省略表示持续流式推送，大于 `0` 表示单次阻塞等待至首批事件或超时返回）。
  - **流式推送（`maxWaitMs == 0` / 省略）**：
    - `rpc.rs` 将请求 `key`（JSON-RPC `id`）传入 `chat::independent::restricted(...)`，返回 `Result<Option<Value>, RpcError>`（`None` 表示该请求已在内部完成首包应答，外层 `rpc.rs` 不再重复回包）。
    - `independent::listen` 验签通过后：① 先注册 `(caller_id, peer)` 获取 RAII `PresenceGuard` 与该 `peer` 专属取消信号 `cancel: Arc<Notify>`；② 调用 `core.reply(peer, key, &listening_result, true).await` 先发出初始 JSON-RPC result `{"jsonrpc":"2.0","id":key,"result":{"listening":true,"callerId":...,"cursor":...,"online":true}}`；③ 随后在同一任务栈上持有 `PresenceGuard`，循环等待 `tokio::select!`（新事件唤醒 `waker.notified()` 或 `cancel.notified()`），每次查得新事件即通过 `core.send_text(peer, &notification_json, true)` 推送 `{"jsonrpc":"2.0","method":"participant.events","params":{"events":[...],"cursor":"..."}}`；④ 收到 `rpc.rs` 的 `Some("close")`、`caller.revoke` 或底层写通道关闭触发 `cancel` 时退出循环，函数返回、`PresenceGuard` drop 并立即切回离线。
  - **单次等待（`maxWaitMs > 0`）**：仍挂 `PresenceGuard`（确保阻塞等待期间同样短暂可见在线并在返回后自动 drop），在 `waker.notified()`、`cancel.notified()` 与 `sleep(maxWaitMs)` 之间 `tokio::select!`，收到首批事件或超时后直接返回 `Ok(Some(json!({"events":..., "cursor":..., "timedOut":...})))`，由 `rpc.rs` 常规回包并由客户端关闭连接。
  - **CLI 读循环（避免 `aliasagent.rs::request()` 丢通知）**：`participant.rs` 的 `listen` 独立实现单一 WebSocket 读循环：发送 `participant.hello` 完成握手后，发送 `id: 2` 的 `participant.invoke(action="listen")`，同一循环持续读取服务端帧，按 `id == 2` 处理初始响应/错误、按 `method == "participant.events"` 将每个事件批次以单行 JSON（NDJSON）输出到 stdout 并立即 `flush`；命令行仅通过显式开关（`--once`、`--wait-ms`、`--cursor`、`--group`、`--group-id`）传参，**绝不读 stdin**，杜绝无人值守挂起。
- **宿主层 WebSocket Ping/Pong 心跳（解决 worker 无 Ping/Pong 帧问题）**：
  - WebSocket 连接由宿主进程 `rust/core-host/src/bridge.rs` 的 `serve_socket` 持有；对 `participant == true` 连接在 `serve_socket` 内增加周期 `Message::Ping`（间隔 15s）与 Pong 追踪（连续 2 次未收到 Pong 或写帧失败即主动断开 WebSocket 并向 worker 发 `close` 帧）。`tokio-tungstenite` 客户端在读循环 `next()` 中自动回 Pong，零 JSON-RPC 噪音且崩溃断网可在 30s 内自动下线。
- **内存在线注册表与统一唤醒**：
  - `Core::caller_presence: Mutex<CallerPresence>` 维护 `peers: HashMap<String, HashMap<u64, Arc<Notify>>>`（`caller_id -> (peer_id -> cancel)`）与 `wakers: HashMap<String, Arc<Notify>>`。
  - `0 -> 1` 广播 `agent.event(type="caller.presence", online=true)`；`1 -> 0` 广播 `online=false`；走 `terminal_notification` 控制通道不丢弃；`Core::notify` 对已配对移动端剥离 `callerId`，保留 `{ online, participantIds, sessionIds }`。
  - `caller.revoke` 提交事务后主动触发该 `caller_id` 全部活跃监听 `peer` 的 `cancel` 并调用 `close(core, peer, 4003, "revoked")`。
  - 将 `core.wake_all_pending_callers()` / `core.wake_caller(caller_id)` 接入 **`participation::dispatch(core)`** 及直聊房/普通群 `@外部` 写入点，确保内部成员 `group_send(notifyParticipantId)`、`participant post(notifyParticipantId)`、直聊房消息、普通群 `@外部` 点名与委托终态触发器**全部**在毫秒级唤醒监听者。
- **调用者级单调游标**：
  - `participation_events.seq` 为全表 `INTEGER PRIMARY KEY AUTOINCREMENT`，调用者级游标格式为 `caller:<callerId>:<seq>`（不指定 `groupId`/`group` 时使用；若指定单群则兼容 `<participantId>:<seq>` 或 `caller:<callerId>:<seq>`）。
  - 查询严格限定在 `external_participants e` 中 `e.source='@caller' AND e.member=?caller_id AND e.revoked IS NULL` 且目标群未归档的记录，沿用 `kind='mention' AND e.can_read AND CAST(ref AS INTEGER) > e.after_seq` 或 `kind='result' AND e.can_send` 权限过滤；推送仅含无正文事件引用（`eventId`, `participantId`, `groupId`, `groupTitle`, `directExternal`, `event`, `ref`, `requestId`, `status`）。

### 3. `group.send` 直聊房、普通群 `@外部Agent` 分流与附件端到端链路
- **直聊房路径与图片/通用文件附件**：
  - `resources/files.rs` 的 `attachment.upload` 增加可选布尔参数 `allowAnyFile`（默认 `false`，保持原图上传行为 100% 不变）：当 `allowAnyFile == true` 时，仍校验非空、体积上限（20 MB）与目标路径位于 `core.root/attachments` 内；优先尝试 `probe(&data)` 识别图片，非图片文件以 `{ "kind": "file", "mediaType": mime_from_ext(safe), "name": safe, "size": data.len(), "path": path }` 保存并沿用相同的移动设备上传登记。
  - 在 `group.rs::send()` 中，若目标房间属于 `external_direct_rooms`：
    - 校验绑定 `external_participants` 未撤销（已撤销则返回 `external_caller_revoked: 此外部 Agent 已撤销，历史记录仍可只读查看`）。
    - 拒绝 `speaker`、`videos`、`freeTrial`、`external.is_some()`。
    - 允许纯文本、纯附件或文本+附件；每个附件路径校验其为 `core.root/attachments` 内的常规文件（无需强制图片 `probe`）。
    - `ledger::accept` 新增直聊跳过标志（`skip_projection_blocks: true`），对直聊房跳过 `model::projection::attachment_block`（0 内部成员无模型投影需求），正常落库 `messages(content, attachments)` 与 `send_receipts`，同一流程写入 `participation::mention(&conn, sid, &participant_id, user_seq)`、将 `send_receipts` / `group_tasks` 结算为 `completed`（`stop_reason = "external_direct"`，在 `send_receipts.result_json` 存入 `{"groupId":sid,"sessionId":sid,"status":"delivered","triggerSeq":user_seq}`）、立即调用 `core.wake_caller(&caller_id)`，返回 `{ groupId, sessionId, status: "delivered", triggerSeq, receipt }` —— **不启动 `Chain`，零模型调用**。
- **普通多人群 `@外部Agent` 路径（前置短路，避免误报错或误唤醒）**：
  - 仅在 `external.is_none()` 时解析 `external_mentions(text, &active_readable_callers)`（复用 `mentions` 的 `PUNCTUATION` 与最长前缀规则，仅匹配本群 `revoked IS NULL AND can_read = 1 AND source = '@caller'`）。
  - **关键执行顺序**：仅外部点名短路分支（`!external_mentioned.is_empty() && mentioned.is_empty() && speaker.is_none()`）**必须前置到 `group.rs:1564` 之前**（即在 `external_owner` 补塞唯一成员 / `recipient_required`、`!reactions` 的 `no_speaker` 与 `chain.revision` 校验之前）：落库后为每个命中的外部参与者写入 `participation::mention` + `core.wake_caller`，直接结单（`stop_reason = "external_only"`、`status: "delivered"`），**不启动 `Chain`，零内部模型回复**。
  - 混合点名（同时命中内部成员或指定了 `speaker`）：照常通过后续校验与 `ledger::accept`，落库后同步为命中的外部参与者写入 `participation::mention` + `core.wake_caller`，并照常启动内部 `Chain`。
- **幂等重放一致（`ledger::replay`）**：
  - `ledger::replay` 对 `kind == "group"` 优先读取 `receipt["result"]["status"]`（若为字符串则沿用如 `"delivered"`），无终态结果时才回退 `"started"`，保证同 `clientSendId` 重放与首次返回一致。

### 4. `participant read` 附件可见性与跨群内部工具隔离
- `cross::public_read`（`rust/core-host/src/native/chat/cross.rs`）增加 `include_attachments: bool` 参数：
  - **仅 `independent.rs`（`participant read`）传 `true`**：SQL 条件放宽为 `(m.content<>'' OR (m.attachments IS NOT NULL AND m.attachments<>'' AND m.attachments<>'[]'))`，解析 `m.attachments` 中的 `{"path":"..."}` 列表，为含附件的消息附加 `"attachments": [{ "path", "name", "mime", "size" }]`（文件已缺失时返回 `path`、`name` 与 `missing: true`，不中断分页）。
  - **`cross.rs`（跨群内部成员工具 `group_external_read`）严格传 `false`**：完全保留既有 `m.content<>''` 与无附件、无本机路径行为，严格遵守 `openspec/specs/cross-group-collaboration/spec.md` 边界。

### 5. `participant post` 实时未读态与桌面托盘气泡
- 在 `group.rs::independent_send` 的 `action == "post"` 分支中，取回 `ledger::accept` 写入的 `seq` 后：
  - 调用 `participation::dispatch(core)`（自动唤醒被点名的外部参与者）。
  - 调用 `core.notify_session_activity(sid, json!({ "busy": live_busy, "runningCount": live_running, "latestPublicSeq": seq, "completionNotice": { "kind": "external_message", "groupId": sid, "groupTitle": group_title, "senderName": caller_name, "dedupeKey": format!("external:{seq}"), "delegationRequestId": Value::Null } }))`。
  - 复用既有 `Core::notify` 的 `is_activity_notice` 分流：桌面端注入 `viewedInActiveDesktop`，已配对移动端剥离 `completionNotice` 仅保留 `latestPublicSeq`（自动点亮侧栏未读红点）。
- `shell/AliasAgent.Desktop/CoreDelegationWatcher.cs`：
  - `GroupCompletionNotice` 末尾增加可选 `string? SenderName = null`（与现有全部构造调用 100% 兼容），`GroupCompletionNoticeParser.TryParse` 读取 `senderName`。
  - `DelegationBalloonPolicy.EvaluateCompletion` 新增 `"external_message"` 分支：标题 `"{senderLabel}发来新消息"`（缺省 `"外部 Agent 发来新消息"`），正文 `"「{groupLabel}」有来自 {senderLabel} 的新消息。点击查看。"`，复用既有前台同群抑制、有界 256 `(groupId, dedupeKey)` 去重与点击跳转 `NavigateToGroupAsync`。

### 6. 前端交互、群时间线附件渲染与三视角分工
- **普通用户看到的**：
  - 侧栏与顶栏：桌面端为已登记且未撤销外部调用者提供一键打开/复用直聊房入口；直聊房条目、顶栏与普通群「外部参与者」卡片实时显示绿点「在线」/灰点「离线」与未读红点，监听 `caller.presence` 即时刷新。
  - 直聊房主界面：复用 `GroupView`，隐藏 `成员视图` 标签、`!owner` 警告条、`group-empty-members` 占位、`VideoPicker`、成员列表与反应开关；`GroupComposerBar` 对 `directExternal` 放开图片与通用文件附件选择（跳过 `solo` 与 `session.imageCapability` 限制），`model.ts` 直接放行文本/附件发送；`App.tsx` + `model.ts` + `GroupView.tsx` 为群时间线用户消息透传并渲染图片缩略图（经 `attachment.read`）与非图片文件芯片（显示文件名）；离线时仅轻量提示不阻断发送，撤销后只读。
  - 普通多人群输入框：保留既有 `<select data-testid="speaker-select" aria-label="请谁回复">`，同时在键入 `@` 或点击 `@` 触发器时展示 `@` 候选弹层，包含活跃内部成员与本群 `can_read` 应用外参与者（标明「应用外」及在线点）。
- **Agent 协作方式**：
  - 外部 Agent 通过 `aliasagent participant listen`（持续流或 `--once --wait-ms`）保持在线并即时接收所有已授权群与直聊房事件，再通过 `participant read` 读取正文与附件、通过 `participant post` 回复或主动发消息。
- **开发者查证位置**：
  - 直聊房真实记录经 `aliasagent call message.query`、`group.list`、`caller.list` 与 `core.ping { "activityCounts": true }`（核对 `gatewayAttempts` 增量为 0）取证；普通多人群照常用 `group.view` + `message.query` 核对内部成员上下文；桌面气泡与进程诊断经桌面壳标准错误流（`desktop.alert` 必须为 0）。

## Risks / Trade-offs

- **[Risk] 外部 Agent 进程异常崩溃未发送 Close 帧导致「假在线」** → Mitigation：宿主 `bridge.rs` 对 `?chat=participant` 连接执行周期 `Message::Ping`（15s）与 Pong 超时（连续 2 次无回包）主动断连并通知 worker 清理 `PresenceGuard`，30s 内自动切回离线。
- **[Risk] 同一调用者同时开启多个监听进程，单个退出误判离线** → Mitigation：`CallerPresence` 按 `peer_id` 集合计数，仅 `0 -> 1` 广播上线、`1 -> 0` 广播离线。
- **[Risk] 扩展 `public_read` 意外向跨群内部成员暴露目标群本机文件路径** → Mitigation：显式增加 `include_attachments: bool` 参数，仅 `participant read` 传 `true`，`group_external_read` 严格传 `false` 并补回归单测。
- **[Risk] `external_direct_rooms` 零内部成员触发既有群逻辑假设 `members.len() >= 1` 报错** → Mitigation：在核心固定边界守卫拦截不适用 RPC，前端对 `directExternal` 明确分支处理并隐藏内部成员/群主专属元素，以单元与组件测试覆盖全路径。

## Verification Strategy

- **离线单元、组件与协议回归（模拟/内存环境）**：
  - Rust Core & CLI：`external_direct_rooms` 增量建表与固定边界（含 `group.update`/`group.parent.set` 拒绝、`session.rename` 允许）、`caller.direct.open` 幂等与归档后重开、直聊房文本+图片+通用文件零模型唤醒与同 `clientSendId` 重放、普通群仅 `@外部` 短路（含 `reactions_enabled=false`、`external_owner=true`）vs 混合 `@` 双生效、`participant listen` 首包应答与流式推送/超时/多连接引用计数/断连下线/`caller.revoke` 踢线、`bridge.rs` participant Ping/Pong 超时断连、`caller.presence` 与 `strip_internal`（`session.rename` + `group.list`）对移动端剥离 `callerId`、`participant read` 纯附件与元数据且 `group_external_read` 严禁返回附件路径、`participant post` `completionNotice(external_message)`、CLI `participant listen` 读循环/参数（无 stdin）与 `--help`/`guide external-agent`。
  - C# 桌面壳（`shell/test/AliasAgent.Desktop.Tests/`）：`external_message` 解析、后台与切群弹出、前台同群抑制、去重、无正文、零 `desktop.alert`。
  - Web 前端（Vitest）：直聊房零成员渲染/图片与文件附件气泡/发送、`Participants` 在线点、`GroupComposerBar` 保留 `speaker-select` 并新增 `@` 外部候选、`App.tsx` `caller.presence` 实时刷新与未读红点。
- **本机唯一开发版实路径与真实窗口验收（真实进程 + `%USERPROFILE%\.aliasagent-dev` + 只读实窗截图）**：
  1. 原地构建并启动唯一开发版 `E:/Projects/AliasAgent/shell/dist/AliasAgent.Desktop.exe`，全程监控 `desktop.alert`（必须为 0）。
  2. 通过管理 CLI 调用 `caller.direct.open` 打开开发版已登记调用者的直聊房，启动真实 `aliasagent participant listen` 进程，核对 `caller.list` 与实窗绿点「在线」；经 `attachment.upload(allowAnyFile=true)` + `group.send` 发送带附件消息，核对监听进程即时收到 `mention`、`core.ping(activityCounts=true)` 显示 `gatewayAttempts` 增量为 0、`message.query` 与 `participant read` 均含正文与附件元数据；外部调用者经 `participant post` 回复并验证实窗实时渲染与切群/后台桌面气泡日志；退出监听进程核对切回「离线」，采集只读实窗截图。
  3. 在真实普通多人群中发送仅 `@<外部调用者名>` 消息，通过 `group.view` 与 `message.query` 核对原群无内部模型回复、监听进程即时收到事件，保留全部真实测试会话。
- **限制说明**：实体手机真机验收未经用户本次明确确认，不列为放行前提；移动端字段剥离（`callerId`、`completionNotice`）由核心协议单测验证。
