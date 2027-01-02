## ADDED Requirements

### Requirement: 私有模型网关对常见供应商 HTTP 与 SSE 故障输出固定分类而不回显正文

私有模型网关（`private_transport == true`）在遇到 `HTTP 401`、`402`、`403`、`429`、`5xx` 以及流式 SSE `type == "error"`（检查错误对象的 `type`、`code` 与已知关键词）故障时，SHALL 输出封闭的固定分类前缀（`provider_auth_failed:`、`provider_billing_exhausted:`、`provider_permission_denied:`、`provider_rate_limited:`、`provider_upstream_error:`）与预定义建议，并保留 HTTP 状态码与 `end` 类型，MUST NOT 回显任意上游响应正文、未知字段或凭据；既有 `400`/`413`/`422` 的上下文超限与五类请求体诊断及非私有旧网关路径保持不变。

#### Scenario: 私有网关收到 HTTP 402/429/403/5xx 或 SSE 限流/过载错误时给出固定分类且零正文泄露

- **WHEN** 私有模型网关请求上游返回 `HTTP 402`、`429`、`403`、`503` 或 HTTP 200 SSE 错误对象（如 `error.type="rate_limit_error"` / `overloaded_error`），且响应体包含内部账单/追踪正文与合成密钥片段
- **THEN** 网关错误包含对应封闭分类前缀（如 `provider_billing_exhausted:` / `provider_rate_limited:` / `provider_permission_denied:` / `provider_upstream_error:`）与对应 HTTP 状态码或 `end=sse_error`，且绝不包含响应体原文或密钥片段
