## MODIFIED Requirements

### Requirement: 后台 job 完成通知触发 Agent 轮

通知 SHALL 仅投递给对应群的原成员，按作业标识去重。通知 MUST NOT 代替任务认领或恢复失效权限。公开回报 SHALL 服从群发言顺序。

后台 job 的完成通知（`background-jobs`「job 完成通知」）SHALL 作为刺激触发 Agent 反应：Agent **空闲**时 SHALL 触发新一轮，让 Agent 读 job 结果并主动回报（无需用户先发消息）；Agent **在跑**时 SHALL 把通知排队/在轮边界注入（下一轮看到），MUST NOT 打断在途工具轮。通知与用户消息 SHALL 吸收式按序处理（不丢、不拒绝用户发送，台账 #28）。通知触发的轮 SHALL 受预算/收敛约束（防「通知→轮→又起 job→又通知」无限循环），预算配置或有出处，MUST NOT 写魔数。通知 SHALL 以运行时通知署名进入上下文（区别于 agent 正文）。

#### Scenario: 空闲时通知触发主动回报
- **WHEN** Agent 已空闲（等用户说话），一个后台 job 结束
- **THEN** SHALL 触发新一轮，Agent 读结果并主动发出回报（如「build 完了，exit 0…」），无需用户先发消息

#### Scenario: 在跑时通知排队不打断
- **WHEN** Agent 正在跑一轮，一个后台 job 结束
- **THEN** 通知 SHALL 排队/在轮边界注入，MUST NOT 打断在途工具轮；Agent 下一轮看到通知

#### Scenario: 通知与用户消息吸收排序
- **WHEN** job 完成通知与用户消息几乎同时到达
- **THEN** 两者 SHALL 都被处理、按序吸收，用户消息 SHALL NOT 被拒绝

#### Scenario: 通知触发轮防循环
- **WHEN** 通知触发的轮又起了一个后台 job
- **THEN** 后续通知触发的轮 SHALL 受预算/收敛约束，不无限循环

#### Scenario: 运行中的原生执行在下一个工具结果之后收到通知
- **WHEN** 同一成员的同一请求已收到作业终态，且仍有新的原生工具续轮
- **THEN** 系统 SHALL 将已就绪的通知按序置于工具结果之后，已成功交付的通知不再额外发起回报请求。未交付或之后新到的作业独立处理

#### Scenario: 回报因请求格式被拒

- **WHEN** 私有网关返回 400 或 422 且具备已知拒绝特征
- **THEN** 成员诊断 SHALL 保留 HTTP 状态和安全分类，不输出响应原文。未知结构不得猜测拒绝字段，群总视图只显示步骤摘要。
