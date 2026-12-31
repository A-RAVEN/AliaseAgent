## ADDED Requirements

### Requirement: 独立调用者支持统一长连接监听与实时在线状态广播
系统 SHALL 在受限参与者通道（`?chat=participant`）提供 `participant listen` 动作，复用既有本机调用者身份与 challenge-response 凭据校验（不得引入新的登录弹窗或交互式授权），支持按调用者级单调游标（`caller:<callerId>:<seq>`）监听该调用者全部未撤销且未归档授权房间的新事件（亦支持按单个 `groupId` / `group` 过滤），并支持流式持续监听与单次阻塞等待（`maxWaitMs`）两种模式。核心 SHALL 在内存中按活跃监听连接实时追踪调用者在线状态，并在调用者状态发生 `0 -> 1`（上线）或 `1 -> 0`（离线）切换时，通过控制通道向桌面端与已配对移动端广播无正文瞬态事件 `caller.presence`（已配对移动端须剥离 `callerId`，保留 `online` 与可见 `participantIds`/`sessionIds`）。

#### Scenario: 外部调用者启动统一监听后即时上线并毫秒级接收跨群事件
- **WHEN** 已登记的独立调用者通过 `?chat=participant` 完成 `participant.hello` 与 `participant.invoke(action="listen")` 验签并进入持续监听，随后其已授权的直聊房或群写入新的 `participation_events`
- **THEN** 核心将该调用者标记为在线并广播 `caller.presence(online=true)`，同时在同一 WebSocket 连接上即时推送包含 `groupId`、`groupTitle`、`directExternal`、`event`、`ref` 与更新后调用者级 `cursor` 的无正文事件批次，无需轮询重连

#### Scenario: 同一调用者多连接并存、全部断开或被撤销时准确切回离线
- **WHEN** 同一调用者先建立两条活跃监听连接，断开其中一条后再断开最后一条，或在监听中由管理员执行 `caller.revoke`
- **THEN** 断开首条连接时在线状态保持 `online=true`；最后一条连接断开或执行 `caller.revoke` 主动断连时，核心立即将在线状态切为 `online=false` 并广播 `caller.presence(online=false)`

#### Scenario: 单次阻塞等待模式在有事件或超时后干净返回
- **WHEN** 独立调用者携带正整数 `maxWaitMs` 调用 `participant listen`
- **THEN** 若窗口内产生新事件则立即返回 `{ events, cursor, timedOut: false }` 并结束连接；若超时仍无新事件则返回 `{ events: [], cursor, timedOut: true }` 并结束连接

### Requirement: 零内部成员 1 对 1 外部直聊房
系统 SHALL 支持为用户与单个已登记且未撤销的独立调用者建立零内部成员的 1 对 1 外部直聊房（`external_direct` 房间，复用 `sessions` 与 `external_participants`，`0` 个内部 `group_members`、`owner_member_id` 为空，绑定唯一 `@caller` 外部参与者且固定权限 `read=true, send=true, delegate=false`）。管理通道（仅本机桌面与 CLI）提供幂等 `caller.direct.open` 方法获取或创建活跃直聊房；未获用户打开前，受限通道不得自行创建直聊房。用户在直聊房发送文本或图片/通用文件附件消息时，系统 SHALL 直接落库、自动写入 `participation_events(kind='mention')` 并即时唤醒监听中的外部调用者，且不得启动内部群链或调用任何模型。直聊房固定参与者与结构边界，拒绝 `group.member.add`、`group.member.remove`、`group.member.update`、`group.owner.transfer`、`group.update`、`group.participant.grant`、`group.participant.revoke`、`group.parent.set`、`group.child.create` 与 `participant delegate`（改名统一经 `session.rename`）；绑定调用者被撤销后，直聊房自动转为只读并完整保留历史记录；向已配对移动端返回任意包含直聊房或外部参与者的响应时须全深度剥离 `callerId`。

#### Scenario: 幂等打开直聊房并在用户发消息时零模型调用唤醒外部调用者
- **WHEN** 用户或本地 CLI 对未撤销调用者连续两次调用 `caller.direct.open`，随后用户在返回的直聊房发送文本或图片/文件附件消息
- **THEN** 两次 `caller.direct.open` 返回同一活跃直聊房（首次 `created=true`、次次 `created=false`）；发送消息直接落库并自动写入对应外部参与者的 `mention` 事件且即时唤醒其监听连接，不启动内部群链或模型请求

#### Scenario: 直聊房固定参与者边界与调用者撤销后只读保护
- **WHEN** 尝试对直聊房调用 `group.member.add`、`group.participant.grant`、`group.participant.revoke` 或 `participant delegate`，或管理员执行 `caller.revoke` 后再向该直聊房发送消息
- **THEN** 核心拒绝上述破坏直聊边界或向已撤销调用者写入的请求并返回明确错误；调用者撤销后，该直聊房历史消息仍可完整读取

### Requirement: 独立调用者 `participant read` 支持纯附件公开消息与只读附件元数据
系统 SHALL 仅在独立调用者 `participant read` 路径中保留用户发送的纯附件无正文公开消息（`content` 为空但 `attachments` 非空），并在返回的消息对象中附带只读附件元数据列表（`path`、`name`、`mime`、`size`，缺失文件时标记 `missing: true` 而非中断读取），同时继续遵守 `can_read` 与 `after_seq` 权限边界；跨群内部成员工具 `group_external_read` SHALL 保持既有隔离约束，不得返回附件元数据或目标群本机文件路径。

#### Scenario: 读取包含图片或文件附件的用户消息
- **WHEN** 用户在直聊房或授权群发送仅含附件（无正文）或正文加附件的消息，具 `can_read` 权限的独立调用者执行 `participant read`
- **THEN** 返回的 `messages` 包含该条消息，且 `attachments` 数组包含可读的附件路径、文件名、MIME 与字节大小元数据

### Requirement: 独立调用者 `participant post` 主动发言触发无正文桌面完成通知
当独立调用者通过 `participant post` 向直聊房或普通群发布公开消息时，核心 SHALL 在消息落库并广播 `user.message` 后，同步广播携带 `latestPublicSeq` 与无正文 `completionNotice`（`kind = "external_message"`，含 `groupId`、`groupTitle`、`senderName`、`dedupeKey = "external:<seq>"`、`delegationRequestId = null`）的 `session.activity` 控制事件；桌面端自动注入 `viewedInActiveDesktop`，已配对移动端剥离 `completionNotice` 仅保留 `latestPublicSeq` 以更新未读态。

#### Scenario: 外部调用者主动发消息更新未读并通知桌面端
- **WHEN** 独立调用者通过 `participant post` 向活跃直聊房或群发送消息
- **THEN** 桌面端与已配对移动端实时收到 `user.message` 与 `session.activity(latestPublicSeq)`；桌面端额外收到不含正文与路径的 `completionNotice(kind="external_message")`，已配对移动端不接收 `completionNotice`
