## Why

隔离安卓验收中，成员只返回正文，核心为同一次发言发起了至少 153 次模型请求，直到用户取消。群反应轮数限制管的是新启动的成员轮，无法结束一次成员轮内部的纠正循环。[复现记录](../2026-12-19-add-android-mobile-client/acceptance.md#群聊模型交卷的已知问题)

## What Changes

- **BREAKING** 将内置网关与外部 Codex 的普通成员、群主自动交卷纠正限制为每个逻辑步骤最多四次。下一次仍缺少有效交卷时结束该步骤的自动请求，显示已暂停及原因。
- 对同类和交替出现的漏交卷、非法交卷使用同一预算。正常执行工具、有效的结构化发言、沉默和用户取消保留各自语义。
- 提供点名到具体成员的状态、次数和手动重试或结束操作，两端共享结果。重试重开一次交卷机会，保留原触发、已完成成员和公开历史。

## Capabilities

### New Capabilities

### Modified Capabilities

- `agent-group-chat`：规范步骤级预算、停止和恢复，以及群主和普通成员的可见结果。
- `external-harness-agent`：将原生 turn、MCP 回错及取消纳入同一预算。
- `user-documentation`：说明暂停、恢复和已执行工具的影响。

## Impact

涉及网关 Agent、外部 runner 和桥、群调度与步骤结果、两端共用的群聊操作及文档。`streamline-chat-workspace` 负责通用反馈布局，本修复在现有群界面即可独立交付。已配对设备沿用当前权限。
