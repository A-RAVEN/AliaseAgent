## MODIFIED Requirements

### Requirement: 左侧会话与群聊列表展示实时工作态、未读与需关注标识

左侧会话侧栏（`SessionList`）SHALL 在保持既有虚拟滚动行高（桌面 36px / 触控 48px）与设计令牌规范的前提下，按优先级展示每个会话与群的实时状态标识（`working` > `attention` > `unread` > `idle`）：

1. **工作中状态（`working`）**：当会话/群有 Agent 正在执行（`busy=true` 或 `runningCount>0`）时，行内 SHALL 显示**清晰可辨的旋转指示器 + 紧凑可见文字胶囊**（如「运行中」，`runningCount > 1` 时显示「N 运行中」），不得仅以不起眼的 `8×8px` 呼吸点表示；在 `@media (prefers-reduced-motion: reduce)` 下暂停旋转动画但保留可见胶囊；悬停提示仍可见完整当前运行状态，无需点进群即可一眼确认后台进展。
2. **需关注状态（`attention`）与重亮语义**：当群出现失败或待处理异常（`needsAttention=true`）且其 `attentionKey` 未被用户查看确认时，以醒目告警态标识区别于普通未读；用户打开该群查看后记住已确认的 `attentionKey`（跨重拉保持消退），后续若发生新的失败产生新 `attentionKey`（即使未产出新公开消息）SHALL 立即重新点亮。
3. **未读新消息提示（`unread`）与升级基线保护**：按数据根作用域持久化各会话已读公开序号水位与已确认关注键；首次升级初始化基线时 SHALL 将当前既有历史会话的 `latestPublicSeq` 与历史 `attentionKey` 默认基线化（防止历史群集体出现假未读或旧失败刷屏），此后新建的会话/群或已有会话在未选中/窗口不可见期间产出新公开消息（`latestPublicSeq > readSeq`）时显示未读标识并提亮标题，用户切入该会话且页面可见后自动消退。
4. **折叠子群状态上卷聚合**：当父群折叠隐藏了子群时，父群行 SHALL 按 `working > attention > unread > idle` 合并展示隐藏子群的最高优先级状态，防止子群进展被折叠掩盖。
5. **非选中群零重拉实时更新**：前端收到非当前选中会话的 `session.activity` 时 SHALL 直接更新侧栏状态表，MUST NOT 触发该非选中群的完整消息重拉。

#### Scenario: 后台群开始工作、产出新回复并被用户查看的全链路状态变化

- **WHEN** 用户停留在 A 群，B 群开始执行回复并随后完成产出新的公开消息，用户最后点击切换到 B 群
- **THEN** B 群在左侧列表先实时显示 `working` 态的旋转指示器与可见文字胶囊（不撑高 36px 行高），完成后切换为 `unread` 标识与提亮标题（期间不触发 B 群整群消息重拉）；用户点进 B 群后 `unread` 立即消退

#### Scenario: 首次升级不刷屏历史假未读且新失败与折叠子群均正确呈现

- **WHEN** 已有多个历史群（含历史失败群）首次加载侧栏，随后某群发生一次未产生新公开消息的新失败，且另一折叠父群下的子群进入 `working`
- **THEN** 既有历史群初次加载全部处于 `idle`（无假未读或旧失败刷屏）；新失败群凭新 `attentionKey` 立即显示 `attention`；折叠状态的父群行立即聚合显示子群的 `working` 旋转指示器与可见胶囊
