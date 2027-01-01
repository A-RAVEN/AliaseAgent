## 1. Layer 1：4A 搜索目录别名、Sidecar `grep_file` 单行截断与 `read_spill` 窗口上限

- [x] 1.1 `[委派 AliasAgent 开发群]` 修改 `sidecar/src/tools.cpp`（`build_match_entry` / `grep_file`）对超长单行执行 UTF-8 安全截断并标注 `line_truncated: true`；修改 `sidecar/src/spill.cpp` 接受宿主传入的窗口派生最大读取上限；在 `sidecar/test/` 新增包含 1 MB 单行文本的 Catch2 单测。
- [x] 1.2 `[委派 AliasAgent 开发群]` 修改 `rust/core-host/src/native/tools.rs` 与 `native/chat/work/proof.rs`（`identity()`）：对 `grep_file`/`glob_file` 在 `root` 缺失或为 `null` 时将非空 `path` 规范化为 `root`（冲突明确报错），由 Rust 侧按 `cfg.window` 向 `read_spill` 下发字节上限，保持 `tool_definitions.json` 不变；补充 Rust 单元测试。

## 2. Layer 2：全工具通用最坏密度双上限有界投影与既有协议兼容

- [x] 2.1 `[委派 AliasAgent 开发群]` 修改 `rust/core-host/src/native/chat/{continuation.rs,model/projection.rs,model.rs,recall/sources.rs}`：保持 `model.rs` 静态挂入 `read_tool_result` 不变；按最终序列化字节与最坏密度从 `cfg.window` 派生单条（`max(3%, 4096 B)`）与单轮总预算（`max(6%, 8192 B)`），覆盖**全部文本型工具结果（含分页工具并发调用，分页工具按剩余容量截短并保留原游标/准确 `nextOffset` 不套娃）**；`read_context_source` 收紧自有 `sourceBudgetBytes`、`group_read`/`group_external_read` 复用原授权回执路径、MCP 沿用 `serviceBinding`、`read_image` 保留图片块仅对文本受限；稳定化 `continuation::save` 的 `run` 键（`runId → message → turn.run_id`）并兼容 `toolName`，数据库完整原件无损。
- [x] 2.2 `[委派 AliasAgent 开发群]` 同步更新 `rust/core-host/src/native/chat/tests.rs` 中依赖 128K 窗口全文内联 44 KB `group_read` 的旧断言（保留原件逐字可拼回、权限拒绝与无重复执行核心断言），并补充新单测覆盖：单条超大、同轮 15 路并行分页（含 `read_spill`/`read_tool_result`）不突破单轮预算、`read_context_source`/`group_external_read`/MCP 续读兼容、单聊/群聊历史回放 `reference` 与消息前缀稳定。

## 3. Layer 3–5：最终 `fit()` 前步内压缩、上游超窗自救 1 次与安全切分 `overflow` 恢复

- [x] 3.1 `[委派 AliasAgent 开发群]` 修改 `rust/core-host/src/native/chat/{fold.rs,model.rs}`：
  - 将步内压缩判断置于最终 `fit()` 拒发之前（复用 `measure → forecast → resolve_output → check_wire` 预检，仅在 `effective_input > waitThreshold` 或预检 `!fits` 时触发），以夹入的未见公开消息为分界确保 `publish()` 覆盖证明通过，**仅替换实际被压缩的历史前缀**（保留尾部、最后一组 `tool_use/tool_result`、开轮指令、纠错、已取提醒与待发媒体块），区分摘要复用与新增可执行批次防徒劳重跑，压缩后重新执行最终 `fit()`；
  - 对齐 `fold::overflow()` 识别 HTTP 400/413/422；延迟 `media::release()` 至重试决策后，每步最多自救 1 次（保留首次失败记录、强制压缩仅跳过等待门槛、仅载荷严格缩减且过最终 `fit()` 时以 `retryOf` 重试 1 次）。
- [x] 3.2 `[委派 AliasAgent 开发群]` 修改 `rust/core-host/src/native/chat/{fold/summaries.rs,fold/checkpoint.rs,fold.rs,model.rs}`（**严守 `compaction_plan.rs` 零修改与 R1–R4**）：
  - L1 摘要装配使用纯函数无写库全工具通用有界投影；
  - `checkpoint.rs` 对首次明确 HTTP 拒绝的 `status IN ('failed','overflow')` 释放占用；`summaries.rs` 遇 `overflow` 时经 `split_at_safe_boundary()` 确认存在严格更小合法子切片才释放父占用并立即转入子切片处理（不可分单元二次失败锁止）；`fold.rs` 规划读取时按 `retryOf IS NULL` + 无 `compaction_parts` + 明确 HTTP `400/413/422` 一次性释放旧版遗留 `overflow` 占用；
  - 仅阻止原样重发已证超窗载荷（主投影已缩减且过自身预算时允许放行）；`resolve_output()` 取原有效上限与 `max(1, window - candidateTokens)` 较小值（保留目录上限、省略规则与 `fits` 准入）。
- [x] 3.3 `[委派 AliasAgent 开发群]` 补齐独立临时目录 Rust 协议回归测试（模拟本地 HTTP 400/422 网关）：
  - 长工具循环预检 `!fits` / 跨过 `waitThreshold` 触发步内压缩（含夹入他员新公开消息不触发 `摘要覆盖范围已变更`、未丢本步提醒与媒体）；
  - 上游明确 HTTP 400/422 超窗步内自救 1 次（带 `retryOf`、载荷严格缩减重试成功、不可缩减即止损）；
  - 2.6 MB 历史工具输出 + 旧版 `retryOf IS NULL` `overflow` 占用一次性解锁 → 核实占用释放、有界主投影可正常恢复（及可采纳时 L1 成功发布）；连续 `assistant(tool_calls)` 不可切分批次二次 `overflow` 锁止不死循环；`completed` 检查点复用、超时/取消不误释放、`resolve_output` 不退化为 `null`。

## 4. 真实用户路径验收与收尾（由主 Agent 统一串行合并回归手册与开发版验收）

- [x] 4.1 `[主 Agent 直做]` 重新构建 Release `sidecar.dll` 与 `aliasagent-core` / `aliasagent.exe`，先统一同步 `Docs/Regression/`（`python scripts/sync_regression_cases.py`），再运行全量离线门禁（C++ Catch2 `~[live]`、Rust 6-crate `-D warnings` + 真 DLL 网关测试、`openspec validate --strict`、`sync_regression_cases.py --check`、`check_native_sources.py`）。
- [x] 4.2 `[主 Agent 直做]` 原地更新唯一开发版（`16706`、`%USERPROFILE%\.aliasagent-dev`）完成真实用户路径验收（不向开发版库注入任何假 `overflow` 行，不以模拟测试冒充旧群 `ord=1220` 已实测恢复），留存原群真实上下文定位与非交互实窗截图（`desktop.alert = 0`）：
  - **路径 A（真实大单行搜索截断）**：在含子目录及 1 MB 单行 ASCII 文件的临时工作区中，由开发版真实网关模型调用 `grep_file` 命中超长单行，对照原群真实上下文核实返回有界 `line_truncated: true` 及实际消息前缀与缓存指标稳定；
  - **路径 B（真实大文件有界投影与 `read_tool_result` 续读）**：在唯一开发版由真实网关模型调用 `read_file` 读取超大文件触发有界投影并通过 `read_tool_result` 续读，核实数据库完整原件无损、跨轮 `reference` 与消息前缀稳定且上下文不爆窗。
- [x] 4.3 `[主 Agent 直做]` 派未参与实施的子 Agent 独立复审最终交付、原始上下文与实窗证据后归档，并在发布上线后关闭 GitHub Issue #4。
