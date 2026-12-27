## 1. 外部执行器实时阶段事件与单/群聊前端渲染（Implementation）

- [x] 1.1 在 `rust/core-host/src/native/chat/external.rs` 中新增 `pub(super) fn emit_phase(turn: &Turn, phase: &str, label: &str)`（调用 `turn.event("external.phase", ...)`，绝不写入 `messages`），在 Codex（`external.rs::setup` / `turns`）与 Antigravity（`rust/core-host/src/native/chat/external/acp.rs::setup` 与 `external.rs::turns`）的启动进程（`starting`）、建立/恢复会话（`thread`）与发出请求（`sending`）节点发出阶段事件。
- [x] 1.2 在单聊路径（`web/src/App.tsx`、`web/src/chat/model.ts`、`web/src/chat/events.ts`、`web/src/chat/render.ts`、`web/src/components/MessageList.tsx`）接入 `streamingPhase`：`App.tsx` 放行 `external.phase` 并在 `refreshAfterReconnect` 结束态清理；`events.ts` 在 `displayPart` 早退分支以及 `assistant.chunk`/`assistant.message`/`tool.call`/`tool.result`/`thinking.delta`/`thinking.block`/`turn.failed`/`agent.streaming` 均清除 `streamingPhase`；`render.ts` 两处 `indicator` 构造点透传 `label`；`MessageList.tsx` 默认回落为 `正在生成…`。
- [x] 1.3 在群聊路径（`web/src/App.tsx` `event.groupId` 分支与 `web/src/group/GroupView.tsx`）按 `memberId` 维护 `groupMemberPhases`（在 chunk/message/tool/thinking/turn.failed/streaming=false/换群/重连时清理），并在 `GroupView.tsx` 对应成员流式/反应状态中展示该阶段文案且不跨成员串话。

## 2. 模板管理与编辑器 Provider 内联指引（Implementation）

- [x] 2.1 在 `web/src/components/TemplatesPage.tsx` 中补齐无 Provider 列表提示（严格守卫 `!form && !onCreated && list.current && providers.length === 0`，`data-testid="templates-no-providers-hint"`）以及模板表单「执行方式」同栏内的无外部执行器指引（`data-testid="template-external-provider-hint"`，已配置或本机探测到 `localCodex`/`localAntigravity` 时隐藏），不新增按钮或弹窗。

## 3. 单元测试与工程回归（Unit & Build Regression）

- [x] 3.1 在 Rust `core-host` 补充单元测试验证 `emit_phase` 经 `Turn::event` 推送正确载荷（含 `sessionId`/`groupId`/`memberId`）且不写入 `messages` 表；在 Web Vitest 补充 `events.test.ts`（含带 `displayPart` 真实载荷与 `turn.failed`）、`render.test.ts`（两处 `indicator`）、`App`/群聊事件路由测试（验证 `external.phase` 到达单聊与群聊且多成员隔离）及 `TemplatesPage.test.tsx`（覆盖 loading / error / 空态 / 仅网关 / 含外部 Provider 5 态）。
- [x] 3.2 运行 Rust 6-crate 全量单测（`core-host` 带 `--test-threads=1`，0 警告）与 Web `npx tsc --noEmit && npm run build && npm test`（全绿），运行 `powershell -File scripts/start_development.ps1 -BuildOnly` 原地重建开发版核心与前端资源，运行 `openspec validate improve-external-turn-progress-and-template-guidance --strict`、`python scripts/sync_regression_cases.py` 与 `python scripts/sync_regression_cases.py --check`。

## 4. 唯一开发版真实用户路径验收（Real Dev-Instance GUI/CLI Acceptance）

- [x] 4.1 核对开发版进程加载最新前端与核心制品，启动唯一开发版（`shell/dist/AliasAgent.Desktop.exe` + `%USERPROFILE%\.aliasagent-dev`，持续监控 stderr `desktop.alert`）：① 通过合法 `workspace.show` 目标 `commandSettings`（列表页）与 `templateEditor`（传已有模板 `id`）及 `workspace.inspect` 核对模板页/编辑器渲染正常、无误闪空态提示并截取非交互只读截图；② 只读查询 `codex.auth.status` 核实是否存在免交互已登录外部账号（若已登录则执行真实外部轮次观测，若未登录则遵守无人值守禁令不发起登录，如实记录外部阶段由 Rust+Web 单测覆盖、空 Provider 配置态由 Vitest 覆盖的客观边界），全程 `ALERTS=0` 后礼停释放端口 `16706`；③ 按实际验证范围更新 `Docs/known-bugs.md`（已验证闭环项移除或标清，受限于外部账号的项如实保留限制说明）。

## 5. 独立复审与归档（Independent Post-Review & Closeout）

- [x] 5.1 派发未参与实施的独立子 agent 复审源码 diff、单测与开发版实证，修复阻断项并获 `VERDICT: PASS` 后归档并同步主规格、RoadMap、TODO 与回归目录。
