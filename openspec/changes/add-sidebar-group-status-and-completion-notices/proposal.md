## Why

用户在 2026-12-28 提出两项紧贴日常多群并行的体验痛点：① 当前左侧会话/群聊列表（`SessionList`）只显示标题与树形缩进，既看不出哪个群里有 Agent 正在工作，也看不出后台群工作完成后是否产生了新消息或异常卡住，多群切换全靠逐个点进去盲查；② 当群里普通对话轮次结束或群内任务完成时，若窗口在后台或用户正在看别的群，也希望在右下角弹出轻量提示并可点击直达对应群。本变更作为阶段 L2，在阶段 L1（后台托盘与外部委托通知）基础上补齐侧栏全局状态辨识度与通用群完成右下角提示。

## What Changes

- **核心轻量会话状态摘要与实时活动广播（`agent-group-chat`）**：
  - `session.list` 为每个顶级会话/群附带向后兼容的只读状态摘要字段（`busy`、`runningCount`、`latestPublicSeq`、`needsAttention`、`attentionKey`），经单次聚合查询计算（零 N+1 开销，零数据库 schema 变更）；
  - 核心仅针对顶级会话/群广播无正文、不落 `messages` 表的瞬态 `session.activity` 事件，实时同步忙碌态与并行成员数变化、最新公开序号、终态关注标记，以及普通群对话完成/失败与正式 `group_work` 完成的右下角提示元数据（仅向本机非配对连接附带 `completionNotice`，配对移动端按连接剥离，并纳入 `terminal` 防背压丢弃）。
- **左侧会话/群聊列表状态辨识度与子群状态聚合（`web-management-ui`）**：
  - `web/src/App.tsx` 在未选中的会话/群事件到达时 `O(1)` 更新内存状态表（不触发非选中群的整群 RPC 重拉），并以按数据根隔离的持久化已读水位与已确认关注键（`aliasagent:session-read:<scope>`，首次升级自动基线化既有历史会话防假未读与旧失败刷屏，之后新建的群从 `0` 起计，新失败凭新 `attentionKey` 立即重亮）精确区分状态；
  - `web/src/components/SessionList.tsx` 严守既有 36px 虚拟滚动行高与 `tokens.test.ts` 间距令牌约束，展示清晰优先级状态标识（**工作中**动态指示 > **需关注/异常**醒目提示 > **未读新消息/刚完成**提示点，含 `aria-label`/`title` 语义且不与悬停菜单重叠）；父群折叠时自动上卷汇总隐藏子群的状态。
- **普通群对话完成/失败与正式任务完成右下角气泡提示（`desktop-shell`，承接 L1 串行实施）**：
  - 复用 L1 的 `CoreDelegationWatcher`（`compactEvents: true` + 安全排空超大非通知帧）与点击气泡直达目标群链路，支持群对话轮次完成/失败与正式 `group_work` 完成弹出右下角气泡；
  - 仅在真正匹配 `delegations WHERE source='@caller'` 时写入 `delegationRequestId` 与 L1 严格去重（绝不误抑制普通群任务）、带按群短节流防刷屏、**当主窗口处于前台且正在查看该目标群时自动抑制**（窗口隐藏/非前台、或前台正在看**其他群**时照常提醒），且绝不暴露消息正文或误触发 `desktop.alert`。

## Capabilities

### New Capabilities
- 无（沿用既有 3 份主规格扩展；与 L1 共享 `desktop-shell` 能力与桌面壳文件，按 **L1 → L2** 严格串行实施与归档）。

### Modified Capabilities
- `agent-group-chat`: 为 `session.list` 增补只读运行/最新公开序号/需关注状态与 `attentionKey` 字段，并定义无正文瞬态 `session.activity` 广播契约。
- `web-management-ui`: 为左侧 `SessionList` 增加「工作中 / 需关注 / 未读新消息」状态辨识度、升级防假未读基线、按 `attentionKey` 消退与重亮、以及折叠子群状态上卷聚合。
- `desktop-shell`: 复用 L1 托盘气泡与点击切群链路，支持普通群对话轮次完成/失败与正式 `group_work` 完成右下角提示，含同群前台抑制与 L1 委托去重。

## Impact

- **核心（Rust）**：`rust/core-host/src/native/{mod.rs,workspace.rs,store/sessions.rs,chat.rs,chat/ledger.rs,chat/group.rs,chat/work.rs}`（零触碰 `compaction_plan.rs`、`database.rs`、`methods.json` 不破坏旧客户端）。
- **Web 前端**：新增 `web/src/components/sidebarStatus.ts` 与单测；修改 `web/src/protocol.ts`（仅补充可选只读类型字段，不改错误抛错格式）、`web/src/App.tsx`、`web/src/components/SessionList.tsx`、`web/src/components/SessionList.test.tsx`。
- **桌面壳（C#）**：在 L1 归档后的 `shell/AliasAgent.Desktop/{CoreDelegationWatcher.cs,ShellApplication.cs}` 及对应 xUnit 单测扩展通用群完成通知、活跃群前台抑制与去重节流。
- **文档**：`Docs/user-guide/{desktop-shell.md,group-chat.md}`、`Docs/RoadMap.md`、`TODO.md`、`Docs/Regression/`。
