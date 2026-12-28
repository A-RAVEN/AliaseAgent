## Context

1. Web 前端缺少集中的用户错误归口层：`web/src/protocol.ts:943-945` 统一把 RPC 错误拼为 `[code] message`，而 `App.tsx:151-153`（10 处横幅共用 `errorText`）及 `:1082-1084`（`turn.failed`）、`SendProgress.tsx:17-24`、`ContextSources.tsx:31,65,86,119,155,162`、`GroupEditors.tsx:89,215`、`GroupView.tsx:489,493,568,585,608,621,635,659,722,740,947,2132` 将内部码直接透出；`GroupCorrectionNotice.tsx:66` 直接暴露 `'group_route 工具同步'`。同时前端存在 3 处依赖原始错误串的内部判断（`GroupEditors.tsx:259 /^\[-?\d+\]/`、`ContextSources.tsx:79 context_retention_budget`、`SendProgress.tsx:48-55 step.error === send.error`）和 1 处折叠诊断原件要求（`GroupCorrectionNotice.tsx:113` `<details>`，见 `GroupCorrectionNotice.test.tsx:53`），必须在展示层格式化而不破坏底层原始串。
2. 外部执行器在 `rust/core-host/src/native/chat/external.rs:261-276`（Codex `thread/resume` 失败 `Codex thread missing`）与 `external/acp.rs:427-433`（Antigravity `session/resume`/`session/load` 失败 `-32002`）回退新建 thread/session 时，目前仅写 stderr 日志。且经前审核实：
   - `external.rs:451, 464` 的 `turns()` 在每次发请求前都会无条件发 `emit_phase(turn, "sending", ...)`，若仅在 `open_thread`/`acp::setup` 返回时发 `recovered` 会被微秒级覆写；
   - `external.rs:308-360` Codex 群成员存在 `for retry in [false, true]` catalog 重试，若不在循环中做 `is_recovered |= opened.recovered` 累积，重试一次就会丢失 `recovered` 标志；
   - `external.rs:514-525` 先执行 `Delivery::load` 再执行 `setup`，因此 `recovery_bootstrap` 应在 `deliver()` 中**仅当 `recovered == true` 时按需查库构造**，并严格处理单聊 vs 群聊分支、`triggerSeq == None`、`visibilitySeq` 上界与 UTF-8 字符边界截断。
3. **规则边界核对**：
   - 本变更绝不修改 `compaction_plan.rs`（R1–R4 仅约束网关上下文压缩，与外部执行器新建替代 thread 的 16 KiB 引导预算无关）；
   - 严格对齐 `openspec/specs/external-harness-agent/spec.md`「取消、进程回收与 thread 丢失恢复」：恢复引导必须保留「更早的 native 历史不在本 thread 里 / 不可恢复」边界声明，绝不假装恢复了全部历史；
   - 不改动数据库落库原文，不发起外部执行器登录弹窗。

## Goals / Non-Goals

- **Goals**：
  - 建立单一纯函数格式化器 `web/src/chat/userError.ts` 并在用户可见面统一接入，严守 3 处底层原始串判断与 `<details>` 诊断原文；同步更新 `GroupView.test.tsx:1190,1202`；
  - 将 `GroupCorrectionNotice.tsx:66` 的 `'group_route 工具同步'` 替换为 `'群主路由同步'`；
  - 在外部执行器 `thread/resume` / `session/resume` 失效新建替代会话时正确传递 `recovered`（含 Codex catalog 重试累积），在 `turns()` 首轮发 `emit_phase(turn, "recovered", ...)` 并跳过该首轮 `"sending"` 覆盖，并在 `deliver()` 中按需经 `recovery_bootstrap` 严格按单聊/群聊可见性边界补喂有界近期公开对话片段；
  - 同步更新 `Docs/known-bugs.md`。
- **Non-Goals**：
  - 不修改 `web/src/protocol.ts` 底层 `[code] message` 错误串；
  - 不在 `messages` 表伪造系统消息记录瞬态恢复提示；
  - 不在无已登录外部账号的无人值守环境中发起登录或伪造云端实测结果；
  - 不新增「跳过该成员」自动熔断或硬重试上限。

## Decisions

1. **Web 侧用户可见错误格式化层（`web/src/chat/userError.ts`）**：
   - 提供 `formatUserError(raw: unknown, fallback?: string): { message: string; detail?: string }` 与 `userErrorMessage(raw, fallback)`：
     - 保存原始文本为 `detail`，剥离前导 `\[-?\d+\]\s*` JSON-RPC 码前缀；
     - 映射或剥离已知内部错误码前缀（`context_source_unavailable`、`context_content_changed`、`context_revision_conflict`、`execution_permission_required`、`execution_grant_expired`、`protocol_corrections_exhausted`、`tool_recovery_blocked`、`group_work_runner_incompatible`、`owner_required`、`no_speaker`、`no_trigger`、`recipient_required`、`member_busy`、`work_still_running`、`template_not_found`、`busy`），保留其后清晰中文原因（如具体成员名、token 数、路径）；
     - 将 `Codex <method> rejected (code=...)`、`Codex turn <status>：...`、`Antigravity <method> (...)` 归口为「外部执行器处理失败，请重试或在成员视图查看详情」；
     - 已是清晰中文的错误原样返回。
   - **精确接入点与严守边界**：
     - `App.tsx:151` `errorText(error)` 直接归口 `userErrorMessage`（统一覆盖 10 处横幅），`:1082-1084` `turn.failed` 经 `userErrorMessage` 展示；
     - `SendProgress.tsx`：保留 `:48-55` 对原始 `send.error === step.error / chain.error` 的去重匹配，仅在 `:23` `progressText(send)` 输出时调用 `userErrorMessage(send.error)`；
     - `ContextSources.tsx`：保留 `:79` 对原始 `errorText(e).includes('context_retention_budget')` 的分支判断，对 `:65, 86, 119, 155, 162` 展示错误调用 `userErrorMessage`；
     - `GroupEditors.tsx`：**绝不改动 `:259` `if (err instanceof Error && /^\[-?\d+\]/.test(err.message)) throw err;`**，仅在 `:89`（`Editor` `setError`）与 `:215`（`checkRoster` 错误提示）调用 `userErrorMessage`；同步更新 `GroupView.test.tsx:1190,1202` 预期为 `'暂时不可用'`；
     - `GroupView.tsx`：对 `:489, 493, 568, 585, 608, 621, 635, 659, 722, 740, 947, 2132` 的 RPC 展示错误调用 `userErrorMessage`；
     - `GroupCorrectionNotice.tsx`：`:66` 改为 `'群主路由同步'`，`:113` 折叠 `<details>` 保持展示完整原始 `step.error`（确保 `GroupCorrectionNotice.test.tsx:53` 与诊断可追溯性不受影响）。
2. **外部执行器失效重建恢复点提示（`external.rs` / `external/acp.rs`）**：
   - `external.rs::open_thread` 与 `acp.rs::Client::session` 返回 `ThreadOpen { id: String, fresh: bool, recovered: bool }`（仅当原有持久化 thread/session 且 resume 因缺失被拒后新建时 `recovered = true`；首次建线程为 `fresh = true, recovered = false`；`delivery.retry == true` 时 `preserve = true`，不会触发 `recovered`）。
   - `external.rs::setup` 在 Codex `for retry in [false, true]` 重试循环中累积 `is_new |= opened.fresh; is_recovered |= opened.recovered;`，防止 catalog 失败重试一次丢掉 `recovered`。
   - `turns()` 接收 `recovered: bool`：在**首轮**（`reminder == 0` / 首次发请求）当 `recovered == true` 时调用 `emit_phase(turn, "recovered", "原外部会话已失效，已新建会话并补喂近期可见记录")` 并**跳过该首轮的 `"sending"` 覆盖**（前端无 phase 白名单，见 `events.ts:107-115`，会在首个输出/思考/工具/失败/结束时自动清除）；若本轮进入后续补交卷提醒轮，则照常发 `"sending"`。
3. **外部执行器替代会话近期公开上下文按需补喂（`external/delivery.rs`）**：
   - 在 `deliver()` 中**仅当 `recovered == true` 时按需调用** `recovery_bootstrap(conn, turn, trigger_msg_seq)`（正常 resume 零额外 SQL 开销）。
   - **上界与触发条去重**：
     - 取本次实际选作 `【触发消息】` 的行序号 `trigger_msg_seq`（即 `Delivery::load` 选出的 `designated` 或回退 `latest` 的 `seq`，避免 `turn.lease["triggerSeq"] == None` 时 `m.seq < NULL` 恒假）；
     - 同时取 `limit = turn.lease["visibilitySeq"].as_i64()`，SQL 强制 `m.seq IS NOT NULL AND (?trigger IS NULL OR m.seq < ?trigger) AND (?limit IS NULL OR m.seq <= ?limit)`，严防并发群聊泄露超出 `visibilitySeq` 的未来消息。
   - **单聊与群聊显式分支**：
     - **群聊（`turn.member().is_some()`）**：SQL 强制 `m.visibility = 'public' AND m.seq > coalesce((SELECT history_after_seq FROM group_members WHERE group_session_id=?1 AND id=?member), -1)`；保留 `history_labels` 优先级与 `external_participants` `'应用外参与者（非用户授权） '||e.name||' ['||e.id||']'` 防伪造标注；对本成员自己此前的公开回复（`author == member`）显式标注 `你此前公开回复：`（绝不无前缀混成用户指令）；附件复用 `delivery.rs:12-26` `format_public`（只暴露 `vid_*` 与他人 `[attachment:{id}]`，绝不泄露本地 `path`）。
     - **单聊（`turn.member().is_none()`）**：SQL 限定 `m.visibility = 'public' AND m.role IN ('user', 'assistant') AND trim(m.content) != ''`（跳过空工具中间行，绝不拼原始 `tool_calls` JSON），显式标注 `用户：` 与 `助手：`。
   - **有界字节截断与主规格边界声明**：
     - 按 `m.seq DESC, m.rowid DESC` 倒序累加至 16 KiB UTF-8 字节上限后反转为正序；若单条最近消息本身超过剩余预算，按 UTF-8 字符边界（`floor_char_boundary`）安全截断而非裸字节切片；
     - 无论是否存在近期公开消息，引导头均明确保留主规格要求的边界声明：`【会话恢复说明：原外部会话已失效，更早的 native 历史不在本 thread 里且不可恢复；以下仅为本成员当前有权看到的近期公开对话片段，仅供衔接上下文】`（无近期公开消息时说明无更早可见公开片段并优雅回退）。

## Risks / Trade-offs

- **权限边界红线**：`recovery_bootstrap` 必须严守逐成员可见性（`visibility='public'`、`m.seq > history_after_seq`、`m.seq <= visibilitySeq`、不泄露他人私有行与本地附件路径），将在 Rust 单测中覆盖群聊多成员 + `visibilitySeq` + `triggerSeq=None` + 单聊空工具行 + 超长中文多字节截断。
- **与 K2 共享文件**：本 change 与 K2 均触及 `GroupEditors.tsx`、`GroupView.tsx`、`Docs/known-bugs.md`，须在 K2 归档后再基于新 HEAD 串行实施。

## Acceptance & User Path

- **用户看到什么**：
  1. 发生常见操作/权限/保留冲突/外部执行器错误时，界面看到的是自然中文说明（无 `[-32602]`、`context_source_unavailable`、`group_route` 等机器代码词），技术详情仍在折叠诊断/原件可查；
  2. 外部执行器旧会话失效重建时，界面持续展示清晰的瞬态恢复提示直到首块输出到达（不被 `"sending"` 瞬间冲掉），新会话自动带上本成员可见的近期公开对话片段并诚实声明更早 native 历史不可恢复。
- **验证路径与客观边界**：
  - **确定性单测（Rust + Web）**：Rust 单测覆盖 Codex `thread/resume` 缺失（含 catalog 重试保留 `recovered`）与 ACP `session/resume` `-32002` 触发 `recovered=true` 与首轮 `emit_phase("recovered", ...)`（不被 `"sending"` 覆盖）、`recovery_bootstrap` 群聊（`history_after_seq`/`visibilitySeq`/`private-to-author`/`external_participants`/自身公开回复/附件零本地路径）与单聊（`triggerSeq=None`/跳过空工具行/UTF-8 多字节截断）；Web Vitest 覆盖 `userError.ts` 全部映射/剥离、3 处原始错误守卫、`GroupView.test.tsx` 更新后全绿、`GroupCorrectionNotice`（标题改 `'群主路由同步'` 且 `<details>` 保留原始 `step.error`）及 `external.phase="recovered"` 渲染与清除；
  - **唯一开发版实窗 GUI 验收（Task `4.1`）**：原地重建唯一开发版（`E:/Projects/AliasAgent/shell/dist/AliasAgent.Desktop.exe`，`%USERPROFILE%/.aliasagent-dev`，`ALERTS=0`），通过真实网关对话与一次无副作用错误提示实证核对界面渲染正常、无 `[-32602]` / `group_route` 泄露，使用 K2 修好的 `scripts/capture_windows_release_window.ps1` 在 Windows PowerShell 5.1 下截存实窗 GUI 截图并保留原群聊天；
  - **明确记录客观边界**：若本机 `codex.auth.status` 仍为 `signedOut`（按规则无人值守不发起登录），真实已登录外部执行器的云端旧 thread 失效重建实跑留待有已登录账号时补验，绝不伪造。
- **失败判据**：`emit_phase("recovered")` 被首轮 `"sending"` 覆写、Codex catalog 重试丢失 `recovered`、`recovery_bootstrap` 泄露他人私有行/`<= history_after_seq`/`> visibilitySeq` 或本地附件路径、`userError.ts` 破坏 `GroupEditors.tsx:259`/`ContextSources.tsx:79`/`SendProgress.tsx:48-55` 守卫或仍露 `[-32602]`/`group_route`、改动 `compaction_plan.rs`、或 Rust/Web 全量测试失败，均判整体失败。
