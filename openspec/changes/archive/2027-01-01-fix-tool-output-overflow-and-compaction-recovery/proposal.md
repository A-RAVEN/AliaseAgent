## Why

GitHub Issue #4 在 `1.9.2` 正式版多 Worktree 并行开发子群中暴露了单步工具输出撑爆上下文且无法恢复的事故；结合源码（`model.rs:2377`、`fold.rs:230-281,578-589,1575-1623`、`continuation.rs`、`checkpoint.rs`）深挖后，确认这是五层缺口叠加形成的系统性溢出隐患：
1. **4A · 搜索目录参数静默失效**：`grep_file`/`glob_file` 传常见别名 `path` 被 C++ 静默忽略退回全仓扫描，误命中 `.fbx` 3D 模型文件；
2. **4B · 缺少全工具通用的单条 + 单轮最坏密度内联硬上限**：`grep_file` 未截断超长单行（把 2.58 MB Base64 整行吐出，上游实测 209 万 tokens），且普通网关路径（`model/projection.rs`）未对全部文本型工具结果（含分页工具并发调用）施加按最坏密度派生的单条与单轮序列化总预算上限；
3. **4C · 工具循环内永远不触发压缩（长步滚雪球）**：`model.rs:2377` 仅在开轮前调一次 `fold::project`，进入长工具循环后全程不再触发压缩，且 `fold.rs:1575-1581` 的 `settled_end` 停在开轮前 `visibilitySeq`，长步循环会一路滚穿 75% 甚至 100% 窗口；
4. **4D · 上游真实 `overflow` 步内不自救**：本地 `UTF-16 / 4` 对高密度代码/JSON/Base64 系统性低估 2–3 倍，主/工具请求撞上上游明确 `HTTP 400/413/422` 上下文超窗时直接报错退出，不做步内强制压缩自救；
5. **4E · 压缩器自身无界内联且 `overflow` 永久锁死 `summary_inputs`**：L1 摘要装配全文内联 `toolCalls`，且 `fold/checkpoint.rs:427-438` 释放占用只认 `status='failed'` 漏了 `status='overflow'`，导致一次超窗即永久锁死该成员。

## What Changes

- **Layer 1（4A + Sidecar 单行截断）**：`native/tools.rs` 与 `work/proof.rs::identity()` 兼容 `grep_file`/`glob_file` 的 `path -> root`（冲突报错）；`sidecar/src/tools.cpp` 对 `grep_file` 超长单行执行 UTF-8 安全截断并标注 `line_truncated: true`；Rust `native/tools.rs` 按当前 `cfg.window` 推导并向 Sidecar 传入 `read_spill` 字节上限。
- **Layer 2（4B 全工具通用双上限有界投影，兼容既有专用分页工具）**：保持 `model.rs` 既有静态挂入 `read_tool_result` 不变；按最坏密度（1 byte ≈ 1 token）由 `cfg.window` 派生单条与单轮序列化总字节预算（128K 窗口保底 4 KiB / 8 KiB），覆盖**全部文本型工具结果（含 `read_tool_result` / `read_spill` 并发分页调用）**：
  - `read_context_source` 保留自有游标并收紧 `sourceBudgetBytes`；`group_read`/`group_external_read` 复用既有授权回执查找路径，MCP 沿用原 `serviceBinding`；`read_image` 保留图片块仅对文本受预算约束；分页工具分配本轮剩余容量并保留原游标/准确 `nextOffset`（绝不产生递归分页引用）；
  - 稳定化 `continuation::save` 的 `run` 键（`call["runId"] → message → turn.run_id`）并兼容 `toolName`，数据库完整原件无损保留。
- **Layer 3（4C 工具循环内动态触发前台压缩，保发布证明与未确认输入）**：在最终 `fit()` 拒发**之前**（复用 `measure → forecast → resolve_output → check_wire` 结果），仅在 `effective_input > waitThreshold` 或预算不满足时触发步内前台压缩（未越线零前缀改动）；步内推进压缩范围时以实际夹入的未见公开消息为分界，**只发布能通过现有 `publish()` 完整覆盖证明的连续区间**；**仅替换实际被压缩的历史前缀**，保留未压缩尾部、最后一组 `tool_use/tool_result` 以及本步临时指令/提醒/待发媒体块，区分已有摘要复用与实际新增可压批次防止徒劳重跑。
- **Layer 4（4D 上游明确超窗步内自救 1 次）**：对齐 `fold::overflow()` 覆盖 `model_gateway.cpp` 已识别的 HTTP 400/413/422 上下文超窗；每步硬限最多自救 1 次：保留首次失败记录与待发媒体块（延迟 `media::release()` 至重试决策后），在当前请求位置触发强制前台压缩（跳过等待门槛但仍守合法批次与切分规则），仅在载荷确实严格缩减后创建带 `retryOf` 的新 `Record` 重试 1 次，否则立即止损。
- **Layer 5（4E 压缩器纯函数有界装配、安全切分 `overflow` 释放与保守输出上限）**：**零修改 `compaction_plan.rs` 阈值规则（严守 `TODO.md` R1–R4）**；L1 摘要装配使用纯函数无写库全工具通用有界投影；`checkpoint.rs` 对首次明确 HTTP 拒绝 `status IN ('failed','overflow')` 释放占用；在 `summarize()` 内遇到 `overflow` 时先用 `split_at_safe_boundary()` 确认**确实存在严格更小的合法子切片**才释放父占用并立即转入子切片处理（不可分单元二次失败永久保留占用）；`fold.rs` 规划读取时按 `retryOf IS NULL` + 无 `compaction_parts` + 明确 HTTP `400/413/422` 一次性释放旧版遗留僵死占用；仅阻断原样重发已证超窗载荷（主请求经有界投影已缩减且过预算时允许放行）；`resolve_output()` 取原有效上限与 `max(1, window - candidateTokens)` 的较小值。

## Capabilities

### New Capabilities

- 无。

### Modified Capabilities

- `file-search`：`grep_file`/`glob_file` 兼容 `path` 作为 `root` 别名（冲突报错），且 `grep_file` 对超长单行执行 UTF-8 安全截断。
- `tool-result-continuation`：普通网关对全部文本型工具结果（含分页工具并发调用，并兼容既有 `read_context_source`/`group_read`/`group_external_read`/MCP 协议）实施按最坏密度随 `cfg.window` 派生的单条 + 单轮序列化总预算有界投影，稳定 `reference` 不破缓存前缀且数据库原件无损。
- `context-compaction`：同步修订近区历史投影与步内可见区间契约，支持工具循环内动态压缩（仅替换已压前缀且仅发布可过覆盖证明的连续区间）、上游明确超窗步内自救 1 次、L1 纯函数有界装配与 `overflow` 占用释放恢复，严守 R1–R4 百分比阈值契约。

## Impact

- **C++ Sidecar**：`sidecar/src/tools.cpp`、`sidecar/src/spill.cpp`、`sidecar/test/`。
- **Rust**：`rust/core-host/src/native/{tools.rs,chat/work/proof.rs,chat/continuation.rs,chat/model/projection.rs,chat/model.rs,chat/fold.rs,chat/fold/checkpoint.rs,chat/fold/summaries.rs,chat/recall/sources.rs,chat/tests.rs}`。
- **Web**：零修改。
- **与 Issue #5 并行边界**：生产源码清单零交集，可并行编码实施；`Docs/Regression/specs.md` 同步与唯一开发版构建验收由主 Agent 统一串行合并处理。
