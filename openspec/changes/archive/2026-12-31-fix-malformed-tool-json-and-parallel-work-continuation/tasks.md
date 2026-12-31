## 1. C++ Sidecar 畸形工具 JSON 结构化上报

- [ ] 1.1 修改 `sidecar/src/model_gateway.cpp`：在 `content_block_stop` 解析 `block.partial` 捕获 `json::parse_error` 时，先核实 `id`/`name` 为非空字符串，再将 `e.what()` 清洗为可打印 ASCII 并截断至 200 字节写入 `malformed_input_error`、`input: null` 发出（不再置位 `invalid_tool_input`）；保留缺 `id`/`name`、孤立 `input_json_delta` 与未闭合 `pending_tool_uses` 的 `code=-1 ("invalid gateway tool input")` 硬失败语义。
- [ ] 1.2 更新 `sidecar/test/sse_parser_test.cpp`：拆分并验证「单块闭合但 JSON 语法错误 → `malformed_input_error` + `code=0`」与「孤立 delta / 未闭合块 → `code=-1` + `invalid gateway tool input`」两个用例；编译 Release `sidecar.dll` 并跑 Catch2 全量回归（`~[live]`）。

## 2. Rust 核心步内自纠与并行续签授权

- [ ] 2.1 修改 `rust/core-host/src/native/chat/model.rs`、`work.rs`、`work/surface.rs`：
  - 在 `GatewayEvent::ToolCall` 识别 `malformed_input_error`（且 `!summary`），写入明确中文 `preflightError`、保持 `call["input"] = null`（不于流中提前报「未授权的工具调用」），排空至 `Done` 保持 `max_tokens` 截断检查优先后走 `refuse_batch`；在 `recovery.batch(...)` 中对畸形 JSON 使用固定哨兵结果 `"malformed_tool_input"`（确保第 2 次置 `closing=true`、第 3 次返回 `recovery::BLOCKED`）；
  - 在 `work.rs` 新增 `held_active_id`、在 `work/surface.rs` 暴露 `has_template_tool`，在 `refuse_batch` 中于 `!offered && turn.work_execution.is_none() && !closing && turn.delegated_by.is_none()` 时返回含工作 ID 与续签/释放指引的明确拒因。
- [ ] 2.2 修改 `rust/core-host/src/group_execution.rs`、`rust/core-host/src/native/chat.rs`、`rust/core-host/src/native/chat/model/group_prompts.rs`、`model.rs`、`group.rs`：
  - 在 `group_execution.rs` 将 `Request.resume_from` 升级为 `HashMap<String, String>` 并支持 `resumeMembers: string[]`（兼容单字符串 `resumeMember`）；
  - 在 `group_route` 静态 schema 增加 `continueWorks: string[]`（与 `continueWork` 二选一，拒空数组/重复/同负责人/群主混传，无动态 enum）；
  - 扩展 `Reply.continuations` 与 `Request.continuations`（保留未消费的 `from.is_none()` 项），支持同一次并行路由校验并向多名持有 `active` 工作的成员分别发放本轮 `work_grant`，严格保持「仅传 `members` 不传续签字段不自动授权」。
- [ ] 2.3 在 Rust 单测（含 `group_execution_tests.rs`）补齐回归覆盖：① 单块畸形 JSON（含单聊与群聊）触发 `refuse_batch` 步内自纠且同批零执行、动态行列号下第 2 次置 `closing` 第 3 次触发 `recovery::BLOCKED`、`max_tokens` 截断仍优先报错；② `group_route(members: [A, B, C], continueWorks: [W1, W2])` 经调度器 `resumeMembers` 并行续签及冲突/版本漂移/空数组/重复/混传/群主混传拒绝；③ 持有未续签 `active` 工作调用 `run_command` 返回含工作 ID 的明确拒因。运行 `cargo test` 全量通过。

## 3. 同步开发版验证、文档更新与归档

- [ ] 3.1 原地更新开发版 `sidecar.dll` 与 Rust 核心/CLI，验证开发版冒烟与 `Docs/Regression/core.md` 同步（`python scripts/sync_regression_cases.py --check`、`python scripts/check_native_sources.py`、`openspec validate --all --strict`）。
- [ ] 3.2 启动独立只读子 Agent 复审实现与测试证据；复审通过后归档本 change 并更新 `Docs/RoadMap.md`。
