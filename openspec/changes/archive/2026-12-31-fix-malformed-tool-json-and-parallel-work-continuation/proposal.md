## Why

2026-12-31 在正式版 `1.8.8` 真实项目群 `CascadedEngine ASSET-06 源产强绑定与DDC缓存`（`ceeee05d-fc71-4b0e-98e0-d6198263cf31`）的连续开发中，通过原群真实上下文与事件原件复盘确认了两个叠加的确定性缺陷：

1. **单个畸形工具 JSON 直接炸毁整步与整条群链**
   - 引擎编码员（`ord=204`, `9c814a2a`）与开发群主（`ord=319`, `cc723be9`）在 HTTP 200、`stop_reason=tool_use` 响应中，因模型偶发多打一个括号（如 `"task": { ... }]}`），被 `sidecar/src/model_gateway.cpp:543,693` 改写为 `code=-1 ("invalid gateway tool input")`，随后 `rust/core-host/src/native/chat/model.rs:1226` 直接熔断整个成员步与整条群链（`stopReason="member_failed"`），导致几十分钟的长任务直接中断，没有任何就地自纠机会。
2. **多成员同时持有未完成 `active` 工作跨轮续跑时无法并行续签授权，且拒因含糊诱发 `tool_recovery_blocked`**
   - 上轮中断后，引擎编码员（`W74c1e02c`）与代码审查员（`W7490e7ca`）各自仍持有 `state="active"` 工作，但其执行许可已随旧步失效（`endReason="step_ended"`）。
   - `group_route` 目前只支持单字符串 `continueWork` 且强制覆盖为单人路由（`model.rs:1292-1307`、`group.rs:304` 仅单个 `Option<Value>`），群主在同一轮想并行唤醒 3 名成员续跑时无法同时为 2 个已有 `active` 工作续签本轮执行授权。
   - 两名成员被唤醒后 `edit_file`/`write_file`/`run_command` 全部丢失，继续调用 `run_command` 时核心只返回含糊的「当前工具不可用，本次操作未执行」，未告知“你持有进行中工作但本轮未获续签授权”，模型连续试探 2 次即触发 `recovery::BLOCKED`（`tool_recovery_blocked`）双双失败。

## What Changes

1. **将可恢复的畸形工具参数 JSON 转为步内自纠反馈（不破坏截断检测与流帧错误拦截）**
   - `sidecar/src/model_gateway.cpp`：当单个已完整闭合（`content_block_stop`）且具非空 `id`/`name` 的 `tool_use` 块因 `json::parse(block.partial)` 语法失败时，不再无条件触发 `code=-1`，而是继续发出该 `tool_use` 事件并附带结构化 `malformed_input_error` 字段（`input` 保持 `null`，绝不伪装成空对象 `{}` 执行）；孤立 `input_json_delta`、缺 `id`/`name` 或 EOF 未闭合 `pending_tool_uses` 等流帧损坏仍维持 `code=-1 ("invalid gateway tool input")`。
   - `rust/core-host/src/native/chat/model.rs`：收到含 `malformed_input_error` 的工具调用时（非摘要请求），不于流中提前报「未授权的工具调用」，而是排空至 `Done` 保持 `stop_reason` 截断拦截优先（`max_tokens` 仍报截断错误），再送入既有 `refuse_batch` 路径（`notExecuted: true, denied: true`，保留 `input: null`），向模型返回私有 `tool_result(is_error: true)` 供自纠；在 `Recovery` 中使用固定哨兵键防止不同列号绕过防重复死循环保护。
2. **支持 `group_route` 并行续签多项 `active` 工作授权，并区分“未续签工作锁工具”的清晰拒因**
   - `rust/core-host/src/native/chat/model/group_prompts.rs`、`model.rs`、`group.rs`：
     - 保留单字符串 `continueWork` 完全向后兼容，新增静态可选字段 `continueWorks: string[]`（不引入动态 enum，保持 KV cache 稳定）；
     - 群主可在同一次 `group_route` 中同时传 `members`（含其他待认领新工单的成员）与 `continueWorks`（多名已持有 `active` 工作的成员对应的工作 ID），逐项校验 `work::link`、负责人归属与 `review_versions` 版本快照；`Request` 改为按 `runner` 维护多条待续签记录，并行唤醒的每名匹配成员各自获得本轮新 `work_grant`；
     - 严格守住原有授权边界：**仅选 `members` 接话、未显式传 `continueWork`/`continueWorks` 时仍不自动授出执行权限**。
   - `rust/core-host/src/native/chat/model.rs`（`refuse()`）：当成员调用的工具属于其模板能力且被拒仅因「名下有 `active` 工作但本轮未获执行授权」时，返回明确拒因（点明工作编号 `W...`，说明当前仅开放只读工具，请用 `group_react` 请群主续签授权或按需 `release`），不再误导模型重复试探直至 `tool_recovery_blocked`。

## Capabilities

### New Capabilities
- 无新增独立能力域。

### Modified Capabilities
- `model-gateway`：细化 `content_block_stop` 时单块 `input_json_delta` 语法非法 JSON 的结构化上报契约（附带 `malformedInputError` 交上层步内自纠，与流帧损坏区分）。
- `group-task-authorization`：扩展群主显式续做支持并行多工作 `continueWorks`，并要求未获本轮续签授权而工具受限时返回清晰可行动拒因。

## Impact

- C++ Sidecar：`sidecar/src/model_gateway.cpp`、`sidecar/test/sse_parser_test.cpp`
- Rust 核心：`rust/core-host/src/group_execution.rs`、`rust/core-host/src/native/chat.rs`、`rust/core-host/src/native/chat/model.rs`、`rust/core-host/src/native/chat/model/group_prompts.rs`、`rust/core-host/src/native/chat/group.rs`、`rust/core-host/src/native/chat/work.rs`、`rust/core-host/src/native/chat/work/surface.rs` 及配套 Rust 单测
- 零前端界面改动、零数据库 schema 变更、零新增依赖。
