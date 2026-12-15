## ADDED Requirements

### Requirement: 管理 CLI 可逐次核对网关用量

主机管理 CLI SHALL 通过方法清单和既有 JSON 调用方式提供只读的 `context.usage.list`，按会话和成员分页，支持发送、运行及单次尝试标识筛选。结果 SHALL 能核对归属、请求用途、预算、实际出站状态、允许的原始用量字段、完整输入、校准采用或弃用原因及终态。

#### Scenario: 一次发送触发多次网关调用
- **WHEN** 操作者按 sessionId、memberId 与 clientSendId 分页查询，再按 attemptId 复查一条
- **THEN** 同次发送的尝试稳定排序，不漏不重。复查与原页一致。后台折叠没有 clientSendId 时可按 runId 查询，重开后仍可定位。无记录时返回空结果和可区分的原因

#### Scenario: 不能扩大可见范围
- **WHEN** 通过无权访问的成员、其他群的尝试标识或配对手机调用诊断方法
- **THEN** 不得泄露受限记录或成员是否存在。合法结果不含凭据、消息内容、工具入参和图片原文。配对端只沿用现有已授权的展示通道
