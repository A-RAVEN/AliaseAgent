## Why

[Docs/known-bugs.md](../../../Docs/known-bugs.md) 中记录了两项真实且高频影响日常开发体验的界面交互缺口（均已在当前源码核实仍未解决）：
1. 外部 Codex / Antigravity 轮次在启动子进程、建立/恢复 thread/session 或发出首轮请求阶段耗时可能长达数秒至数十秒，期间 Web 聊天区（单聊与群聊）全程只显示静态的「正在生成…」或「正在反应…」，用户无法区分“正在启动/建会话”还是“已经卡死”；
2. 模板管理页（`web/src/components/TemplatesPage.tsx`）在尚未配置任何 Provider 时「添加模板」按钮直接置灰且无提示；打开模板编辑器时若可用列表（含本地自动探测）中不含任何 Codex / Antigravity 外部 Provider，执行方式下拉框旁也无指引告知用户可在「Provider 配置」中添加。

## What Changes

- **外部轮次实时阶段外露（Rust 核心 + Web 单聊与群聊前端，纯内存实时事件、不写聊天库）**：
  - 在 `rust/core-host/src/native/chat/external.rs` 与 `rust/core-host/src/native/chat/external/acp.rs` 的外部执行器启动、建立/恢复会话（Codex thread / Antigravity ACP session）与发起请求阶段，通过 `turn.event("external.phase", json!({"phase": ..., "label": ...}))` 发送非持久化实时事件（`starting` / `thread` / `sending`）；
  - 在 Web 前端接入单聊与群聊双路径：
    - 单聊：`web/src/App.tsx` 白名单放行 `external.phase`（并在重连收敛时清理），`web/src/chat/{model.ts,events.ts,render.ts}` 与 `web/src/components/MessageList.tsx` 保存与展示 `streamingPhase`（**同时在 `events.ts` 的 `displayPart` 早退路径以及 `assistant.chunk`/`assistant.message`/`tool.call`/`tool.result`/`thinking.delta`/`thinking.block`/`turn.failed`/`agent.streaming` 均清除**），缺省回落为 `正在生成…`；
    - 群聊：`web/src/App.tsx` 的 `event.groupId` 分支按 `memberId` 维护 `groupMemberPhases`（在 chunk/message/tool/streaming=false/turn.failed/换群/重连时清理），传给 `web/src/group/GroupView.tsx` 在对应成员状态/流式头部展示当前阶段文案且不同成员间绝不串话。
- **模板管理与编辑器 Provider 可发现指引（Web 前端，不增新按钮/弹窗）**：
  - 在 `web/src/components/TemplatesPage.tsx` 中：仅在 `!form && !onCreated && list.current && providers.length === 0`（已成功加载且无错、非加载中）时展示 `data-testid="templates-no-providers-hint"`；在模板表单「执行方式」同一栅格单元内，当可用 `providers`（含已配置与本地自动发现的 `localCodex`/`localAntigravity`）不含任何外部执行器时展示 `data-testid="template-external-provider-hint"`，存在外部执行器时自动隐藏。
- 补齐 Rust 单元测试与 Web Vitest 单测（含带 `displayPart` 的真实载荷、`App` 事件路由、群聊多成员隔离与模板加载中/报错/空态/存在态边界），并在唯一开发版完成构建与只读 GUI 验收。

## User-Facing Workflow & Acceptance Boundary

- **用户看到什么**：在单聊或群聊中使用 Codex / Antigravity 外部成员发起请求时，首字返回前能直观看到当前所处阶段（「正在启动外部执行器…」→「正在建立外部会话…」→「正在等待外部模型回复…」），出字/工具出现或结束后自动恢复既有展示且历史聊天零杂音；模板页在已加载完成且缺服务/缺外部执行器时看到 1 行清晰内联提示。
- **真实依赖与前置**：Rust 单测 + Web Vitest + `vite build` + 原地开发版构建（`scripts/start_development.ps1 -BuildOnly`）+ 唯一开发版（`shell/dist/AliasAgent.Desktop.exe` + `%USERPROFILE%\.aliasagent-dev`）。验收前先只读查询 `codex.auth.status` 核实是否存在已登录且免交互的外部账号：若已登录则可做真实外部轮次观测；若未登录则遵守无人值守禁令不触发任何登录，外部阶段流转由 Rust + Web 单测覆盖并在报告与 `known-bugs.md` 如实注明剩余限制。同理，开发版 `providers` 非空且本机可能已装本地 Codex，两种空态提示在开发版不可破坏既有配置制造空态，由 Vitest 严格覆盖并说明开发版实窗状态。
- **怎样算失败**：`external.phase` 在 `App.tsx` 被静默丢弃、在带 `displayPart` 的真实流中被早退卡住未清除、被写入 `messages` 表，或在群聊跨成员串话；`TemplatesPage` 加载中或 RPC 失败时误闪空服务提示；或破坏既有单测。

## Capabilities

### New Capabilities

（无）

### Modified Capabilities

- `web-chat-screen`: 外部执行器轮次（单聊与群聊）在首段输出前通过实时指示展示当前准备阶段，并在输出到达、工具活动或轮次结束/失败时自动清除、绝不落入持久消息历史。
- `web-management-ui`: 模板管理页在成功加载且缺少 Provider 时、以及模板编辑器在可用执行方式（含本地探测）中缺少外部执行器时，提供简洁内联引导指向「Provider 配置」。

## Impact

- **Rust 核心**：`rust/core-host/src/native/chat/external.rs`、`rust/core-host/src/native/chat/external/acp.rs`（及相关单测）
- **Web 前端**：`web/src/App.tsx`、`web/src/group/GroupView.tsx`、`web/src/chat/{model.ts,events.ts,render.ts}`、`web/src/components/{MessageList.tsx,TemplatesPage.tsx}` 及配套 Vitest 用例
- **文档与规格**：`openspec/specs/web-chat-screen/spec.md`、`openspec/specs/web-management-ui/spec.md`、`Docs/known-bugs.md`、`Docs/Regression/`
