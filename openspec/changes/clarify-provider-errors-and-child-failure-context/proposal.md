## Why

在 1.9.3 多模型混编与多子群并行开发实践中，连续暴露出两处紧密关联的故障可观测性缺陷（GitHub Issues `#10` 与 `#9`）：

1. **供应商报错晦涩且不指明来源（Issue `#10`）**：当某个上游模型供应商余额耗尽（`HTTP 402`）、触发限流（`HTTP 429`）或权限受限（`HTTP 403`）时，`sidecar/src/model_gateway.cpp:1202-1226` 在私有传输路径下仅对 `401` 和 `400/413/422` 做了分类，其余状态一律回落为原始英文 `API returned HTTP 402 (...)`；Rust `model.rs:1291-1296` 又包裹成 `gateway code=-1 stop=: ...` 且未将当时生效的公开供应商名与模型名写入失败步骤；`GroupProcessRow` 在桌面和移动端均请求 `group.task.get(publicOnly=true)`，缺少公开 `provider`/`model` 字段导致混编群过程行无法区分是哪一个供应商失败；同时移动端 `group.chain`/`send.status`/`turn.failed` 及 `GroupView` 成员视图缺少原始诊断剥离。此外 `fold/checkpoint.rs:509` 漏掉了 `'402'` 终态释放。
2. **子群失败通知与跨群读取丢失原因（Issue `#9`）**：子群链因 `HTTP 402` 等原因以 `failed` 终态唤醒父统筹群时，`participation::take` 生成的 `[跨群私有提醒]`、`group_external_read`（`cross.rs:421-529`）以及独立调用者 `participant read` / `events`（含不指定群与指定群两条路径）/ `receipt` 只给出 `status: "failed"`，完全不含脱敏后的错误分类、摘要与是否可重试（`retryable`），导致统筹群主无法区分临时抖动与不可重试的余额不足。

## What Changes

1. **Sidecar 私有网关固定分类补齐（`sidecar/src/model_gateway.cpp`）**：
   - 在严守 `openspec/specs/model-gateway/spec.md`「私有网关仅限状态、固定分类与预定义建议，绝不回显任意响应正文或凭据」边界的前提下，为 `HTTP 401` / `402` / `403` / `429` / `5xx` 及流式 SSE `type == "error"`（直接检查错误对象的 `type`、`code` 与已知关键词）输出封闭分类前缀（`provider_auth_failed:`、`provider_billing_exhausted:`、`provider_permission_denied:`、`provider_rate_limited:`、`provider_upstream_error:`）与预定义建议，绝不回显上游未知正文。
2. **Rust 核心封闭错误分类、公开供应商/模型归属、移动端严格脱敏与 CLI 状态回退（`rust/core-host`）**：
   - 新增纯确定性分类函数 `classify_failure`，输出封闭 `errorCode` 枚举、固定脱敏中文 `errorSummary` 及确定性 `retryable: bool`（`401/402/403/400/422/context/cancelled` 为 `false`，`429/5xx`/超时/传输中断为 `true`）。
   - `model.rs` 格式化网关错误时附带当时生效的公开 `provider` 与 `model` 名称（不含凭据），保持 `fold::overflow` 与 `should_retry_summary_with_output_limit` 子串检测兼容；`fold/checkpoint.rs:509` 补齐 `'402'`。
   - `group.rs` 与 `ledger.rs` 在失败步骤记录该步实际使用的公开 `provider`、`model` 与封闭 `reasonCode`（不从当前模板倒推历史归属），并在 `group.task.get(publicOnly=true)` 白名单中放行上述封闭 `reasonCode` 与公开 `provider`/`model`（继续剥离原始 `step.error`）。
   - 收紧移动端脱敏出口（`rpc.rs` 与 `native/mod.rs`）：对配对移动端（`device.is_some()`）的 `group.chain`、`send.status`、`agent.send`、`group.send`（含幂等重放回执）、`group.step.retry`、`group.step.end` 响应以及 `turn.failed` 事件统一剥离原始 `error`/`step.error`/`chain.error`/`result.error` 诊断正文，仅保留封闭 `reasonCode`、`retryable` 与公开 `provider`/`model` 归属（桌面端与无损历史原件保持不变）。
   - `dev-group status`（`dev_group.rs`）在内存 `chain.error` 为空（如重启后）时回退读取最新未恢复失败（步骤重试时优先取 `group_task_evidence` 最新步骤尝试，否则取持久化 `receipt.result`）。
3. **子群失败通知与跨群读取/事件透传脱敏失败元信息（`rust/core-host`）**：
   - 仅在委托终态 `status == "failed"` 时，经同一脱敏辅助函数（优先从 `group_task_evidence` 读取最新未恢复步骤尝试，首次失败回退 `send_receipts.result_json`——准确覆盖步骤重试后换错因的场景，保留原发送回执契约）生成 `{ reason, errorCode, errorSummary, retryable }`（零原始 `step.error`、路径或私有工具输出，零新表），统一接入：
     1. `participation::take`（`[跨群私有提醒]`，`kind == "result"` 且 `outcome == "failed"`）；
     2. `cross::public_read_with_origin`（`group_external_read` 与 `participant read` 指定 `requestId` 且 `status == "failed"`）；
     3. `independent.rs` 的全部两条事件查询路径（无 `groupId` 的 `query_caller_events` **以及**指定 `groupId`/群名的 `events()`）与 `receipt`。
   - 同步更新 `cross-group-collaboration` 主规格的对应条款（`MODIFIED Requirements`），明确允许失败终态在读取/提醒时附加上述四个脱敏字段，不与既有排他性限制冲突。
4. **Web 统一错误展示与移动端成员视图守卫（`web/src/`）**：
   - `web/src/protocol.ts` 在 `GroupSendStep` 补充可选 `provider?: string`、`model?: string`；
   - `web/src/chat/userError.ts` 补齐对封闭 `provider_*`/`gateway_*` 分类码、`[provider / model]` 归属与历史 `HTTP 401/402/403/429/5xx` 的中文说明；
   - `GroupView.tsx`、`GroupCorrectionNotice.tsx` 与 `GroupProcessRow.tsx` 在共享群聊视图/横幅/过程行中**仅展示已识别的封闭分类及公开 `provider`/`model` 归属**，未知错误保持既有通用兜底文案（不破坏 `group_host_ended` 与 `HTTP 400 PRIVATE` 既有回归断言）；`GroupView` 向诊断组件传 `memberView` 时增加 `!remote` 守卫，确保移动端无法展开原始 `<details>` 诊断。

## Capabilities

### Modified Capabilities
- `model-gateway`: 私有模型网关为 HTTP `401` / `402` / `403` / `429` / `5xx` 及 SSE 网关错误提供固定分类码与预定义建议，不回显上游正文或凭据。
- `web-chat-screen`: 网关与群成员失败在单聊、群聊横幅、过程行（含 `publicOnly` 公开 `provider`/`model` 与封闭 `reasonCode`）与 `dev-group status` 中展示受影响供应商、模型名与可读中文原因，配对移动端在所有出口均剥离原始诊断正文。
- `cross-group-collaboration`: 修订既有外部读取、协作事件与私有提醒条款，允许在委托终态 `status == "failed"` 时于读取/投递侧附加四个脱敏失败字段（`reason`、`errorCode`、`errorSummary`、`retryable`），保持原数据库事件只存引用、原授权与正文隐私边界不变。

## Impact

- C++ Sidecar：`sidecar/src/model_gateway.cpp`、`sidecar/test/http_client_test.cpp`。
- Rust Core & CLI：`rust/core-host/src/native/{mod.rs,rpc.rs}`、`rust/core-host/src/native/chat/{model.rs,group.rs,ledger.rs,cross.rs,participation.rs,independent.rs,fold/checkpoint.rs}`、`rust/core-host/src/bin/aliasagent/dev_group.rs` 及单测。
- Web：`web/src/protocol.ts`、`web/src/chat/userError.ts`、`web/src/group/{GroupView.tsx,GroupCorrectionNotice.tsx,GroupProcessRow.tsx}` 及 Vitest 单测。
- 零数据库破坏性迁移（不新增表）。
