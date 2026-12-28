# 执行与验收记录：`remove-cli-mcp-server-and-add-unattended-cli-skill`（阶段 M）

## 1. AliasAgent 委派核对表（按 `unattended-long-task` 门禁）

> **实测核对**：本变更全部改动类任务（Tasks `1.1–1.3` 与 `2.1–2.2`，共 5/5 = **100%**）均经纯 CLI `aliasagent dev-group`（套用 `dev-owner` / `dev-coder` / `dev-reviewer` 预设 + 已获准网关模型 `magpie` / `deepseek/deepseek-flash`）交由 AliasAgent 开发群完成编码与群内只读审查，外部主 Agent 未直接手写任何业务代码、Skill 或文档改动。

| 任务项 | `tasks.md` 标注归属 | 原群 ID（唯一开发版） | 委托 `clientRequestId` / 服务端 `requestId` | 正式工单 ID 与状态 | 实际执行者 | 若跳过委派的具体原因 |
|---|---|---|---|---|---|---|
| `1.1` | `[AliasAgent 开发群]` | `40ffb576-89a6-4145-88ef-7a9ea3e5c880` | `stage-m-batch1-20261228` / `5d1e997f-8a98-4141-8d25-5108ebfcb175` | `W10d34fd7`（编码 `done`）+ `W6675aa23`（审查 `done`） | AliasAgent 开发群 | 未跳过 |
| `1.2` | `[AliasAgent 开发群]` | `40ffb576-89a6-4145-88ef-7a9ea3e5c880` | `stage-m-batch1-20261228` / `5d1e997f-8a98-4141-8d25-5108ebfcb175` | `W10d34fd7`（编码 `done`）+ `W6675aa23`（审查 `done`） | AliasAgent 开发群 | 未跳过 |
| `1.3` | `[AliasAgent 开发群]` | `40ffb576-89a6-4145-88ef-7a9ea3e5c880` | `stage-m-batch1-20261228` / `5d1e997f-8a98-4141-8d25-5108ebfcb175` | `W10d34fd7`（编码 `done`）+ `W6675aa23`（审查 `done`） | AliasAgent 开发群 | 未跳过 |
| `2.1` | `[AliasAgent 开发群]` | `40ffb576-89a6-4145-88ef-7a9ea3e5c880` | `stage-m-batch2-20261228` / `56dab0f1-54ea-4c1f-bd8c-0ccad74c69ff` | `Wbdf2d147`（编码 `done`）+ `W29284cc9`（审查 `done`） | AliasAgent 开发群 | 未跳过 |
| `2.2` | `[AliasAgent 开发群]` | `40ffb576-89a6-4145-88ef-7a9ea3e5c880` | `stage-m-batch2-20261228` / `56dab0f1-54ea-4c1f-bd8c-0ccad74c69ff` | `Wbdf2d147`（编码 `done`）+ `W29284cc9`（审查 `done`） | AliasAgent 开发群 | 未跳过 |
| `3.1` | `[主 Agent：全仓验证与门禁]` | — | — | — | 主 Agent | 全量 6-crate 单测与保护区 diff 门禁（主 Agent 把关边界） |
| `3.2` | `[主 Agent：全仓验证与门禁]` | — | — | — | 主 Agent | 归档前关键字巡检与双端 Skill SHA-256 校验（主 Agent 把关边界） |
| `3.3` | `[主 Agent：全仓验证与门禁]` | — | — | — | 主 Agent | `openspec validate` / `sync_regression_cases.py` / `check_native_sources.py` 门禁 |
| `4.1` | `[主 Agent：唯一开发版原地构建与实窗验收]` | `dd0bcbdf-0344-453e-9b47-3ca0f736f156` | `stage-m-phaseb-20261228` / `3ff62de0-bab3-474e-8500-716bed46cc08` | —（单人群主直接答复 `seq=5135`） | 主 Agent 驱动 + 唯一开发版真实网关模型 | 唯一开发版原地构建、Phase A 冷启动与 Phase B 实窗截图验收（主 Agent 把关边界） |
| `5.1` | `[主 Agent：收口与独立复审]` | — | — | — | 主 Agent + 独立复审子 Agent | 独立后审与归档收口（主 Agent 把关边界） |

- 实施群原件位置（唯一开发版 `%USERPROFILE%\.aliasagent-dev`，全部原件完整保留未删）：
  - 群名：`实战·阶段M 移除CLI mcp-server与落地纯CLI无人值守Skill`（`groupId=40ffb576-89a6-4145-88ef-7a9ea3e5c880`，`ownerMemberId=95f5e26b-0d9d-475c-bf0e-5b8e5c8ae6a0`，`callerId=dcac17d0-fa47-4d83-bae8-346b767cbf23`）；
  - 第 1 批（Tasks `1.1–1.3`）：`triggerSeq=4963`，`publicSeqs=[4970,4972,4975,5012,5020,5022,5026,5049,5055]`，`status=completed`；
  - 第 2 批（Tasks `2.1–2.2`）：`triggerSeq=5057`，`publicSeqs=[5064,5066,5068,5096,5100,5102,5104,5122,5132]`，`status=completed`；
  - 两批委派期间后台托盘实例（PID `61560`）全程实时监听 stderr，`DEV_BG_ALERTS=0`，收尾 `core.shutdown` 返回 `{"ok":true}`、`DEV_BG_EXIT=0`、`PORT_16706=0`。

## 2. 工程回归、保护区核对与静态守卫（Tasks `3.1–3.3`）

- **全量 Rust 6-crate workspace 测试**（`cargo test --manifest-path rust/Cargo.toml --workspace`）：
  - `aliasagent` CLI：**28 passed / 0 failed**（含新增 `usage_documents_only_the_pure_cli_surface`、`mcp_server_subcommand_is_rejected_as_input_error`、`dev_group_status_argument_negatives_are_input_errors`）
  - `aliasagent-core`：**499 passed / 0 failed**（MCP 客户端与外部 harness 内部 `/mcp/codex` 桥单测全通过）
  - `task_cli`：**1 passed**；`audio-*` / `music-*` 5 crates：**14 passed**（`2+2+2+3+5`）
  - 合计：**542 passed, 0 failed, 0 编译警告**。
- **保护区零改动核对**：`rust/core-host/src/native/mcp/*`、`rust/core-host/src/native/chat/external*`、`rust/core-host/src/compaction_plan.rs`、`rust/core-host/src/native/store/database.rs`、`shell/`、`web/`、`sidecar/`、`android/`、`Docs/user-guide/mcp.md`、`openspec/changes/archive/*` 均零改动。
- **双端 Skill 逐字节一致**：
  - `.agent/skills/unattended-long-task/SKILL.md` == `.claude/skills/unattended-long-task/SKILL.md`（`SHA256=C378327F4DBE47982746646D00669F2343665680CA796FBA449EE3E93D468E73`）
  - `.agent/skills/openspec-apply-change/SKILL.md` == `.claude/skills/openspec-apply-change/SKILL.md`（`SHA256=FCBB57AD6CFBED41389F0A2813B73539350821493F4A1CE43B2F0EA633B3E5AF`）
- **归档前关键字巡检**：扫描非测试代码、双端 skills、规则与用户指南（排除受保护 `mcp_servers`、`mcp-server-filesystem` 与 `tests.rs` 显式负例行）：**`SCAN_HITS=0`**；`tests.rs` 仅余 5 行显式负例断言。
- **规格与仓库脚本守卫**：
  - `openspec validate "remove-cli-mcp-server-and-add-unattended-cli-skill" --strict`：**valid**
  - `python scripts/sync_regression_cases.py` + `--check`：**passed（2,960 条）**
  - `python scripts/check_native_sources.py`：**passed（4,756 文件）**

## 3. 唯一开发版真实用户路径验收（Task `4.1`）

- **新二进制构建与同源核对**：
  - 命令：`cargo build --locked --bin aliasagent --manifest-path rust/core-host/Cargo.toml --target-dir rust/core-host/target`
  - 产物：`rust/core-host/target/debug/aliasagent.exe`（`SHA256=42A6B4F6F38A23FFC285EE55287632540C02F55288FEA7E9606B8C3C2C9AAFB8`）
  - `scripts/aliasagent.cmd --help`：`HELP_EXIT=0`，`mcp-server=False`、`--participant-only=False`、`autoStartBackground=False`。
  - `scripts/aliasagent.cmd --profile dev mcp-server`：退出码 **`2`**，输出 `{"error":"未知参数：mcp-server","kind":"input"}`。
  - `scripts/aliasagent.cmd --profile dev mcp-server --participant-only`：退出码 **`2`**，输出 `{"error":"未知参数：mcp-server","kind":"input"}`。
- **Phase A（新二进制 `--auto-start-background` 冷端口实测）**：
  - 前置：`PHASE_A_PORT_BEFORE=0`（端口 `16706` 空闲，未碰 `daily` `16705`）。
  - 执行 `scripts/aliasagent.cmd --profile dev dev-group list --workspace E:\Projects\AliasAgent --limit 3 --auto-start-background`：`PHASE_A_LIST_EXIT=0`（`1141ms`，`totalMatched=33`），`core.ping` 核验 `profile=dev` / `dataRoot=C:\Users\76956\.aliasagent-dev` / `pid=44976`，`PHASE_A_VISIBLE_WINDOWS=0`；`logs/desktop-shell.log` 新增 33 行零异常/零告警；`core.shutdown` 返回 `{"ok":true}` 后 `PHASE_A_PORT_AFTER=0`、`PHASE_A_PROCS_AFTER=0`。
- **Phase B（实时 stderr 监听可见窗口实测，`ALERTS=0`）**：
  - 可见启动唯一开发版 `E:\Projects\AliasAgent\shell\dist\AliasAgent.Desktop.exe --profile dev`（`PID=57492`，`HWND=4267028`），全程异步监听 stderr。
  - **MCP 客户端完好性核对**：`scripts/aliasagent.cmd --profile dev call mcp.status --empty` 返回 `exit=0`、`{"servers":[],"timeouts":{"connect_timeout_ms":60000,"shutdown_timeout_ms":5000,"tool_call_timeout_ms":null},"warnings":[]}`。
  - **新二进制纯 CLI 端到端真实网关委托**：
    - `dev-group open` 建群：`阶段M·新CLI纯命令行实测群`（`groupId=dd0bcbdf-0344-453e-9b47-3ca0f736f156`，`ownerMemberId=c14e9db7-5e39-42eb-a680-79ae0b6bfc24`，网关模型 `deepseek/deepseek-flash`）；
    - `dev-group delegate-wait --text-file`（`clientRequestId=stage-m-phaseb-20261228` / `requestId=3ff62de0-bab3-474e-8500-716bed46cc08` / `clientSendId=e65caf0d-439b-4503-9b0e-0d9ae0f166c6`）：`exit=0`，`status=completed`，`publicSeqs=[5135]`，真实网关回复 `[5135] 开发群主: STAGE-M-PURE-CLI-OK（只读确认，未修改任何文件）`；
    - `dev-group status`（`exit=0`，`chain.status=completed`，`stopReason=all_passed`，`triggerSeq=5134`）、`dev-group summary`（`exit=0`，791 B）与 `group.view`（`exit=0`，7,925 B）全部读回一致原件；
    - `workspace.show` 切至目标群后由 `scripts/capture_windows_release_window.ps1` 只读截存实窗截图 `build/history-review/stage-m-dev-accept.png`（153,346 B），已人工核图确认窗口标题「AliasAgent 开发版」、左侧列表同时可见本次实测群与实施群、主时间线清晰呈现外部委托与回复；
    - `core.shutdown` 优雅停机：`PHASE_B_EXIT=True CODE=0`、`PHASE_B_ALERTS=0`、`PHASE_B_PORT_16706_AFTER=0`，未删除任何开发版聊天、未启停日常正式版。
- **如实记录的细微事项**：Phase B 脚本中 `message.query` 误传了 `limit` 而非必填的 `pageSize`（核心正常返回 `-32602`），真实上下文已由同群 `group.view`（7,925 B）、`dev-group status` 与 `dev-group summary`（791 B）原件完整核对；日常正式版 `1.8.5` 本轮未启动亦未受触碰。

## 4. 独立后审与归档收口（Task `5.1`）

- **独立后审子 Agent（`9e7cd930-3d47-4c4f-b5e8-02165e08b29f`）**：`VERDICT: PASS`（阻断项：无）。独立复核确认全部代码移除与零保护区违例（`PROTECTED_VIOLATIONS=0`）、双端 Skill 逐字节一致、CLI 单测 `28 passed / 0 warnings`、归档前巡检 `SCAN_HITS=0`、新编 `aliasagent.exe`（`SHA256=42A6B4F6...`）负例实测退出码 `2`、高分辨率实窗截图 `stage-m-dev-accept.png` 核验一致，以及 `unattended-long-task` 三道门禁（5/5 改动类任务 100% 委派至 AliasAgent 开发群）合规通过。
- **归档与归档后校验**：随 `openspec archive` 合并主规格 `agent-management-cli`（4 组 `RENAMED` + `MODIFIED`）与 `user-documentation`（1 组 `MODIFIED`），归档后执行 `openspec validate --specs --strict`、`python scripts/sync_regression_cases.py`、`python scripts/sync_regression_cases.py --check`、`python scripts/check_native_sources.py` 及 `openspec/specs/` + `Docs/Regression/` 归档后关键字巡检，并同步更新 `Docs/RoadMap.md` 与 `TODO.md`。
