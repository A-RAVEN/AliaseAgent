## MODIFIED Requirements

### Requirement: 独立调用者支持统一长连接监听与实时在线状态广播
系统 SHALL 在受限参与者通道（`?chat=participant`）提供 `participant listen` 动作，复用既有本机调用者身份与 challenge-response 凭据校验（不得引入新的登录弹窗或交互式授权），支持按调用者级单调游标（`caller:<callerId>:<seq>`）监听该调用者全部未撤销且未归档授权房间的新事件（亦支持按单个 `groupId` / `group` 过滤），并支持流式持续监听与单次阻塞等待（`maxWaitMs`）两种模式。核心 SHALL 在内存中按 `(callerId, scope)`（全局无过滤 `None` vs 单群 `Some(participantId)`）实时追踪活跃监听连接与调用者在线状态，默认硬拒作用域冲突的重复监听（见新增冲突防抢答条款），仅允许**不同显式单群**的监听连接并存或经显式 `takeover: true` 原子接管；当调用者活跃连接总数发生 `0 -> 1`（上线）或 `1 -> 0`（离线）切换时，通过控制通道向桌面端与已配对移动端广播无正文瞬态事件 `caller.presence`（已配对移动端须剥离 `callerId`，保留 `online` 与可见 `participantIds`/`sessionIds`）。

#### Scenario: 外部调用者启动统一监听后即时上线并毫秒级接收跨群事件
- **WHEN** 已登记的独立调用者通过 `?chat=participant` 完成 `participant.hello` 与 `participant.invoke(action="listen")` 验签并进入持续监听，随后其已授权的直聊房或群写入新的 `participation_events`
- **THEN** 核心将该调用者标记为在线并广播 `caller.presence(online=true)`，同时在同一 WebSocket 连接上即时推送包含 `groupId`、`groupTitle`、`directExternal`、`event`、`ref` 与更新后调用者级 `cursor` 的无正文事件批次，无需轮询重连

#### Scenario: 同一调用者不同单群多连接并存、全部断开或被撤销时准确切回离线
- **WHEN** 同一调用者先针对两个不同授权群分别建立两条活跃单群监听连接（`groupId=g1` 与 `groupId=g2`），断开其中一条后再断开最后一条，或在监听中由管理员执行 `caller.revoke`
- **THEN** 两条不同单群连接不冲突且并存；断开首条连接时在线状态保持 `online=true`；最后一条连接断开或执行 `caller.revoke` 主动断连时，核心立即将在线状态切为 `online=false` 并广播 `caller.presence(online=false)`

#### Scenario: 单次阻塞等待模式在有事件或超时后干净返回
- **WHEN** 独立调用者携带正整数 `maxWaitMs` 调用 `participant listen`
- **THEN** 若窗口内产生新事件则立即返回 `{ events, cursor, timedOut: false }` 并结束连接；若超时仍无新事件则返回 `{ events: [], cursor, timedOut: true }` 并结束连接

## ADDED Requirements

### Requirement: 按工作区确定性绑定专属外部调用者（`caller.ensure`）

核心 SHALL 提供仅限本机桌面与管理 CLI 调用的 RPC `caller.ensure`（不入 `check_mobile` 白名单，配对移动端调用返回 `-32601`），按规范化本机绝对目录幂等获取或创建该工作区专属的独立外部调用者：
1. 输入仅接受必填 `workspace`（本机存在的绝对目录）与可选 `name`（修剪后非空且无控制字符，纯空白拒绝）；目录不存在或非绝对目录时确定性拒绝；
2. 若 `caller_workspace_bindings` 中已存在该规范化工作区（Windows 大小写不敏感）且关联调用者未撤销，MUST 幂等返回既有 `{callerId, name, workspace, created: false, policy}`（忽略新传 `name`，不覆写管理员已调整的 `policy`）；
3. 若尚无有效绑定（或旧绑定调用者已撤销），在同一事务内先写入 `independent_callers`、`caller_workspace_bindings` 与初始策略 `allowedWorkspaces = [canonical_workspace]`（`canCreateGroup=false`、`canArchiveOwnGroup=false`、`maxActiveGroups=20`、`allowedTemplates=[]`，不得额外提权），再在提交前生成本机凭据绑定（失败即回滚，不残留孤儿凭据）；未传 `name` 时基于目录名（含盘符根回退与碰撞去重后缀）自动生成唯一可读名称；
4. `caller.list` 每项 SHALL 返回可选 `boundWorkspace` 字段以呈现工作区归属。

#### Scenario: 同一工作区幂等复用专属调用者，不同工作区自动隔离为独立调用者

- **WHEN** 依次对目录 `RepoA` 调用两次 `caller.ensure`，再对目录 `RepoB` 调用 `caller.ensure`，最后经配对移动端调用 `caller.ensure`
- **THEN** `RepoA` 两次调用返回同一个 `callerId`（首次 `created: true`、第二次 `created: false`，策略 `allowedWorkspaces` 含 `RepoA`）；`RepoB` 返回另一个不同的 `callerId`（`created: true`，策略 `allowedWorkspaces` 含 `RepoB`）；移动端调用返回 `-32601`

### Requirement: 核心层强制校验外部调用者工作区范围（授权与运行时双拦）

当某外部调用者的 `caller_group_policies.allowed_workspaces_json` 非空时，核心 SHALL 在**群授权（`group.participant.grant`）**与**全部运行时参与入口（`participant read` / `post` / `delegate` / `receipt` / `events` / `listen`）**强制校验目标群归属：
1. 在运行时入口（`access()`）中 MUST 先校验调用者有效性与目标群既有的参与授权（未授权探测他人群继续返回统一 `DENIED`，严禁泄露群存在性或工作区路径），仅在确认已持有该群参与授权后再执行工作区范围校验；
2. 仅当目标群属于该调用者本人的 1 对 1 直聊房（`external_direct_rooms` 同时匹配 `session_id` 与 `caller_id`）时显式放行；
3. 其余群 MUST 绑定工作区，对 `sessions.workspace` 与 `group_workspaces.source_root` 采用「磁盘存在时 `canonical_dir`（消除 8.3 短路径/符号链接）、已回收不存在时词法规范化」后按路径段精确比对（禁止 `Repo2` 绕过 `Repo` 前缀），任一命中 `allowedWorkspaces` 即放行（支持活跃及已回收 `git_worktree` 子群），否则确定性拒绝并返回 `caller_workspace_mismatch`；
4. 事后收紧策略或变更群工作区后，跨群事件查询（`query_caller_events`）MUST 在循环翻页中跳过失配群事件，确保连续 ≥ 100 条失配群事件不会饿死后续合法群事件；
5. 既有 `allowedWorkspaces == []` 的通用旧调用者保持原有行为不变。

#### Scenario: 绑定 RepoA 的外部调用者被服务端硬拒绝接入或操作 RepoB 的群，且未授权探测不泄露路径

- **WHEN** 调用者 `CallerA` 的 `allowedWorkspaces` 为 `[RepoA]`，尝试将其 `group.participant.grant` 加入工作区为 `RepoB`（含前缀相似 `RepoA2`）的群、未获授权直接调用 `participant read` 探测 `RepoB` 群、以及对其已加入的群变更工作区至 `RepoB` 后调用 `participant post` / `delegate` / `read`
- **THEN** `group.participant.grant` 与变更工作区后的运行时调用均被确定性拒绝并返回 `caller_workspace_mismatch`；未获授权探测 `RepoB` 群仍返回统一 `DENIED` 不泄露路径；对 `RepoA`、已回收的 `RepoA` worktree 子群以及 `CallerA` 自身直聊房的合法访问均正常放行

### Requirement: 同一外部调用者并发监听冲突硬拒与显式 `--takeover` 接管

核心监听注册表（`register_caller_listener`）SHALL 按 `(callerId, scope)`（全局无过滤 `None` vs 单群 `Some(participantId)`）检测活跃连接冲突：
1. 若同一 `callerId` 下新监听连接与已有活跃连接作用域冲突（任一方为全局监听，或双方监听同一 `participantId`），且新连接未显式传入 `takeover: true`（`takeover` 仅接受布尔或 `null`，非布尔报错 `-32602`），系统 MUST 确定性拒绝并返回 `caller_listener_conflict`，绝不让多个进程共用同一 `callerId` 同时抢答直聊房或 `@提及`；
2. 同一 WebSocket 连接不得自踢；当不同连接显式传入 `takeover: true` 时，核心 MUST 在同一把锁内原子移除冲突旧连接的监听项与 `by_peer` 索引、插入新连接、并以关闭码 `4008`（`"taken_over"`）关闭旧连接，且在线状态保持 `online: true` 不产生假离线抖动（旧连接退出清理不得误踢新连接）；
3. 同一 `callerId` 下监听两个**不同**显式 `--group-id` 群的连接不构成冲突，可并发在线。

#### Scenario: 同 callerId 重复全局监听被硬拒，带 `--takeover` 接管后旧连接断开且新连接保持在线

- **WHEN** 进程 1 以 `CallerA` 建立全局 `participant listen` 后，进程 2 以同一 `CallerA` 不带 `takeover` 发起全局或单群 `listen`，随后进程 2 带 `takeover: true` 重试
- **THEN** 进程 2 首次请求被确定性拒绝（`caller_listener_conflict`）且进程 1 不受影响；进程 2 带 `takeover: true` 重试后成功接管，进程 1 连接收到 `4008` 关闭帧断开，`CallerA` 全程保持在线不闪烁，后续事件仅送达进程 2
