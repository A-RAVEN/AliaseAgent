## Context

- 当前 `rust/core-host/src/native/chat/external.rs` 与 `rust/core-host/src/native/chat/external/acp.rs` 在外部 Codex / Antigravity 轮次启动子进程、建立或恢复 thread/session、以及等待首轮响应期间不发出任何阶段事件；前端 `web/src/App.tsx` 仅白名单转发固定 `agent.event` 类型，且群聊分支（`event.groupId`）完全绕过单聊 `applyAgentEvent`；同时 `web/src/chat/events.ts` 在遇到带 `displayPart` 的文本/思考事件时会提前返回。
- 当前 `web/src/components/TemplatesPage.tsx` 在 `providers.length === 0` 时直接禁用 `template-add` 按钮且无文字提示；进入新增/编辑表单后，当可用 `providers`（含已配置与本地自动发现的 `localCodex`/`localAntigravity`）中没有外部执行器时，执行方式下拉框旁也无指引。

## Goals / Non-Goals

**Goals:**
- 在 Codex（`external.rs`）与 Antigravity（`acp.rs` + `external.rs`）外部轮次的启动进程、建立/恢复会话、等待回复节点，通过现有非持久化实时事件通道 `turn.event("external.phase", ...)` 向前端推送阶段文案；
- 在 Web 单聊（`App.tsx` → `applyAgentEvent` → `render.ts` → `MessageList.tsx`）与群聊（`App.tsx` `event.groupId` → `GroupView.tsx`）双路径均正确展示并在输出/思考/工具/结束/失败/换群/重连时彻底清除 `streamingPhase`，绝不污染 SQLite 消息表；
- 在 `TemplatesPage.tsx` 已成功加载（`list.current`）且无 Provider 时，以及编辑器可用列表中无外部执行器时，展示内联中文指引且不破坏两栏栅格与加载/报错态。

**Non-Goals:**
- 不改动普通网关（HTTP SSE）轮次的流式事件；
- 不改变 `TemplatesPage` 的保存载荷、RPC 契约或 `workspace.show` / `workspace.inspect` 语义；
- 无人值守验收期间不触发任何外部 Codex / Antigravity 账号登录，也不删除开发版现有 Provider 配置。

## Decisions

### D1：非持久化实时阶段事件 `external.phase`（Codex + Antigravity 双覆盖）
- 在 `rust/core-host/src/native/chat/external.rs` 定义 `pub(super) fn emit_phase(turn: &Turn, phase: &str, label: &str)`，内部直接调用 `turn.event("external.phase", json!({"phase": phase, "label": label}))`（`Turn::event` 自动跳过子任务租约、附带 `sessionId` / `groupId` / `memberId`、经 `Core::notify` 实时广播 WebSocket 且**绝不写 `messages` 或 `history_events`**）：
  - Codex（`external.rs::setup`）：`Server::open` 前发 `("starting", "正在启动外部执行器…")`，`open_thread` 前发 `("thread", "正在建立外部会话…")`；
  - Antigravity（`acp.rs::setup`，含 `role_needed` 重开路径，不影响无 `Turn` 的 `acp::models` 探测）：`Client::open` 前发 `("starting", "正在启动外部执行器…")`，`client.session` 前发 `("thread", "正在建立外部会话…")`；
  - 双方请求阶段（`external.rs::turns`）：发起 `turn/start` 或 `client.prompt` 前发 `("sending", "正在等待外部模型回复…")`。

### D2：Web 单聊 + 群聊双路径归约与渲染
- **单聊路径**：
  - `web/src/App.tsx`：在单聊 `switch (event.type)` 中放行 `case 'external.phase':`，并在 `refreshAfterReconnect` 的 `ended` 收敛分支清空 `streamingPhase: undefined`；
  - `web/src/chat/model.ts`：`ChatView` 新增 `streamingPhase?: string`；
  - `web/src/chat/events.ts`：
    - 在处理 `displayPart` 早退分支前，若 `event.type` 属于 `assistant.chunk` / `thinking.delta` / `thinking.block` / `tool.call` / `tool.result`，先清除 `streamingPhase: undefined`，避免真实 Codex/Antigravity 带 `displayPart` 事件跳过 `switch` 导致阶段文案卡死；
    - 在 `switch (event.type)` 新增 `case 'external.phase':` 设置 `streamingPhase`（仅非空字符串）；在 `assistant.chunk`、`assistant.message`、`tool.call`、`tool.result`、`thinking.delta`、`thinking.block`、`turn.failed` 及 `agent.streaming`（`true` 新轮重置、`false` 结束清除）均清空 `streamingPhase: undefined`；
  - `web/src/chat/render.ts`：`ChatItem` 增加可选 `label?: string`，在 `orderedTurnItems` 与 `renderMessages` 两处 `kind: 'indicator'` 构造点均透传 `view.streamingPhase`（缺省时不设或 `undefined`）；
  - `web/src/components/MessageList.tsx`：`streaming-indicator` 展示 `{item.label || '正在生成…'}`（无头像，兼容既有全部断言）。
- **群聊路径**：
  - `web/src/App.tsx`：维护 `groupMemberPhases: Record<string, string>`（键为 `memberId`），在 `event.groupId === currentSessionIdRef.current` 分支中：
    - 收到 `external.phase` 且有 `memberId` 与非空 `label` 时记录 `groupMemberPhases[memberId] = label`；
    - 收到该成员的 `assistant.chunk`、`assistant.message`、`tool.call`、`tool.result`、`thinking.delta`、`thinking.block`、`turn.failed` 或 `agent.streaming(false)` 时移除该成员键；切换会话、重连恢复或链结束时清空整个映射；
  - `web/src/group/GroupView.tsx`：接收可选 `memberPhases?: Record<string, string>`，当成员处于流式/反应态且存在对应阶段文案时，在头部状态行或对应成员状态标签处展示该阶段文案（如 `成员名：正在启动外部执行器…`），不串到其他成员。

### D3：模板管理与编辑器内联指引（`TemplatesPage.tsx`）
- 列表空态指引：条件严格为 `!form && !onCreated && list.current && providers.length === 0`（确认已连接、加载完成且无报错，绝不在加载中或失败时误闪），渲染 `<p data-testid="templates-no-providers-hint">暂无可用服务，请先在「Provider 配置」中添加模型服务或外部执行器。</p>`。
- 编辑器外部执行器指引：放在「执行方式」`<label>` 同一栅格单元内（保持 `sm:grid-cols-2` 两栏对齐），条件为 `!providers.some((name) => isExternalProvider({ kind: providerKinds[name] }))`（已配置与本机探测到的 `localCodex`/`localAntigravity` 均计入可用外部执行器），满足时渲染 `<p data-testid="template-external-provider-hint">如需使用 Codex 或 Antigravity，可先在「Provider 配置」中添加对应服务。</p>`。

## 交互与验收视角

- **普通用户看到什么**：单聊与群聊中使用外部成员时，首字前可见当前准备阶段，出字后平滑切回正常回复且历史聊天零阶段残留；模板页缺服务或缺外部执行器时可见清晰 1 行中文提示。
- **开发者如何查证**：
  - Rust 单测：验证 `emit_phase` 经 `Turn::event` 推送正确载荷（含 `sessionId` / `groupId` / `memberId`）且不写入 `messages` 表；
  - Web Vitest：`events.test.ts`（含带 `displayPart` 的真实载荷与 `turn.failed`）、`render.test.ts`（两处 `indicator` 构造点）、`App` 级事件路由测试（单聊 + 群聊多成员隔离）与 `TemplatesPage.test.tsx`（loading / error / 空态 / 仅网关 / 含外部 Provider 5 种状态）；
  - 唯一开发版真实 GUI：原地构建（`powershell -File scripts/start_development.ps1 -BuildOnly`）后启动唯一开发版，用合法 `workspace.show` 目标（`commandSettings`、`templateEditor` 传已有模板 `id`）与 `workspace.inspect` 核对实窗截图与零弹窗（`ALERTS=0`），先只读查询 `codex.auth.status` 确认外部账号可用性，不可免交互登录时如实记录限制而不发起登录、不提前宣称全闭环。

## Risks / Trade-offs

- **[Risk] jsdom 下 `MessageList` 的 `@tanstack/react-virtual` 默认产出 0 行** → Mitigation：渲染层断言落在纯函数 `render.test.ts` + `App`/`GroupView` 集成测试，避免脆弱的 jsdom 虚拟高度 mock。
- **[Risk] 开发版已有 Provider 且本机可能已装本地 Codex** → Mitigation：绝不删开发版既有配置制造空态；两种空态提示以 Vitest 完整覆盖，开发版真实验收核对正常页面渲染、无误闪提示与无回归。
