## Why

用户看到同一成员连续两条已回复、一次失败和底部红字。开发版记录显示该请求已有两次公开交付，随后后台命令完成通知触发独立请求，网关 HTTP 400，界面把通知失败归为未回复。工具的权限拒绝和已纠正参数错误也反复显示为红色失败。

## What Changes

- 在同一成员、同一请求的后续原生工具轮中及时交付已就绪的命令通知。只对未交付的通知触发独立回报。
- 区分工具尝试、公开交付和通知回报。保留失败的原始证据、私有详情和真正需要处理的失败，避免重复警告。明确认领授权和 confirm 附言规则。

## Capabilities

### Modified Capabilities

- `agent-runtime` 运行中命令通知的交付时点和去重。
- `agent-group-chat` 工具活动和结尾状态的归属、合并与可追溯性。

- `model-gateway` 区分私有网关的脱敏诊断与旧接口反馈。

## Impact

Rust 群调度和模型上下文、Web 群总视图与活动行。沿用 CLI 的 group.task.get、message.query 和 context.usage.list 分开核对。没有授权的真实重测不作为本轮任务。
