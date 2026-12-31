## 1. Windows `--auto-start-background` Job Object 脱管修复

- [x] 1.1 在 `rust/core-host/src/bin/aliasagent/dev_group.rs` 重构 `spawn_detached_desktop`，抽出可测 helper `spawn_windows_process(exe, args, on_breakaway_fallback)`：优先携带 `CREATE_BREAKAWAY_FROM_JOB | CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW | DETACHED_PROCESS` 调用 `CreateProcessW`；失败时立即捕获 `last_os_error()`，若为 `ERROR_ACCESS_DENIED` 则使用全新克隆的 `cmd_wide` 缓冲与清零 `PROCESS_INFORMATION` 自动回退为不含 `CREATE_BREAKAWAY_FROM_JOB` 的调用，并触发回调向 stderr 输出一行明确提示

## 2. 未结单工单退出码 `7` 守卫与外部执行器 `rolePreset` 如实诊断

- [x] 2.1 在 `rust/core-host/src/bin/aliasagent/dev_group.rs` 扩展 `wait_for_delegation_with` 与 `run_resume_with`：① 当 `status == "completed"` 且 `delivery.works` 存在非终态工单（非 `done`/`cancelled`/`withdrawn`/`rejected`/`failed`）时，保持 `status: "completed"` 并写入 `incompleteWorks: true`、`unfinishedWorks`、`hint`，返回退出码 **`7`**；② `run_resume_with` 在 `wait_for_delegation_with` 返回 `0` 且原 `pending_works` 非空时追加一次只读 `group.work.list` 复核原待续工单 ID，若仍未结单同样写入 `incompleteWorks: true`/`unfinishedWorks`/`hint` 并返回退出码 `7`；③ 由上层 `run_delegate_wait`/`run_wait`/`run_resume` 在退出码为 `7` 时向 stderr 输出一行提示，保持 `wait_for_delegation_with` 无直接 stderr 副作用；无未结单工单时严格保持退出码 `0`
- [x] 2.2 在 `rust/core-host/src/native/store/templates.rs` 收紧 `dev-owner` 角色预设 `systemPrompt`（补充“发布工单后须在同轮明确 @ 对应编码员或审查员接手，不得仅留下未派工的 open 工单就结束本轮”）
- [x] 2.3 在 `rust/core-host/src/bin/aliasagent/dev_group.rs`（`resolve_preset_overrides` / `run_open`）增强外部执行器模板（`providerKind` 为 `codex` 或 `antigravity`）套用 `rolePreset` 的诊断：严格保留既有 `overrides.toolsSubset` 交集收紧与真实 `omittedTools`，当 `omittedTools` 非空时在 `appliedPresets` 补充 `providerKind` 与可读沙箱桥接补勾 `hint`（并在 stderr 输出一条提示）
- [x] 2.4 同步更新 `rust/core-host/src/bin/aliasagent/usage.txt`、`external_guide.rs`、`Docs/user-guide/external-dev-workflow.md` 与 `Docs/Regression/core.md`（补充退出码 `7`、`dev-group resume` 跨轮复核、`CREATE_BREAKAWAY_FROM_JOB` 脱管与外部执行器沙箱桥接说明）

## 3. 离线单元测试与回归校验

- [x] 3.1 补齐并运行 Rust 6-crate 全量测试（`RUSTFLAGS=-D warnings cargo test --workspace`）：
  - `dev_group` 退出码 `7` 覆盖（`delegate-wait`/`wait` 的 `open`/`active`/`submitted` 返回 `7` + `unfinishedWorks`；全 `done`/空 `works`/无 `delivery` 返回 `0`；`run_resume_with` 跨轮盲区复核：新轮 `delivery.works` 为空但原 `pending_works` 在 `group.work.list` 中仍为 `open` 返回 `7`，全部变为 `done` 返回 `0`）；
  - `dev-group open` 对 `providerKind: "codex"` / `"antigravity"` 缺项模板套 `:dev-owner` 保留真实 `omittedTools` 与只收紧 `toolsSubset` 且附带 `providerKind` 与 `hint`；全齐与 `gateway` 模板回归；
  - 隔离自举子进程真实 Windows Job Object 测试（`std::env::current_exe()` + `CREATE_SUSPENDED` → 绑定临时 `J_test` → `ResumeThread`，严禁绑定 `GetCurrentProcess()`）：① `KILL_ON_JOB_CLOSE | BREAKAWAY_OK` 验证关闭 `J_test` 后子进程退出、孙进程存活且 `!IsProcessInJob(grandchild, J_test)`，随后回收孙进程；② 无 `BREAKAWAY_OK` 验证触发 `ERROR_ACCESS_DENIED` 回退回调且孙进程成功启动、关闭 `J_test` 自动回收
- [x] 3.2 运行 `python scripts/sync_regression_cases.py`、`python scripts/sync_regression_cases.py --check` 与 `python scripts/check_native_sources.py`

## 4. 本机唯一开发版实路径验收

- [x] 4.1 核对开发端口 `16706` 空闲，通过 `scripts/start_development.ps1 -BuildOnly` 原地同步构建唯一开发版 `shell/dist/` 同源核心与 `aliasagent.exe`（严禁副本与切换 `%USERPROFILE%/.aliasagent-dev`，不触碰日常正式版 `16705`）
- [x] 4.2 **真实验收 A（Job Object 脱管存活）**：在同一次命令进程内创建带 `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_BREAKAWAY_OK` 的临时测试 Job，在其隔离辅助子进程内运行新 `aliasagent.exe --profile dev dev-group list --auto-start-background` 拉起唯一开发版后台核心，随后关闭该临时测试 Job 并在同一命令内立即核对唯一开发版桌面壳/核心进程与端口 `16706` 仍存活、`core.ping` 正常，核查 `%USERPROFILE%\.aliasagent-dev\logs\desktop-shell.log` 零 `desktop.alert`
- [x] 4.3 **真实验收 B（Codex 缺项 `:dev-owner` 如实提示 + `dev-group wait`/`resume` 退出码 `7` vs `0`）**：对开发版现有缺项 Codex 模板（如 `Codex·Astra-6.3-High`）验证 `dev-group open` 返回真实 `omittedTools`、`providerKind` 与沙箱桥接 `hint` 且保持只收紧 `toolsSubset`；先只读排查开发版原群历史委托回执可否复用验证，若无合适未结单样本则在开发版隔离测试群用获准真实模型执行可控委托（群主发布 1 条规划 `open` 工单并结束本轮 → 退出码 `7` + `unfinishedWorks`；随后 `dev-group resume` 推进验收结单 → 退出码 `0`），保留全部真实测试会话不删除
- [x] 4.4 礼停本组开发版测试进程并核对端口 `16706` 释放（不触碰日常正式版）

## 5. 独立复审、归档与关闭 GitHub Issue #1

- [x] 5.1 启动未参与实施的独立子 Agent 复审全部源码改动、单测与开发版真实验收证据，修复全部阻断项并获 `PASS`
- [x] 5.2 归档本 change 并同步 `openspec/specs/`、`Docs/RoadMap.md`、`TODO.md`；推送含 `Fixes #1` 的提交至 `origin/master`（自动关闭 Issue #1），并视可用工具通过已连接的 GitHub 插件 `gh` 补充修复与验证摘要评论确认关单
