## ADDED Requirements

### Requirement: 聊天与交互界面对用户可见错误剥离内部协议码并保留原始诊断

聊天界面的错误横幅、发送进度、群聊协作提示及上下文保留/来源弹窗在向用户呈现失败原因时，SHALL 经统一的错误格式化层剥离 JSON-RPC 数字码前缀（如 `[-32602]`）并将已知内部错误码与协议术语（如 `context_source_unavailable`、`execution_permission_required`、`group_route`、`Codex ... rejected` 等）转换为清晰可理解的中文说明，同时 MUST 保留原始错误信息在日志、历史原件或折叠技术诊断中可供按需排查。

#### Scenario: 内部 RPC 错误码在聊天界面展示为可读中文说明

- **WHEN** 核心返回带 `[-32602]` 前缀或内部错误码（如 `context_source_unavailable`、`owner_required`、`execution_permission_required`）的失败响应，或群聊呈现路由同步提示
- **THEN** 用户默认可见的横幅、进度条、弹窗与协作标题 SHALL 显示清晰中文说明（不含 `[-32602]`、`group_route` 或原始英文内部错误码），而原始错误详情仍可在技术诊断或原件记录中追溯
