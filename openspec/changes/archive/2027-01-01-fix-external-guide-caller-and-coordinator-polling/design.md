## Context

本设计基于 GitHub Issue #5、本地 Codex 源码调查与两轮独立实施前复审（已逐项闭环 `B-B1`–`B-B3`、`B-M1`–`B-M4`）。严格遵循项目第一原则：能由调度器程序确定性保证的等待、唤醒、撤权收敛与反空刷，全部由程序实现，不依赖提示词承诺。

## Goals / Non-Goals

- **Goals**：
  1. 让外部 Agent 照抄 `aliasagent guide external-agent` 即可一次跑通 `open → delegate-wait → wait → resume`；
  2. 在调度器层实现 SQLite 持久化驱动的**在途跨群委托休眠等待 + 自动唤醒 + 撤权防永挂收敛**（支持缺省 `clientSendId`、剩余轮次校验、波次不覆盖、精确绑定原工单同 `claim_seq` 自动续签）；
  3. 外部执行器在途工具返回即时注入跨群提醒，并对单步重复零等待读取执行基于真实内容比对的 `1500ms` 抑制。
- **Non-Goals**：
  - 不新增数据库表、不改 `group_external_send`/`group_external_read` 向后兼容入参、不新增冗余 `group_external_wait` 工具；
  - 不打破既有 `delegation_still_authorized()` 授权校验，也不承诺模型主观上绝不再发任何查询（程序承诺的是休眠自动唤醒与重复零等待 1500ms 抑制）。

## Decisions

### 1. 5.1：`external_guide.rs` 调用者身份示例补全

- 修改 `rust/core-host/src/external_guide.rs:37-50`：第 1 节开头使用既有 `{cmd}` 变量补充 `{cmd} call caller.list --empty` 与 `$env:ALIASAGENT_CALLER` 说明（保持 dev/daily 实例一致），并在 `dev-group open`/`delegate-wait`/`wait`/`resume` 四条示例中统一补齐 `--caller-id <callerId>`。

### 2. 5.2-A：SQLite 驱动的在途跨群委托休眠、唤醒、撤权收敛与精确续签（`group.rs` & `group_execution.rs`）

- **缺省 `clientSendId` 补齐（B-B2）**：复用 `group.rs:1445-1449` 的缺省发送标识补齐逻辑，使省略 `clientSendId` 的正常 `group.send` 自动生成稳定发送标识并写入 `group_tasks`，避免 `d.source_send IS NULL` 导致父成员交棒休眠后在途子群失权；
- **精确 Schema 派生与保留 `PENDING` 语义（B-M1）**：
  - `group.rs::pending_work()` 通过 `delegations d JOIN work_grants g ON g.execution = d.execution`（`d.source = ?1 AND d.operation = 'send'`）映射到 `chain.requests` 中 `!r.settled` 的活跃父请求 `g.scope`：
    - `delegationsRunning`：`d.status IN ('accepted','running')` 对应的活跃 `g.scope`；
    - `delegationsReady`：保留现有 `participation.rs` `PENDING` 语义（同时兼容运行中 `delivery` 提醒与终态 `result` 事件，不统一加终态过滤，也不因运行期 `delivery` 误判委托已结束；在途委托仍保留在 `delegationsRunning` 中），随附原委托关联的 `(work, scope, member, claim_seq)` 元数据；
- **取消/轮次耗尽防死锁守卫与波次规则（B-M2、B-M3）**：
  - `group_execution.rs` 独立接收 `delegationsRunning` 与 `delegationsReady`：
    - 进入委托休眠或派发委托唤醒前，严格校验 **`!request.stopped && !request.capped && !request.serial_failed && request.rounds < request.admission.max_rounds`**（耗尽轮次时按既有 `round_cap` 结算，绝不因 `capped` 尚未置位而死等或白赚一轮）；
    - 派发委托唤醒遵循现有 `wave_pending()`、成员忙碌判断和 `new_wave()` 完整清理规则（含 `last_message`/`visibility`/`resume_from`/`handoffs.assigned`）与既有 `charge()` 计费规则：上一波仍有未完成必派目标时保留未消费事件，待可合法切换波次再派发，绝不覆盖上一波未开始派工；
    - 群主唤醒走 `mode: "owner"`（`source: "delegation-settled"`），非群主走 `mode: "reaction"`；
- **撤权收敛防永挂（B-B1）**：
  - 在 `group.rs::settle()` 提交子委托终态事务后，利用已取得的 `source`（父群 ID），即使参与关系已被撤销而未产生 `participation_events`，也通知对应活跃父链执行一次 `chain.advance()` 重算等待状态：若已无在途委托与合法 `delegationsReady`，父任务立即自然收敛结算，绝不永久休眠，也绝不重新授权已撤权成员；
  - `group.rs::wake_member()` 在 `chain.run.is_some()` 时直接驱动 `chain.advance(core, sid).await`（无匹配活跃父请求时走原有空闲 `privateNotice` 兼容路径）；
- **精确绑定原委托工单的自动续签（B-B3）**：
  - 在 `group.rs::launch()` 对携带委托提醒/唤醒的步（含普通群主候选消费同一委托提醒时），从触发该提醒的 `d.execution → work_grants` 精确读出原 `(work_id, scope, runner, claim_seq)`，核实当前群该 `work_id` 仍是原工单、`state = 'active'`、同负责人、同 `claim_seq` 且处于正常交棒可续签状态；
  - 使用经权限确认的群主 ID（`store::cross::owner(c, sid)?`）作为 `work::link(c, sid, owner_actor, work_id)` 的 `actor`，执行者保持原 `runner`，经现有 `Attempt::resume_work()` 与 `work::resume()` 完成续签（权限或工单不匹配时绝不自动接管其他工作）。

### 3. 5.2-B：外部执行桥安全在途提醒注入（`external/bridge.rs`）

- 挂载在 `external/bridge.rs:429-456` `dispatch_once()` 的 `if entered_closing` 之后：仅当 `!entered_closing && result["isError"] != true && self.turn.member().is_some()` 时，调用 `participation::take(&self.turn)?` 将新到达的跨群私有提醒作为独立 `{"type":"text","text":notice}` 项追加到 `result["content"]` 末尾，保持 `content[0]` 原始 JSON 完整、自动覆盖图片/视频早返回路径、且绝不因 `entered_closing` 丢弃响应却误标已消费。

### 4. 5.2-C：`group_external_read` 状态比对反空刷与描述对齐（B-M4）

- `cross.rs`（`group_external_read`）：
  - 仅在 `status IN ('accepted','running') && d.participant == a["id"]`（原委托人本人）写入 `autoWakeOnTerminal: true`；
  - 在 `Turn`（`chat.rs`）新增共享 `Arc<Mutex<...>>` 记录本步内对在途 `(groupId, requestId)` 上一次返回的 `(status, latestSeq/hasMore, workVersion)` 摘要；当同一步内对同一在途 `(groupId, requestId)` 发起第 2+ 次零等待（`waitMs == 0` 或省略）调用且快照与上次一致时，进入独立的短等待循环（上限 `1500ms`，**不复用遇 `hasMore`/`afterSeq` 即刻返回的 `wait()`**），仅在状态/消息进度/工作版本真正变化、进入终态、撤权、取消或 `1500ms` 到期时返回，仍未变化则写入 `unchanged: true`；显式 `waitMs > 0` 维持既有逻辑；
  - **`autoWakeOnTerminal` 与 `unchanged` 必须在 `cross.rs:514` 保存续读回执之前写入返回值**，保证最终交付正文与续读回执完全一致；
- `tool_definitions.json` & `store/templates.rs`：删除 `group_external_send`（L230）过时主动轮询诱导，精简 `group_external_read`、`group_workspace_status` 与 `coordinator-owner` 预设说明。
