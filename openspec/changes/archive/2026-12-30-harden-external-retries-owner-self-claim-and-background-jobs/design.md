## Context

阶段 Q1 归档后（基线 `c878b2e`），在 Q1 真实开发群 `d72018f1-e0a4-41ec-96f6-d7b2e069c902` 与验收群 `a0fe5c8f-883f-438a-8c26-61dc9110c2f4` 中暴露出三处可程序化根治的确定性摩擦：

1. **Codex 启动期瞬时 `-32603` 整链失败（`d72018f1` `step-21`）**：`external/app_server.rs:558` 的 `account/read` 与 `external.rs:354/369` 的 `Server::open` / `open_thread` 对瞬时 JSON-RPC `-32603` 零重试且 `account/read` 报错时未先 `server.close().await`，直接把整条反应链判 `failed`。
2. **多人群群主亲自执行被 `members.len() == 1` 截断（`a0fe5c8f` `seq=9655–9658`）**：`group-task-authorization` 规格要求同轮 `publish` 与 `claim` 互斥（返回 `work_turn_conflict`），并在下一调度步允许认领；但 `group_execution.rs:887` 与 `work/surface.rs:395` 将 `self_claim` 硬限定为 `members.len() == 1`，导致多人群群主发布未邀工作并交棒下一轮后链直接 `all_passed` 结束、遗留孤儿 `open` 工单。
3. **后台长命令缺少无正文实时可见性、单作业精准终止与外部成员通知投递（`d72018f1` `seq=9498`）**：`Chain.job_stops` 仅存 `(request_id, member_id, watch::Sender<bool>)`，`group.chain`、`group.task.get`、`dev-group status` 与 Web 均不外露在途后台命令的 `jobId`/已耗时/静默时长，也没有不连坐并发成员的本机单作业终止入口，且外部 Codex 成员的 `Delivery::load()` 仅查 `visibility='public'`，尚未投递本人 `private-to-author` 的 `job-settled` 通知。

> **H3 独立单聊入口客观限制（经源码与只读库核实）**：`native/store/sessions.rs:142–150` 与 `native/chat.rs:694–704` 确认公开 `session.create` 创建的是 `kind='group'` 单成员群并走 `group::compat()`，而 `web/src/App.tsx:1227–1249` 的独立单聊 `external.phase` 分支仅服务历史 `kind='single'` 会话；唯一开发版库中仅存 1 条 `general` 历史 `single` 会话、无 Codex 独立 `single` 会话。遵循 `AGENTS.md` 禁止提出不可完成验收项与禁止伪造数据的约束，本变更保留 `Docs/known-bugs.md` H3 单聊待补验状态，绝不用单成员群截图关闭 H3。

## Goals / Non-Goals

### Goals
- **D1**：仅在 Codex `turn/start` 投递用户消息**之前**，在统一优先拦截全部明确鉴权失败的基础上，对明确瞬时启动/RPC 错误做最多 2 次有界退避重试（取消/超时路径保证回收子进程），绝不掩盖真实未登录/鉴权失败，绝不重复发 `turn/start`。
- **D2**：严格保持 `work_turn_conflict` 同轮互斥与精确错误码不变，通过 `MODIFIED Requirements` 显式对齐主规格，让多人群群主在无邀发布工作且未路由任何其他成员时自动获得下一自领调度步（受既有轮次预算与取消约束，零死循环风险），并在动态尾部提示给出准确说明（不写入 `system`，不破坏静态前缀）。
- **D3**：在不改动 Sidecar 的前提下，在 Rust 核心、纯 CLI（`dev-group status` + `group.job.kill`）与 Web 过程条提供无正文 `backgroundJobs` 实时可见性与仅本机单作业精准终止，补齐外部成员本人 `job-settled` 私有通知的安全投递与确认路径，并完整定义终止状态机与 Web 协调契约。

### Non-Goals
- 不修改 `rust/core-host/src/compaction_plan.rs`、`sidecar/`、`shell/`、`android/`；
- 不放宽 `work_turn_conflict` 同轮互斥，不新增 `publish_claim` 组合动作；
- 不在 `turn/start` 发出后自动重试 Codex 轮次（避免重复发送/重复执行副作用或重复计费）；
- 不把命令正文、参数、文件路径或 stdout/stderr 内容放入任何公开 `backgroundJobs` 元数据或事件；
- 不引入或恢复 `aliasagent mcp-server`，不新增写死的后台命令自动强杀超时阈值；
- 不在本变更中关闭 `Docs/known-bugs.md` H3 的独立单聊待补验项。

## Decisions

### D1：Codex 投递前瞬时 RPC 有界退避重试与鉴权优先隔离
- **修改文件**：`rust/core-host/src/native/chat/external/app_server.rs`、`rust/core-host/src/native/chat/external.rs`
- **关键细节**：
  1. **`Server::open()` 失败清理与取消安全**：`app_server.rs:558` 的 `server.request("account/read", json!({"refreshToken": false})).await` 返回 `Err(e)` 时，必先 `server.close().await` 再返回 `Err(e)`。同时将 `external.rs:606–611` 对 `setup()` 的外层 `tokio::select! { _ = stop.changed() => ... }` 取消检查收束进 `setup()` 内部（对 `Server::open`、`open_thread`、`catalog` 与退避休眠各 await 点显式监听 `turn.stop.changed()`），使得任意阶段被取消或触发外层超时时均先执行 `drop(guard); server.close().await;` 完成进程树回收，不再仅依赖 `Run::drop()` 异步发取消信号。
  2. **统一优先识别全部投递前 RPC 的明确鉴权失败（解决 B1）**：在 `app_server.rs::await_response()` L669–692，**在进入通用拒绝分支之前**，先对所有方法统一判定鉴权失败：
     - `account/read`：`code == 401` 或 `codexErrorInfo == "unauthorized"` → 返回 `"Codex 授权已失效，请重新登录"`（`.with_data(json!({"codexAuthFailed": true}))`）；
     - `model/list` / `mcpServerStatus/list`：`code in (401, 403)` 或 `codexErrorInfo == "unauthorized"` → 返回 `"当前授权无法读取 Codex 目录，已停止刷新"`（`.with_data(json!({"directoryIncomplete": true, "codexAuthFailed": true}))`）；
     - **其余所有方法（含 `thread/start`、`thread/resume`）**：若 `matches!(code, Some(401 | 403))` 或 `msg["error"]["data"]["codexErrorInfo"] == "unauthorized"`，**优先**返回 `"Codex 授权已失效，请重新登录"`（`.with_data(json!({"codexAuthFailed": true, "codexMethod": method}))`），绝不落入带 `codexRpcCode: -32603` 的通用瞬时分支！
     - 通用拒绝分支保留原文本 `"Codex {method} rejected (code={code})"`，附加 `.with_data(json!({"codexRpcCode": code, "codexMethod": method}))`。
  3. **`Server::pages()` L722 合并而非覆写 `e.data`**：将 `incomplete` 改为向已有 `e.data` 对象**合并** `"directoryIncomplete": true`（保留 `codexRpcCode`、`codexMethod`、`codexAuthFailed`），同时保持 `model/list` 首页 `-32601` 兼容回退与既有单测 `codex_directory_first_page_only_falls_back_for_missing_method` 断言通过。
  4. **纯判定函数 `pub(super) fn is_transient_setup_error(err: &RpcError) -> bool`**：
     - 若 `err.data` 中 `codexAuthFailed == true` 或 `modelListUnsupported == true`，一律返回 `false`；
     - 仅当以下两类之一成立时返回 `true`：① `err.data["codexRpcCode"] == -32603`；② 投递前进程瞬断 EOF（`err.message == "Codex 启动前退出"` 或 `err.message == "Codex App Server 已退出"`）。
     - 刻意**排除** `"Codex App Server 退出，退出码 "`（`ev["kind"] == "exit"`）、所有鉴权/登录错误（`401`/`403`/`unauthorized`/`login_required`）、`-32601`/`-32602`、`Codex 正在变更登录`、缺少官方安装、取消（`cancelled`）与 `Codex thread missing`。
  5. **`external.rs::setup()` 有界重试与 `preserve` 守卫**：
     - 常量 `MAX_TRANSIENT_SETUP_RETRIES: usize = 2`（生产退避 `300ms` / `900ms`，`#[cfg(test)]` 缩短为 `5ms` / `10ms`），与既有单次 catalog 刷新（`catalog_retried: bool`）独立计数；
     - `open_thread` 的 `preserve` 参数严格为 `delivery.retry || catalog_retried || !opened.id.is_empty()`（`Server::open` 瞬时重试不污染首次 `open_thread` 的丢失重建恢复）；
     - `catalog()` 报错时先判 `is_transient_setup_error(&e) && transient_retries < MAX_TRANSIENT_SETUP_RETRIES`（沿用 `thread = Some(opened.id.clone())` 保持 `ThreadOpen::merge` 的 `fresh`/`recovered`），耗尽或非瞬时后再走原有 `directoryIncomplete` 终止与单次刷新；
     - 绝不调用 `turn.step_request()`（`gatewayAttempts` 仅在 `request_turn()` 发出真实 `turn/start` 时递增）；单测须通过真实 fake app-server 覆盖 `account/read`、`thread/resume`、`thread/start`、`mcpServerStatus/list` 四类投递前 RPC 的同码不同错误语义（`-32603` 普通内部错 vs `-32603 + unauthorized`）、取消/超时进程回收验证（确认子进程已退出而非仅返回取消）及 `turn/start` 后零重试。

### D2：多人群群主无邀发布工作后的自动自领续轮与主规格对齐
- **修改文件**：`rust/core-host/src/group_execution.rs`、`rust/core-host/src/group_handoff.rs`、`rust/core-host/src/native/chat/work/surface.rs`
- **关键细节**：
  1. **主规格显式修订（解决 B2）**：在 `specs/agent-group-chat/spec.md` 使用 `## MODIFIED Requirements` 更新 `### Requirement: 群主与发言路由`，在「候选收窄与优先级」与「收敛」条款中明确记录唯一受控例外：当群主在当前群主步显式发布了至少一项仍开放、未指定 `inviteMember`（且无前任 `previous`、未被 `unavailable` 阻断）的工作，且 `route_work` 解析后 `selected` 为空（未有效派发给任何其他成员）时，在未取消且满足 `maxRounds` 预算前提下，允许推进新波次为群主安排一次全新 `stepId` 的自领调度步；其余选空场景仍按原规则自然收敛 `all_passed`。
  2. **`group_handoff.rs` 与 `group_execution.rs::complete()` L886–905**：
     - 将 `Offer.invited`、`Offer.previous` 设为 `pub(super)`；
     - 先记录 `let has_uninvited_self_publish = offers.iter().any(|o| o.published_here && o.invited.is_none() && o.previous.is_none() && !o.unavailable.contains_key(member.as_str()));`，再执行 `request.route_work(&lease, &mut selected, offers, committed);`；
     - `let self_claim = request.admission.owner_id.as_deref() == Some(member.as_str()) && selected.is_empty() && has_uninvited_self_publish;`
     - **混合发布与无效邀请行为明确**：
       - 若同批发布含 1 项有效邀请（`inviteMember = 乙`）和 1 项无邀工作：`route_work` 后 `selected` 非空（含乙），`self_claim = false`，优先执行已派发成员，不打断派工；
       - 若同批发布 1 项指向繁忙/不可用成员的邀请（进入 `handoffs.results`、未加入 `selected`）与 1 项无邀工作：`selected` 为空且存在可自领无邀工作，`self_claim = true` 允许群主在下一步收看 `handoffResults` 并决定自领或改派；
       - 若仅发布 1 项指向不可用成员的邀请（无无邀工作）：`has_uninvited_self_publish = false`，保持原有收敛语义不变；
       - 若下一步未发布新工作即结束：`published_here = false`，零死循环；若预算已耗尽（`!can_count()`），按既有 `maxRounds` 截停；
       - 同轮 `publish` + `claim` 仍严格在 `work.rs:365` 返回精确 `"work_turn_conflict"`。
  3. **`work/surface.rs::step_notices()` 准确判定（解决 M2）**：
     - 仅作为尾部动态提示（不写入 `system`，不破坏静态前缀；不宣称 100% 零缓存影响，因尾部消息本身属新增 token）；
     - 单人群（`member_count == 1`）保留既有逻辑；多人群（`member_count > 1`）要求 `turn.mode() == "owner"` 且复用当前**仍处于 `state = 'open'`**（已认领/已撤回的不命中）的本步无邀发布查询（联合 `group_work w` 与 `messages m`：`w.sid = ? AND w.state = 'open' AND m.session_id = w.sid AND m.seq = w.published_seq AND m.visibility = 'work-event' AND m.author = ? AND json_extract(m.content,'$.action')='publish' AND json_extract(m.content,'$.stepId')=? AND json_extract(m.content,'$.invited') IS NULL`，且不存在本步已发布但带有效其他成员 `invited` 的仍开放工作）；
     - 文案客观不作超预算绝对承诺：`"本步骤已发布未指派他人的开放工作，同一步不能认领；若要派给其他成员请在 group_route 选择对应成员，若要亲自认领执行请不选其他成员结束本步骤（在剩余轮次预算内系统会安排下一步供认领）。"`；同时在外部 Codex 群主交卷前/轮末工作提醒（`external.rs::deliver` / `work::assignment`）复用同一 `step_notices` 函数（仅在有新动态提示时附于动态输入段），确保内置与外部群主口径一致。

### D3：后台作业无正文可见性、仅本机 `group.job.kill` 与外部成员私有作业通知投递
- **修改文件**：
  - Rust：`rust/core-host/src/native/chat.rs`、`rust/core-host/src/native/chat/group.rs`、`rust/core-host/src/native/chat/group/commands.rs`、`rust/core-host/src/native/chat/external.rs`、`rust/core-host/src/native/chat/external/delivery.rs`、`rust/core-host/src/native/chat/ledger.rs`、`rust/core-host/src/native/chat/model.rs`、`rust/core-host/src/native/mod.rs`、`rust/core-host/src/native/rpc.rs`、`rust/core-host/src/bin/aliasagent/{dev_group.rs,methods.json,usage.txt,tests.rs}`、`rust/core-host/tests/fixtures/public_extensions_v1.json`
  - Web：`web/src/{protocol.ts,protocol.test.ts,App.tsx,App.runningSteps.test.tsx}`、`web/src/group/{activity.ts,GroupView.tsx,GroupView.test.tsx,GroupProcessRow.tsx,GroupProcessRow.test.tsx}`
- **关键细节**：
  1. **结构化后台作业表（`chat.rs` `Slot::jobs`）与精确计时口径**：
     - 定义状态枚举 `#[derive(Clone, Copy, PartialEq, Eq)] pub(super) enum JobStop { Running, OperatorKill, Cancel, MemberKill }`（`OperatorKill`/`MemberKill` 先到先得且 `Cancel` 总可抢占，`OperatorKill` 绝不覆盖 `Cancel` 或 `MemberKill`）；
     - 在 `chat.rs` `Slot`（L135–146，紧邻 `running`）新增 `jobs: Mutex<HashMap<String, Arc<BackgroundJobEntry>>>`；旧链 watcher 注销时按 **`Arc::ptr_eq`** 校验（只移除自己登记的那条记录，绝不影响新链同名作业）；
     - **`startedAt` 与 `silentMs` 精确定义**：`model.rs` 在实际调用 `run_command` 时记录 `launched_at = now_ms()` 并透传给 `watch_job` 作为 `startedAt`（准确反映命令从启动以来的总耗时，包含进入后台前的宽限期）；`lastOutputAt` 初始为 `startedAt`（若转后台首帧已有非零 `stdoutBytes + stderrBytes` 则更新为注册时刻 `now_ms()`），每次 `stdoutBytes + stderrBytes` 严格递增时更新 `lastOutputAt = now_ms()`；`elapsedMs = (now_ms() - started_at).max(0)`、`silentMs = (now_ms() - last_output_at).max(0)`；无 `spill` 对象时字节数回退 `v["stdout"].as_str().map(str::len)` / `v["stderr"].as_str().map(str::len)`；
     - `BackgroundJobEntry` 含 `settling: AtomicBool`（一旦 `watch_job` 观测到终态即置 `true`，此后不再接受新的 `group.job.kill`）及单调 `progress_seq: AtomicU64`；
     - 公开快照形状（零命令文本/参数/路径/输出正文）：
       `{ groupId, clientSendId, jobId, kind, memberId, memberName, startedAt, elapsedMs, lastOutputAt, silentMs, stdoutBytes, stderrBytes, progressSeq, canKill }`（终态清除事件另附 `terminal: true`）。
  2. **完整终止状态机与竞态定义（解决 M3 & M4）**：
     - `Chain.job_stops` 升级为 `HashMap<String, BackgroundJobHandle>`（含 `request_id, member_id, kind, entry: Arc<BackgroundJobEntry>, stop: watch::Sender<JobStop>`）；
     - `send_stop(target)` 严格遵循单调序 `Running < OperatorKill < Cancel`：`OperatorKill` **绝不能**覆盖 `Cancel`；对已处于 `Cancel` 或 `entry.settling == true` 的作业调用 `group.job.kill` 返回明确 `-32602`（作业已取消或已进入收尾）；仅当作业仍在途且当前状态为 `OperatorKill`（尚未进入 `settling`）时，重复调用 `group.job.kill` 幂等返回 `{ ok: true, alreadyKilling: true, jobId, memberId }`；首次受理返回 `{ ok: true, killing: true, jobId, memberId }`（语义为「已受理终止并通知底层进程树终止」，Sidecar `job_kill` 底层等待上限 5000ms，不虚称底层进程已同步退出）；
     - `watch_job` 轮询用 `tokio::select! { _ = rx.changed() => {}, _ = tokio::time::sleep(Duration::from_millis(125)) => {} }` 实现零延迟响应，配 RAII Drop guard 在任何退出路径（正常/失败/取消/落盘异常/视频退出）均按 `Arc::ptr_eq` 从 `Slot::jobs` 注销并发送带 `terminal: true` 的 `group.job.progress` 清除事件；
     - **终态归因与唤醒严格边界**：
       - 若命令在终止瞬间自然结束（`v["status"] == "done"` 或 `"failed"`）：**保留原始 `status` 与正常唤醒语义**，绝不改写为 `"killed"` 或贴 `"operator_killed"`；
       - 仅当 `v["status"] == "killed"` 且持 `chain` 锁复核 `*rx.borrow() == JobStop::OperatorKill` 且 `!grant_lost`（此前未因 `work::recheck` 失败触发取消）时，在 `notice` 写入 `"reason": "operator_killed"`（成员自行调 `job_kill` 时 `*rx.borrow() == JobStop::Running`，不贴 `"operator_killed"`；整链取消/`group.step.skip` 为 `JobStop::Cancel`，不贴 `"operator_killed"` 且 `wake = false`）；
       - **审计语义保留**：`status == "killed"` 继续在 `ledger::record_tool` 记为 `"cancelled"`、`admission.finish(false)` 记失败审计（绝不伪记为执行成功）；`"reason": "operator_killed"` 持久化在 `messages`（`visibility='private-to-author'`、`id='job-settled-<jobId>'`）及 `command.settled` 事件中可追溯；
       - **诚实调度唤醒语义**：仅当 `live && work::recheck(&turn, "run_command").is_ok()` 且上述 `OperatorKill` 条件成立（或自然 `done`/`failed` 且未被取消）时将成员入队 `chain.job_ready` 并调用 `chain.advance()`；实际是否立即派发仍遵守既有调度器约束（同成员同请求若仍有其他在途后台作业、成员忙碌或 `maxRounds` 已耗尽时，按既有调度规则排队或停止，绝不破坏调度不变量）。
  3. **外部成员接收本人 `job-settled` 私有通知的完整路径（解决 B3）**：
     - 在 `commands.rs` 新增成员级辅助函数 `pending_external_notices(turn: &Turn) -> Vec<Notice>` 与 `acknowledge_external_notices(turn: &Turn, ids: &[String])`；
     - 投递来源与隔离：① 在 `external/delivery.rs::Delivery::load()` 中，除既有 `visibility = 'public'` 公开行外，当 `turn.member().is_some()` 时仅查询当前成员自己的 `job-settled` 私有通知（`WHERE session_id = ?1 AND visibility = 'private-to-author' AND author = ?2 AND id LIKE 'job-settled-%' AND seq > coalesce(?3, 0) ORDER BY seq`），与 `commands::pending_external_notices(turn)` 合并并按 `message.id` 稳定去重；② 严守 `author = current_member` 硬过滤，绝不读取或混入任何其他成员的私有行、工具调用或命令正文；
     - 投递确认与至少一次语义：在 `external.rs::deliver()` 将该成员本人待送达的 `job-settled` 通知拼入本轮 `input`（并区分普通投递与重试）；**仅在 `turns()` 成功完成后**调用 `commands::acknowledge_external_notices(turn, &sent_ids).await` 从 `chain.job_ready` 消费（若本轮外部模型失败或被取消则保留，下轮可重送，与既有 `external_last_seq` 水位语义一致）。
  4. **单作业事件形状、移动端硬隔离与控制预算准确表述（解决 M5）**：
     - 固定 `group.job.progress` 事件 `data` 形状为**单作业对象**（与 `group.step.progress` 一致）：`{ groupId, clientSendId, jobId, kind, memberId, memberName, startedAt, elapsedMs, lastOutputAt, silentMs, stdoutBytes, stderrBytes, progressSeq, canKill, terminal?: boolean }`；
     - `native/mod.rs:112` 将 `"group.job.progress"` 加入 `terminal_notification`（走控制通道发送预算，与 `group.step.progress` / `command.settled` 一致，不虚称绝对不丢弃）；`notify_checked`（L227 及 **L291 `if is_mobile && (is_activity_notice || is_step_progress || is_job_progress)`**）在完整与紧凑两种通知路径上均对桌面端按 `kind == "command"` 保留 `canKill`、对配对移动端强制覆写 `data["canKill"] = false`；
     - `chat.rs:852–853` 接入 `group.job.kill` 桌面路由（供 `route_contract.rs` 静态检查）；`rpc.rs:132` 加入回复控制预算白名单；`check_mobile` 拒绝 `group.job.kill`（`-32601`）；`strip_internal`（L602）覆写 `backgroundJobs[].canKill = false`；`rpc.rs:774` `cross_group_desktop_only` 单测补入 `"group.job.kill"`；`ledger.rs:658` `group.task.get` 严格按当前 `clientSendId` 过滤 `backgroundJobs`（`background_job_values(sid, Some(client), true)`）；`group.rs::handle()` 校验 `store::require_active` 拒绝已归档群。
  5. **CLI 与 Web 协调契约（解决 M5 & Minor）**：
     - `methods.json`、`rust/core-host/tests/fixtures/public_extensions_v1.json` 紧跟 `group.step.skip`（`after: true`）登记 `group.job.kill`；`dev_group.rs` `dev-group status` 顶层透传 `backgroundJobs`（老核心回退 `[]`）；`usage.txt`、`bin/aliasagent/tests.rs`（L78, L1598）及 5 份用户指南同步更新（直接核查 `Docs/user-guide/web-core-shim.md` 表格行存在，不依赖只查冻结 `public_methods_v1.txt` 的 `check_native_sources.py` 替代人工核验）；
     - Web：`protocol.ts` 新增 `BackgroundJob`、`readBackgroundJobs` 及 `GROUP_RPC_METHODS` `'group.job.kill'`（紧跟 `'group.step.skip'`，同步更新 `protocol.test.ts:384–418` 精确数组 33→34 断言）；`App.tsx` 按 `(jobId, progressSeq)` 单调合并 + 快照代次（仅在 `group.chain` 快照属于最新请求代次且显式带 `backgroundJobs` 字段时才做缺项清除，兼容未返回该字段的老核心）+ `terminal: true` / `command.settled` / 终态链清理独立维护 `backgroundJobs`（绕开 `runningSteps` 的 `partial && incoming.length === 0` 早退，切群/重连清空防旧事件复活）；`GroupView.tsx` 透传 `backgroundJobs`、提升按 `jobId` 防重入的 `useJobKill`（同步补 `GroupView.test.tsx` 跨页/防重入/防重复展示测试）；`GroupProcessRow.tsx`（折叠态与展开态在 `backgroundJobs` 非空时均直接展示，哪怕 `runningSteps` 为空；严格沿用既有 design tokens 通过 `tokens.test.ts`；`backgroundJobs` 为空时与既有文案一字不差）及 `GroupRunningStepsBar`（`steps.length > 0 || jobs.length > 0`）渲染在途后台作业与仅桌面端「停止命令」按钮（移动端不渲染）。

## Risks / Trade-offs

- **瞬时重试边界误判风险**：通过全方法前置鉴权识别（`codexAuthFailed` 优先）+ 排除退出码与 `turn/start` 之后任何错误，并用 fake app-server 端到端覆盖四类投递前 RPC 的同码不同语义，杜绝误重试鉴权失败。
- **外部成员私有通知隔离风险**：`Delivery::load()` 与 `pending_external_notices()` 严格限定 `visibility = 'private-to-author' AND author = current_member AND id LIKE 'job-settled-%'`，绝不跨成员读取，且仅在 `turns()` 成功后消费，兼顾隐私隔离与至少一次投递。
- **多人群 `self_claim` 与既有调度交互风险**：经 `MODIFIED Requirements` 对齐主规格，严格在 `route_work` 后校验 `selected.is_empty()` 与 `o.published_here && o.invited.is_none() && o.previous.is_none()`，受 `maxRounds` 与取消规则约束。
- **`group.job.kill` 并发竞态风险**：通过单调 `JobStop`、`settling` 门控、`Arc::ptr_eq` 注销、自然终态保护与真实 DLL 集成测试（`group/commands.rs`）共同收敛。

## Migration Plan

- 零数据库 schema 迁移，零 Sidecar/桌面壳/Android 重编，零配置格式破坏；
- 新字段 `backgroundJobs` 全部向后兼容（老核心缺省时 CLI/Web 优雅回退 `[]`）；
- 本变更所有代码/单测/文档任务交由 AliasAgent 混合开发群实施与群内审查，全仓门禁、唯一开发版真实路径验收与独立后审由主 Agent 负责。
