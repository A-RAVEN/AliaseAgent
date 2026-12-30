## ADDED Requirements

### Requirement: 群聊过程行实时展示活跃成员纠正次数与耗时并提供本机跳过出口

Web 群聊界面 SHALL 订阅 `group.step.progress` 并为存在活跃 `runningSteps` 的发送合成 `hasProcess = true`（确保无工具调用或纯文本交卷纠正循环时 `GroupProcessRow` 正常挂载，无 `clientSendId` 或跨页活跃步亦有可见状态入口），在 `GroupProcessRow` 中以非嵌套兄弟按钮布局实时展示活跃成员步的纠正次数与耗时（仅活跃步期间启 1 秒防回拨计时器，空闲/卸载立即清理），本机视图（`!remote && step.canSkip`）提供防重入「跳过该成员」按钮，配对移动端隐藏该按钮；展开详情按并发成员分别展示请求次数、纠正次数、耗时、脱敏原因与各自本机跳过入口；默认聊天视图放行 `reasonCode = "user_skipped"` 且 `GroupCorrectionNotice` 与过程行优先将其渲染为简洁的「已由用户跳过」（绝不误判为错误纠正暂停，不暴露内部协议码，严守 `tokens.test.ts` 标准间距与零裸色守卫）。

#### Scenario: 界面无工具调用时亦实时显示纠正/耗时并允许本机单点跳过

- **WHEN** 群成员运行中收到 `group.step.progress`（`correctionsUsed = 2`、耗时 ≥ 10s，尚无工具卡片），本机用户点击「跳过该成员」
- **THEN** 过程行正常挂载并实时展示「自动纠正第 2 次」与已耗时，点击后仅发送一次 `group.step.skip` 且按钮防重入禁用，完成后默认聊天视图与过程行均清晰显示「已由用户跳过」而不展示故障框或模态框；配对移动端不渲染跳过按钮。
