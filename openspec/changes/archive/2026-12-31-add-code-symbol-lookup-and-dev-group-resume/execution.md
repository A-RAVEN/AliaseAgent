# 实施与验收记录 — `add-code-symbol-lookup-and-dev-group-resume`

- **日期**：2026-12-31
- **独立前审**：`86f59d2e`（`REVISE_REQUIRED` → 已逐项修订全部 4 项阻断与 2 项收口项）
- **实现归属**：主 Agent 直接实施（聚焦纯 Rust 两模块 `symbols.rs` 与 `dev_group.rs` 扩展，零 C++ ABI 改动、零新增 Cargo 依赖、零 UI 控件变更）。

## 1. 离线工程回归与静态门禁

- `RUSTFLAGS=-D warnings cargo test --manifest-path rust/Cargo.toml --workspace`（0 警告全绿）：
  - `aliasagent` CLI：**38 passed / 0 failed**（含 `dev_group_resume_argument_parsing_and_help_sync`、`dev_group_resume_guards_running_background_restart_and_terminal_states`、`dev_group_resume_dry_run_and_delegation_flow`）
  - `aliasagent-core`：**642 passed / 0 failed**（含 `symbols::tests` 3 项 + `find_symbol_integrates_with_proof_automatic_parallel_and_presets`）
  - `task_cli`：**1 passed**；音频/音乐 5 crate：**14 passed**
- `python scripts/check_native_sources.py`：**4,868 project files passed**
- `python scripts/sync_regression_cases.py --check`：**3,028 / 24 / 3,049 passed**（已同步登记 `Docs/Regression/tools.md` `TF-14` 与 `Docs/Regression/core.md` `CORE-S-01`）
- `openspec validate add-code-symbol-lookup-and-dev-group-resume --strict`：**valid**

## 2. 唯一开发版真实路径与实窗验收

- **实例与数据根**：唯一开发版 `E:\Projects\AliasAgent\shell\dist\AliasAgent.Desktop.exe --profile dev` + `%USERPROFILE%\.aliasagent-dev`（端口 `16706`），全程实时读取 stderr，**`desktop.alert = 0`**，礼停 `core.shutdown` 后 `desktopExit = 0`、端口 `16706` 监听清零，未触碰日常正式版。
- **原群与身份定位**（原群原样保留不删除）：
  - 群名：`阶段S·符号定位与续跑实测`
  - `groupId`：`cd179266-bb1f-43fb-89f1-556a4e8233f2`
  - `ownerMemberId`：`26b4d445-8606-47fc-b738-fb33ee722610`（模板 `StageS-SymbolAccept`，`magpie` / `deepseek/deepseek-flash`，套用 `dev-owner` 预设，实证 `appliedPresets[0].toolsSubset` 含 `find_symbol`）
  - `callerId`：`92476551-7d34-473d-af25-a3423fda9f28`
- **场景 A（真实模型调用 `find_symbol` 双模式）**：
  - `template.list` 实证 `file-read` 工具组及 `dev-owner` / `dev-coder` / `dev-reviewer` 预设均包含 `find_symbol`。
  - 真实模型 `deepseek/deepseek-flash` 实际调用两次 `find_symbol`（经 `message.query(privateMemberId=26b4d445-8606-47fc-b738-fb33ee722610)` 与 `group.view` / `context.history` 核实）：
    1. `call_00_p59pqQJB9QGxzyRbDe3X2983`：`{"kind":"fn","path":"rust/core-host/src/native/chat","query":"resolve_output"}` → `done`，命中 `model.rs:228 [fn] resolve_output`；
    2. `call_01_Bkafvqz1QXIixey6zbG12888`：`{"path":"rust/core-host/src/native/tools/symbols.rs"}` → `done`，返回 `DEFAULT_MAX_RESULTS`（11）、`HARD_MAX_RESULTS`（12）、`MAX_FILE_BYTES`（13）等单文件符号大纲。
  - 公开回复 `seq=10197` 准确报告上述定义路径与行号并含 `STAGE-S-SYMBOL-OK`；同窗只读截图 `build/history-review/stage-s-find-symbol-accept.png`（`219,983` 字节）。
- **场景 B（`dev-group resume` 空闲幂等、`--dry-run` 与真实续跑）**：
  - B1（已结单空闲群）：`aliasagent --profile dev dev-group resume --group cd179266-bb1f-43fb-89f1-556a4e8233f2 --caller-id 92476551-7d34-473d-af25-a3423fda9f28` → 退出码 `0`，`resumed=false, reason="nothing_to_resume"`，公开消息数维持 `2`（零写入）。
  - B2（`--dry-run`，不传 `--caller-id`）：`aliasagent --profile dev dev-group resume --group cd179266-bb1f-43fb-89f1-556a4e8233f2 --note "..." --dry-run` → 退出码 `0`，`dryRun=true, resumed=false`，公开消息数维持 `2`（零写入）。
  - B3（真实续跑委托）：`requestId=f8e78541-0f5c-4ca6-ae5f-420d3f1451dc`、`clientSendId=c13a5018-bcdd-4b30-b9bc-434954f985c1` → 退出码 `0`，`resumed=true`，公开回复 `seq=10200` 含 `STAGE-S-RESUME-OK`，`group.view`（`messages=8`）核实无误；同窗只读截图 `build/history-review/stage-s-resume-accept.png`（`255,405` 字节）。
- **覆盖边界说明**：运行中/`backgroundJobs`、全量 `works[]` `restartBlocked`/`hasUnknownOperation`、`pendingDirectOperations` 与 5 终态过滤守门由离线单测 `dev_group_resume_guards_running_background_restart_and_terminal_states` 确定性覆盖，不在开发版人为造重启故障。
