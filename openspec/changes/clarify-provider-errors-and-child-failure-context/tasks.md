## 1. Sidecar 私有网关固定分类（C++）

- [ ] 1.1 修改 `sidecar/src/model_gateway.cpp`：在 `private_transport == true` 分支新增 HTTP `401`/`402`/`403`/`429`/`5xx` 与流式 SSE `type == "error"`（直接检查错误对象的 `type`、`code` 与已知关键词）的封闭分类前缀与预定义建议，保持 `400/413/422` 既有诊断与非私有旧路径不变，绝不回显上游正文或凭据。
- [ ] 1.2 在 `sidecar/test/http_client_test.cpp` 补充 HTTP `401`/`402`/`403`/`429`/`500`/`503` 与 SSE `rate_limit_error`/`overloaded_error` 单测，验证输出固定分类前缀且零泄露 `fixture-private-body` 与 `synthetic-key`。

## 2. Rust 核心错误分类、公开步骤归属、移动端脱敏、跨群透传与 CLI 回退

- [ ] 2.1 在 `rust/core-host/src/native/chat/model.rs` 新增封闭失败分类器（`errorCode`、`errorSummary`、`retryable`）并在网关报错时附带当时生效的公开 `provider` 与 `model` 名称（保持 `fold::overflow` 与摘要重试子串检测兼容）；在 `rust/core-host/src/native/chat/fold/checkpoint.rs:509` 补齐 `'402'`。
- [ ] 2.2 更新 `rust/core-host/src/native/chat/{group.rs,ledger.rs}` 与 `rust/core-host/src/native/{rpc.rs,mod.rs}`：
  - 失败步骤持久化封闭 `reasonCode` 与该步实际使用的公开 `provider`/`model`，`group.task.get(publicOnly=true)` 放行上述封闭码与公开 `provider`/`model`（继续剥离原始 `step.error` 与 `receipt`）；
  - 面向配对移动端（`device.is_some()`）的 `group.chain`、`send.status`、`agent.send`、`group.send`（含幂等重放回执）、`group.step.retry`、`group.step.end` 响应以及 `turn.failed` 广播统一剥离原始 `error` 诊断正文，仅保留封闭 `reasonCode`、`retryable` 与公开 `provider`/`model`；
  - 更新 `rust/core-host/src/bin/aliasagent/dev_group.rs` 使 `dev-group status` 在内存 `chain.error` 为空时从持久化任务证据（优先最新重试步骤，否则回执）回退展示失败分类、错误与 `retryable`。
- [ ] 2.3 更新 `rust/core-host/src/native/chat/{cross.rs,participation.rs,independent.rs}`：在委托终态 `status == "failed"` 时经统一只读辅助（优先按 `group_id` 查询 `group_task_evidence` 最新未恢复步骤以兼容步骤重试，首次失败回退 `send_receipts.result_json`）为 `[跨群私有提醒]`、`group_external_read(requestId)`、`participant read(requestId)`、`participant events`（含无 `groupId` 的 `query_caller_events` 与指定 `groupId`/群名的 `events()` 两条路径）及 `participant receipt` 附带脱敏 `reason`、`errorCode`、`errorSummary`、`retryable`（绝不泄露原始 `step.error`、路径或私有工具输出）；补齐 Rust 单测覆盖 402 `retryable: false`、429/503 `retryable: true`、步骤重试换错因、两条 `events` 路径及移动端 `group.chain`/`send.status`/`agent.send`/`group.send`/`group.step.retry`/`group.step.end`/`turn.failed` 脱敏边界。

## 3. Web 统一错误翻译、混编群过程行与移动端守卫

- [ ] 3.1 更新 `web/src/protocol.ts`（`GroupSendStep` 补充可选 `provider`/`model`）、`web/src/chat/userError.ts`、`web/src/group/{GroupView.tsx,GroupCorrectionNotice.tsx,GroupProcessRow.tsx}`：
  - 共享群聊横幅与过程行对已识别的封闭分类展示受影响 `provider`/`model` 与清晰中文原因，未知错误保持既有通用兜底文案（保留 `group_host_ended` 与 `HTTP 400 PRIVATE` 既有断言与去重逻辑）；
  - `GroupView` 向诊断组件传 `memberView` 时增加 `!remote` 守卫，确保移动端无法展开 `<details>` 原始诊断；
  - 补齐 `userError.test.tsx`、`GroupView.test.tsx`、`GroupCorrectionNotice.test.tsx`、`GroupProcessRow.test.tsx`。

## 4. 全量门禁、真实开发版与 Android 验收及复审归档

- [ ] 4.1 先运行 `python scripts/sync_regression_cases.py` 同步 `Docs/Regression/`，再重建 Release `sidecar.dll` 与 `sidecar_tests.exe`，跑全量 C++ Catch2（`~[live]`）、Rust 6-crate `-D warnings`、Web Vitest + `tsc`/`vite build`、`openspec validate --strict`、`sync_regression_cases.py --check`、`check_native_sources.py`。
- [ ] 4.2 原地更新唯一开发版（`16706`）并拉起 `rustmobile` Android 15 模拟器完成验收（严格区分模拟上游故障分支与真实服务证据，`desktop.alert = 0`）：
  - **故障分支实测（可控本地 mock HTTP 上游接唯一开发版真实进程）**：分别返回 `HTTP 402` 与 `HTTP 429` 触发真实子群委托失败，对照原群真实上下文核实 `[跨群私有提醒]`、`group_external_read`、`participant events`/`receipt` 与 `dev-group status` 输出准确分类、供应商/模型名与 `retryable`（402 为 `false`、429 为 `true`），并通过 `workspace.show` 留存桌面实窗只读截图验证群聊横幅与过程行中文展示；
  - **移动端边界实测**：`rustmobile` 连接 `16706` 交付非交互只读截图（核实移动端正常渲染与只读边界；移动端 RPC/事件剥离原始 `step.error` 与 `<details>` 守卫同步由 Rust 与 Web 自动化测试锁定）；绝不以坏 Key 401 冒充 402/429 分类验收。
- [ ] 4.3 派未参与实施的子 Agent 独立复审最终交付并归档。
