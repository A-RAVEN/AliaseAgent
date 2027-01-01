# Tasks: `fix-coordinator-child-survival-and-owner-recovery`

> **并行归属**：本 change 仅修改 `rust/core-host/src/native/chat/{cross.rs, model.rs, work.rs, work/surface.rs, external/bridge.rs}`，与 `add-github-device-flow-auth` 及 `add-coordinator-worktree-status-badges` 文件零交集，可由独立 `git_worktree` 子群完整并行开发。

## 1. 修复 `cross.rs::supervise` 正常交棒误杀在途子群

- [x] 1.1 `[AliasAgent 隔离子群 A]` 在 `rust/core-host/src/native/chat/cross.rs` 中将 `supervise()` 内的存活查询抽为 `delegation_still_authorized(c: &Connection, id: &str) -> Result<Option<bool>, RpcError>`：在 `e.revoked IS NULL` 且 `w.state = 'active'` 时，除保留原执行在 `temp.usable_work_grants` 的直通分支外，新增同认领交棒/续签分支——同时核验原授权 `g` 与当前授权 `cg` 均 `same_instance = 1`、归属同负责人与同 `claim_seq`、`g.ended = 'step_ended'`、`cg` 在 `usable_work_grants` 或正常 `step_ended` 且无 `work_cleanup_blocked`，以及父 `group_tasks(d.source, d.source_send).status IN ('accepted', 'running')`（并同步使 `cross::live()` 复用同一 `delegation_still_authorized()` 避免子群准入层重复校验返回 `delegation_expired`）。
- [x] 1.2 `[AliasAgent 隔离子群 A]` 在 `cross.rs` `#[cfg(test)]` 补齐单测覆盖 8 种情形：正常 `step_ended` + 父链 `running` 返回 `Some(true)`；群主 `continueWork` 同 `claim_seq` 续签新 `execution` 期间返回 `Some(true)`；`step_ended` 后成员变更/移除导致 `same_instance = 0` 返回 `Some(false)`；释放后重领产生新 `claim_seq` 返回 `Some(false)`；父链已 `completed`/`failed` 返回 `Some(false)`；`ended = 'cancelled'` / `'core_restarted'` 返回 `Some(false)`；`w.state = 'done'` 返回 `Some(false)`；`e.revoked` 非空返回 `Some(false)` 与 `@caller` 放行，并同步覆盖 `cross::live()` 正反例。

## 2. 统一群主持单未续签自续签提示（原生 + Codex 外部桥 + `step_notices`）

- [x] 2.1 `[AliasAgent 隔离子群 A]` 在 `rust/core-host/src/native/chat/work/surface.rs` 新增 `pub(in crate::native::chat) fn held_ungranted_hint(turn: &Turn, wid: &str) -> String`（并在 `work.rs:30` 重导出）：群主模式明确引导调用 `group_route` 传 `members: []` + `continueWork: "{wid}"`（或 `continueWorks: ["{wid}"]`，勿与其他成员混传），普通成员保持原文案；同时在 `step_notices()` 中为 `current.is_none()` 且持有活跃工单的群主追加一条尾部提示（严禁改动 `system` 静态前缀）。
- [x] 2.2 `[AliasAgent 隔离子群 A]` 在 `rust/core-host/src/native/chat/model.rs`（`Attempt::refuse_batch`）与 `rust/core-host/src/native/chat/external/bridge.rs`（`invoke` 未授权分支，补齐 `work::has_template_tool(&turn, &self.cfg, name)` 守卫）接入 `work::held_ungranted_hint(&turn, &wid)`；在 `model.rs` / `external/bridge.rs` 补齐单测验证群主原生拒绝、群主外部桥拒绝（含非模板工具不误报）、普通成员保持原文案以及 `step_notices` 尾部提示。

## 3. 门禁与唯一开发版实窗验收

- [x] 3.1 `[主 Agent / 子群自检]` 运行 `RUSTFLAGS='-D warnings' cargo test --locked --manifest-path rust/core-host/Cargo.toml -- --test-threads=1`、`openspec validate fix-coordinator-child-survival-and-owner-recovery --strict`、`python scripts/sync_regression_cases.py --check` 与 `python scripts/check_native_sources.py` 全绿。
- [x] 3.2 `[主 Agent：唯一开发版实窗验收]` 原地构建唯一开发版（`16706`），在 `desktop_alerts.ps1` 监听下通过真实统筹群实测：① 统筹群主并行拉起两个 `git_worktree` 子群（一快一慢），快子群先完交棒审查员期间，慢子群不被 `supervise` 误取消并顺利交付；② 审查员交回后统筹群主未带 `continueWorks` 唤醒时顺利自续签无 `tool_recovery_blocked`，从原群 `message.query` / `group.delegation.get` 核对原件并留存非交互只读截图；派独立只读子 Agent 后审 `VERDICT: PASS` 后归档（零涉及 Web/Android，如实记录）。
