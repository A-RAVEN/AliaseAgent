# Change: `fix-coordinator-child-survival-and-owner-recovery`

## Why

在 2027-01-01 日常统筹群 `AliasAgent 统筹群（方案B试跑）`（`ad7c76d2-71e2-4bb0-9423-44480543789b`，委托 `69cb65ad-aeb1-42ab-9916-8cb767e76ac7`）并行拉起 `1.1` 与 `1.2` 两个 `git_worktree` 子群实测中，经逐条核对原群与数据库原件（`work_grants` `0d3ac3c3`、`delegations` `ec6bd061` 与 `runId=b053de6f`），确认存在两处直接破坏多职能统筹群「先完先审、并行推进」的核心缺陷：

1. **父群正常交棒触发子群被误杀（`cross.rs::supervise`）**：
   - `统筹群主` 在 Step 2（`3deb4574-2`）同时派发子群 `1.1` 与 `1.2` 后，因 `1.1` 率先交付而在 `seq=1326` 经 `group_route` 交棒给 `审查员`「先完先审」；Step 2 正常结束（`work_grants.ended = 'step_ended'`，`live = 0`），父工单 `Wf322b60d` 仍为 `active`、父群链 `9e544cb0` 仍为 `running`。
   - `cross.rs:563` `supervise()` 每 250ms 仅检查 `w.execution IN (SELECT execution FROM temp.usable_work_grants)`，把正常的 `step_ended` 误判为授权失效，在交棒后 250ms 内直接调用 `group::expire` 强行取消了仍在正常执行的并行子群 `1.2`（`ec6bd061` 变为 `cancelled`）。
2. **群主在未续签接话步调用受限工具缺乏自续签指引，导致外部执行器反复重试并触发 `tool_recovery_blocked`**：
   - Step 3 审查员回复后，Step 4（`3deb4574-4`）`统筹群主`（Codex 外部执行器）以 `turn.work_execution == None` 唤醒（仍持有进行中工单 `Wf322b60d`）。
   - `work/surface.rs::step_notices` 未告知群主本轮未续签及如何自续签；当 Codex 调用 `group_external_read` 与 `group_workspace_status` 时，`external/bridge.rs:472` 仅返回泛化的 `"execution_permission_required：当前工作未授权此操作"`（`model.rs:648` 原生路径则对群主本人误输出「请群主用 continueWork/continueWorks 续签授权」），导致模型原地重试一次即触发 `tool_recovery_blocked` 整链失败。

## What Changes

1. **修正 `cross.rs::supervise` 子群委托存活判据**：
   - 当来源为群成员（`d.source <> '@caller'`）时，若参与关系未撤销（`e.revoked IS NULL`）且来源工单仍为 `w.state = 'active'`，则以下任一条件满足即保持在途子群委托存活：① 原执行授权仍在 `temp.usable_work_grants` 中；② 原授权（`work_grants g`）与父工单当前授权（`work_grants cg`）均为 `same_instance = 1`、归属同一负责人与同一次认领（`cg.execution = g.execution` 或同 `claim_seq`）、原授权以 `step_ended` 正常结束、当前授权仍处于 `usable_work_grants` 或正常 `step_ended`（且无 `work_cleanup_blocked`），且父群本次发送 `group_tasks(group_id = d.source, client_send_id = d.source_send)` 仍处于 `accepted` 或 `running`。
   - 一旦发生参与撤销、父工单非 `active`（完成/撤回/释放/取消）、成员变更/移除导致 `same_instance = 0`、释放后重领产生新 `claim_seq`、授权异常终止（`ended` 非 `step_ended`，如 `cancelled` / `core_restarted` / `failed`）或父群任务已脱离 `accepted`/`running`，仍立即按既有逻辑 `group::expire` 终止在途子群委托。
2. **统一群主持单未续签的清晰自续签提示（原生 + Codex 外部桥 + `step_notices`）**：
   - 在 `work/surface.rs::step_notices` 中，当群主（`turn.mode() == "owner"`）以 `current.is_none()` 唤醒且名下持有 `active` 工单 `wid` 时，在尾部动态提示（不改动静态系统前缀，零 KV Cache 影响）中补充一句：`你名下有进行中工作 {wid}，本轮尚未续签执行授权；若需调用跨群、工作区或其他受限工具，请先调用 group_route，members 传空数组 [] 并传入 continueWork: "{wid}"（或 continueWorks: ["{wid}"]，勿与其他成员混传）续签授权。`
   - 抽取共用辅助函数 `work::held_ungranted_hint`（经 `work.rs` 重导出）区分群主与非群主文案，在 `model.rs::Attempt::refuse_batch` 与 `external/bridge.rs::invoke` 两处未授权拦截路径同时使用（均校验 `work::has_template_tool`）：群主触发时明确指引调用 `group_route`（`members: []` + `continueWork: "{wid}"` 或 `continueWorks: ["{wid}"]`，勿原地重试）；非群主保持原有文案不变。

## Impact

- **受影响规格**：`coordinator-group-workspace-workflow`、`group-task-authorization`
- **文件归属（与并行 Change B / C 零交集）**：
  - `rust/core-host/src/native/chat/cross.rs`
  - `rust/core-host/src/native/chat/model.rs`
  - `rust/core-host/src/native/chat/work.rs`（仅追加重导出 `held_ungranted_hint`）
  - `rust/core-host/src/native/chat/work/surface.rs`
  - `rust/core-host/src/native/chat/external/bridge.rs`
- **前端与移动端影响**：零改动 `web/`、`android/` 与移动端 RPC 边界。
