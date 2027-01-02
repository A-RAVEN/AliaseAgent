## Context

1. **Sidecar 现状（`sidecar/src/model_gateway.cpp:30-39, 69-106, 481-490, 698-701, 1185-1226`）**：
   - Rust 核心经 `create_gateway_transport()`（`sidecar_api.cpp:80-87`）始终以 `private_transport = true` 创建 `ModelGateway`。
   - `model-gateway/spec.md:225-248` 与 `http_client_test.cpp:76-170` 严格要求：私有网关报错仅限 HTTP 状态、固定分类与预定义建议，绝不回传上游未知正文或凭据。
   - 私有分支目前遗漏 `402/403/429/5xx`，且 SSE `type == "error"` 仅走 `provider_error_message()`（主要取 `message`），容易漏掉 `error.type="rate_limit_error"` / `overloaded_error` 等仅在 `type`/`code` 给出分类的响应。
2. **Rust 现状与边界**：
   - `model.rs:1291-1296`：`Response::ingest` 未附带当时生效的公开 `provider`（`cfg.template["provider"]`）与 `model`（`cfg.model`）；`fold/checkpoint.rs:509` 漏 `'402'`。
   - `ledger.rs:708-739`：`GroupProcessRow` 在桌面和移动端均请求 `group.task.get(publicOnly=true)`，该响应剥离 `receipt` 与 `step.error`，因此仅把 `[provider / model]` 放进 `step.error` 会导致混编群过程行看不到各失败步骤的供应商与模型。
   - 移动端除 `group.task.get` 外，还能访问 `group.chain`（`rpc.rs:185`、`group.rs:448-464`）、`send.status`（`rpc.rs:222`）及普通事件 `turn.failed`（`native/mod.rs:339-386`），当前均未对移动端剥离原始 `error` 正文。
   - 步骤重试时，`ledger::finish()`（`ledger.rs:47-60`）仅更新 `status='accepted'` 的原发送回执，重试后的最新失败步骤记录在 `group_task_evidence`（`group.rs:1439-1458`），不能只查 `send_receipts.result_json`。
   - 独立调用者 `participant events` 存在两条独立实现路径：无 `groupId` 走 `query_caller_events`（`independent.rs:1135-1183`），指定 `groupId`/群名走 `events()`（`independent.rs:1438-1467, 1603-1610`）。
3. **Web 现状与回归约束**：
   - `GroupView.test.tsx:1456-1479` 断言未知 `chain.error`（如 `'group_host_ended'`）仍显示 `'本次群聊执行中断'`；`GroupCorrectionNotice.test.tsx:66-75` 禁止共享视图泄露 `HTTP 400 PRIVATE` 原始诊断；`GroupView.tsx:1090-1094, 1784-1799` 向诊断组件传 `memberView` 时未叠加 `!remote`。

## Goals / Non-Goals

**Goals:**
- 用户与统筹群主遇到 `401/402/403/429/5xx` 等供应商故障时，在桌面端、配对移动端、跨群提醒/`group_external_read` 与 `dev-group status` 中均能清晰看到受影响的供应商名、模型名、中文原因与是否可重试。
- 严格守住三道安全/隐私边界：私有网关零正文回显、跨群零私有内容/路径/原始 `step.error` 泄露、配对移动端全出口零原始诊断泄露。
- 零数据库破坏性迁移（不新增表），完全兼容既有测试断言。

**Non-Goals:**
- 不自动切换模型、不自动重试 `401/402/403`。
- 不在 `delegations` 或 `participation_events` 表新增正文列，不破坏原发送回执不可变契约。

## Decisions

### D1: Sidecar 私有网关固定分类映射（含 SSE `type`/`code` 检查，零正文泄露）
- 在 `sidecar/src/model_gateway.cpp` 为 `private_transport == true` 新增 `private_http_status_diagnostic(int http_code)`：
  - `401` → `provider_auth_failed: API key invalid or unauthorized`（保留 `gateway_failure(...)` 的 `HTTP 401, content-type=..., end=http_error`）
  - `402` → `provider_billing_exhausted: Provider account balance or quota exhausted`
  - `403` → `provider_permission_denied: Provider rejected access or model permission`
  - `429` → `provider_rate_limited: Provider rate limit or quota exceeded`
  - `500..=599` → `provider_upstream_error: Provider upstream service error`
- SSE `type == "error"`（`model_gateway.cpp:481-490`）在 `private_transport == true` 下直接检查错误 JSON 对象的 `error.type`、`error.code` 及必要已知关键词（如 `rate_limit_error` / `overloaded_error` / `insufficient_balance` / `billing` / `authentication_error` / `permission_error`），映射到上述封闭分类前缀（保留现有 `context_length_exceeded:` 优先判断），未知回落 `"Gateway provider error"`，**绝不回显原始 `message`/未知字段/密钥**。
- `400/413/422` 保持现有 `context_length_exceeded:` 与 `private_request_diagnostic` 不变；非私有旧网关路径保持不变。

### D2: Rust 封闭分类器、公开步骤归属（`provider`/`model`）与移动端全出口脱敏
- 在 `rust/core-host/src/native/chat/model.rs` 提供封闭分类器 `classify_failure(error: &str, reason_code: Option<&str>, stop_reason: Option<&str>) -> FailureSummary`：
  - 封闭 `code`：`provider_billing_exhausted`（402, `retryable: false`）、`provider_auth_failed`（401, `false`）、`provider_permission_denied`（403, `false`）、`provider_rate_limited`（429, `true`）、`provider_upstream_error`（5xx, `true`）、`context_length_exceeded`（`false`）、`gateway_timeout`（`true`）、`gateway_transport_error`（`true`）、`cache_miss_storm_stopped`（`false`）、`tool_recovery_blocked`（`false`）、`protocol_corrections_exhausted`（`true`）、`delegation_expired`/`cancelled`/`participant_revoked`（`false`）、`interrupted`（`true`）、回落 `member_failed`（`false`）。
  - `model.rs:1291-1296`：`Response::ingest` 接收公开 `provider`（`cfg.template["provider"]`）与 `model`（`cfg.model`），将网关错误格式化为 `[{provider} / {model}] {error}`（保留 `HTTP <code>` 与 `context_length_exceeded:`/`tool_pair:`/`media:`/`messages:`/`parameter:`/`unknown:` 供 `fold::overflow` 与摘要重试命中）；`fold/checkpoint.rs:509` 补充 `'402'`。
- **失败步骤公开归属（修复混编群 `GroupProcessRow` 盲区）**：
  - `group.rs` 在记录失败步骤（`group_task_evidence` `kind='steps'`）与链快照时，除 `reasonCode` 外一并写入当时实际生效的公开 `provider` 与 `model`（来自本次调用实际配置，绝不从当前模板倒推历史）；
  - `ledger.rs:708-739` 的 `group.task.get(publicOnly=true)` 白名单放行所有封闭 `provider_*`/`gateway_*`/`context_length_exceeded` `reasonCode` 及步骤级可选 `provider`/`model` 字段，同时继续严格剥离原始 `step.error` 与 `receipt`。
- **配对移动端全出口脱敏（修复所有允许移动端调用的 RPC 与事件泄露）**：
  - 在 `rust/core-host/src/native/rpc.rs`（面向 `device.is_some()` 的 `group.chain`、`send.status`、`agent.send`、`group.send` 幂等重放回执、`group.step.retry`、`group.step.end` 响应，覆盖顶层失败结果、嵌套 `receipt.result` 与链快照 `steps[]`/`chain`）与 `rust/core-host/src/native/mod.rs`（`turn.failed` 广播面向配对移动端）执行同一套脱敏投影函数：
    - 剥离原始 `error` / `step.error` / `chain.error` / `result.error` 诊断正文；
    - 保留（或按 `classify_failure` 补齐）封闭 `reasonCode`、`retryable` 及允许公开的 `provider`/`model` 归属（桌面端与无损历史原件保持完全不变）。

### D3: 跨群失败元信息透传（兼顾步骤重试与全部两条 `events` 路径）
- 在 `rust/core-host/src/native/chat/cross.rs` 新增只读辅助 `delegation_failure_meta(c: &Connection, target_group: &str, target_send: &str, reason: Option<&str>) -> Option<Value>`：
  1. 优先查询 `group_task_evidence`（`group_id = target_group AND client_send_id = target_send AND kind = 'steps'`，与 `schema.sql:212-218` 及 `ledger.rs:715` 一致）按每步最新尝试找出当前未恢复的失败步骤（准确反映**步骤重试后**的新失败原因，不破坏原发送回执契约）；
  2. 若无步骤证据则回退读取 `send_receipts.result_json`；
  3. 经 `classify_failure` 生成严格脱敏的四个字段：`{ "reason": ..., "errorCode": ..., "errorSummary": ..., "retryable": ... }`（若步骤含公开 `provider`/`model` 则写入固定中文 `errorSummary`，**绝不复制原始 `step.error`、路径或私有工具输出**）。
- 统一接入全部 4 个既有出口（仅在委托终态 `status == "failed"` 时附加，非失败态不变）：
  1. `participation::take`（`participation.rs:155-190`）：`kind == "result"` 且 `outcome == "failed"` 时注入 `[跨群私有提醒]` JSON（数据库 `participation_events` 仍只存引用不存正文）；
  2. `cross::public_read_with_origin`（`cross.rs:421-529`：`group_external_read` 与 `participant read` 共用）：显式传 `requestId` 且 `status == "failed"` 时附加；
  3. `independent.rs` 两条事件路径：`query_caller_events`（无 `groupId`）**以及** `events()`（指定 `groupId`/群名）在 `kind == "result"` 且 `outcome == "failed"` 时均附加；
  4. `independent.rs::receipt`（`status == "failed"` 时附加）。
- `dev-group status`（`dev_group.rs`）：当内存 `group.chain.error` 为空但指定请求或发送的持久化任务存在失败时，经既有 `group.task.get` 分页结果读取最新未恢复失败步骤或回执中的 `reasonCode`/`error`/`retryable` 回填展示。

### D4: Web 安全翻译与双端展示（不破坏既有回归断言）
- `web/src/protocol.ts`：在 `GroupSendStep` 与 `Chain` 失败步骤类型补充可选 `provider?: string`、`model?: string`、`reasonCode?: string`。
- `web/src/chat/userError.ts`：新增封闭分类辅助（如 `knownProviderOrGatewayError(error, reasonCode, provider, model)`）：
  - 能识别封闭 `provider_*`/`gateway_*`/`context_length_exceeded` 码与历史 `HTTP 401/402/403/429/5xx` 字串，输出明确中文说明与供应商/模型归属；
  - 无法识别时返回 `null`（供共享群聊回退通用文案，不泄漏未知内部错误原文）；`formatUserError` 用于单聊与桌面明确诊断路径，保留原始 `detail`。
- `web/src/group/GroupView.tsx`：
  - 共享群聊 `group-chain-error` 仅当识别出已知封闭分类时展示清晰中文原因（含公开 `provider`/`model`），未知错误保持 `'本次群聊执行中断'`，并保留 `work_failed` 与步骤已解释错误的去重逻辑（100% 兼容 `GroupView.test.tsx:1456-1479`）；
  - 向 `GroupCorrectionNotice` 等诊断组件传递 `memberView` 时叠加 `!remote`（`memberView={!remote && ...}`），确保移动端绝不展示 `<details>` 原始诊断。
- `web/src/group/GroupCorrectionNotice.tsx` 与 `GroupProcessRow.tsx`：
  - 优先依据步骤的封闭 `reasonCode` + 公开 `provider`/`model` 展示可读中文说明（桌面与移动端均生效，混编群一眼区分每个失败成员对应的供应商与模型）；
  - 未知原因在共享群聊中继续显示通用文案（兼容 `GroupCorrectionNotice.test.tsx:66-75` `HTTP 400 PRIVATE` 断言），`<details>` 原始诊断严格限于桌面非远程成员视图。

## Risks / Trade-offs

- **风险 1**：移动端 `group.chain`/`send.status`/`turn.failed` 剥离原始错误后，是否影响移动端展示已知供应商错误？
  - **缓解**：剥离原始 `error` 字符串的同时保留封闭 `reasonCode`、`retryable` 与公开 `provider`/`model`，移动端前端据此直接渲染清晰中文供应商故障说明，既准确又零原文泄露。
- **风险 2**：验收时坏 Key 401 与模拟 HTTP 402/429 的证明范围不同。
  - **缓解**：在 `tasks.md` 中严格分开记录——可控本地 mock HTTP 上游验证真实进程处理 `HTTP 402`（`retryable: false`）与 `HTTP 429`（`retryable: true`）全链路，真实模型服务验证正常路径与（如适用）401 鉴权路径，绝不把 401 冒充 402/429 验收。
