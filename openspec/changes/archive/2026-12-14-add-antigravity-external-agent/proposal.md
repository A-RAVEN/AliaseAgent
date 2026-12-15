# Antigravity 外部 Agent 与 Codex 能力对齐

## Why

用户希望在 AliasAgent 中像使用 Codex 一样使用本机 Antigravity，能跨重启续聊、调用应用工具、参加群聊并担任群主。当前 Rust 宿主、执行分流与管理界面只识别 Codex，单靠替换命令无法使用 Antigravity 的 ACP 协议。

## What Changes

- 新增已登记的 `kind: "antigravity"` 和内置目标 `@local/antigravity`，通过官方 Antigravity CLI 的 `agy acp` 接入。沿用普通模板、既有管理 CLI、Windows 桌面与配对 Android 入口。HTTP、Codex、旧配置和旧会话保持兼容。
- 共用会话投递、工具桥、消息存储和调度。在协议边界分别处理 Codex App Server 与 ACP 的进程、登录状态、模型与思考档位、人格、流式事件、工具、计量、取消和恢复。
- 对齐单聊自主执行、模板工具、图片读取与产物、群聊发言、群主换任与派工、工作认领和撤权。真实双端、真实 CLI、受控协议测试分开留证。仅能发送消息或只通过模拟服务不构成对齐。
- 以当前正式 Codex 路径为比较基线。保留独立会话和按轮回收的行为，区分单聊权限与群聊授权。独有的多模态直传、运行中追加指令、分叉、独立差异视图及接管桌面 App 旧会话留给后续讨论。

## Capabilities

### New Capabilities

无。沿用既有外部 Agent 能力。

### Modified Capabilities

- `agent-config` 扩展 Provider 类型、字段往返和内置目标解析。
- `agent-template-management` 对齐本地与已登记目标校验、工具建议及编辑保留。
- `provider-model-discovery` 支持 ACP 账号模型、档位及目录不可用时的回退。
- `agent-runtime` 支持单聊与群聊的外部执行分流与提供方切换。
- `external-harness-agent` 定义 ACP 生命周期、原生上下文、事件、权限、图片和 MCP 互操作。
- `agent-group-chat` 让 Antigravity 复用现有成员、群主与工作授权规则。
- `agent-management-cli` 公开两类 Antigravity 执行目标及同一套管理操作。
- `web-management-ui` 对齐首启、Provider、模板和双端状态展示。
- `user-documentation` 补足配置、身份、权限、成本、故障恢复及安装说明。

## Impact

仅在选择或探测 Antigravity 时依赖可用的官方 CLI 和相应账号。真实执行可能使用模型额度、创建 CLI 历史并修改工作区。复用 SQLite 现有列、回环 MCP 与现有前端，不捆绑 CLI，不修改用户 Antigravity App、全局指令文件或已有配置。详细路径、验证范围及恢复边界见 [设计](design.md)。

## 工件记录

2026-12-14 初稿。按用户确认的 Codex 对齐范围建立，ACP 本机兼容性待实测。
