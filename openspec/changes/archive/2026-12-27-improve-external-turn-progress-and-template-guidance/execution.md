# H3 执行与验收记录 (`improve-external-turn-progress-and-template-guidance`)

- **日期**：2026-12-27
- **执行模式**：无人值守（仅本机 PC，不触发外部登录，不删改开发版聊天记录）

## 1. 实现摘要

1. **Rust `core-host` 实时阶段事件**：
   - `rust/core-host/src/native/chat/external.rs`：新增 `pub(super) fn emit_phase(turn: &Turn, phase: &str, label: &str)`，通过 `turn.event("external.phase", json!({"phase": phase, "label": label}))` 广播瞬态事件，绝不写入 `messages` 表；在 Codex `setup()`（`starting` / `thread`）与公共 `turns()`（`sending`）发出阶段事件。
   - `rust/core-host/src/native/chat/external/acp.rs`：在 Antigravity `setup()`（`starting` 含 `role_needed` 重建分支、`thread` 在 `client.session` 前）发出阶段事件。
   - `rust/core-host/src/native/store/messages.rs`：`compact` 对 `external.phase` 走 `_ => {}`，完整保留 `data.phase` 与 `data.label`。
2. **Web 单聊与群聊前端接入**：
   - 单聊：`web/src/chat/model.ts`（`streamingPhase?: string`）、`web/src/chat/events.ts`（在 `displayPart` 早退分支之前清除 `streamingPhase`，并在 `assistant.chunk` / `assistant.message` / `tool.call` / `tool.result` / `thinking.delta` / `thinking.block` / `turn.failed` / `agent.streaming` 均清理；处理 `external.phase`）、`web/src/chat/render.ts`（两处 `indicator` 构造点均透传 `label`）、`web/src/components/MessageList.tsx`（`{item.label || '正在生成…'}`）、`web/src/App.tsx`（放行 `external.phase` 并在 `refreshAfterReconnect` 结束态清理）。
   - 群聊：`web/src/App.tsx` 按 `memberId` 维护 `groupMemberPhases`（在 chunk / message / tool / thinking / turn.failed / streaming=false / chain.completed / 换群 / 重连均清理并传给 `<GroupView>`）；`web/src/group/GroupView.tsx` 在顶部 `reactionText`、成员流式状态与成员列表展示对应成员阶段文案且跨成员隔离。
3. **模板管理页与编辑器内联指引**：
   - `web/src/components/TemplatesPage.tsx`：列表页新增 `data-testid="templates-no-providers-hint"`（严格守卫 `!form && !onCreated && list.current && providers.length === 0`，加载中与失败不误闪）；编辑器「执行方式」同栏新增 `data-testid="template-external-provider-hint"`（仅当已配置与本地探测的 `localCodex` / `localAntigravity` 均无外部执行器时显示），不新增按钮或弹窗。

## 2. 单元测试与工程回归证据

- **Rust 6-crate 全量单测**（`cargo test --workspace --locked -- --test-threads=1`）：
  - `aliasagent` CLI：20 passed / 0 failed
  - `aliasagent-core`：472 passed / 0 failed（含新增 `native::chat::external::emit_phase_broadcasts_live_event_without_persisting_messages`）
  - 其余 crates：1 + 2 + 2 + 2 + 3 + 5 = 15 passed / 0 failed
  - **合计：507 passed / 0 failed / 0 warnings**
- **Web 类型检查、生产构建与 Vitest 全量单测**：
  - `npx tsc --noEmit`：PASS
  - `npm run build`：PASS（生成 `web/dist/assets/index-k010wJXs.js`）
  - `npm test -- --run`：**68 test files / 749 tests PASSED**（含 `events.test.ts`、`render.test.ts`、`App.workspace.test.tsx` 单/群聊路由与隔离、`TemplatesPage.test.tsx` 5 态新增覆盖）
- **OpenSpec 与回归目录校验**：
  - `openspec validate improve-external-turn-progress-and-template-guidance --strict`：PASS
  - `python scripts/sync_regression_cases.py` & `--check`：PASS（2884/198/2980）
- **原地构建开发版**：
  - `powershell.exe -NoProfile -ExecutionPolicy Bypass -File scripts/start_development.ps1 -BuildOnly`：exit 0，重建 `aliasagent-core`、`aliasagent.exe`、`sidecar.dll`、`web/dist` 与 `shell/dist/AliasAgent.Desktop.exe`。

## 3. 唯一开发版真实 GUI / CLI 验收证据

- **实例与数据根**：`E:\Projects\AliasAgent\shell\dist\AliasAgent.Desktop.exe`（`DEV_PID=42276`, `HWND=125703670`），CLI `E:\Projects\AliasAgent\rust\core-host\target\debug\aliasagent.exe --profile dev`，数据根 `%USERPROFILE%\.aliasagent-dev`，端口 `16706`。
- **实时异常弹窗监控**：全程持续读取 stderr，`ALERTS_COUNT=0`。
- **只读外部账号核查**：`codex.auth.status` 返回 `{"state":"signedOut"}`（遵守无人值守规则，未触发任何登录）。
- **模板列表与编辑器真实渲染**：
  - `workspace.show` + `workspace.inspect`（`{"target":"commandSettings"}`）：`requested: true` / `matched: true`；非交互只读截图 `build/history-review/stage-h3-templates-list.png`（2062x1246），人工视觉核对显示「Agent 模板」列表及本地 Codex/网关模板正常渲染，无误闪空 Provider 提示。
  - `workspace.show` + `workspace.inspect`（`{"target":"templateEditor","id":"general"}`）：`requested: true` / `matched: true`；非交互只读截图 `build/history-review/stage-h3-template-editor.png`（2062x1246），人工视觉核对显示「编辑模板（general / 执行方式 magpie）」布局完整；因开发机通过 `includeLocalCodex: true` 已探测到本地 Codex，`template-external-provider-hint` 按设计隐藏。
- **礼停与资源清理**：`core.shutdown` 后 `DEV_EXITED=True`、`POST_PORT_16706_OPEN=False`、`ALERTS_COUNT=0`。

## 4. 已知验证边界（诚实声明）

1. **真实外部轮次（Codex / Antigravity）端到端观测**：因无人值守环境本机 `codex.auth.status` 为 `signedOut` 且按规则禁止发起登录，未触发真实外部模型轮次；该链路由 Rust `emit_phase_broadcasts_live_event_without_persisting_messages` 与 Web `events.test.ts`、`render.test.ts`、`App.workspace.test.tsx` 单元测试覆盖，`Docs/known-bugs.md` 已如实标明「代码与单测已落地，真实外部账号实测待验」。
2. **破坏性空 Provider / 纯网关无外部执行器配置态**：因不得删改开发版真实配置，该 5 态（loading / error / 空 Provider / 仅网关 / 含本地外部执行器）由 `TemplatesPage.test.tsx` Vitest 单测覆盖。

## 5. 独立复审结论

- **复审子 agent**：`4534c95d-96fd-4253-9c25-b07f9999db24`（`H3 Independent Post-Reviewer`，只读核对）
- **首轮发现并当轮修复**：① `events.test.ts` 的 `displayPart` 补全必填 `id` 并断言 `liveDisplayParts` 命中以证明早退分支实际执行；② `App.workspace.test.tsx` 补齐单聊 `App` 级 `external.phase` 路由测试与群聊 `reaction-active` 顶部文案断言，并同步修正 `execution.md` 文件名与测试数（68 files / 749 tests）。
- **复核结论**：**`VERDICT: PASS`**（`npx tsc --noEmit` 与 4 个关联测试文件 48/48 通过，全量 Vitest 68/68 文件 749/749 用例通过，Rust 6-crate 507/507 通过且 0 警告）。
