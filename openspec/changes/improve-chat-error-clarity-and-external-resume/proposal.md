## Why

对照 `AGENTS.md`「先让人看懂、用得顺手」第一原则与 `Docs/known-bugs.md` 留存项，当前聊天界面与外部执行器恢复路径仍存在两类确定性体验问题：

1. **内部错误码与协议术语仍直接暴露给普通用户**：
   - `web/src/protocol.ts:943-945` 将所有 JSON-RPC 错误拼成 `[code] message`；
   - `web/src/App.tsx:151-153`（共 10 处横幅错误）与 `:1082-1084`（`turn.failed`）、`web/src/chat/SendProgress.tsx:17-24`、`web/src/group/ContextSources.tsx:31,65,86,119,155,162`、`web/src/group/GroupEditors.tsx:89,215` 与 `web/src/group/GroupView.tsx:489,493,568,585,608,621,635,659,722,740,947,2132` 将 `[-32602] context_source_unavailable：...`、`owner_required:`、`no_speaker:`、`execution_permission_required`、`protocol_corrections_exhausted`、`Codex <method> rejected (code=...)` 等内部码与英文协议串直接渲染在聊天横幅与交互提示中；
   - `web/src/group/GroupCorrectionNotice.tsx:66` 直接向用户展示内部工具名 `'group_route 工具同步'`。
2. **外部执行器 `thread/resume` / `session/resume` 失败重建会话时缺少恢复点提示与近期上下文补喂**：
   - `rust/core-host/src/native/chat/external.rs:261-276`（Codex `thread/resume` 报 `Codex thread missing`）与 `rust/core-host/src/native/chat/external/acp.rs:427-433`（Antigravity `session/resume`/`session/load` 报 `-32002`）在重建新 thread/session 时仅向 stderr 打印一行日志，聊天界面没有任何可见恢复点提示；
   - `rust/core-host/src/native/chat/external/delivery.rs:94-156` 在已有旧 `external_last_seq` 时仅带上当前触发消息（`AND m.seq > ?4 OR m.seq = ?5`）与固定短句「更早的 native 历史不在本 thread 里」，重建后的外部执行器既不知道之前讨论了什么，也没有明确告知用户外部会话已从新线程接续。

## What Changes

- **Web 侧统一用户可读错误格式化层（严守原始判断逻辑与诊断原件）**：
  - 新增纯函数模块 `web/src/chat/userError.ts`，统一剥离 `[-32xxx]` JSON-RPC 码前缀并将常见内部错误码/协议前缀归口为清晰、可执行的中文提示；
  - 接入 `App.tsx`（含 `:151 errorText` 共用入口与 `turn.failed`）、`SendProgress.tsx`（仅渲染输出层，保留 `:48-55` 原始去重匹配）、`ContextSources.tsx`（保留 `:79 context_retention_budget` 原始匹配，仅格式化展示串）、`GroupEditors.tsx`（仅格式化 `:89`/`215` 展示层，绝不破坏 `:259 /^\[-?\d+\]/` 断线判断）、`GroupView.tsx` 与 `GroupCorrectionNotice.tsx`（将 `'group_route 工具同步'` 改为 `'群主路由同步'`，保留 `:113` 成员视图折叠 `<details>` 原始 `step.error`）；同步更新 `GroupView.test.tsx:1190,1202` 既有断言；
  - 不改动 `protocol.ts` 底层错误格式，不删除或改写任何后端落库记录。
- **外部执行器失效重建会话时的恢复点提示与权限内近期公开上下文补喂**：
  - 在 `rust/core-host/src/native/chat/external.rs`（`open_thread` / `setup`，并在 Codex catalog 重试循环中累积 `is_recovered |= opened.recovered`）与 `external/acp.rs`（`Client::session` / `setup`）区分「首次建线程」与「原外部会话失效后新建替代线程（`recovered`）」；
  - 当 `recovered == true` 时：① 在 `turns()` 首轮发请求前通过 `emit_phase(turn, "recovered", "原外部会话已失效，已新建会话并补喂近期可见记录")` 发出瞬态恢复提示并**跳过该首轮的 `"sending"` 覆盖**（直到首个输出/思考/工具/终态事件自动清除；后续提醒轮照常发 `"sending"`，不污染 `messages` 表）；② 在 `deliver()` 中按需调用 `external/delivery.rs::recovery_bootstrap`，按 16 KiB UTF-8 安全字节预算、分单聊/群聊分支、严格遵守 `visibility='public'`、`m.seq > history_after_seq`、`m.seq < trigger_msg_seq` 与 `visibilitySeq` 上界，向新会话补喂近期公开对话片段，同时明确保留「更早的 native 历史不在本 thread 里 / 不可恢复」边界声明。
- **同步更新 `Docs/known-bugs.md`**：关闭对应的两条已解决体验条目。

## Capabilities

### New Capabilities

无。

### Modified Capabilities

- `web-chat-screen`：明确用户可见的聊天错误横幅、发送进度、保留/来源弹窗与协作提示须剥离内部 RPC 码与协议术语并呈现清晰中文说明，同时保留原始诊断入口不丢失。
- `external-harness-agent`：修订「取消、进程回收与 thread 丢失恢复」，明确外部执行器（Codex / Antigravity）在 `thread/resume` 或 `session/resume` 失效后新建替代会话时，发出不被首轮 `"sending"` 覆写的瞬态 `recovered` 阶段提示，并在保留「更早的 native 历史不可恢复」说明的前提下按严格可见性边界补喂有界近期公开对话片段。

## Impact

- 涉及 `web/src/chat/userError.ts`、`web/src/App.tsx`、`web/src/chat/SendProgress.tsx`、`web/src/group/{GroupCorrectionNotice.tsx,ContextSources.tsx,GroupEditors.tsx,GroupView.tsx,GroupView.test.tsx}`、`rust/core-host/src/native/chat/external.rs`、`rust/core-host/src/native/chat/external/{acp.rs,delivery.rs}`、`Docs/known-bugs.md` 及对应 Rust/Vitest 单测；**不改动** `compaction_plan.rs`（零涉及 R1–R4 压缩规则）、不改动 SQLite schema、不删除或改写任何原件历史。与 K2 共享 `GroupEditors.tsx`/`GroupView.tsx`/`Docs/known-bugs.md`，按序在 K2 之后串行实施。
- 用户体验：界面不再突然弹出 `[-32602] context_source_unavailable` 或 `group_route 工具同步` 等内部代码词；外部执行器旧 thread 失效重建时用户能看见清晰恢复提示（不被 `"sending"` 瞬间冲掉），且新 thread 能接上近期可见公开讨论而不完全失忆。
- 适合优先通过 AliasAgent `1.8.3` 开发群完成 Rust + Web 实现、单测与只读审查，再由外部主 Agent 在唯一开发版完成实窗 GUI 验收与独立复审（并如实标明未登录外部账号时的实时云端重建测试边界）。
