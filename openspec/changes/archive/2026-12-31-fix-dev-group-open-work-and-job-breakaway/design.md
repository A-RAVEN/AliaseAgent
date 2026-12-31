## Context

GitHub [Issue #1](https://github.com/A-RAVEN/AliaseAgent/issues/1) 来自外部 Agent 在 Windows 11 真实使用 `aliasagent 1.8.9 dev-group` 的一线反馈，经逐行核实源码与主规格，对应三处明确问题：
1. `rust/core-host/src/bin/aliasagent/dev_group.rs:795-808`（`spawn_detached_desktop`）调用 `CreateProcessW` 仅传 `CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW | DETACHED_PROCESS`，缺少 `CREATE_BREAKAWAY_FROM_JOB`，导致命令 runner（带 `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`）在 `delegate-wait` 超时退出（exit `5`）时一并终结后台拉起的桌面壳与核心。
2. `rust/core-host/src/bin/aliasagent/dev_group.rs:1203-1417, 2193-2209`（`delegation_exit_code` / `wait_for_delegation_with` / `run_resume_with`）仅根据 `delegations.status == "completed"` 返回退出码 `0`，忽略 `latest["delivery"]["works"]` 里仍处于 `open` / `active` / `submitted` 等非终态的工单；且跨轮 `dev-group resume` 复用旧 `open` 工单（其 `request_id` 属于旧轮）时，若新轮无人认领（无新 `work_grants.scope`），新轮 `delivery.works` 为空，仅查 `delivery.works` 会漏报。
3. **群聊外部执行器真实沙箱机制（已核源码）**：Codex 群聊（`external/app_server.rs:575-580`、`external.rs:223-227`）与 Antigravity 群聊（`external/acp_group.rs:33-40`）显式禁用原生 shell/exec 并运行在只读无网沙箱，所有文件读写与命令完全依赖 `store::resolved_tools ∩ overrides.toolsSubset` 经 AliasAgent MCP 工具桥提供；阶段 P1 已将新建 `@local/codex` / `@local/antigravity` 模板的 `recommendedTools` 对齐为 25 项 `DEFAULTS`，但不静默修改旧模板。因此旧版 Codex 模板套 `:dev-owner` 报 `omittedTools` **是真实缺权**，绝不可置空或跳过 `toolsSubset`，而应保留真实 `omittedTools` 并附带清晰可执行的沙箱桥接修复提示。

## Goals / Non-Goals

**Goals:**
- Windows `--auto-start-background` 默认以 `CREATE_BREAKAWAY_FROM_JOB` 脱管拉起桌面壳，允许父 Job Object 关闭后核心持续存活；遇 `ERROR_ACCESS_DENIED` 时用全新克隆命令缓冲平滑回退并在 stderr 明确提示。
- `dev-group delegate-wait` / `wait` / `resume` 在核心 `status == "completed"` 但仍有未结单工单时，统一通过独立退出码 `7` 与 `incompleteWorks` / `unfinishedWorks` / `hint` 明确告知调用方（其中 `resume` 追加只读 `group.work.list` 复核原 `pending_works` 防跨轮盲区），零静默误判、零误杀纯问答与已结单委托。
- `dev-group open` 对外部执行器模板（`codex` / `antigravity`）套用 `rolePreset` 出现 `omittedTools` 时，如实保留 `toolsSubset` 与 `omittedTools` 并附加 `providerKind` 与可读修复 `hint`（含 stderr 提示），帮助调用方立即理解并补勾旧模板工具。
- 在 `store/templates.rs` 收紧 `dev-owner` 预设提示词一句，减少首轮空留 `open` 工单的浪费。

**Non-Goals:**
- 不修改核心 `delegations.status` 终态机定义（`completed` 仍如实反映群链收尾，不伪造核心状态）。
- 不置空或伪造 `omittedTools`，不跳过 `overrides.toolsSubset`（严守“只收紧不越权”与群聊只读沙箱安全边界），不静默改写既有已保存模板。
- 不修改桌面壳 `JobObject.cs`（壳启动子核心仍独立受壳的 Job 管理，与 CLI 脱管互不冲突）。
- 不引入 Windows 提权或绕过父 Job Object 权限边界的 hack。

## Decisions

### 1. Windows `spawn_detached_desktop` 优先 `CREATE_BREAKAWAY_FROM_JOB` 并带 `ERROR_ACCESS_DENIED` 安全回退
- **实现**：
  - 在 `rust/core-host/src/bin/aliasagent/dev_group.rs` 中（`Cargo.toml` 已启用 `Win32_System_Threading` 与 `Win32_Foundation`）：
    - 定义 `BASE_FLAGS = CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW | DETACHED_PROCESS`。
    - 抽出可测的内部 helper `spawn_windows_process(exe: &Path, launch_args: &[OsString], on_breakaway_fallback: impl FnOnce()) -> Result<u32>`（返回子进程 PID 并在上层关闭句柄）。
    - 构造不可变 UTF-16 `app_wide` 与模板 `cmd_template`，**每次调用 `CreateProcessW` 都传入全新克隆的 `mut cmd_wide` 与全新清零的 `PROCESS_INFORMATION`**（避免 Win32 原地修改 `lpCommandLine` 污染重试缓冲）。
    - 首次调用 `CreateProcessW(..., BASE_FLAGS | CREATE_BREAKAWAY_FROM_JOB, ...)`；若返回 `0`，立即读取 `let err = std::io::Error::last_os_error();`。
    - 若 `err.raw_os_error() == Some(ERROR_ACCESS_DENIED as i32)`：使用全新 `cmd_template.clone()` 与清零 `pi` 重试 `CreateProcessW(..., BASE_FLAGS, ...)`；重试成功后触发 `on_breakaway_fallback()`，由上层向 `stderr` 打印一行清晰提示：
      `提示：当前父环境禁止子进程脱离作业控制（Job Object），已回退常规后台启动；若本命令提前退出，后台核心可能随之终止，建议先独立启动桌面端。`

### 2. `dev-group delegate-wait` / `wait` / `resume` 未结单工单程序级守卫（退出码 `7`）
- **终态判定集合**：复用 `dev_group.rs` 既有的 5 个终态常量 `TERMINAL_WORK_STATES = ["done", "cancelled", "withdrawn", "rejected", "failed"]`。任何不在该集合中的工单状态（如 `open`、`proposed`、`active`、`submitted`、`stopping`）均视为未结单。
- **`wait_for_delegation_with` 检查（覆盖 `delegate-wait` / `wait` / `resume` 的本轮工单）**：
  - 当 `code == 0`（即 `latest["status"] == "completed"`）时，扫描 `latest["delivery"]["works"]` 提取未结单数组 `unfinished_works`。
  - 若 `!unfinished_works.is_empty()`：保持 `out["status"] = "completed"` 不变，写入 `out["incompleteWorks"] = json!(true)`、`out["unfinishedWorks"] = json!(unfinished_works)`、`out["hint"] = json!("本轮委托已收尾，但仍有未结单工单，请通过 dev-group resume 或后续 delegate-wait 明确要求群主派工并验收结单")`，返回 `(7, out)`。
  - **解耦 stderr 副作用**：`wait_for_delegation_with` 本身不直接写 stderr；统一由上层 `run_delegate_wait` / `run_wait` / `run_resume` 在收到退出码 `7` 时打印一行简洁 stderr 提示（便于单测纯净验证 JSON 与退出码）。
  - **范围边界说明**：`delegate-wait` 与 `wait` 走受限参与者通道，其 `delivery.works` 仅包含本轮 `requestId` 发布或通过 `work_grants.scope` 关联的工单，不影响历史无关工单，也不影响无工单的纯问答委托。
- **`run_resume_with` 跨轮盲区补全**：
  - `run_resume_with` 本身持有管理 RPC 通道及本轮待续的原 `pending_works` ID 列表。
  - 当 `wait_for_delegation_with` 返回 `(0, mut out)` 且原 `pending_works` 非空时，追加一次只读 `group.work.list` 查询，筛选所有 ID 属于原 `pending_works` 且当前仍为非终态的工单；若非空，则同样写入 `out["incompleteWorks"] = json!(true)`、`out["unfinishedWorks"]` 与 `out["hint"]`，返回 `(7, out)`（并由上层输出 stderr 提示），彻底消除“续跑后群主仍未派活却静默退出 `0`”的跨轮盲区。
- **配套群主提示词增强**：在 `rust/core-host/src/native/store/templates.rs` 的 `dev-owner` `systemPrompt` 末尾追加一句：`发布工单后须在同轮明确 @ 对应编码员或审查员接手，不得仅留下未派工的 open 工单就结束本轮。`

### 3. `dev-group open` 外部执行器模板 `omittedTools` 如实透明提示
- 在 `rust/core-host/src/bin/aliasagent/dev_group.rs`（`resolve_preset_overrides` / `AppliedPreset`）：
  - 读取 `template["providerKind"]`（默认为 `"gateway"`），完全保留既有 `tools_subset = preset_tools ∩ template_tools` 与 `omitted_tools = preset_tools \ template_tools` 及 `overrides.toolsSubset` 语义不变。
  - 当 `matches!(provider_kind, "codex" | "antigravity")` 且 `!omitted_tools.is_empty()` 时：
    - 在 `appliedPresets` 对应项附带 `"providerKind": provider_kind` 与 `"hint": "群聊中外部执行器运行于只读沙箱且禁用原生命令，所有读写/命令依赖模板勾选的 AliasAgent 工具桥；当前模板缺少以上预设工具，如为旧模板请通过模板编辑或 template.save 补勾（新建推荐模板默认已含全部基础工具）。"`；
    - 在 `run_open` 成功后通过 stderr 回调输出一条简洁中文提示，避免调用方误解。
  - 既有网关模板与无缺项模板的 JSON 结构保持完全向后兼容。

## Risks / Trade-offs

- **[Risk] 既有外部脚本只判断 `exit == 0` 时，遇到“群主漏派工留 `open` 工单”从静默 `0` 改为 `7`** → Mitigation：这正是 Issue #1 要求消除的假阳性；纯问答（无工单）和全部工单已终态（`done`/`cancelled`/`withdrawn`/`rejected`/`failed`）严格保持 `exit == 0`。
- **[Risk] 某些沙箱/CI 环境的父 Job Object 严格禁用 `BREAKAWAY_OK`** → Mitigation：捕获 `ERROR_ACCESS_DENIED` 后用全新 `cmd_wide` 自动回退常规启动并向 `stderr` 输出一条明确提示，不阻断启动。
- **[Risk] 在 `cargo test` 进程自身调用 `AssignProcessToJobObject` 会杀掉整个测试进程或污染其他测试** → Mitigation：Windows Job Object 单测必须通过 `std::env::current_exe()` 以 `CREATE_SUSPENDED` 拉起**隔离的子测试进程**，将其绑入临时测试 Job `J_test` 后 `ResumeThread`，由子进程调用被测 `spawn_windows_process` 拉起短驻孙进程并返回孙 PID 与 fallback 标志；父测试关闭 `J_test` 后验证子死孙活且 `!IsProcessInJob(grandchild, J_test)`，随后显式 `TerminateProcess` 清理孙进程（严禁把 `GetCurrentProcess()` 加入测试 Job）。

## Verification Strategy

- **离线单测（`RUSTFLAGS=-D warnings cargo test --workspace`）**：
  - `dev_group` 退出码 `7` 覆盖：`delegate-wait`/`wait` 在 `completed` + `open`/`active`/`submitted` 时退 `7` 且含 `incompleteWorks`/`unfinishedWorks`/`hint`；全 `done`/空 `works`/无 `delivery` 退 `0`；`run_resume_with` 跨轮盲区测试（`wait_for_delegation_with` 收到空 `delivery.works` 返回 `0`，但 `group.work.list` 显示原 `pending_works` 仍为 `open` ⇒ 退 `7`；全部变为 `done` ⇒ 退 `0`）。
  - `dev-group open` 外部执行器 `omittedTools` 提示测试：`providerKind: "codex"` 缺 `read_file`/`find_symbol` 时保留真实 `omittedTools` 与只收紧 `toolsSubset`，附带 `providerKind` 与 `hint`；全齐时无 `hint`、`omittedTools == []`；普通 `gateway` 模板原行为不变。
  - **隔离自举子进程 Windows Job Object 真实 API 测试**：① `KILL_ON_JOB_CLOSE | BREAKAWAY_OK` 场景验证关闭 `J_test` 后子进程已死、孙进程存活且 `!IsProcessInJob(grandchild, J_test)`，随后清理孙进程；② 仅 `KILL_ON_JOB_CLOSE`（无 `BREAKAWAY_OK`）场景验证触发 `ERROR_ACCESS_DENIED` 回退回调且孙进程成功启动，关闭 `J_test` 自动回收。
- **本机唯一开发版实路径验收**：
  1. 核对开发端口 `16706` 空闲，通过 `scripts/start_development.ps1 -BuildOnly`（同步原地更新 `shell/dist/` 同源开发版核心与 `aliasagent.exe`，不建副本、不切 `%USERPROFILE%\.aliasagent-dev`）。
  2. **真实验收 A（Job Object 脱管存活）**：在**同一命令进程内**创建带 `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_BREAKAWAY_OK` 的临时测试 Job，在其隔离辅助子进程内执行新 `aliasagent.exe --profile dev dev-group list --auto-start-background` 拉起唯一开发版后台核心，随后关闭该临时测试 Job，**紧接在同命令内**核对唯一开发版桌面壳/核心进程与端口 `16706` 仍存活、`core.ping` 正常，并核查 `%USERPROFILE%\.aliasagent-dev\logs\desktop-shell.log` 零 `desktop.alert`。
  3. **真实验收 B（Codex 模板 `:dev-owner` 如实提示 + `dev-group wait`/`resume` 退出码 `7` vs `0`）**：
     - 对开发版现有缺项 Codex 模板（如 `Codex·Astra-6.3-High` 缺 `find_symbol`/`job_*`）验证 `dev-group open`（或受控群创建）返回真实 `omittedTools`、`providerKind: "codex"`、沙箱桥接 `hint` 与只收紧 `toolsSubset`；
     - 先只读排查开发版既有历史委托回执是否有可直接复用验证的 `open`/`done` 样本；若无未结单真实样本，则在开发版隔离测试群用获准真实模型执行可控委托（群主发布 1 条规划 `open` 工单并结束本轮 → `delegate-wait` 退 `7` 含 `unfinishedWorks`；随后 `dev-group resume` 推进验收结单 → 退 `0`），保留全部真实测试会话不删除。
  4. 礼停本组开发版进程并核对 `16706` 释放（绝不触碰日常正式版 `16705`）。
- **限制说明**：不涉及 Web/Android UI 改动（无需额外实体手机）。
