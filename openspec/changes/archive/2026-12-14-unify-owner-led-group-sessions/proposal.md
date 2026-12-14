## Why

同一用户从独自讨论转到多人协作时，当前需要另建群，原成员的上下文与工作记录留在旧会话。无群主群又允许多人发布同一工作，[授权实验](../2026-12-14-enforce-group-task-authorization/field-report.md)已经观察到重复开工。

## What Changes

- **BREAKING** 所有顶层聊天统一为群。选一个模板即可开聊，唯一成员自动成为群主。邀请第二人或退回一人都保留原会话 ID 和留任成员的上下文。
- **BREAKING** 可运行的群必须恰有一名有效群主。创建时原子写入首位成员和群主，支持转让，禁止清空群主或直接移除群主。旧空群和缺少明确群主的旧多人群保留历史，补齐群主后恢复派工。
- **BREAKING** 仅当前群主可发布工作或采纳提议。原单聊入口也执行群授权和结清规则。唯一成员直接响应用户，发布与自领分步骤进行，无需用户再发一条消息。
- 按原 ID 迁移消息、成员身份、外部线程、私有摘要、附件、工作区和发送回执。邀请时明确共享范围，新增成员默认从加入后开始接收公开消息。
- 保留旧单聊 CLI 的单成员兼容入口，补齐创建、转让、修复及续查命令。同步桌面、移动端和文档。

## Capabilities

### New Capabilities

- `unified-group-sessions`：统一顶层会话、原地增减成员、单成员调度和加入前历史隔离。

### Modified Capabilities

- `agent-group-chat`：群主生命周期、群主管理界面、主持与工作权限。
- `session-persistence`：旧库迁移、成员身份、群主约束和数据回退。
- `agent-management-cli`：原子建群、旧入口兼容及可归因失败。
- `web-core-shim`：群创建参数和历史会话兼容路由。
- `web-chat-screen`：单成员界面沿用模板快捷切换，操作对象是唯一成员。
- `mobile-remote-access`：配对手机遵循同样的群主转让规则。
- `user-documentation`：统一群模型、转让、升级和授权说明。

## Impact

涉及 Rust 核心、SQLite、CLI 和 RPC、网关与外部运行器、Web 和 Android 共享界面。依赖 [enforce-group-task-authorization](../2026-12-14-enforce-group-task-authorization/proposal.md) 的授权和结清契约。此项对应[路线图阶段 7](../../../../Docs/RoadMap.md)的第一步。父子群、跨群访问、异步唤醒和旧子运行模型的替换另行设计。
