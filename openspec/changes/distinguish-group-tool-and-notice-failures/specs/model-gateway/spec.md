## MODIFIED Requirements

### Requirement: API 报错时要说明原因

旧接口的上层报错 SHALL 包含 HTTP 状态和已有服务端原因。私有模型网关 SHALL 限于状态、固定分类和预定义建议，不回传、记录未知字段、服务端原文或凭据。私有 400、422 区分工具结果配对、消息、参数、媒体和上下文，未知原因不猜测。认证与上下文长度错误保留既有处理。

#### Scenario: 私有网关参数拒绝
- **WHEN** 私有网关收到含错误字段与敏感正文的 400
- **THEN** 回调仅含状态、既有元数据和已知固定分类及建议。未知正文不显示也不触发重试。

#### Scenario: 4xx 的错误文本带上服务端原因

- **WHEN** 旧接口端点返回 HTTP 400，正文是 `{"error":{"message":"insufficient balance"}}`
- **THEN** 交给上层的错误文本 SHALL 同时含状态码与 `insufficient balance`；把原因去掉（只留状态码）SHALL 让对应用例失败

#### Scenario: 401 也带上服务端原因

- **WHEN** 旧接口端点返回 HTTP 401，正文里带了原因
- **THEN** 错误文本 SHALL 在指明鉴权失败的同时带上那段原因，SHALL NOT 只有一句固定话术

#### Scenario: 读不出原因时不编

- **WHEN** 旧接口端点返回 4xx 但正文为空或不含可读原因
- **THEN** 错误文本 SHALL 只报状态码并注明"没有更多信息"，SHALL NOT 编一个原因

