## Why

当前外部 Agent（如 Antigravity、Codex、Claude Code）通过纯 CLI 接入 AliasAgent 时，缺少统一的在线状态与双向即时对话能力：用户无法直观看到外部 Agent 是否正在监听、在普通群里 `@外部Agent` 会误触发内部模型或根本不被识别，也不能在不拉入内部模型的情况下与单个外部 Agent 直接聊天和互发消息。

## What Changes

- **外部 Agent 统一监听与实时在线状态（复用既有本机绑定，零弹窗登录）**
  - 在受限参与者通道（`?chat=participant`）新增 `participant listen` 动作与纯 CLI 子命令 `aliasagent participant listen`，复用既有 `ALIASAGENT_CALLER` 与本机 challenge-response 凭据校验，无需新增登录流程或弹窗。
  - 支持**调用者级统一监听**（覆盖该调用者全部已授权群与直聊房的单调递增游标 `caller:<callerId>:<seq>`），同时支持流式持续监听（NDJSON 实时推送）和单次阻塞等待（`--once` / `maxWaitMs`），并兼容按单个 `groupId` / `group` 过滤。
  - 核心在内存中按活跃监听连接实时维护调用者在线状态（`0 -> 1` 上线、`1 -> 0` 离线，连接断开或 `caller.revoke` 时立即下线），通过无正文瞬态事件 `caller.presence` 实时同步至桌面端与已配对移动端（移动端剥离 `callerId`），在侧栏、聊天顶栏与外部参与者列表中显示绿色「在线」/灰色「离线」指示。
- **零内部成员 1 对 1 外部直聊房与普通群 `@外部Agent` 双向唤醒**
  - 新增零内部成员外部直聊房（`external_direct` 房间，复用 `sessions` 与 `external_participants`，`0` 个内部 `group_members`、`owner_member_id = NULL`，绑定单个已登记且未撤销的 `@caller`，默认权限 `read=true, send=true, delegate=false`），支持文本与附件（图片/文件）发送，桌面端与已配对移动端均可收发；用户发出的每条消息直接落库并自动写入 `participation_events(kind='mention')`、立即唤醒监听中的外部 Agent，不触发任何内部模型或计费。
  - 提供极简桌面入口（已登记外部调用者一键打开/复用直聊房）与等价管理 CLI RPC `caller.direct.open`（按调用者幂等获取或创建活跃直聊房），`caller.list` 同步返回实时 `online` 与 `directGroupId`。
  - 在普通多人群中，识别用户消息正文中的 `@<外部参与者名>`（匹配本群未撤销且 `can_read=1` 的 `@caller` 外部参与者），写入 `participation_events(kind='mention')` 并即时唤醒监听者；当一条用户消息**仅点名外部参与者、未点名任何内部成员且未指定 `speaker`** 时，消息正常落库并唤醒外部 Agent，不启动内部群链与模型回复。群聊输入框 `@` 候选列表同步包含本群 `can_read` 外部参与者及其在线状态。
  - 扩展 `participant read`（`cross::public_read`），不再跳过“仅附件无正文”的公开消息，并随消息返回只读附件元数据（路径、文件名、MIME、大小），便于外部 Agent 读取用户在直聊房或群中发送的图片/文件。
- **外部 Agent 主动发消息的桌面提醒与未读态**
  - 当外部 Agent 通过 `participant post` 向直聊房或普通群主动发消息时，消息实时落库并推送至桌面端与已配对移动端，更新侧栏未读态，并复用现有无正文 `session.activity` 的 `completionNotice`（新增 `kind = "external_message"`，仅含群名与发送者名，不含正文与路径，仅推送桌面端）触发右下角托盘气泡；仅当桌面主窗口不在前台或当前正在查看其他会话时弹出，点击气泡直接跳转至对应直聊房或群。
- **纯 CLI 与外部提示词同步（不引入 `mcp-server`）**
  - 更新 `aliasagent --help`、可复制外部 Agent 提示词（`external_guide.rs`）与 `Docs/Regression/` 回归手册，补充 `participant listen` 与直聊房用法。

### 用户视角变化（遵守产品第一原则）

- **用户要完成的事**：在桌面端或手机端直接和正在运行的外部 Agent 对话（像普通 1 对 1 聊天一样发文字和附件），或在多人群里直接 `@外部Agent` 叫它发言，并在外部 Agent 主动回复时及时收到桌面提醒。
- **默认看到的结果**：
  - 外部 Agent 启动监听后，其在直聊房顶栏、侧栏和群外部参与者栏实时显示「在线」绿点；退出后自动变「离线」。
  - 打开直聊房发消息后立即入账，不会多出一堆内部机器人或模型扣费；外部 Agent 回复直接出现在同一聊天流里；窗口在后台或看别的群时收到右下角气泡，点击直达。
  - 在多人群里只 `@外部Agent` 时不会惊动内部成员回复。
- **省掉的操作**：无需用户手动登录或扫码，无需手工建一个挂着假内部成员的空群，外部 Agent 也无需按群分别开 N 个轮询进程。
- **真实依赖与验收前提**：本机唯一开发版桌面壳、配套核心、纯 CLI 与本地已登记外部调用者（Windows 本机凭据绑定，零弹窗）；移动端字段剥离与兼容通过核心协议与单测/契约测试验证（实体手机真机未经用户确认不列为放行前提）。

## Capabilities

### New Capabilities
- 无（全部能力作为增量扩展落入既有四个规格域，不新增冗余规格目录）。

### Modified Capabilities
- `independent-agent-access`: 新增受限通道 `participant listen`（调用者级统一监听与流式/单次等待、实时在线状态追踪与 `caller.presence` 瞬态广播）、零内部成员 1 对 1 外部直聊房（`caller.direct.open` 与固定参与者边界）、`participant read` 附件消息可见性，以及 `participant post` 触发无正文 `external_message` 桌面通知。
- `agent-group-chat`: 普通多人群支持识别用户正文中的 `@<外部参与者名>` 并在仅点名外部参与者时跳过内部模型群链；前端群视图与侧栏支持直聊房零内部成员模式、在线/离线状态展示、已登记外部调用者一键发起直聊，以及 `@` 自动补全包含活跃外部参与者。
- `agent-management-cli`: 新增 `aliasagent participant listen` 纯 CLI 监听子命令、`caller.direct.open` 管理 RPC 帮助与 `caller.list` 在线状态字段，并同步外部 Agent 提示词模板。
- `desktop-shell`: 扩展 `CoreDelegationWatcher.cs` 的 `GroupCompletionNoticeParser` 与 `DelegationBalloonPolicy.EvaluateCompletion`，支持 `kind = "external_message"` 的无正文右下角托盘气泡与点击直达目标房间。

## Impact

- **Core / DB (`rust/core-host/src/`)**：
  - `bridge.rs`：为 `?chat=participant` 长连接增加周期 WebSocket Ping/Pong 心跳与 Pong 超时断连。
  - `native/store/schema.sql`、`native/store/database.rs`：增量新增 `external_direct_rooms` 表（兼容 v37 既有数据根，无破坏性迁移、不改历史数据）。
  - `native/mod.rs`、`native/rpc.rs`：新增内存 `caller_presence` 注册表与唤醒 `Notify`、流式 `listen` 应答与连接关闭清理、`caller.presence` 桌面/移动端分流广播、`strip_internal` 递归剥离 `callerId`、`caller.direct.open` 路由。
  - `native/resources/files.rs`、`native/chat/ledger.rs`、`native/chat/independent.rs`、`native/chat/participation.rs`、`native/chat/cross.rs`、`native/chat/group.rs`、`native/store/cross.rs`、`native/store/sessions.rs`：实现 `participant listen`、直聊房创建/发送（含图片与通用文件附件）/固定边界守卫、普通群外部 `@` 点名解析与仅外部点名短路、`participant read` 附件元数据（不影响 `group_external_read`）、`participant post` 通知。
- **CLI (`rust/core-host/src/bin/aliasagent/`)**：`participant.rs`、`usage.txt`、`external_guide.rs`、`tests.rs`。
- **Web 前端 (`web/src/`)**：`App.tsx`、`group/GroupView.tsx`、`group/GroupComposerBar.tsx`、`group/Participants.tsx`、`group/model.ts` 及对应组件单测（含直聊房附件选择与群时间线用户附件渲染）。
- **桌面壳 (`shell/AliasAgent.Desktop/`)**：`CoreDelegationWatcher.cs` 及 `shell/test/AliasAgent.Desktop.Tests/` 单测。
- **文档与回归手册**：`Docs/Regression/core.md`、`Docs/Regression/ui.md`、`Docs/USER_GUIDE.md`（同步运行 `scripts/sync_regression_cases.py`）。
