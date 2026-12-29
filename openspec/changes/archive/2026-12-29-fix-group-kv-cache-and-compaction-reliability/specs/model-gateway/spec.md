## ADDED Requirements

### Requirement: 按会话与成员隔离的稳定 `metadata.user_id`

C++ Sidecar SHALL 提供向后兼容的可选接口 `set_gateway_user_id`，允许调用方为单次 `gateway_transport` 请求指定稳定的 `metadata.user_id`（字符集 `[a-zA-Z0-9\-_]`，长度 ≤ 512）；未设置或传入空值时继续默认发送 `"aliasagent"`。核心 SHALL 为同一会话及同一成员派生跨轮恒定的 `metadata.user_id`，以隔离不同会话与不同群成员的网关缓存路由。

#### Scenario: 指定成员级 user_id 写入 `/v1/messages` 请求体
- **WHEN** 调用方在发起网关请求前调用 `set_gateway_user_id(transport, "aliasagent-0123456789abcdef01234567")`
- **THEN** `/v1/messages` 出站 JSON 包含 `metadata.user_id == "aliasagent-0123456789abcdef01234567"`

#### Scenario: 未指定或非法字符安全回退默认值
- **WHEN** 调用方未调用 `set_gateway_user_id` 或传入空字符串
- **THEN** `/v1/messages` 出站 JSON 保持默认 `metadata.user_id == "aliasagent"`，既有 FFI 调用方零破坏
