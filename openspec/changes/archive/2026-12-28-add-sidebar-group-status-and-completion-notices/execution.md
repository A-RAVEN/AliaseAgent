# 阶段 L2 执行与验收记录（`add-sidebar-group-status-and-completion-notices`）

## 1. 实施与自查摘要

- **Rust 核心状态聚合与瞬态事件（2.1）**：
  - `rust/core-host/src/native/store/sessions.rs`：`session.list`（同步兼容 `group.list`）以 2 条单次批量聚合 SQL（零 N+1）返回 `busy`、`runningCount`、`latestPublicSeq`、`needsAttention`、`attentionKey`（按 `group_tasks` `MAX(rowid)` 判定最新一笔是否为 `failed`）。
  - `rust/core-host/src/native/workspace.rs`：`Window` 增加 `active_session_id`；`workspace.attach` 专门分支兼容空 `{}`（保留既有 `active_session_id`）与 `{ activeSessionId: string | null }` 更新，拒绝未知键。
  - `rust/core-host/src/native/{mod.rs,chat.rs,chat/ledger.rs,chat/group.rs,chat/work.rs}`：
    - 严格仅对顶级会话（`parent_session_id IS NULL`）广播无正文瞬态 `session.activity`，且加入 `terminal_notification` 控制通道防背压丢弃；
    - 释放 `busy`/`db` 锁后再发通知；覆盖 `ledger::accept`、`ledger::store_reply`、`work::notify` 全部 3 条公开消息写路径及 `Turn::begin`/`Turn::finish` 并行计数更新；
    - `group.rs::settle` 读取实时 `core.is_busy`/`running`（不提前硬写 `busy=false`），以 `had_public_reply || final_text.is_some() || group_task_evidence` 覆盖纯附件公开回复，`delegationRequestId` 严格仅在命中 `delegations.source='@caller'` 时填充，`clientSendId` 为空时 `dedupeKey` 回退 `request_id`；
    - `work.rs` `action == "complete"` 跳过幂等空重放与 `automatic_work`，广播 `work_completed`；
    - `notify_checked` 按连接区分：对 `peer.device.is_some()` 配对手机剥离 `data.completionNotice`（compact 与非 compact 均生效），仅对非配对桌面端计算 `viewedInActiveDesktop`。
- **Web 侧栏状态模型与视觉辨识度（2.2）**：
  - 新增 `web/src/components/sidebarStatus.ts`：按 `coreChatStorageScope` 隔离持久化 `readSeq` 与 `dismissedAttention`；首次升级基线化历史 `latestPublicSeq` 与历史 `attentionKey`（零历史假未读与旧失败刷屏），新建群从 `0` 计未读，后续新失败凭新 `attentionKey` 重亮；优先级 `working > attention > unread > idle`，折叠父群自动上卷隐藏子群最高优先级状态。
  - `web/src/protocol.ts`：仅补充 `Session` 5 个可选只读状态字段，完全不改 RPC `[code] message` 错误格式。
  - `web/src/App.tsx`：在 `onEvent` 过滤前消费 `session.activity` O(1) 更新侧栏（不触发非选中群 `loadGroup`）；`reloadSessions` 合并时保留更高 `latestPublicSeq`；`workspace.attach` 先发空 `{}` 兼容旧核心再同步 `{ activeSessionId }`；后台标签页暂不消退，回到前台时自动消退。
  - `web/src/components/SessionList.tsx`：严守 36px 行高与 `tokens.test.ts` 间距白名单，标题右侧、`.session-action` 左侧渲染 `data-testid="session-status-indicator"`（`idle` 不渲染多余 DOM），未读/关注行标题提亮 `text-fg font-medium`。
- **Desktop Shell 通用群完成托盘气泡与文档（2.3）**：
  - 扩展 `shell/AliasAgent.Desktop/{CoreDelegationWatcher.cs,ShellApplication.cs}`：`GroupCompletionNoticeParser` 解析 `session.activity` `completionNotice`；`DelegationBalloonPolicy.EvaluateCompletion` 无条件跳过非空 `delegationRequestId`（与 L1 严格零竞态去重）、按 `(groupId, dedupeKey)` 有界去重、在 `isWindowForeground && viewedInActiveDesktop` 时抑制（前台查看其他群照常提示）、同群 `work_completed` 3 秒短冷却（终态 `group_completed`/`group_failed` 不抑制），直走 `PresentBalloon` 零误触 `desktop.alert` 并复用点击气泡直达目标群链路。
  - 同步更新 `Docs/user-guide/{desktop-shell.md,group-chat.md}`（保留全部 `CoreHealthDocumentationTests` 守卫字符串）。

## 2. 确定性测试与不变量核对（3.1 & 3.2）

- **Rust 6-crate 全量 `cargo test --workspace`**：`544 passed, 0 failed, 0 warnings`（`aliasagent` CLI `30/30`、`aliasagent-core` `499/499`——含 `work_completion_and_all_three_public_message_paths_emit_session_activity`、`task_cli` `1/1`、`audio-*`/`music-*` `14/14`）。
- **Desktop Shell `dotnet test shell/AliasAgent.Desktop.sln`**：`223 passed, 0 failed`（含 `BackgroundTrayAndDelegationTests` 12 项——含 `OversizedNonNoticeFrameIsSafelyDrainedWithoutDisconnectingAndSubsequentNoticeStillParses` 与 `CoreHealthDocumentationTests` 4/4）。
- **Web `tsc --noEmit && npm run build && npm test`**：`70 test files, 776 passed, 0 failed`（含 `sidebarStatus.test.ts`、`SessionList.test.tsx`、`App.workspace.test.tsx` 与 `tokens.test.ts` 全绿）。
- **不变量核对**：`rust/core-host/src/compaction_plan.rs`、`rust/core-host/src/native/store/database.rs` 零改动；`web/src/protocol.ts` 仅增补 `Session` 可选字段、错误格式零改动。

## 3. 唯一开发版真实路径验收（4.1）

- **构建制品**：原地执行 `scripts/start_development.ps1 -BuildOnly` 构建唯一开发版 `E:/Projects/AliasAgent/shell/dist/AliasAgent.Desktop.exe`，数据根 `%USERPROFILE%/.aliasagent-dev`，`DesktopMonitor` 实时监控 stderr（`L2_LOG_ALERTS=0 MONITOR_ALERTS=0`），所有原群聊天完整保留。
- **验收群与定位**：
  - Group A：`35b62b01-0583-4233-8ee8-f99463ae3ba7`（`阶段L1·后台托盘实测群`）
  - Group B：`deb0e56d-6142-477e-9473-70ee8d3063a6`（`阶段L2·侧栏未读与气泡实测群B`，群主 `def3cbc7-2ef0-4bef-a9b6-889b0ddf8baf`，普通 `group.send` 轮次 `clientSendId: 69f0af0c-ad6c-4569-bd3e-7e47bb78ec4b`，`triggerSeq: 4961`，模型实答 `侧栏状态与完成气泡已就绪`，`seq: 4962`）。
- **实测结果**：
  - 实窗停留 Group A（`workspace.show`）期间，向 Group B 发起真实网关提问，`task wait` 退出 `0`（`status: completed`）；
  - `session.list` 返回 Group B：`latestPublicSeq: 4962, busy: false, runningCount: 0, needsAttention: false, attentionKey: null`；
  - `desktop-shell.log` 记录 `19:46:36.028 [shell] 收到群完成通知：kind=group_completed group=deb0e56d-6142-477e-9473-70ee8d3063a6 dedupe=send:69f0af0c-ad6c-4569-bd3e-7e47bb78ec4b:completed viewed=False`（因前台在看 Group A，触发托盘气泡且零 `desktop.alert`）；
  - 实窗双截图（Windows PowerShell 5.1 `scripts/capture_windows_release_window.ps1`）：
    - `build/history-review/stage-l2-unread.png`（`147,407` 字节）：主区停留 Group A，左侧列表 Group B 提亮标题并显示蓝色未读点，其余全部历史群无假未读/旧失败红点；
    - `build/history-review/stage-l2-cleared.png`（`142,752` 字节）：经 `workspace.show` 切至 Group B 后主区展示真实回复，左侧列表 Group B 未读点已消退；
  - 原群 `group.view`（`snapshot.attemptId: 11afa1ec-edcf-44c1-b011-f8c0f70d8557`）与 `message.query`（`publicOnly: true` 2 条、`privateMemberId` 0 条）核对一致；
  - `core.shutdown` 礼停后核实 `AFTER_L2_PROCS=0 PORT_16706=0`。
- **验收边界说明**：Windows 系统「专注助手/勿扰模式」下 `NotifyIcon.ShowBalloonTip` 系统气泡弹层无法经非交互只读窗口截图直接拍摄，由 xUnit 策略测试 + `desktop-shell.log` 真实 `收到群完成通知 ... viewed=False` 日志与双张实窗侧栏截图共同证明。

## 4. 独立交付复审（4.2）

- 独立复审子 Agent `bd62c293-187f-46fd-918b-261f73742a60`（`Stage L2 Independent Post-Reviewer`）首轮复审未发现任何生产代码缺陷，指出 Task `3.1` 尚缺两项确定性单测（`work.rs` `work_completed` / 3 条公开消息写路径与 C# >64 KiB 超大帧排空不断连）；补齐两项单测及 `App.tsx` 依赖数组整理后交回 `bd62c293` 复核，复审者独立执行了全部 Rust/C#/Web 受影响测试、核对 `desktop-shell.log` 与双截图及不变量，出具明确结论：**`VERDICT: PASS`**。

