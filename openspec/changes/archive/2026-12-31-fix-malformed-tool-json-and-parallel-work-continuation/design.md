## Context

原群 `ceeee05d-fc71-4b0e-98e0-d6198263cf31` 的真实上下文复盘已定位两处直接根因：
1. [sidecar/src/model_gateway.cpp:537-545](file:///E:/Projects/AliasAgent/sidecar/src/model_gateway.cpp#L537-L545) 与 [model_gateway.cpp:692-695](file:///E:/Projects/AliasAgent/sidecar/src/model_gateway.cpp#L692-L695) 对单个 `tool_use` 块 `json::parse(block.partial)` 失败直接置 `invalid_tool_input = true`，导致 `dispatch_done(-1, "invalid gateway tool input")`，进而由 [rust/core-host/src/native/chat/model.rs:1226](file:///E:/Projects/AliasAgent/rust/core-host/src/native/chat/model.rs#L1226) 直接终止整个成员步与群链。
2. [rust/core-host/src/native/chat/model.rs:1292-1307](file:///E:/Projects/AliasAgent/rust/core-host/src/native/chat/model.rs#L1292-L1307) 与 [rust/core-host/src/native/chat/group.rs:304,831-835,1070-1076](file:///E:/Projects/AliasAgent/rust/core-host/src/native/chat/group.rs#L831-L835) 仅支持单个 `continueWork: string` 且会用 `routes = vec![target]` 覆盖整条路由列表；同时 [model.rs:625-627](file:///E:/Projects/AliasAgent/rust/core-host/src/native/chat/model.rs#L625-L627) 在工具未开放时统一只回泛泛的「当前工具不可用」，成员完全不知道自己名下有未续签的 `active` 工作。

## Goals / Non-Goals

**Goals:**
- 模型在正常未截断响应（`stop_reason == "tool_use"`）中偶发输出语法非法工具参数 JSON 时，能在当前成员步内通过私有错误 `tool_result` 自纠重发，不中断长任务，且整批零执行、受既有 `Recovery` 防死循环保护。
- 群主可在单次并行 `group_route` 中同时为多名持有 `active` 工作的成员显式续签本轮执行授权（同时允许附带其他待接新工单的成员），并保持「只选成员接话不自动授权」的原安全边界。
- 成员名下有 `active` 工作但本轮未获执行授权时，受限工具被拒返回明确原因和可行动作，避免无意义重试撞上 `tool_recovery_blocked`。

**Non-Goals:**
- 不在 C++ 或 Rust 里做“猜测修补畸形 JSON 并自动执行”的启发式解析（存在误改代码/命令内容的风险，绝不可自动执行畸形参数）。
- 不放松「无显式 `continueWork`/`continueWorks` 仅靠 `group_route` 接话不自动获得工作执行权」的授权边界。
- 不修改 OpenAI SSE 传输协议格式或数据库表结构。

## Decisions

### 1. 畸形工具参数 JSON 的分层处理（`model_gateway.cpp` + `model.rs`）
- **C++ Sidecar（`sidecar/src/model_gateway.cpp:531-555`）**：
  - 区分两类错误：
    1. **流帧损坏**（无对应 `content_block_start` 的孤立 `input_json_delta`、`content_block_start` 缺有效 `id`/`name`、或流结束时 `pending_tool_uses` 仍有未闭合块）：继续置 `impl->invalid_tool_input = true`，由 `dispatch_done` 返回 `code=-1 ("invalid gateway tool input")`。
    2. **单块闭合后的参数 JSON 语法错误**（`content_block_stop` 时确认 `id` 与 `name` 均为非空字符串，仅 `json::parse(block.partial)` 抛 `json::parse_error`）：**不置** `impl->invalid_tool_input`，改为在发出的 `tool_json` 中设置：
       - `tool["input"] = nullptr`（保持非 object，防止任何路径误当作空参数执行）；
       - `tool["malformed_input_error"]` 为将 `e.what()` 清洗为可打印 ASCII 并截断至 200 字节后的短摘要（避免 raw `.substr` 切断多字节 UTF-8 导致 `tool.dump()` 抛 `type_error.316`）；
       - 正常通过 `on_tool_call` 发出，同时保留 `message_delta` 的真实 `stop_reason` 与 `usage`。
- **Rust 核心（`rust/core-host/src/native/chat/model.rs`）**：
  - 在 `GatewayEvent::ToolCall` 收到含 `malformed_input_error`（非空字符串）的调用时（且 `!summary`）：
    - 写入 `call["preflightError"] = json!(format!("工具参数 JSON 语法错误，本次操作未执行。请检查括号、引号或转义后修正参数并重新调用。（{brief}）"))`，**保持 `call["input"]` 为 `Value::Null`**（回放给上游 API 时 `model/projection.rs:331-333` 已在 `notExecuted == true && !input.is_object()` 时自动映射为 `{}`，同时保留真实落盘原件不被伪造成 `{}`）；
    - 不在单聊或委派子任务上提前中止并误报「未授权的工具调用」，而是标记 `*outside_catalog = true` 排空至 `GatewayEvent::Done`（确保 `max_tokens` 截断检查仍优先执行），随后由 `refuse_batch` 统一拒绝整批调用（`notExecuted: true, denied: true`）；摘要请求仍拒绝任何工具调用。
  - **防死循环与原件无损**：
    - `history_events` 中的 `response` 原始 SSE 字节原样保留，`tool.refused` 记录脱敏后的拒绝原因；
    - `refuse_batch()` 调用 `self.recovery.batch(...)` 时，若 `raw.get("malformed_input_error").is_some()`，传入固定哨兵结果 `&json!("malformed_tool_input")`（而不是随错误行列号变化的 `error["result"]`），确保连续重复触发畸形 JSON 时第 2 次置 `closing = true`、第 3 次返回 `recovery::BLOCKED`，绝不绕过防死循环保护。

### 2. 并行多工作续签 `continueWorks` 与清晰拒因（`group_prompts.rs` + `model.rs` + `group.rs`）
- **静态 Schema 扩展（`model/group_prompts.rs:84`）**：
  - 在 `group_route` 的 `properties` 保留原 `continueWork`（`type: "string"`），新增静态属性：
    - `continueWorks`: `{"type": "array", "items": {"type": "string"}, "minItems": 1, "description": "并行继续多项已认领的原工作时填各工作 id 数组，仍由各自原负责人执行；与 continueWork 二选一。"}`
  - 静态结构不含动态枚举，不破坏 KV cache。
- **解析与校验（`model.rs:1292-1315`）**：
  - 不可同时传 `continueWork` 与 `continueWorks`（同时传返回明确错误「continueWork 与 continueWorks 请二选一」）；拒绝 `continueWorks: []`（空数组）、非字符串或空白 ID；
  - 统一归一化为 `continuation_ids: Vec<String>`（单字符串为 1 项，数组先查重复 ID 报错）；
  - 逐项校验 `work::link(&c, &turn.sid, self_id, id)` 与 `turn.review_versions` 快照版本一致；禁止两个待续工作指向同一 `runner`；若含群主自己的工作，拒绝与其他工作或其他 `members` 混传（群主自续保持单目标）；
  - 路由成员合并规则：
    - 若使用单字符串 `continueWork` 且原 `members` 含非该工作负责人，维持既有行为报错「续做只能安排给原负责人」（不破坏既有单测）；
    - 若使用 `continueWorks`，允许 `members` 同时包含这些工作的原负责人**以及其他待接新工单的成员**（若 `members` 漏写了某 `continueWorks` 的负责人则自动并入 `routes`，确保续签对象一定被唤醒）。
  - `chat.rs` 中 `Reply` 扩展为 `continuations: Vec<Value>`（保留辅助或迁移原单测断言）。
- **多路并行续签发放（`group_execution.rs` + `group.rs`）**：
  - `rust/core-host/src/group_execution.rs`：将 `Request.resume_from` 由 `Option<(String, String)>` 升级为 `HashMap<String, String>`（`member_id -> owner_step_id`），在 `eligible()` 检查 `contains_key`、`new_wave()` `clear()`、`next_with_work()` 按 `remove(&lease.candidate.member)` 消费；`complete()` 同时支持 `resumeMembers: string[]` 与既有单字符串 `resumeMember: string`；
  - `group.rs`：`Request.continuation` 升级为 `continuations: Vec<Value>`；`complete()` 写入 `link["from"] = json!(step_id)` 时保留尚未消费的 `from.is_none()`（外部 mention 续做）并替换旧 `from.is_some()` 项，向调度器传 `resumeMembers`（单条时同步保留 `step["resumeWork"]` 与 `resumeMember` 兼容）；`launch()` 使用 `.iter().position(...)` + `.remove(idx)` 仅消费匹配当前 `memberId` 与 `resumeFrom` 的那一条并调用 `context.resume_work(&turn, link)`。
- **清晰的“未续签工作锁工具”拒因（`work.rs` + `work/surface.rs` + `model.rs`）**：
  - 在 `work.rs` 新增 `pub(super) fn held_active_id(c: &Connection, sid: &str, member: &str) -> Result<Option<String>, RpcError>`（查询 `group_work` 中 `sid=? AND runner=? AND state='active'`）；在 `work/surface.rs` 暴露 `has_template_tool` 辅助函数（排除 `is_control_tool`）；
  - 在 `model.rs::refuse_batch()` 中，仅当 `!offered && turn.work_execution.is_none() && !closing && turn.delegated_by.is_none()` 且 `has_template_tool` 为真、同时 `work::held_active_id` 命中 `Some(wid)` 时，返回：
    `format!("你名下有进行中工作 {wid}，但本轮未获得执行授权（当前仅开放只读工具），本次操作未执行。请用 group_react 说明进展并请群主用 continueWork/continueWorks 续签授权，或按需先 release 原工作。")`
    否则保持原有 `"当前工具不可用，本次操作未执行。可换用可用工具或说明限制。"`。

## Risks / Trade-offs

- **既有 C++ 单测适配**：`sidecar/test/sse_parser_test.cpp:376` 现有断言针对 `invalid gateway tool input`，实施时需核对该用例测的是“单块 JSON 语法错”还是“流帧损坏”，拆分为两个清晰用例（单块 JSON 语法错 → 产出 `malformed_input_error` 且 `code==0`；孤立 delta / 未闭合块 → 仍返回 `code==-1` + `"invalid gateway tool input"`）。
- **KV cache 稳定性**：`group_route` 新增 `continueWorks` 为纯静态 schema 字段，无动态枚举，不会引起缓存失效。
- **不破坏原 `continueWork` 单测与授权边界**：单字符串 `continueWork` 的既有校验（如 `stage_n_continue_work_version_conflict_and_external_snapshot`）完全保留，仅传 `members` 不传 `continueWork`/`continueWorks` 依然不自动授予工作执行权。
