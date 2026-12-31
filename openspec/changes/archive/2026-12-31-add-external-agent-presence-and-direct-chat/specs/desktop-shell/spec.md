## ADDED Requirements

### Requirement: 外部 Agent 主动发消息触发桌面端无正文气泡提醒与点击直达
桌面壳（`CoreDelegationWatcher.cs`）SHALL 扩展 `GroupCompletionNoticeParser` 与 `DelegationBalloonPolicy.EvaluateCompletion` 以支持 `session.activity` 中 `completionNotice.kind == "external_message"`（附带可选 `senderName`）：
- 仅在桌面主窗口不在前台，或桌面主窗口在前台但当前正在查看其他会话（`viewedInActiveDesktop == false`）时弹出右下角托盘气泡；窗口在前台且正查看同一目标房间时静默抑制。
- 气泡标题与正文仅使用发送者名称与房间标题，严禁包含消息正文、文件路径、秘密或工具输出。
- 复用按 `(groupId, dedupeKey)` 的有界去重（上限 256），不因任何业务事件触发 `desktop.alert`。
- 用户点击气泡时，复用既有热窗口跳转逻辑（`workspace.show` 定位到目标 `groupId`）并将窗口带到前台。

#### Scenario: 外部 Agent 主动发消息且用户未在看该房间时弹出气泡并点击直达
- **WHEN** 桌面壳收到 `session.activity` 中的 `completionNotice(kind="external_message", groupId="dm-1", groupTitle="Antigravity", senderName="Antigravity", dedupeKey="external:42", viewedInActiveDesktop=false)`，且窗口在后台或前台正查看其他群
- **THEN** 托盘策略生成仅含发送者与房间名称的提醒气泡；用户点击该气泡后主窗口恢复前台并跳转至 `dm-1`；重复收到同一 `(groupId, dedupeKey)` 不重复弹窗

#### Scenario: 桌面窗口在前台且正查看同一房间时静默抑制
- **WHEN** 桌面主窗口处于前台且收到 `completionNotice(kind="external_message", viewedInActiveDesktop=true)`
- **THEN** 托盘策略返回空（不弹出气泡），且不记录或上报 `desktop.alert`
