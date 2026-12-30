## Why

2026-12-30 在唯一开发版连续完成 O1、O2、P1、P2 四次 Codex 混合开发群实战后，暴露出三处高频协作摩擦，直接拖慢无人值守开发群吞吐与过程可观察性：

1. **已获群委托权限的外部调用者发起 `participant delegate` 仍被标成「非用户授权」，导致 Codex 群主反复阻断开工并要求二次人工确认**：`history.sql` 触发器、`model/projection.rs` 与 `external/delivery.rs` 将所有 `source='@caller'` 消息一律写死为 `应用外参与者（非用户授权） <name> [<id>]`（且 `external/delivery.rs:98` 实时投递路径未优先读取 `history_labels`），即使调用者已获用户显式授予 `can_delegate = 1` 并发起正式 `participant delegate`，Codex 群主仍因看到「非用户授权」而拒不派工（如群 `866e4288` `seq=8932`），迫使每次手动补发一条本机 `group.send`。
2. **Codex 等外部执行器单轮执行 3–5 分钟期间在 `runningSteps` / Web / `dev-group status` 中呈“黑盒”**：外部执行器整轮数十次工具调用都在单次 `turn/start` 内完成，`RunningStep` 仅记录 `gatewayAttempts`（全程停在 `1`），缺少当前阶段（`phase`/`phaseLabel`）、正在执行的工具名（`activeTool`）、已完成工具数（`toolCallsCompleted`）与最近活动时间戳（`lastActivityAt`），同时 `Docs/known-bugs.md` 中 H3 `external.phase` 仍待真实已登录外部账号实窗闭环。
3. **工单收尾存在不必要的角色误解与额外空转**：`work/surface.rs` 对 `group_work` 的 `complete/withdraw` 未明示「仅群主可操作、成员完成后直接用 `group_react` 汇报由群主结单」，`work.rs` 非群主对正常工单误调 `complete`/`withdraw` 落入裸码 `work_action_denied`（幂等换群主重放分支亦仅回裸码 `work_role_denied`），导致实测群 `aecd485a`（`seq=9293`/`9296`/`9301`）中群主要求执行成员自行 `complete`、成员交卷后又尝试调用 `group_work` 触发 `本轮已提交`。

## What Changes

- **D1 · 区分「正式已授权委托」与「普通外部发言」的确定性作者标注（`independent.rs`、`external/delivery.rs`、`model/projection.rs`）**：
  - 在 `independent::record(&tx, d, seq)` 同一数据库事务内，仅当该消息为 `can_delegate = 1` 的未撤销独立调用者发起的正式 `participant delegate` 请求（写入 `delegations`）时，将该条消息的不可变 `history_labels` 标注为 `应用外委托方（已获本群委托权限） <name> [<participantId>]`；
  - 所有普通 `participant post` 与无委托权外部发言**严格保持** `应用外参与者（非用户授权） <name> [<participantId>]` 不变，外部调用者绝不冒充本机用户；
  - 统一 `external/delivery.rs:98`（实时投递）与 `external/delivery.rs:244`、`model/projection.rs:23` 一致优先读取 `history_labels`，保证内置与外部成员对新旧消息的作者身份认知 100% 一致且不触动静态 L4 系统前缀（零缓存击穿）。
- **D2 · 活跃成员步实时阶段与工具活动外露（`group.rs`、`chat.rs`、`external.rs`、`external/bridge.rs`、`model.rs`、`dev_group.rs`、Web UI）**：
  - 扩展 `RunningStep` 增加纯元数据、无正文可选字段：`progressSeq`（单调递增序号）、`phase`、`phaseLabel`、`activeTool`、`toolCallsCompleted`、`lastActivityAt`；
  - 通过确定性钩子同步更新并广播 `group.step.progress`：`external.rs::emit_phase` 同步写入 `RunningStep` 的基底阶段（严格保留首轮 `recovered` 不被 `sending` 覆写）；在 `external/bridge.rs::invoke()`（全部前置鉴权与参数校验通过之后）与 `model.rs` 调用方（单工具、`run_parallel_readonly` 及同步查询对，严禁放进 `model::tool()` 内部防双重计数）通过 RAII 守卫记录工具起止（取消或失效必定清理 `activeTool` 且不虚增 `toolCallsCompleted`，跳过 `group_react`/`group_route` 交卷工具，工具名经 `public_tool_name()` 白名单字符集脱敏，零参数/零路径/零正文）；
  - `group.chain`、`group.task.get`、`dev-group status` 与 Web 端（`protocol.ts`、`activity.ts` 按 `progressSeq` 权威单调合并、`App.tsx` `runningSeen` 推进、`GroupProcessRow.tsx` 折叠/展开与 `GroupRunningStepsBar`）统一展示实时阶段、当前工具名与已完成工具数；并借已登录 Codex 实窗验收闭环群聊（及可选单聊）H3 `external.phase` 实证。
- **D3 · 工单收尾角色边界与错误指引清晰化（`work/surface.rs`、`work.rs`、`external/bridge.rs`）**：
  - 静态更新 `group_work` 工具描述（按群主/非群主静态固定，零 KV Cache 抖动），明确 `complete/withdraw` 仅群主可操作、执行成员完成后直接用 `group_react` 汇报由群主核实结单；
  - 非群主调用 `complete`/`withdraw` 返回保留错误码前缀的清晰指引 `work_role_denied: 仅群主可执行 complete/withdraw，请直接用 group_react 汇报结果，由群主核实结单。`；外部成员交卷后再调其他工具返回 `本轮已提交，无需再调用其他工具；如需后续操作请等待下一轮。`（兼容既有 `work_role_denied` 与 `本轮已提交` 断言）。

### 用户可见结果与操作变化

- **用户要完成的事**：用一条纯 CLI 命令 `aliasagent --profile dev dev-group delegate-wait` 向已授权开发群派发任务并直接启动群主与编码员执行；在群聊主界面与 `dev-group status` 中实时看清 Codex/网关成员此刻处于什么阶段、正在跑哪个工具、已完成几次工具调用；以及避免群主与成员因 `complete` 角色边界误解多空转一轮。
- **默认看到的结果**：
  - 通过 `dev-group delegate-wait` 发出的正式委托在模型上下文中准确标为「应用外委托方（已获本群委托权限）」，Codex 群主无需再停下来向用户二次索要确认，直接进入拆解、派工与执行；普通 `participant post` 仍保持「应用外参与者（非用户授权）」严格隔离。
  - Codex 成员运行期间，过程行与进度条实时显示阶段（如「正在建立外部会话…」「正在等待外部模型回复…」「正在执行 run_command · 已完成 3 次工具 · 已耗时 24s」），`dev-group status` 同步返回结构化字段。
  - 成员完成任务通过 `group_react` 汇报后由群主直接核实 `complete`，不再出现群主要求成员自行 `complete` 的额外往返。
- **真实依赖与验收入口**：
  - 在唯一开发版（`E:/Projects/AliasAgent/shell/dist/AliasAgent.Desktop.exe --profile dev`，数据根 `%USERPROFILE%/.aliasagent-dev`，复用已配置真实网关与 `codex.auth.status = signedIn` 的 `Codex·Astra-6.3-High`，绝不触发登录弹窗）实测：
    1. 纯 CLI `dev-group open` + **单条** `dev-group delegate-wait`（**不补发任何本机 `group.send`**），验证 `Codex` 群主直接发布工单、派发并完成收尾，且 `participant post` 仍保留「非用户授权」标注；
    2. 同一真实 Codex 执行过程中采集 `dev-group status` `runningSteps`（含 `phase`/`phaseLabel`/`activeTool`/`toolCallsCompleted`/`lastActivityAt`）与真实可见窗口非交互截图（验证 `external.phase` 与实时工具进度渲染），核对原群上下文与 `desktop.alert = 0`。

## Capabilities

### New Capabilities

（无新增顶层能力；均属既有能力的规格修订与强化。）

### Modified Capabilities

- `independent-agent-access`: 修订「根群使用真实外部作者」，区分普通外部发言（`participant post` 继续强制标注 `应用外参与者（非用户授权）`）与已获本群 `can_delegate = 1` 权限的正式委托（`participant delegate` 在同事务 `history_labels` 标注 `应用外委托方（已获本群委托权限）`），仍严格保留外部身份、绝不冒充用户。
- `agent-group-chat`: 修订「活跃成员步实时重试进度广播与单成员人工跳过控制」，在 `RunningStep` / `group.step.progress` / `runningSteps` 扩展无正文阶段与工具进度字段（`phase`、`phaseLabel`、`activeTool`、`toolCallsCompleted`、`lastActivityAt`），并明确工单 `complete`/`withdraw` 仅群主可操作的角色指引与错误提示。
- `external-harness-agent`: 修订「可观察性与可归因」/ 实时投递与阶段同步条款，要求外部实时投递优先尊重 `history_labels`、将 `external.phase` 与 MCP 桥工具起止状态同步至活跃步骤进度，并在交卷后重复调用时返回清晰的已提交引导文案。

## Impact

- **外部委托标注（Rust）**：`rust/core-host/src/native/chat/independent.rs`、`rust/core-host/src/native/chat/independent/tests.rs`、`rust/core-host/src/native/chat/external/delivery.rs`。
- **实时阶段与工具进度（Rust + CLI + Web）**：`rust/core-host/src/native/chat/group.rs`、`rust/core-host/src/native/chat.rs`、`rust/core-host/src/native/chat/external.rs`、`rust/core-host/src/native/chat/external/bridge.rs`、`rust/core-host/src/native/chat/model.rs`、`rust/core-host/src/bin/aliasagent/tests.rs`、`web/src/protocol.ts`、`web/src/App.tsx`、`web/src/group/activity.ts`、`web/src/group/GroupProcessRow.tsx`、`web/src/group/GroupProcessRow.test.tsx`、`web/src/App.runningSteps.test.tsx`。
- **工单收尾指引（Rust）**：`rust/core-host/src/native/chat/work/surface.rs`、`rust/core-host/src/native/chat/work.rs`、`rust/core-host/src/native/chat/external/bridge.rs`。
- **文档与已知问题清理**：`Docs/user-guide/`、`Docs/known-bugs.md`（H3 `external.phase` 实窗闭环后更新）、`Docs/Regression/`。
- **明确不改动的保护边界**：不动 `rust/core-host/src/compaction_plan.rs`、`sidecar/`、`shell/`、`android/`；不引入或恢复 `aliasagent mcp-server`；不改变 KV Cache 静态前缀与未授权外部消息的隔离红线。
