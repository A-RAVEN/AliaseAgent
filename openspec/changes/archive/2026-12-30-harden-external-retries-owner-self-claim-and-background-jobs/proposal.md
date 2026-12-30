## Why

阶段 Q1 实战与验收中暴露出三处直接打断多 Agent 无人值守开发的确定性摩擦：
1. **Codex 启动期瞬时 RPC 抖动整链中断**（原群 `d72018f1` `step-21`）：并发拉起多个 Codex 成员时偶发单次 `account/read` 等 `-32603` 瞬时内部错误，在尚未投递 `turn/start` 前就直接将整条反应链判 `failed`，被迫人工催促续推；
2. **多人群群主亲自执行卡在 `self_claim` 仅限单人群**（原群 `a0fe5c8f` `seq=9655–9658`）：`group_execution.rs:887` 仅在 `members.len() == 1` 时为群主显式发布且未派发他人的工作安排下一自领步，导致多人群里群主发布无邀工作并按 `work_turn_conflict` 规矩交棒下一轮后整链直接 `all_passed` 结束、遗留孤儿 `open` 工单；
3. **后台长命令缺少无正文实时可见性与单作业精准终止出口**（原群 `d72018f1` `seq=9498`）：成员长命令转入后台后，CLI `dev-group status` 与 Web 均看不到在途 `jobId`/已耗时/静默时长，也没有不连坐并发成员的本机单作业终止入口，且外部 Codex 成员尚未接线接收自身后台作业的 `job-settled` 私有终态通知。

> **客观范围说明（B4）**：经核查当前源码（`sessions.rs:142–150`、`chat.rs:694–704`）与唯一开发版数据库只读记录，公开 `session.create` 实际创建 `kind='group'` 单成员群并走 `group::compat()`，开发版亦无历史 Codex 独立 `kind='single'` 会话。因此本变更**不**试图用单成员群替代独立单聊去关闭 `Docs/known-bugs.md` H3，H3 的独立单聊入口限制如实留存。

## What Changes

1. **D1 · Codex 投递前瞬时 RPC 有界退避重试（`external-harness-agent`）**：
   - 在 `external/app_server.rs` 中确保 `Server::open()` 内 `account/read` 失败必调 `server.close().await`；在 `await_response()` **统一提前识别全部明确鉴权失败**（含 `thread/start`、`thread/resume` 的 `code == 401`/`403` 或 `codexErrorInfo == "unauthorized"`，优先于任何瞬时码判定）；在通用拒绝分支附加结构化 `codexRpcCode`/`codexMethod`，并在 `pages()` 合并而非覆写 `directoryIncomplete: true`；
   - 仅在 `turn/start` 投递用户消息**之前**（`Server::open`、`open_thread`、`catalog`），对明确瞬时错误（非鉴权失败的 `-32603`、`Codex 启动前退出`、`Codex App Server 已退出`，严格排除 `401`/`403`/`unauthorized`/`login_required`/`-32601`/`-32602`/`cancelled` 及带退出码的子进程退出）执行最多 2 次有界退避重试；将取消监听收束到 `setup()` 内部以确保取消/超时路径同步关闭进程，绝不虚增 `gatewayAttempts`，耗尽后原错上抛。
2. **D2 · 多人群群主无邀发布自领续轮（`agent-group-chat`）**：
   - 严守 `group-task-authorization` 同轮 `work_turn_conflict` 互斥与精确错误码不变，并在 `agent-group-chat` 通过 `MODIFIED Requirements` 显式修订「群主与发言路由」中「每条触发只跑一次群主轮 / 选空自然收敛」的例外条款；
   - 将 `group_execution.rs` 的 `self_claim` 扩展至多人群：当群主本轮显式发布了未指定 `inviteMember`（且无前任归属、未被 `unavailable` 阻断）的新工作、且经 `route_work` 解析后 `selected.is_empty()` 时，自动推进 `wave += 1` 安排全新 `stepId` 下一调度步（受 `maxRounds` 与取消规则约束，次轮 `published_here == false`，零死循环）；同步对齐 `work/surface.rs::step_notices()` 尾部动态提示（不写入 `system`，不破坏静态前缀；复用当前仍开放且无有效邀请/派工条件的准确判定，不作超出轮次预算的绝对承诺）。
3. **D3 · 后台作业无正文实时可见性、仅本机 `group.job.kill` 与外部成员私有作业通知投递（`agent-group-chat` + `agent-management-cli`）**：
   - 在 `chat.rs` `Slot::jobs` 维护结构化活跃后台作业表（公开快照：`groupId`/`clientSendId`/`jobId`/`kind`/`memberId`/`memberName`/`startedAt`/`elapsedMs`/`lastOutputAt`/`silentMs`/`stdoutBytes`/`stderrBytes`/`progressSeq`/`canKill`，可选 `terminal`，零命令串/零参数/零路径/零输出正文），按 `clientSendId` 过滤透出至 `group.task.get`，同步透出至 `group.chain`、`dev-group status` 与走控制通道预算的瞬态事件 `group.job.progress`（老核心兼容 `[]`，配对移动端在完整与紧凑通知及 RPC 响应中强制 `canKill = false`）；
   - 新增仅限本机控制 RPC `group.job.kill`（`chat.rs` 桌面路由 + `rpc.rs` 回复控制预算 + 拒绝配对移动端与已归档群，登记 `methods.json`/`public_extensions_v1.json`/`web-core-shim.md`/`protocol.ts`）：定义完整的 `JobStop` 单调状态机（`Running < OperatorKill < Cancel`），仅受理在途未终态 `kind = "command"` 作业，自然退出竞态绝不改写为 `killed`，保留失败审计并持久化 `operator_killed` 原因，在符合既有调度器约束时将归属成员入队 `job_ready`；
   - 补齐外部 Codex/Antigravity 成员接收**仅限本人** `private-to-author` `job-settled` 通知的投递、去重与成功确认路径（严格按 `author = member` 隔离，绝不混入他人私有内容或命令正文）；Web 端 `App.tsx`/`GroupView.tsx`/`GroupProcessRow.tsx`/`GroupRunningStepsBar` 基于单调 `progressSeq`、快照代次与终态通知协调展示（折叠/展开均可见，桌面端防重入「停止命令」，移动端不渲染）。

## Capabilities

### New Capabilities
- 无新增独立能力目录（全部落入既有能力规格增量）。

### Modified Capabilities
- `external-harness-agent`：Codex 投递前启动/建链/目录阶段对明确瞬时 RPC 错误的有界退避重试边界、全方法鉴权失败优先零重试及外部成员本人 `job-settled` 私有通知投递边界。
- `agent-group-chat`：修订「群主与发言路由」支持多人群群主无邀发布自领续轮例外；新增群后台作业无正文 `backgroundJobs` 实时可见性与仅本机单作业精准终止 `group.job.kill` 及前端过程条展示。
- `agent-management-cli`：`dev-group status` 透出顶层 `backgroundJobs` 及本机目录登记 `group.job.kill`（保持纯 CLI，绝不引入 `mcp-server`）。

## Impact

- **受影响代码**：
  - Rust：`rust/core-host/src/group_execution.rs`、`rust/core-host/src/group_handoff.rs`、`rust/core-host/src/group_execution_tests.rs`、`rust/core-host/src/native/chat.rs`、`rust/core-host/src/native/chat/external.rs`、`rust/core-host/src/native/chat/external/app_server.rs`、`rust/core-host/src/native/chat/external/delivery.rs`、`rust/core-host/src/native/chat/work/surface.rs`、`rust/core-host/src/native/chat/group.rs`、`rust/core-host/src/native/chat/group/commands.rs`、`rust/core-host/src/native/chat/ledger.rs`、`rust/core-host/src/native/chat/model.rs`、`rust/core-host/src/native/mod.rs`、`rust/core-host/src/native/rpc.rs`、`rust/core-host/src/bin/aliasagent/{dev_group.rs,methods.json,usage.txt,tests.rs}`、`rust/core-host/tests/fixtures/public_extensions_v1.json`
  - Web：`web/src/{protocol.ts,protocol.test.ts,App.tsx,App.runningSteps.test.tsx}`、`web/src/group/{activity.ts,GroupView.tsx,GroupView.test.tsx,GroupProcessRow.tsx,GroupProcessRow.test.tsx}`
  - 文档与回归：`Docs/user-guide/{web-core-shim,agent-management-cli,group-chat,external-harness-agent,external-dev-workflow}.md`、`Docs/Regression/`
- **严格零改动保护路径**：`rust/core-host/src/compaction_plan.rs`、`sidecar/`、`shell/`、`android/`；严禁新增或恢复 `aliasagent mcp-server`；严禁削弱 `work_turn_conflict` 同轮互斥与既有权限边界；严禁通过单成员群替代独立单聊关闭 `Docs/known-bugs.md` H3。
