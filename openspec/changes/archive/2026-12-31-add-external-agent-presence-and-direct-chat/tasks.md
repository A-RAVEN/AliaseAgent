## 1. 数据模型、宿主心跳与核心在线态注册表

- [x] 1.1 在 `rust/core-host/src/native/store/schema.sql` 与 `rust/core-host/src/native/store/database.rs` 同步增量建表 `external_direct_rooms`（兼容既有 v37 数据根，无破坏性迁移、不改历史消息）
- [x] 1.2 在 `rust/core-host/src/bridge.rs`（`serve_socket`）为 `participant == true` 连接增加周期 `Message::Ping`（15s）与 Pong 超时（连续 2 次无回包）主动断连并通知 worker 关闭；在 `rust/core-host/src/native/mod.rs` 与 `rust/core-host/src/native/rpc.rs` 实现内存 `CallerPresence`（活跃监听连接 `peer_id -> cancel` 引用计数、按 `caller_id` 唤醒的 `Notify`、断连与 `caller.revoke` 清理）、`caller.presence` 桌面/移动端分流广播，以及 `rpc::strip_internal` 递归剥离全部 `callerId`

## 2. 受限通道统一监听、直聊房、附件与普通群 `@外部` 双向唤醒

- [x] 2.1 在 `rust/core-host/src/native/rpc.rs` 与 `rust/core-host/src/native/chat/independent.rs` 实现 `participant listen`（复用既有 `participant.hello` + challenge-response 验签，支持调用者级单调游标 `caller:<callerId>:<seq>`、可选 `groupId`/`group` 过滤、单 `peer` 防重入；流式模式先通过 `core.reply` 返回初始 `listening: true` result 并在同任务栈持有 `PresenceGuard` 持续推送 `participant.events` 通知；`maxWaitMs > 0` 单次阻塞等待模式返回单个 result），并将 `core.wake_caller` 接入 `participation::dispatch(core)` 覆盖全部 `@caller` 事件写入点
- [x] 2.2 实现管理 RPC `caller.direct.open`（仅本机桌面与 CLI，幂等获取或创建 0 内部成员直聊房，已归档后可新建）与 `caller.list` 扩展字段（`online`、`directGroupId`），在 `rust/core-host/src/native/rpc.rs` 注册路由与离线帮助目录，并在 `store/cross.rs` / `rpc.rs` 填充 `directExternal`、`ownerRequired=false`、`directParticipant`、所有外部参与者的实时 `online` 字段（对直聊房跳过 `availableCallers`）
- [x] 2.3 为直聊房增加固定边界守卫（拒绝 `group.member.add`/`group.member.remove`/`group.member.update`/`group.owner.transfer`/`group.update`/`group.participant.grant`/`group.participant.revoke`/`group.parent.set`/`group.child.create`/`participant delegate`，允许 `session.rename`/归档/恢复/删除）与已撤销调用者只读保护
- [x] 2.4 在 `rust/core-host/src/native/resources/files.rs` 为 `attachment.upload` 增加可选 `allowAnyFile` 支持（校验大小与 `attachments` 目录安全边界，保留图片 `probe` 并支持通用文件）；在 `rust/core-host/src/native/chat/ledger.rs` 与 `group.rs` 实现：① 直聊房 `group.send` 零内部成员路径（支持文本与图片/通用文件附件、跳过模型图片块投影、落库并自动写入 `participation_events(kind='mention')` + 立即唤醒、直接结单 `status="delivered"` 不启动 `Chain`）；② 普通多人群 `external_mentions` 解析（仅 `external.is_none()`，将仅外部点名短路前置到 `external_owner`/`!reactions`/`chain.revision` 校验之前，零内部模型回复；混合点名双边生效）；③ `ledger::replay` 优先保留 `result.status` 终态；④ `participant post` 写后广播无正文 `session.activity`（`completionNotice.kind = "external_message"`，含 `senderName`）
- [x] 2.5 在 `rust/core-host/src/native/chat/cross.rs` 为 `public_read` 增加 `include_attachments: bool` 参数：仅 `independent.rs`（`participant read`）传 `true` 以保留纯附件公开消息并返回只读 `attachments` 元数据（`path`、`name`、`mime`、`size` / 缺失时 `missing: true`）；`cross.rs`（`group_external_read`）严格传 `false` 保持跨群无附件无路径边界

## 3. 纯 CLI、桌面壳气泡与 Web 前端

- [x] 3.1 在 `rust/core-host/src/bin/aliasagent/participant.rs`、`usage.txt` 与 `external_guide.rs` 新增 `aliasagent participant listen`（独立 WebSocket 读循环同时处理 `id: 2` 首包应答与 `participant.events` 通知，绝不读 stdin，默认持续 NDJSON 流式 flush，支持 `--once`、`--wait-ms`、`--cursor`、`--group`、`--group-id`），更新 `--help` 与 `aliasagent guide external-agent` 可复制提示词（纯 CLI，零 `mcp-server` 引用）
- [x] 3.2 在 `shell/AliasAgent.Desktop/CoreDelegationWatcher.cs` 扩展 `GroupCompletionNotice`（末尾可选 `string? SenderName = null`）、`GroupCompletionNoticeParser` 与 `DelegationBalloonPolicy.EvaluateCompletion`，支持 `kind = "external_message"` 无正文右下角气泡、前台同群抑制、有界去重与点击 `workspace.show` 直达目标房间
- [x] 3.3 更新 `web/src/App.tsx`、`web/src/group/GroupView.tsx`、`web/src/group/GroupComposerBar.tsx`、`web/src/group/Participants.tsx` 与 `web/src/group/model.ts`：监听 `caller.presence` 实时刷新绿/灰在线点；提供已登记外部调用者一键打开直聊房入口；直聊房隐藏 `成员视图` 标签、`!owner` 警告条、`group-empty-members` 占位、`VideoPicker`、内部成员与反应控件，放开图片与通用文件附件选择（绕过 `solo` / `session.imageCapability`）并在群时间线渲染用户图片缩略图与非图片文件芯片（离线轻量提示、撤销后只读）；普通群保留 `speaker-select` 并新增 `@` 候选弹层纳入本群 `can_read` 外部参与者

## 4. 离线单元、组件与协议回归测试

- [x] 4.1 补齐并运行 Rust Core & CLI 测试（`RUSTFLAGS=-D warnings cargo test --workspace`）：覆盖 `external_direct_rooms` 增量建表与固定边界（含 `group.update`/`group.parent.set` 拒绝与 `session.rename` 允许）、`caller.direct.open` 幂等与归档后重开、直聊房文本/图片/通用文件零模型唤醒与同 `clientSendId` 重放、普通群仅 `@外部` 短路（含 `reactions_enabled=false` 与 `external_owner=true`）vs 混合 `@` 双生效、`participant listen` 首包应答与流式推送/超时/多连接引用计数/断连下线/`caller.revoke` 踢线、`bridge.rs` participant Ping/Pong 超时断连、`caller.presence` 与移动端 `session.rename`/`group.list` 全深度剥离 `callerId`、`participant read` 纯附件与元数据且 `group_external_read` 不返回附件路径、`participant post` `completionNotice(external_message)`、CLI `participant listen` 读循环/参数（无 stdin）与 `--help`/`guide external-agent`
- [x] 4.2 补齐并运行桌面壳测试（`dotnet test shell/test/AliasAgent.Desktop.Tests`）：覆盖 `external_message` 解析、后台与切群弹出、前台同群静默抑制、重复键去重、零正文泄漏与零 `desktop.alert`
- [x] 4.3 补齐并运行 Web 前端测试（`npm test` + `npm run build`）：覆盖直聊房零成员渲染/图片与文件附件气泡/发送、`Participants` 在线点、`GroupComposerBar` 保留 `speaker-select` 与 `@` 外部参与者候选弹层、`App.tsx` `caller.presence` 实时切换与未读红点
- [x] 4.4 更新 `Docs/Regression/core.md`、`Docs/Regression/ui.md`、`Docs/USER_GUIDE.md`（实际用户指南位置 `Docs/user-guide/external-dev-workflow.md`），运行 `python scripts/sync_regression_cases.py`、`python scripts/sync_regression_cases.py --check` 与 `python scripts/check_native_sources.py`

## 5. 本机唯一开发版实路径与真实窗口验收（独立于离线测试）

- [x] 5.1 核对开发版进程与端口释放，原地构建并启动唯一开发版 `E:/Projects/AliasAgent/shell/dist/AliasAgent.Desktop.exe`（开发根 `%USERPROFILE%/.aliasagent-dev`，严禁副本与切换数据根），持续读取标准错误流监控 `desktop.alert`（预期为 0）
- [x] 5.2 **真实验收 A（在线态与 1 对 1 直聊房全链路）**：通过管理 CLI 对开发版已登记调用者调用 `caller.direct.open` 打开直聊房；启动真实 `aliasagent participant listen` 进程，核对 `caller.list` 与真实桌面窗口显示「在线」绿点；先调 `attachment.upload(allowAnyFile=true)` 上传开发根内附件，再经 `group.send` 向直聊房发送文本+附件消息，核对监听进程即时收到 `mention` 事件、`core.ping { "activityCounts": true }` 的 `gatewayAttempts` 增量为 0、`message.query` 与 `participant read` 均返回正文与附件元数据；外部调用者经 `participant post` 回复并验证实窗消息与附件渲染及切群/后台桌面气泡日志；退出监听进程并核对实窗与 `caller.list` 切回「离线」；采集只读实窗截图
- [x] 5.3 **真实验收 B（普通多人群仅 `@外部Agent` 短路唤醒）**：在真实普通多人群中发送仅 `@<外部调用者名>` 消息，通过 `group.view` 与 `message.query` 核对原群真实上下文零内部模型回复、监听进程即时收到 `mention` 事件，并保留全部真实测试会话供用户审阅（禁止删除或清理聊天）
- [x] 5.4 关闭本组测试进程并核对开发端口释放（不触碰日常正式版）；说明未包含实体手机真机的范围限制（移动端字段剥离由 4.1 协议单测覆盖）

## 6. 独立复审与归档

- [x] 6.1 启动未参与实施的独立子 Agent 对源码改动、测试结果、原群真实上下文与实窗截图执行逐项复审，核实并修复全部阻断问题后交其复核通过
- [x] 6.2 确认全部门禁与回归同步通过后，归档本 change 并同步 `openspec/specs/`、`Docs/RoadMap.md` 与 `TODO.md`
