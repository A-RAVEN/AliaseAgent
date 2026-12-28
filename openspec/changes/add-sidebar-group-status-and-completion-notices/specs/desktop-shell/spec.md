## ADDED Requirements

### Requirement: 普通群聊对话与正式任务完成右下角气泡提示（承接 L1 通知与点击直达链路）

桌面壳 SHALL 复用 L1 建立的本机 WebSocket 事件监听与点击托盘气泡直达目标群链路，消费来自所托管核心的 `session.activity` 中携带的 `completionNotice`（覆盖普通群对话完成 `group_completed`、群执行失败 `group_failed` 与正式群任务完成 `work_completed`）：

1. **精准前台免打扰**：当主窗口处于隐藏托盘、非系统前台焦点，或虽在前台但正在查看**其他群**（`viewedInActiveDesktop == false`）时，SHALL 在右下角弹出简洁中文气泡提示，点击气泡直接唤起主窗口并切到该群；当主窗口处于系统前台焦点且正在查看**同一个群**（`viewedInActiveDesktop == true`）时 SHALL 抑制气泡避免打扰。
2. **与 L1 外部委托通知严格去重与零误告警**：若该完成事件已归属 L1 `@caller` 外部委托（`delegationRequestId` 已由 `delegation.notice` 覆盖），桌面壳 MUST 跳过重复提示（绝不连弹两条）；同一群连续高频 `work_completed` 事件 SHALL 经短冷却节流（但群链终态不被前序任务冷却抑制）；所有群完成提示均直走托盘气泡，MUST NOT 触发 `desktop.alert` 异常告警。

#### Scenario: 主窗口在看 A 群或缩在托盘时，B 群完成对话弹出右下角气泡且点击直达 B 群

- **WHEN** 桌面壳窗口隐藏在托盘或前台正停留在 A 群，B 群完成一轮普通群聊回复
- **THEN** 桌面壳在右下角弹出「群聊回复已完成 · B 群」气泡（零 `desktop.alert`、不抢焦点）；用户点击该气泡后窗口激活并直接切换到 B 群

#### Scenario: 前台正看同一群或属于 L1 外部委托时不重复弹窗

- **WHEN** 主窗口位于前台且正停留在 B 群时 B 群完成回复，或某外部 `@caller` 委托完成同时触发 `delegation.notice` 与 `session.activity`
- **THEN** 前台同群场景抑制气泡；外部委托场景仅弹出一次 L1 委托完成气泡而不连弹两条
