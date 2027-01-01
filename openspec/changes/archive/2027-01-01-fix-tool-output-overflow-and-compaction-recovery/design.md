## Context

本设计基于 GitHub Issue #4、本地 Codex 源码调查及两轮独立实施前复审（已逐项闭环 `A-B1`–`A-B5`、`A-M1`–`A-M4`）。目标是从「单条结果 → 单轮全部工具叠加 → 长工具循环滚雪球 → 上游明确超窗兜底 → 压缩器自身防爆解锁」五层彻底根治上下文溢出死循环，同时严守 `TODO.md` R1–R4、无损历史原件与现有单测/主规格一致性。

## Goals / Non-Goals

- **Goals**：
  1. 消除 `grep_file`/`glob_file` 传 `path` 静默全仓扫描及超长单行爆炸；
  2. 为普通网关建立覆盖**全部文本型工具（含分页工具）**的单条 + 单轮序列化总字节上限，并兼容既有专用分页/授权协议；
  3. 在最终 `fit()` 拒发前支持工具循环内动态压缩（只替换被压历史前缀、以未见公开消息为分界保证 `publish()` 覆盖证明通过）与每步最多 1 次上游明确超窗步内自救；
  4. 修复 L1 摘要器全文内联与 `overflow` 锁死 `summary_inputs`，确保真实存在合法子切片时才释放多行父占用并立即切分，旧版遗留首次 `overflow` 安全一次性恢复。
- **Non-Goals**：
  - **绝不修改 `compaction_plan.rs` 的 R1–R4 百分比阈值与切分规则**；
  - 不覆盖或丢弃数据库 `messages.tool_calls[].result` 完整原件；
  - 不修改 `tool_definitions.json` 的 `grep_file`/`glob_file` Schema，不在 `grep_file` 引入扩展名黑名单。

## Decisions

### 1. Layer 1：`path -> root` 规范化、Sidecar 单行截断与 Rust 下发 `read_spill` 上限

- `native/tools.rs` & `native/chat/work/proof.rs::identity()`：对 `grep_file`/`glob_file`，当 `root` 缺失或为 `null` 且 `path` 为非空字符串时规范化写入 `root` 并移除 `path`；同时传入且冲突时明确报错；
- `sidecar/src/tools.cpp`（`build_match_entry`）：对每条匹配行文本执行 UTF-8 安全最大长度截断（如 512 字符并附明确省略标记与 `line_truncated: true`），保留完整 `path` 与 `line`；
- `native/tools.rs` + `sidecar/src/spill.cpp`：由 Rust 侧依据实际 `cfg.window` 计算单条预算并在调用 `read_spill` 时注入最大字节上限（C++ 本身不感知模型窗口），防止模型传超大 `limit` 绕过。

### 2. Layer 2：全工具通用双上限有界投影（`continuation.rs` & `model/projection.rs` & `recall/sources.rs`）

- **保持既有静态工具定义不变**：维持 `model.rs:2332-2334, 2421-2423` 在 `defs` 非空时静态挂入 `continuation::definition()`（`read_tool_result`）；
- **预算定义（按最终投影后的序列化字节计算，最坏密度 1 byte ≈ 1 token）**：
  - `per_call_bytes = max(cfg.window * 3 / 100, 4096)`（例：1M 窗口约 30 KB，128K 窗口保底 4096 B 即 3.2%）；
  - `per_turn_bytes = max(cfg.window * 6 / 100, 8192)`（例：1M 窗口约 60 KB，128K 窗口保底 8192 B 即 6.4%）；
  - 单轮预算覆盖**全部文本型工具结果（包含 `read_tool_result` 与 `read_spill` 在内的并行调用）**，按最终序列化体积扣减，并为同轮其他工具的必要回执预留最小空间：
    - **分页工具（`read_tool_result` / `read_spill`）**：按本轮剩余预算截短本页切片并保留原游标与准确的 `nextOffset`，**绝不套娃生成递归分页引用**；历史已保存的大分页结果在回放投影时同样受该单轮预算约束；
    - **`read_context_source`**：维持其专用游标协议（`continuation::read()` 明确拒收该工具名），直接收紧既有 `sourceBudgetBytes` 使其符合单条与单轮预算，绝不外包 `read_tool_result` 破坏原 `nextCursor`；
    - **`group_read` / `group_external_read` / MCP / `read_image`**：`group_read` 与 `group_external_read` 复用既有授权回执查找路径（`cross.rs:513-517` 保留参与者/执行号/工单权限作用域），MCP 沿用原 `serviceBinding`，`read_image` 保留图片块仅对其文本部分应用文本预算；其余普通工具走统一 `continuation::save()` + `page()`；
  - **稳定 `reference` 防缓存漂移**：`continuation::save()` 关联已持久化消息 `message = Some(msg_id)` 时，采用 `call["runId"].as_str().or(message).unwrap_or(&t.run_id)`，并兼容 `call["name"].as_str().or(call["toolName"].as_str())`；数据库 `messages.tool_calls[].result` 完整原件无损保留；
  - 同步更新 `chat/tests.rs:2914-2987` 中依赖 128K 窗口完整内联 44 KB `group_read` 的旧断言（保留原件逐字可拼回、权限拒绝与无重复执行核心断言）。

### 3. Layer 3：最终 `fit()` 之前的工具循环内动态压缩（`model.rs` & `fold.rs`）

- **解决 `fit()` 提前报错不可达（A-B1）**：在 `model.rs:2482-2491` 最终 `attempt.projection.fit(...)` 拒发**之前**，复用 `measure → forecast → resolve_output → check_wire` 预检本轮预算；仅当 `purpose == "tool"` 且 `max(localInputTokens, candidateTokens) > waitThreshold`（沿用现有严格 `>` 门槛）或预检 `fits != true` 时触发步内前台压缩，压缩完成后再执行最终 `fit()`（仍不满足则保留原有拒发报错与 `rejected` 记录）。未越线且 `fits == true` 时绝不动前缀。
- **严守 `publish()` 覆盖证明与可见性（A-B2）**：
  - 步内加载历史仍严格维持租约 `visibilitySeq`（绝不泄露他员新公开消息）；
  - 推进步内压缩边界至本成员已落盘的前序私有工具行时，检查数据库中在 `visibilitySeq` 之后、本成员私有工具行之间是否夹入了他人新公开消息——**以夹入的未见公开消息为分界，只把能通过 `publish()` 完整覆盖证明的连续区间提交为可发布 L1 批次**，绝不放松 `publish()` 校验，也不扩大本步可见范围。
- **仅替换被压历史前缀、保留未确认输入（A-M1）与防徒劳重跑（A-M2）**：
  - 步内压缩成功后，**只替换 `attempt.messages` 中实际被新 L1 覆盖的历史前缀**，原样保留未压缩尾部、最后一组 `[assistant(tool_use), user(tool_result)]` 以及本步已注入的开轮指令、纠错提示、已取出的跨群/后台提醒和待发送媒体块；
  - 根据规划结果明确区分「已有摘要复用」与「实际新增可执行 L1 批次」，若无新增可压区间则不再重复发起摘要规划，若最终 `fit()` 仍不满足直接止损（绝不引入工具轮数门槛）。

### 4. Layer 4：上游明确超窗步内自救 1 次（`model.rs`）

- 对齐 `fold::overflow()` 同时识别 `model_gateway.cpp:1207-1209` 已归类的明确 HTTP `400` / `413` / `422` 上下文超窗错误；
- 整个步骤（`attempt`）**硬限最多自救 1 次**：
  - 延迟 `media::release(&mut attempt.messages)` 至「确认无需重试」之后，确保重试不丢失待发媒体块；
  - 首次 `request()` 收到明确 `fold::overflow` 时保留首次失败终态记录 `first_id`，在当前请求位置调用强制前台压缩（`force_compact = true` 跳过等待门槛但仍严格遵守合法批次阈值与安全切分规则，不绕过 R1–R4）；
  - 仅当压缩后的 `attempt.messages` 字节数/估算 token **严格小于**失败请求且通过最终 `fit()` 时，以 `retryOf = Some(first_id)` 创建新 `Record` 重试 1 次（保持原 `attempt.reviews`、纠错次数与 `cache_guard`，不重跑已执行的工具调用）；否则立即释放媒体并返回清晰错误。

### 5. Layer 5：L1 纯函数有界装配、安全切分 `overflow` 释放与保守输出上限

- **L1 纯函数无写库有界装配（`fold/summaries.rs:213-217`）**：对 `item["toolCalls"]` 中所有超长工具结果执行纯函数有界投影（不写 `tool_deliveries`），保留原始 `summary.sources` 与消息原件；
- **精确释放 `overflow` 占用（`fold/checkpoint.rs:427-438`, `fold/summaries.rs:519-542`, `fold.rs:842-855`）**：
  - 首次尝试（`active_parent.is_none()`）遇明确 HTTP `400/401/403/404/413/415/422/429` 拒绝的 `status IN ('failed','overflow')` 释放 `summary_inputs`（保留超时/取消/未知状态与 `completed` 检查点保护）；
  - 在 `summaries.rs::summarize()` 中捕获 `checkpoint::request` 返回的 `overflow` 时，**先调用 `split_at_safe_boundary()` 验证确实存在严格更小的合法子切片**：仅当存在合法子切片时才释放该父尝试的 `summary_inputs` 占用并立即在本次 `summarize()` 内转入子切片处理；若为不可分单元则不释放二次失败占用，彻底杜绝跨轮重复超窗；
  - `fold.rs` 规划读取旧版遗留占用时，严格限定 `status = 'overflow'` + 明确 HTTP `400/413/422` 原件 + `NOT EXISTS compaction_parts` + `json_extract(a.record, '$.retryOf') IS NULL` 一次性释放；
- **主请求放行条件与保守 `resolve_output()`（A-M3）**：
  - 仅阻止原样重发已经证明超窗的载荷；若旧群历史工具结果经 Layer 2 有界投影后已显著缩减并通过主模型自身预算（即便 `Consumer::compare` 因投影已小而拒绝新建 L1，或小窗口整理器摘要失败），允许主请求正常继续执行；
  - `Config::resolve_output()`（`model.rs:229-246`）沿用 `local_remaining`、模型目录上限、既有省略规则与原 `fits` 准入不变；当 `local_remaining > 0 && candidateTokens > local_input` 时，取原有效上限与 `self.window.saturating_sub(candidateTokens).max(1)` 的较小值。

### 6. R1–R4 压缩阈值自检（对照 `TODO.md`）

1. 全变更零条数/轮次/层级门槛（合法安全切点属结构不变量，不以行数代替）；
2. 压缩批次阈值（25%）与等待阈值（75%，严格 `>`）仍 100% 由 `compaction_plan.rs` 按 `window × percent / 100` 计算（`compaction_plan.rs` 零修改）；
3. 换用任意窗口模型时压缩阈值自动线性缩放（工具内联预算随窗口比例派生并设 4 KiB / 8 KiB 最小可用保底）；
4. 百分比仍是压缩唯一旋钮，`force_compact` 仅跳过等待门槛而不绕过批次门槛。
