## Context

在阶段 O（O1/O2）与阶段 P（P1/P2）的多次 Codex + DeepSeek 混合开发群实战中，以下三处高频工程与体验瓶颈通过原群原件与源码已定位清楚：

1. **已获委托权限的独立调用者在模型视角仍被标成「非用户授权」**：
   - `rust/core-host/src/native/store/history.sql:102-104` 的 `history_external_label` 触发器、`rust/core-host/src/native/chat/model/projection.rs:23` 以及 `rust/core-host/src/native/chat/external/delivery.rs:98,244` 对所有 `external_participants.source = '@caller'` 的消息统一拼接 `'应用外参与者（非用户授权） '||e.name||' ['||e.id||']'`；
   - 并且 `external/delivery.rs:98`（外部执行器正常增量投递 SQL）遗漏了 `coalesce((SELECT label FROM history_labels WHERE message=m.id), ...)`，未与 `projection.rs:23` 及 `recovery_bootstrap`（`delivery.rs:244`）对齐；
   - 结果当已获用户显式授予 `can_delegate = 1` 的独立调用者（如 `Antigravity` 通过 `dev-group open` + `dev-group delegate-wait`）提交正式 `participant delegate` 请求时，核心刚验过 `can_delegate == true` 并写入 `delegations`，紧接着却把这条委托消息标注成「非用户授权」投递给 Codex 群主，导致群主合理地停下来索要人工确认（群 `866e4288` `seq=8932`）。
2. **活跃成员步缺少实时阶段与工具进度元数据**：
   - `rust/core-host/src/native/chat/group.rs:80-175` 的 `RunningStep` 仅记录 `startedAt`、`elapsedMs`、`correctionsUsed`、`gatewayAttempts`、`lastCorrectionReason`、`canSkip`；
   - 外部执行器（Codex/Antigravity）整轮多步工具调用共享同一次 `turn/start`，导致 `gatewayAttempts` 长时间停留在 `1`，`group.chain.runningSteps`、`group.task.get.runningSteps`、`dev-group status` 与 Web `GroupProcessRow` / `GroupRunningStepsBar` 无法看出成员是在启动进程、建会话、思考还是正在执行具体哪个工具、已跑完多少次工具；
   - 同时 `external.rs::emit_phase` 推送的 `external.phase` 事件与 `RunningStep` 割裂，且 `Docs/known-bugs.md` 中 H3 的真实外部账号实窗验收仍挂在待验状态。
3. **工单 `complete`/`withdraw` 角色边界说明不直观**：
   - `rust/core-host/src/native/chat/work/surface.rs:172` 对群主仅写 `complete 标完成，withdraw 撤回`，未说明非群主无权调用 `complete`；
   - `rust/core-host/src/native/chat/work.rs` 中非群主对正常 `open`/`active` 工单误调 `complete`/`withdraw` 实际从 `update()` L557 落入 L601 兜底返回裸错误码 `work_action_denied`（幂等重放分支 L302 仅在换群主重放时命中）；
   - `rust/core-host/src/native/chat/external/bridge.rs:364`（主入口）与 `bridge.rs:483`（`invoke()` 内已提交兜底）在交卷后再调工具仅回 `本轮已提交。` / `本轮已结束或已提交。`，不够明确。

## Goals / Non-Goals

**Goals:**
- 以数据库事务内确定性标签区分「已获本群委托权限的正式 `participant delegate`」与「普通 `participant post`」，消除 `dev-group delegate-wait` 触发 Codex 群主二次确认的摩擦，同时 100% 守住未获委托权或普通外部发言的安全隔离红线。
- 统一在 `RunningStep`、`group.step.progress`、`group.chain`、`group.task.get`、`dev-group status` 与 Web 进度条/过程行中暴露无正文实时阶段与工具活动（`phase`、`phaseLabel`、`activeTool`、`toolCallsCompleted`、`lastActivityAt`），并完成真实已登录 Codex 的 `external.phase` 与工具进度实窗验收以闭环 `Docs/known-bugs.md` H3 条目。
- 明确 `group_work` `complete`/`withdraw` 仅群主可操作的角色边界及清晰错误指引，减少群主与成员收尾空转。

**Non-Goals:**
- 不让任何外部调用者冒充本机用户，不放宽 `participant post` 或 `can_delegate = 0` 调用者的权限，不修改历史已落库消息的 `history_labels`。
- 不在 `group.step.progress` 或 `runningSteps` 中暴露任何工具参数、文件路径、消息正文或私有输出（严格保持无正文公共元数据边界，兼容配对移动端只读查看）。
- 不新增数据库表或破坏性迁移，不触碰 `rust/core-host/src/compaction_plan.rs`、`sidecar/`、`shell/`、`android/`，不引入 `aliasagent mcp-server`。

## Decisions

### D1. 区分「正式已授权委托」与「普通外部发言」的不可变标签（`independent.rs` + `external/delivery.rs`）

- **方案**：
  1. **同事务写入正式委托标签（`rust/core-host/src/native/chat/independent.rs::record()`）**：
     - `ledger::accept()` 在同一 SQLite 事务 `tx` 中先执行 `INSERT INTO messages`（触发 `history_external_label` 写入默认 `'应用外参与者（非用户授权） ...'`），紧接着调用 `independent::record(&tx, d, seq)`（跨群成员委托走 `cross::record` 且 `e.source != '@caller'`，完全隔离不受影响）；
     - 在 `independent::record()` 的 `if let Some(req) = s("requestId")` 分支内（已在该事务内复核 `a["delegate"] == true` 并插入 `delegations` 之后、事务提交之前），以 `ON CONFLICT` 原地更新该条消息标签：
       ```sql
       INSERT INTO history_labels(message, label, at_upgrade)
       SELECT m.id, '应用外委托方（已获本群委托权限） ' || e.name || ' [' || e.id || ']', 0
       FROM messages m
       JOIN external_participants e ON e.target = m.session_id AND e.id = m.author
       WHERE m.session_id = ?1 AND m.seq = ?2
         AND e.source = '@caller' AND e.can_delegate = 1 AND e.revoked IS NULL
       ON CONFLICT(message) DO UPDATE SET label = excluded.label, at_upgrade = excluded.at_upgrade
       ```
     - 事务提交后该条消息的 `history_labels` 一经落库即不可变；后续即使调用者改名或被撤销，该历史消息仍忠实反映发出时的身份与委托授权事实，而任何新请求在 `access()`/`prepare()` 阶段即被拒。
  2. **普通 `participant post` 零变化**：`s("requestId").is_none()` 时绝不改写 `history_labels`，继续保留触发器写入的 `'应用外参与者（非用户授权） '||e.name||' ['||e.id||']'`；既有测试 `independent/tests.rs:134` 与 `external/delivery.rs:393` 100% 保持通过。
  3. **统一外部投递读取 `history_labels`（`rust/core-host/src/native/chat/external/delivery.rs:98`）**：
     - 将 `delivery.rs:98` 的作者列改为与 `model/projection.rs:23` 及 `delivery.rs:244` 完全一致：
       `coalesce((SELECT label FROM history_labels WHERE message=m.id), g.name, CASE WHEN e.source='@caller' THEN '应用外参与者（非用户授权） '||e.name||' ['||e.id||']' ELSE '外部参与者 '||e.name END, m.author)`；
     - 由此无论是内置网关成员、Codex/ACP 外部成员正常增量投递，还是 thread 丢失重建恢复（`recovery_bootstrap`），三处路径看到的作者标注逐字节完全一致，且不改动任何静态 L4 系统提示词（零 KV Cache 影响）。
  4. **单测覆盖**：在 `independent/tests.rs` 与 `external/delivery.rs` 新增测试验证：① `participant delegate` 写入 `history_labels` 为 `应用外委托方（已获本群委托权限） <name> [<id>]`，内置投影 `model::projection::history_at`、外部正常投递 `Delivery::load` 与恢复 `recovery_bootstrap` 三处均读到该标注；② 同调用者随后发的 `participant post` 与无 `delegate` 权调用者的 `post` 仍严格保持 `应用外参与者（非用户授权） <name> [<id>]`；③ 撤权后新 `delegate` 被拒且历史标注不变。

### D2. 活跃成员步实时阶段与工具活动外露（`group.rs` + `chat.rs` + `external.rs` + `bridge.rs` + `model.rs` + `App.tsx` + Web UI）

- **Rust 核心模型与 RAII 工具守卫（`group.rs` + `chat.rs`）**：
  1. 在 `RunningStep`（`group.rs:80`）新增线程安全内存字段（零落库、零锁竞争，按独立细粒度原子/短临界区锁更新）：
     - `progress_seq: AtomicU64`（初始为 `0`，每次 `gateway_attempt`、`correction`、`set_phase`、`tool_start`、`tool_end` 严格单调递增 `+1`，彻底解决同毫秒状态推进排序与取消后残留幽灵 `activeTool` 问题）
     - `base_phase: Mutex<Option<String>>`（白名单值：`"starting"` | `"thread"` | `"sending"` | `"recovered"`，仅由 `set_phase` 更新，工具起止**绝不改写**）
     - `base_phase_label: Mutex<Option<String>>`（对应短中文公共文案，仅由 `set_phase` 更新）
     - `active_tools: Mutex<Vec<String>>`（支持并行只读工具同时在途，对外序列化取最后加入的活跃工具名作为 `activeTool`，为空时为 `null`）
     - `tool_calls_completed: AtomicUsize`
     - `last_activity_at: AtomicI64`（初始为 `started_at`，每次状态变更更新为 `now_ms()`）
  2. 抽取纯脱敏函数 `public_tool_name(raw: &str) -> String`：严格校验 `^[a-zA-Z_][a-zA-Z0-9_.:-]{0,95}$`，含路径分隔符、空格、控制字符或超长一律折为 `"工具调用"`，严禁泄露任何参数/路径/正文。
  3. `RunningStep::progress(can_skip)` 在既有 11 个字段基础上**向后兼容新增 6 个字段**：
     - `"progressSeq"`：`u64`
     - `"phase"`：`Option<String>` — 当 `active_tools` 非空时统一输出 `Some("tool")`；当 `active_tools` 为空时直接回显 `base_phase`（由此重建首轮 `recovered` 在工具结束后自然恢复为 `"recovered"`，绝不覆写为 `"sending"`；普通外部轮恢复为 `"sending"`；内置成员恢复为 `null`）
     - `"phaseLabel"`：`Option<String>` — 当 `active_tools` 非空时统一输出 `Some("正在执行工具")`；当 `active_tools` 为空时直接回显 `base_phase_label`
     - `"activeTool"`：`Option<String>` — `active_tools.last().cloned()`（已通过 `public_tool_name` 脱敏）
     - `"toolCallsCompleted"`：`usize`
     - `"lastActivityAt"`：`i64`
  4. **RAII 守卫 `StepToolGuard`（`chat.rs`）**：
     - `Turn::step_phase(&self, phase: &str, label: &str)`：更新 `base_phase`/`base_phase_label`/`last_activity_at`、递增 `progress_seq` 并广播 `group.step.progress`；
     - `Turn::begin_step_tool(&self, tool_name: &str) -> StepToolGuard`：推入 `public_tool_name(tool_name)` 到 `active_tools`、更新 `last_activity_at`、递增 `progress_seq` 并广播 `group.step.progress`；
     - `StepToolGuard::complete(mut self)`：置位 `completed = true` 并交由 `Drop` 从 `active_tools` 移除一条匹配项、`tool_calls_completed += 1`、更新 `last_activity_at`、递增 `progress_seq` 并广播 `group.step.progress`；
     - 若因取消、失效或异常提前返回而未调用 `.complete()`，`Drop` 仍确保立即从 `active_tools` 移除、更新 `last_activity_at`、递增 `progress_seq` 并广播 `group.step.progress`，绝不残留幽灵 `activeTool`，也不虚增 `toolCallsCompleted`。
  5. **确定性挂载点（严禁放进 `model::tool()` 内部防双重计数）**：
     - `external.rs::emit_phase(turn, phase, label)`：在发既有 `external.phase` 事件的同时调用 `turn.step_phase(phase, label)`（`external.rs:509-527` 在 `recovered == true` 时只发 `"recovered"` 不发 `"sending"`，天然保持 `recovered` 不被首轮 `"sending"` 覆写；单聊无 `RunningStep` 时为空操作）；
     - `external/bridge.rs::invoke()`：在**全部前置鉴权与参数校验通过之后**（即越过 `执行授权已变更`、`execution_permission_required`、`本轮未授权该工具或工具参数无效`、`本轮已结束或已提交` 四处拒绝出口，真正进入 `work::manage` / `speech::call` / `model::tool` 前）创建 `StepToolGuard`；执行返回且 `self.available()` 为真时调用 `.complete()`（含真实执行返回非零退出码等业务结果）；未授权前置拒调不创建守卫，取消或 `!self.available()` 走 `Drop` 仅清理不计数。说明：非桥 Codex 原生 item（`external/events.rs`）仍由既有 `group.activity` 承接，不重复挂载；
     - `model.rs`（内置网关工具调用方）：在单工具分发（跳过 `is_control`）、`run_parallel_readonly` 内每个并发工具调用以及 `query_results` 同步查询对的外层创建 `StepToolGuard`，**严禁**放进 `model::tool()` 内部。
- **CLI 与 Web 展示（严格向后兼容既有测试断言）**：
  1. `rust/core-host/src/bin/aliasagent/dev_group.rs` 既已透传 `chain.runningSteps`，在 `rust/core-host/src/bin/aliasagent/tests.rs` 补齐对 `progressSeq`/`phase`/`phaseLabel`/`activeTool`/`toolCallsCompleted`/`lastActivityAt` 的透传断言与老核心缺省字段向后兼容断言。
  2. `web/src/protocol.ts`（`RunningStep` 接口）与 `web/src/group/activity.ts`（`readRunningStep` + `mergeRunningRecord`）：
     - 严格解析并脱敏新可选字段（`progressSeq` 须为非负安全整数；`activeTool` 用同源正则 `/^[a-zA-Z_][a-zA-Z0-9_.:-]{0,95}$/` 校验，非法值置 `null`）；
     - **权威单调合并（杜绝旧事件覆盖新字段与同毫秒丢状态）**：在 `mergeRunningRecord(prior, step)` 同一 `attemptId` 内：
       - 若双方均含 `progressSeq`：以 `step.progressSeq > prior.progressSeq` 为权威判定（`step` 胜出则取 `step` 作为 `primary`，否则 `prior` 作为 `primary`）；
       - 若任一方缺省 `progressSeq`（老核心或历史夹具）：回退比较 `(correctionsUsed, toolCallsCompleted ?? 0, gatewayAttempts, lastActivityAt ?? 0)`（严格 `>` 时 `step` 胜出）；
       - 返回对象**禁止**靠 `{ ...prior, ...step }` 透传动态字段，必须全部显式取自 `primary`（计数类 `correctionsUsed`、`gatewayAttempts`、`toolCallsCompleted`、`progressSeq`、`lastActivityAt` 取 `Math.max`，`phase`/`phaseLabel`/`activeTool` 严格取自 `primary`，确保旧事件迟到绝不把新阶段/已清空的 `activeTool` 覆盖回旧值）。
  3. **`web/src/App.tsx` 并发快照保护（L1325–1332）**：更新 `group.step.progress` 处理中的推进判定，除 `correctionsUsed` / `gatewayAttempts` 增长外，纳入 `progressSeq`、`toolCallsCompleted`、`lastActivityAt` 增长及 `phase`/`phaseLabel`/`activeTool` 变化，确保 Codex 整轮 `gatewayAttempts = 1` 期间 `runningSeen` 持续推进，并发群中其他成员触发的旧/空 `group.chain` 快照绝不误删在途 Codex 步骤。
  4. `web/src/group/GroupProcessRow.tsx`（保持既有单测精确文案兼容）：
     - 当 `step.activeTool` 与 `step.phaseLabel` 均为空时，主行（`{name} 正在处理`）与 `GroupRunningStepsBar`（`{name} · 正在处理`）保持原有精确文案不变；
     - 当 `step.activeTool` 非空时展示 `正在执行 ${step.activeTool}`，否则若 `step.phaseLabel` 非空时展示 `${step.phaseLabel}`；当 `(step.toolCallsCompleted ?? 0) > 0` 时附加 `已完成 ${step.toolCallsCompleted} 次工具`；
     - 展开列表 `group-running-steps` 完整保留既有片段 `请求 ${step.gatewayAttempts} 次 · 纠正 ${step.correctionsUsed} 次 · 已耗时 ${elapsed}s`，将非空阶段/活跃工具/已完成工具次数作为附加段展示；
     - 折叠主行 `showProgress` 条件放宽仅依赖 `current` 自身字段（`Boolean(current) && (corrections > 0 || elapsed >= 10 || Boolean(current.activeTool) || Boolean(current.phaseLabel) || (current.toolCallsCompleted ?? 0) > 0)`），不破坏并发成员隔离与移动端只读 `canSkip = false`。

### D3. 工单收尾角色边界清晰化（`work/surface.rs` + `work.rs` + `external/bridge.rs`）

- **方案**：
  1. `rust/core-host/src/native/chat/work/surface.rs:170-185`：
     - 群主侧 `group_work` 描述更新为：`"...complete/withdraw 仅群主可操作（执行成员无权 complete，核实其汇报结果后由群主标完成）。..."`
     - 非群主侧 `group_work` 描述更新为：`"...（complete/withdraw 仅群主可操作，完成任务后请直接用 group_react 汇报结果，由群主核实结单。）"`
     - 完全按角色静态固定，绝不引入动态变量或破 KV Cache。
  2. `rust/core-host/src/native/chat/work.rs`（精准命中真实路径，不误伤其他动作）：
     - 在 `work.rs::update()` L557 之前显式新增分支：
       `"complete" | "withdraw" if !manager => return Err(invalid("work_role_denied: 仅群主可执行 complete/withdraw，请直接用 group_react 汇报结果，由群主核实结单。")),`
       使非群主对正常 `open`/`active` 工单误调 `complete`/`withdraw` 不再落入 L601 裸码 `work_action_denied`，而是返回清晰角色指引；
     - `work.rs:302`（幂等重放换群主分支）仅对 `matches!(action, "complete" | "withdraw")` 返回上述清晰指引，其余 6 个动作保持原 `"work_role_denied"`；`work.rs:518`（`restricted`）及 `publish`/`propose`/`submit` 既有错误码保持不动（确保 `commands.rs:441` 等严格断言零破坏）。
  3. `rust/core-host/src/native/chat/external/bridge.rs:364` & `483`：
     - `bridge.rs:364`（`call()` 主出口，`submitted.decision.is_some()`）与 `bridge.rs:483`（`invoke()` 内 `state.decision.is_some()` 分支；`!self.available()` 仍保持 `"本轮已结束或已提交。"`）返回 `"本轮已提交，无需再调用其他工具；如需后续操作请等待下一轮。"`（保留 `"本轮已提交"` 子串兼容既有测试）。

## 交互与分层视角

- **普通用户看到什么**：
  - 通过外部编程助手（如 Antigravity）用 `dev-group open` + `dev-group delegate-wait` 派活给 Codex 开发群时，群主直接开工拆任务，不再停在首轮追问“请确认是否授权”。
  - 群聊中 Codex 或内置成员执行长耗时工具时，界面立刻可见「正在启动外部执行器… / 正在建立外部会话… / 正在执行 run_command · 已完成 4 次工具 · 已耗时 32s」，一眼分清是在干活还是卡住。
  - 群主验收完成员交付直接 `complete` 结单，不再多发一条“请成员自己 complete”的无效指令。
- **Agent 怎样协作**：
  - 模型根据核心写入的不可变作者标签确定性区分「普通外部发言（非用户授权）」与「已获本群委托权限的正式委托」，无需在 L4 塞入冗长规则提示词。
  - `group_work` 工具描述与服务端拒绝文本形成闭环，杜绝非群主误调 `complete` 或群主错派 `complete`。
- **开发者在哪里查证**：
  - `history_labels` 表、`model::projection::history_at` 与 `external::delivery` 单测、原群 `group.view`；
  - `group.chain.runningSteps`、`group.task.get.runningSteps`、`dev-group status` 与实时 `group.step.progress` / `external.phase` 事件。

## Risks / Trade-offs

- **[Risk] 既有测试可能对 `work_role_denied` 或 `本轮已提交。` 做全等字符串断言** → Mitigation：实施前先全仓搜索 `work_role_denied` 与 `本轮已提交` 断言，确保兼容或按规格同步测试。
- **[Risk] `external/delivery.rs:98` 改读 `history_labels` 可能影响既有改名/外部作者单测** → Mitigation：核查 `external/delivery.rs` 与 `independent/tests.rs` 全部用例，确保 `post` 与无委托记录仍 100% 保持 `应用外参与者（非用户授权）`，且新写入 `history_labels` 仅发生在 `independent::record` 事务中 `requestId.is_some()` 且 `can_delegate = 1` 的唯一路径。
- **[Risk] 并行只读工具或高频 `group.step.progress` 事件刷屏** → Mitigation：`StepToolGuard` 仅在工具开始/结束（离散状态变化点）发射 `group.step.progress`，绝不按定时器或字节流刷屏；`mergeRunningRecord` 单调合并不受乱序影响。

## 验证策略

- **单元测试 / 协议回归（自动化）**：
  - Rust：`independent/tests.rs` + `external/delivery.rs`（正式 `delegate` vs `post` 标签隔离、三路读取一致、撤权后历史不变）；`group.rs` + `external.rs` + `bridge/sse_tests.rs`（`RunningStep` 阶段/工具守卫起止、取消不残留、不虚增计数、`recovered` 不被 `sending` 覆写、脱敏工具名校验）；`work.rs` + `bridge.rs`（`complete`/`withdraw` 角色描述与清晰拒绝指引、交卷后重复调用引导）；`bin/aliasagent/tests.rs`（`dev-group status` 透传新字段及老核心兼容）。
  - Web：`GroupProcessRow.test.tsx`、`App.runningSteps.test.tsx`、`activity.ts`（`readRunningStep` 新字段校验与非法工具名脱敏、`mergeRunningRecord` 在 `gatewayAttempts=1` 下按 `toolCallsCompleted`/`lastActivityAt` 单调更新、`GroupProcessRow` 与 `GroupRunningStepsBar` 阶段/活跃工具/已完成次数展示及移动端只读不变）。
- **唯一开发版真实用户路径验收（`%USERPROFILE%\.aliasagent-dev`，复用真实网关与已登录 Codex `signedIn`，绝不触发登录弹窗）**：
  - **路径 A（单命令 `dev-group delegate-wait` 免二次确认 + `post` 隔离核对）**：纯 CLI `dev-group open` 创建含 `开发群主:Codex·Astra-6.3-High:dev-owner` 与 `验证员:general:dev-coder` 的开发群，仅发**单条** `dev-group delegate-wait`（**绝不补发任何本机 `group.send`**），通过纯 CLI `group.view`（成员真实投影上下文）与 `message.query` / `group.work.list` 核实该委托在上下文中标注为 `应用外委托方（已获本群委托权限） ...`、Codex 群主直接发布工单并派发执行完成且自行 `complete` 结单；同时由同一调用者再发一条 `participant post`，经 `group.view` 核实其投影作者标注严格保持 `应用外参与者（非用户授权） ...`（绝不复制数据库或自建采集脚本）。
  - **路径 B（真实已登录 Codex `external.phase` + 实时 `runningSteps` 工具进度实窗验收，并如实更新 `Docs/known-bugs.md` H3 条目）**：先查 `codex.auth.status = signedIn` 与 `template.list`，在唯一可见开发版窗口运行已登录 `Codex·Astra-6.3-High` 需连续执行多步只读/命令工具（预计持续 10–30s）的真实群任务，在成员活跃期间实时采样 `dev-group status` / `group.chain` 核实 `runningSteps` 出现非空 `progressSeq`/`phaseLabel`/`activeTool`/`toolCallsCompleted >= 1`（零正文/零参数），同时采集窗口停在该群时的同根非交互实窗截图验证界面实时阶段/工具进度渲染且 `desktop.alert = 0`；若同轮未额外做 Codex 单聊实窗验，则在 `Docs/known-bugs.md` H3 条目中如实记明「群聊真实已登录 Codex 已实窗验证通过、单聊仍待补验」（或同轮补验一次单聊 `external.phase` 后整体闭环 H3，严禁超范围宣称）。
