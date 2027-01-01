# Execution Record: `fix-coordinator-handoff-and-daily-shutdown-guard`

## 1. 变更与委派台账（含 AliasAgent 统筹群委派记录）

| 任务 | 归属与执行路径 | 交付证据与合回结论 |
| --- | --- | --- |
| 1.1 Issue #2（`work_turn_conflict` 单向化 + `surface.rs` 对齐） | **AliasAgent 统筹群子群 A 实施 + 主 Agent 核验补齐**：日常统筹群 `AliasAgent 统筹群（方案B试跑）`（`ad7c76d2-71e2-4bb0-9423-44480543789b`，委托 `fix-coord-11-12-parallel` / `69cb65ad-aeb1-42ab-9916-8cb767e76ac7`）拉起 `git_worktree` 子群 `15f69d2c-1dbb-48bb-95d5-fadc92c226e9`（分支 `aliasagent/fix-issue2-work-turn-conflict`），完成 `work.rs` 与 `tests.rs` 改动并提交 `51d52045f5b8fc2ded7cee6ed7015578fff28bb1`（子群内 `work_` 47/47 通过）。主 Agent 挑拣合回主仓并跑全仓单测时进一步发现两处与旧双向禁令耦合的位置：`rust/core-host/src/native/chat/work/surface.rs:174` 的 `!did("claim")?` 会在群主 `claim` 后把 `dispatch.publish_disabled` 置为 `true`；`rust/core-host/src/native/chat/model.rs:4822` 的 `dispatch_wrong_publish_does_not_block_an_owned_execution` 借助旧的 `claim -> publish` 报错触发坏发布。主 Agent 同步清理了 `surface.rs` 过时的 `!did("claim")?`（改为 `can_publish = owner && !automated`）并将 `model.rs:4822` 改为传空标题 `publish_input("")` 触发坏发布。 | 已修改 `rust/core-host/src/native/chat/work.rs`、`rust/core-host/src/native/chat/work/surface.rs`、`rust/core-host/src/native/chat/tests.rs`、`rust/core-host/src/native/chat/model.rs`；试跑 worktree `15f69d2c` 已安全回收。 |
| 1.2 Issue #3（同父群只读 `group_external_read(requestId)`） | **AliasAgent 子群 B 启动后因父群 `tool_recovery_blocked` 取消，主 Agent 接管闭环**：父群在同次委托中并发拉起子群 `9467184d-a417-436b-a288-abd195aad577`，但父群因工具恢复阻塞提前停步并自动取消了子群 B（未提交代码）。主 Agent 回收子群 B 的 worktree 后，直接在主仓 `rust/core-host/src/native/chat/cross.rs` 完成 `public_read` SQL 放行同父群非 `@caller` 未撤销参与者按 `requestId` 只读查单，并补齐 7 组正反例单测 `public_read_allows_same_parent_readonly_reviewer_and_blocks_cross_parent_caller_or_revoked`。 | 已修改 `rust/core-host/src/native/chat/cross.rs`；试跑 worktree `9467184d` 已安全回收。 |
| 2.1 合入方案 B 试跑两项成果 | **主 Agent 精准挑拣合回**：从 `E:\Projects\AliasAgent-Work\AliasAgent` 合回 `063388a4` 的 5 个文件（`rust/core-host/src/bin/aliasagent.rs`、`usage.txt`、`tests.rs`、`rust/core-host/src/external_guide.rs`、`scripts/install_windows_release.ps1`）与 `7b8f8310` 的 `Docs/user-guide/workflow-onboarding.md`；明确未合入 `Docs/trial-plan-parallel-workflow.md`，并删除了 `Docs/user-guide/workflow-onboarding.md` 原第 179 行指向 `../trial-plan-parallel-workflow.md` 的断链条目（核验残留断链数 = 0）。 | 5 个修改文件 + 1 个新增指南文件全部落盘。 |

## 2. 离线门禁与全量单测实测记录

1. **Rust 全量单测（`-D warnings`）**：
   - 命令：`RUSTFLAGS='-D warnings' cargo test --locked --manifest-path rust/core-host/Cargo.toml -- --test-threads=1`
   - 结果：**0 失败、0 警告**
     - `aliasagent` CLI：`48 passed; 0 failed`（含 `daily_shutdown_guard_decision_and_switch_stripping`、`daily_shutdown_call_is_rejected_before_stdin_or_connection`、`usage_documents_daily_shutdown_guard_and_switch`、`external_guide_forbids_external_agent_shutdown_for_all_profiles`）
     - `aliasagent-core` Core：`654 passed; 0 failed; 34 ignored`（含 `work_owner_claim_then_publish_same_turn_allows_open_work_and_blocks_claim`、`dispatch_wrong_publish_does_not_block_an_owned_execution`、`public_read_allows_same_parent_readonly_reviewer_and_blocks_cross_parent_caller_or_revoked`）
     - `task_cli` 集成测试：`1 passed; 0 failed`
2. **规格、回归手册与原生源码门禁**：
   - `openspec validate fix-coordinator-handoff-and-daily-shutdown-guard --strict` → `Change 'fix-coordinator-handoff-and-daily-shutdown-guard' is valid`
   - `python scripts/sync_regression_cases.py` + `python scripts/sync_regression_cases.py --check` → 同步 4 份回归用例文档（`cases/agent-management-cli.md`、`cases/coordinator-group-workspace-workflow.md`、`cases/group-task-authorization.md`、`specs.md`），合计 `3087` 条用例，`--check` 退出码 `0`
   - `python scripts/check_native_sources.py` → `Native source check passed (4919 project files).`
3. **Android / Web 影响说明**：
   - 本次变更仅涉及 Rust Core（`chat/work.rs`、`chat/work/surface.rs`、`chat/cross.rs`、`chat/tests.rs`、`chat/model.rs`）、Rust CLI（`bin/aliasagent*`、`external_guide.rs`）、Windows 发布安装脚本（`scripts/install_windows_release.ps1`）与用户指南（`Docs/user-guide/workflow-onboarding.md`），**零改动 `web/`、`android/` 及移动端 RPC 脱敏/只读边界**；因此无需拉起 `rustmobile` 做 Android 界面回归（如实记录范围，不冒充已做 Android 实测）。

## 3. 唯一开发版（`16706`）真实用户路径实窗验收证据

- **原地构建**：`.\run.bat -BuildOnly` 退出码 `0`（产物 `E:\Projects\AliasAgent\shell\dist\AliasAgent.Desktop.exe` + `E:\Projects\AliasAgent\rust\core-host\target\debug\aliasagent-core.exe` + `aliasagent.exe`）。
- **日常正式版 CLI 关停保护实测（零触碰 `16705`）**：
  - 执行 `E:\Projects\AliasAgent\rust\core-host\target\debug\aliasagent.exe --profile daily call core.shutdown --empty`
  - 结果：`GUARD_RC=2`，`PORT_16705_BEFORE=1`、`PORT_16705_AFTER=1`，stderr 返回 `{"error":"日常正式版（daily）仅允许人类用户通过桌面窗口或托盘关闭；外部 Agent 不得关闭或重启运行中的 AliasAgent。发布升级确需停服时，请显式追加 --allow-daily-shutdown。","kind":"input"}`。
- **实窗监控与进程核验**：
  - 通过 `scripts/desktop_alerts.ps1` `Invoke-MonitoredDesktop` 启动唯一开发版 `AliasAgent.Desktop.exe --profile dev`（`DEV_DESKTOP_PID=53160`），`core.ping` 核验 `profile=dev`、`dataRoot=C:\Users\76956\.aliasagent-dev`、`pid=52500`、`CORE_EXE=E:\Projects\AliasAgent\rust\core-host\target\debug\aliasagent-core.exe`。
  - 全程 `desktop.alert == 0`，礼停退出码 `0`，最终 `PORT_16705=1`（日常正式版全程零触碰）、`PORT_16706=0`。
- **真实统筹群全链路原件定位（永久保留于 `%USERPROFILE%\.aliasagent-dev`）**：
  - 统筹群：`验收·Issue2与3统筹交接实测`（`groupId=553e2cab-161d-414b-931d-300368addc66`，工作区 `E:\Projects\aliasagent-g1b-accept-repo`，`--allow-worktree-children`）
  - 成员：`统筹群主`（`99dd8ae1-237f-407a-be46-4d387fc69edf`，`统筹群主·Codex-High`，`coordinator-owner`）、`审查员`（`55328f1a-e092-4572-a4b7-42de006105a7`，`统筹协作·Max`，`coordinator-reviewer`）
  - 委托回执：`clientRequestId=accept-issue23-run-01`，`requestId=b00ffc74-092e-4843-bce0-a3c76b63acd8`，`clientSendId=b5d826db-a40d-45c2-a0ee-b84f7e833293`，`status=completed`，耗时 2m50s，两项工单 `W824c17be-d626-4ebe-92ed-2536cb27c998`（W1）与 `W50ad62e7-e065-43c8-8d26-edfbf6e7291d`（W2）均最终 `done`。
  - **Issue #2 原件核验（`message.query` `privateMemberId=99dd8ae1-237f-407a-be46-4d387fc69edf`）**：
    - `seq=10400` 同一执行步内依次调用：
      1. `group_work(action="claim", id="W824c17be-d626-4ebe-92ed-2536cb27c998")` → `status=done`，`state=active`
      2. `group_create_child(workspaceMode="git_worktree", branch="aliasagent/accept-issue23", ownerKind="external")` → 创建子群 `122391f4-5408-48b7-bc1e-849829568eb7`
      3. `group_external_send(groupId="122391f4-5408-48b7-bc1e-849829568eb7", ...)` → 返回 `requestId=b213613b-e5d0-4f7c-9a3b-cb50d6647293`
      4. `group_external_read(groupId="122391f4-5408-48b7-bc1e-849829568eb7", requestId="b213613b-e5d0-4f7c-9a3b-cb50d6647293", waitMs=30000)` → 读回编码员交付 `seq=10398`
      5. `group_work(action="publish", task={inviteMember:"审查员", ...})` → `status=done`，**直接创建 `W50ad62e7-e065-43c8-8d26-edfbf6e7291d`（`state=open`），零 `work_turn_conflict`**。
  - **Issue #3 原件核验（`message.query` `privateMemberId=55328f1a-e092-4572-a4b7-42de006105a7`）**：
    - `seq=10405` 审查员调用 `group_external_read(groupId="122391f4-5408-48b7-bc1e-849829568eb7", requestId="b213613b-e5d0-4f7c-9a3b-cb50d6647293")` → `status=done`（零 `invalid_reference`），返回 `source="external_public_data"`、`requestId="b213613b-e5d0-4f7c-9a3b-cb50d6647293"`、`status="completed"`、`work=[]`（`workCount=0`，未越权暴露工单管理权）、`messages=[seq 10398]`。
    - 同 `seq=10405` 调用 `group_workspace_status(groupId="122391f4-5408-48b7-bc1e-849829568eb7")` → 返回 `ahead=1, behind=0, dirty=false, branchDiffStat="notes_issue23.txt | 1 +\n 1 file changed, 1 insertion(+)"`。
    - `group.view(groupId=553e2cab..., memberId=55328f1a...)` 持久化快照 `attemptId=a93dc2a8-1eab-4ad2-895e-93beb650a5a1` 可回溯。
  - **合并与回收实证**：
    - 统筹群主在 `seq=10417` 依次 `group_external_decide(complete)`、`group_workspace_merge`、`group_workspace_reclaim(deleteBranch=true)` 并结单 W2、W1。
    - `E:\Projects\aliasagent-g1b-accept-repo` `main` 合并提交 `46e29d8eb98308b049876e7fe5b1a665297f0499`（父提交 `a041c3c` + 子群提交 `9fd3c2355e05b3a44e9e9c14d23b29ce6008c185`），`notes_issue23.txt` 内容精确为 `verified issue 2 and issue 3`，`git worktree list` 仅余主仓。
- **非交互只读桌面截图**：
  - 路径：`E:\Projects\AliasAgent\build\history-review\fix-issue2-3-dev-accept.png`（Win32 `PrintWindow` 只读采集，`2062x1246`，`183,546` 字节，唯一开发版窗口 `AliasAgent 开发版` `HWND=290525692`），已视觉核验群聊列表、子群 `Issue 2 与 3 验收文件提交（委托 · 已完成）`、审查员 `PASS` 报告与统筹群主终结汇总。

## 4. 独立只读后审结论

- **后审子 Agent**：`Coordinator Fix Independent Post-Reviewer`（`434fbd37-b63c-452d-bed3-45991c2cae5e`，未参与代码实施）
- **审查结论**：**`VERDICT: PASS`**（零 Blocking / Major 缺陷）
- **独立复核要点**：
  - 核对全部代码改动（`work.rs`、`work/surface.rs`、`tests.rs`、`model.rs`、`cross.rs`、`aliasagent.rs`、`usage.txt`、`aliasagent/tests.rs`、`external_guide.rs`、`install_windows_release.ps1`、`workflow-onboarding.md`），确认零涉及 `web/`、`android/` 与移动端脱敏边界；
  - 独立以 SQLite 只读模式（`mode=ro`）核验 `%USERPROFILE%\.aliasagent-dev\aliasagent.db`：`work_events` 确认 `99dd8ae1...` 在同一 `turn_key = ["b5d826db-a40d-45c2-a0ee-b84f7e833293","39d4d5ed-b4c4-40d2-8a86-9ef657f50a91-2"]` 内连续完成 `claim` 与 `publish`；`seq=10405` 确认审查员 `group_external_read(requestId="b213613b...")` 成功返回 `status="completed"`, `work=[]`, `messages=[seq 10398]`；
  - 实测已编 `aliasagent.exe --profile daily call core.shutdown --empty` 与省略 `--profile` 均直接返回退出码 `2`；
  - 独立视觉复核 `build/history-review/fix-issue2-3-dev-accept.png` 与合并仓 `E:\Projects\aliasagent-g1b-accept-repo`（`46e29d8`）一致。
