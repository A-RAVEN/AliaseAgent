# 执行与验收记录：`fix-dev-group-open-work-and-job-breakaway`（GitHub Issue #1）

## 1. 变更范围与实现摘要
- **Windows `--auto-start-background` Job Object 脱管**（[dev_group.rs](../../../rust/core-host/src/bin/aliasagent/dev_group.rs)）：抽出 `spawn_windows_process`，优先以 `CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW | DETACHED_PROCESS | CREATE_BREAKAWAY_FROM_JOB` 调用 `CreateProcessW`；仅当返回 `ERROR_ACCESS_DENIED` 时，使用全新克隆的 UTF-16 `cmd_wide` 与清零 `PROCESS_INFORMATION` 回退不含 `CREATE_BREAKAWAY_FROM_JOB` 的调用，并向 stderr 输出明确警告。
- **未结单工单程序级守卫（退出码 `7`）**（[dev_group.rs](../../../rust/core-host/src/bin/aliasagent/dev_group.rs)、[templates.rs](../../../rust/core-host/src/native/store/templates.rs)）：
  - `wait_for_delegation_with` 在 `status == "completed"` 时扫描 `delivery.works` 非终态工单（非 `done`/`cancelled`/`withdrawn`/`rejected`/`failed`），有未结单则保留 `status: "completed"`、附带 `incompleteWorks: true` / `unfinishedWorks` / `hint` 并返回退出码 `7`；
  - `run_resume_with` 在 `wait_for_delegation_with` 返回 `0` 且原待续 `pending_works` 非空时追加只读 `group.work.list` 复核原工单 ID，堵住跨轮 `delivery.works` 为空的盲区；
  - `run_delegate_wait` / `run_wait` / `run_resume` 在退出码 `7` 时统一向 stderr 输出一行提示；
  - `templates.rs` 的 `dev-owner` 预设 `systemPrompt` 增加一句明确要求“发布工单后须在同轮明确 @ 对应编码员或审查员接手，不得仅留下未派工的 open 工单就结束本轮”。
- **外部执行器缺工具如实诊断**（[dev_group.rs](../../../rust/core-host/src/bin/aliasagent/dev_group.rs)）：保留严格交集 `overrides.toolsSubset` 与真实 `omittedTools`，当 `providerKind` 为 `codex` / `antigravity` 且 `omittedTools` 非空时，在 `appliedPresets` 补充 `providerKind` 与可读沙箱桥接补勾 `hint`（并在 stderr 输出对应提示）。
- **文档与回归手册同步**：[usage.txt](../../../rust/core-host/src/bin/aliasagent/usage.txt)、[external_guide.rs](../../../rust/core-host/src/external_guide.rs)、[external-dev-workflow.md](../../../Docs/user-guide/external-dev-workflow.md)、[core.md](../../../Docs/Regression/core.md)。

## 2. 离线全量测试与静态校验
- `RUSTFLAGS=-D warnings cargo test --locked --manifest-path rust\Cargo.toml --workspace`：**全绿、0 警告**
  - `aliasagent` CLI：**41/41 passed**（含 `dev_group_incomplete_works_returns_exit_7_for_wait_and_resume_cross_round`、`dev_group_open_external_preset_omitted_tools_keeps_narrowing_and_adds_bridge_hint`、`windows_spawn_breakaway_survives_job_close_and_falls_back_when_denied` 隔离自举子进程真实 Windows Job Object 测试）
  - `aliasagent-core`：**642/642 passed**
  - `task_cli`：**1/1 passed**；音频/音乐 5 crate：**14/14 passed**
- `python scripts/sync_regression_cases.py --check`：通过（`3039 + 36 = 3071`）
- `python scripts/check_native_sources.py`：通过（`4882 files`）

## 3. 本机唯一开发版实路径验收（数据根 `%USERPROFILE%\.aliasagent-dev`，端口 `16706`）
- **4.1 原地构建**：确认 `PORT_16706=0`，执行 `cargo build --locked --bin aliasagent --bin aliasagent-core` 与 `scripts/start_development.ps1 -BuildOnly`，原地更新 `shell/dist/AliasAgent.Desktop.exe` 与配套核心/CLI。
- **4.2 真实验收 A（Windows Job Object 脱管存活）**：
  - 在带 `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_BREAKAWAY_OK` 的真实 Windows Job Object 内运行新 `aliasagent.exe --profile dev dev-group list --auto-start-background`（`CLI_IN_JOB_EXIT=0`），关闭该父 Job 后立即在同进程核验：`SURVIVED_AFTER_JOB_CLOSE=true CORE_PID=56780 PROFILE=dev OK=True`，端口 `16706` 持续监听且 `desktop-shell.log` 新增 `desktop.alert = 0`。
- **4.3 真实验收 B（外部执行器预设提示 + 未结单退出码 `7` → `resume` 退出码 `0`）**：
  - **Codex 缺项预设提示**：实测群 `cc33fc9e-87c1-420f-b869-69a642190c15`（`Issue1验收·Codex预设提示`，模板 `Codex·Astra-6.3-High`），`dev-group open` 在 stderr 输出沙箱桥接提示并列出真实缺项 `find_symbol、job_output、job_list、job_kill`；`group.list` 持久化核实 `overrides.toolsSubset = ["read_file","list_dir","get_current_time","glob_file","grep_file","run_command","read_spill"]`（严格不含 `write_file`/`edit_file`）及新版 `dev-owner` `systemPromptAppend`。
  - **未结单工单退出码 `7` 与 `dev-group resume` 结单退出码 `0`**：实测群 `04c4971d-ce16-4d2f-bc5d-911c769fc161`（`Issue1验收·未结单退出码7与续跑`，真实网关模型 `general`）：
    - 首轮 `dev-group delegate-wait`（`requestId=540455e6-1a17-48a6-a33f-a31b4468c702`, `triggerSeq=10201`）由群主发布 `W2dcb59a1-05d8-4716-8ec3-c94b2b6a42bc`（`state="open"`）后结束，CLI 返回 **`DELEGATE_WAIT_EXIT=7`**、`incompleteWorks: true`、`unfinishedWorks: [{id:"W2dcb59a1-...", state:"open"}]` 与一行 stderr 提示；
    - 随后 `dev-group resume`（`requestId=808c9e1e-073b-46a1-9a76-ca880c154bb0`, `triggerSeq=10208`）由群主撤回结单并公开回复 `ISSUE1-RESUME-CLOSED`（`seq=10211`），经跨轮 `group.work.list` 复核无未结单后返回 **`RESUME_EXIT=0`**。
- **4.4 收尾与隔离**：`core.shutdown` 礼停后核实 `PORT_16706_AFTER=0`、`PORT_16705_DAILY=1`（未触碰日常正式版）、`NEW_DESKTOP_ALERTS=0`；全部真实测试会话保留在 `%USERPROFILE%\.aliasagent-dev` 未删除。
