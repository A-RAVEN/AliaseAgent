# Execution Record: `fix-coordinator-child-survival-and-owner-recovery`

## 1. AliasAgent 三路并行委派与主 Agent 把关台账

- **统筹群委派**：日常正式版 `1.9.1` 统筹群 `AliasAgent 统筹群（方案B试跑）`（`ad7c76d2-71e2-4bb0-9423-44480543789b`，委托 `parallel-abc-094cde4-01` / `requestId=25e3815e-0bcc-4ea6-8c02-dcbbbb9e7342`，共同基线 `094cde4a91650f18d0be195a17930ba08c8011bb`）在同一步并行创建并同时派发 A / B / C 三个 `git_worktree` 子群（派发间隔 `0.335s`、三路墙钟重叠 **`1167.81s`**、全局 `seq` 交错切换 `104` 次）。
- **子群 A 交付**：`cd2bf9b9-0be4-47a9-80cb-0be5d344d35a`（分支 `aliasagent/change-a-child-survival`，`requestId=5eabe25c-84ee-438f-a804-2f3f117c779a`），提交 `960229bfc651cda86bee995cb6693ed0c2e15df7`，经 `审查员`（`Wa5c73bf7`）独立只读审查 PASS 后合回 `b4d2ef9` 并回收 Worktree，快进合入主仓 `29d0b40`。
- **主 Agent 实测捕获并根治的隐藏同类缺口（保留首败）**：
  - 首轮唯一开发版（`16706`）真实验收（群 `d9523271-182b-40f5-912e-fb7a722c47bc`，`accept-abc-run-01` / `95927007`）中：**A2 自续签首轮即通过**（`seq=10456..10458`，零 `tool_recovery_blocked`），但 **A1 首败**：`子群慢`（`712296ed`，`a28805a4`）在父群 Step 2 于 `1798797189886` `step_ended` 交棒后，虽未被 `supervise()` 取消，但 `send_receipts` 返回 `failed`（`error="delegation_expired"`）。
  - 根因定位：`rust/core-host/src/native/chat/cross.rs:10-18` 的 `live()` 仍保留了一份与旧 `supervise()` 完全相同的内联 SQL（仅检查 `temp.usable_work_grants`），在子群下一步工具准入边界返回了 `delegation_expired`。
  - 根治修复：将 `cross.rs::live()` 统一改为复用 `delegation_still_authorized(c, id)` 单一事实来源，并在 `delegation_survival_covers_handoff_renewal_and_termination_guards` 补齐 `live()` 正反例断言。首败对话与收据原件完整保留在 `%USERPROFILE%\.aliasagent-dev`。

## 2. 离线门禁与单测实测

- `RUSTFLAGS='-D warnings' cargo test --locked --manifest-path rust/core-host/Cargo.toml --bin aliasagent-core cross -- --test-threads=1`：`32 passed; 0 failed; 1 ignored`（含 `delegation_survival_covers_handoff_renewal_and_termination_guards` 覆盖 `supervise` 与 `live` 全部正反例）
- 全量 Rust Core + CLI 套件（`-D warnings`）：复跑全绿，0 失败、0 警告（见下方最终复跑计数）
- `openspec validate fix-coordinator-child-survival-and-owner-recovery --strict`、`python scripts/sync_regression_cases.py --check`（3,091 条）、`python scripts/check_native_sources.py`（4,939 文件）全通过
- **Web / Android 影响**：零改动 `web/`、`android/` 与移动端脱敏边界。

## 3. 唯一开发版（`16706`）真实用户路径实窗验收（含首败留存与修复复验）

- **测试群**：`验收·ABC三路并发与徽标实测`（`d9523271-182b-40f5-912e-fb7a722c47bc`，永久保留于 `%USERPROFILE%\.aliasagent-dev`）
- **首败记录（已保留）**：`accept-abc-run-01`（`requestId=95927007`，`子群慢` `712296ed` / `a28805a4` 报 `delegation_expired`，A2 自续签 `seq=10456..10458` 首轮通过）。
- **修复后同场景复验（全部通过）**：`accept-a1-reverify-01`（`requestId=8364ccda-bbaf-4786-b2cc-c2bdd77377de`，耗时 2m42s，`DEV_DESKTOP_PID=12736`，`desktop.alert == 0`，礼停后 `PORT_16706=0, PORT_16705=1`）：
  - **A1 交棒存活实证（只读核验 `%USERPROFILE%\.aliasagent-dev\aliasagent.db` 原件）**：
    - 父工单 `W86e197ec` Step 2（`execution=e28f7fa0`，`claim_seq=10488`）于 **`1798798104533`** 以 `ended='step_ended'` 正常交棒审查员（`seq=10510`）；
    - `子群慢2`（`7dfed9d1-bac7-4f02-b4a8-4b7f70582bf7`，原始 `requestId=6fe72672-5315-4e67-a530-9265cc8b5a0e`）在父 Step 2 结束后继续执行了 6 个消息/工具步（`seq=10513` at `1798798107459` … `seq=10523` at `1798798121525`），并在审查员交回（`seq=10522`）后的 **`1798798126024`**（交棒后 21.5 秒）完成交付 `seq=10524`（`delegations.status='completed', reason='all_passed'`，未重发、未续做、零 `delegation_expired`、零 `cancelled`）；
    - 父工单 Step 5（`execution=0008792f`，同 `claim_seq=10488`）于 `1798798134318` 续签并合并回收 `子群快2`（`829c2af8`）与 `子群慢2`（`df2b3693`），两项工单 `W86e197ec`、`W8fe47f1b` 均 `done`。
  - **A2 群主自续签实证**：`seq=10527` 统筹群主按 `step_notices` 直接调用 `group_route` 自续签 W1，零 `tool_recovery_blocked`。
  - **非交互只读桌面截图**：`E:\Projects\AliasAgent\build\history-review\abc-desktop-change-a-pass.png`（`2062x1246`，`182,927` 字节，已视觉核验）。

## 4. 最终全量回归与独立后审结论

- **最终全量 Rust 单测（`-D warnings`，含 `cross::live` 修复后复跑）**：CLI `49 passed; 0 failed`、Core `664 passed; 0 failed; 34 ignored`、`task_cli` `1 passed; 0 failed`（0 警告）。
- **独立只读后审**：`Change A Independent Post-Reviewer`（`64a94dfa-e74f-4097-bb14-0b69629eb66d`）复核全部 5 个 Rust 源文件、SQLite `mode=ro` 首败与复验原件及实窗截图后返回 **`VERDICT: PASS`**。
