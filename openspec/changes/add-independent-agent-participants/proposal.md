## Why

用户在根群里应能分清「我说的」和「Codex 说的」。应用外已在运行的 Agent 取得该群授权后，就能用自己的身份读写、委托和收取回执，无需建父群、启动第二个 Agent 或每次指定署名。

## What Changes

- 在群的外部参与者区选择已登记的独立调用者，确认来源、群和权限。将授权绑定到调用者的 CLI 环境，后续发言由核心署名。支持查看、撤销和重新授权。失效时停止并说明原因。
- 根群沿用现有成员面板、外部署名、授权起点、发言顺序、委托与点名。消息、引用、历史和模型输入均能区分外部作者、用户及本群成员。
- 复用[前置 change](../archive/2026-12-20-improve-cross-group-participation/proposal.md)的事件。外部调用者通过 CLI 等待事件或断线后补读，按权限另取正文。无需登记回调网址。应用不负责启动外部进程。
- 保持用户本人 CLI 入口和应用托管的 Codex 成员行为。独立调用者首版作为参与者，委托由目标群主处理，不接管群主、执行者或管理者身份。

## Capabilities

### New Capabilities

- `independent-agent-access` 应用外调用者的绑定、群授权、真实署名、撤销和离线补读。

### Modified Capabilities

- `cross-group-collaboration` 支持来自另一群或来自应用外的两类已验证身份，共用目标群参与和事件规则。
- `agent-management-cli` 管理端授权与受限调用端分离，提供发言、委托、查询与接收通知入口。

## Impact

在 `improve-cross-group-participation` 的共用契约落地后实施。涉及 Rust 持久化、RPC 身份分派与群调度、CLI、Web 群成员面板和历史消息。当前 PC 可用仓库 CLI 和唯一开发版核对身份与展示。独立调用者由本机已运行的 Codex 发起，无需登录新账号。群内模型真实回复另受已有服务条件限制。
