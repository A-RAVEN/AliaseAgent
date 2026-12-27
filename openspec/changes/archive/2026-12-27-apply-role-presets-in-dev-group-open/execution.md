# `apply-role-presets-in-dev-group-open` 执行与验收记录

## 1. 协作实施（AliasAgent 开发版狗粮实战）

- **开发版实例**：`E:/Projects/AliasAgent/shell/dist/AliasAgent.Desktop.exe` + `%USERPROFILE%/.aliasagent-dev`（`PID=21256`，端口 `16706`，持续监听标准错误流，全程 `DESKTOP_ALERT=0`）
- **外部调用者身份**：`Antigravity·F3验收`（`dcac17d0-fa47-4d83-bae8-346b767cbf23`，复用既有已登记调用者）
- **实战开发群**：`实战·dev-group open 角色预设`（`e2476d2c-b407-4c6d-8121-e1024973ccc7`）
  - 成员：`开发群主`（`16b5e578-937f-4709-9c7c-c6948f197b64`，`dev-owner`）、`开发编码员`（`d5fc86ad-4a2a-424e-862a-3e07e2791756`，`dev-coder`）、`代码审查员`（`e7eaa9c9-d291-45a8-b9ba-d83c10cb9339`，`dev-reviewer`，只读无写工具）
  - 现场复现痛点：建群后直接将原始 `preset.tools` 写入 `group.member.update` 被核心 `-32602` 拦截（`覆盖层工具 job_output 重复或不在模板内`），印证本变更 `preset.tools ∩ template.tools` 设计的必要性。
- **委托与结项**：
  - `clientSendId=c53789f2-16e7-4df7-86cf-04086d292792`，`requestId=2fe7ea3e-c748-49f8-97b8-13c48012ab2f`
  - 工作项 `W251c1b32-ae3f-43ae-8928-d08d704b650b`（编码、文档与单测）：`done`
  - 工作项 `W20e30334-0969-4fc1-92e3-ae82b228f122`（只读代码审查与单测复核）：`done`
  - `task wait` 退出码 `0`，`evidenceCompleteness="complete"`

## 2. 工程构建与单元测试

- `cargo test --bin aliasagent`：**17 passed / 0 failed / 0 warnings**（新增 4 项角色预设解析、交集裁剪、原子嵌入与 MCP schema/边界校验用例）
- `cargo build --bin aliasagent`：原地构建 `E:/Projects/AliasAgent/rust/core-host/target/debug/aliasagent.exe`（`6,093,824` bytes，0 warnings）
- `cargo test --workspace --locked`（Rust 6-crate 全量）：**503 passed / 0 failed / 29 ignored / 0 warnings**（`aliasagent` 17 + `core-host` 471 + `task_cli` 1 + `audio-contract` 2 + `audio-edit` 2 + `audio-local` 2 + `music-analysis` 3 + `music-transcription` 5）
- 静态校验：`openspec validate "apply-role-presets-in-dev-group-open" --strict` PASS，`python scripts/sync_regression_cases.py --check` PASS（`2,972` 条），`python scripts/check_native_sources.py` PASS（`4,667` 文件）

## 3. 唯一开发版真实用户路径验收

- **负例（任务 3.1）**：
  - 命令：`aliasagent --profile dev dev-group open --title "负例·未知预设拦截" --owner "群主:general:not-a-preset"`
  - 结果：退出码 `2`，stderr 返回 `{"error":"未知角色预设 not-a-preset，可用预设：dev-owner、dev-coder、dev-reviewer","kind":"input","target":"dev ws://127.0.0.1:16706/ws"}`；`group.list` 群总数前后均为 `26`（未建出半成品群）。
- **正例与独立持久化读回（任务 3.2）**：
  - 命令：`aliasagent --profile dev dev-group open --title "验收·dev-group open 角色预设" --workspace "E:\Projects\AliasAgent" --owner "群主:general:dev-owner" --member "编码员:general:dev-coder" --member "审查员:general:dev-reviewer" --caller-id "dcac17d0-fa47-4d83-bae8-346b767cbf23"`
  - 退出码 `0`，新建群 `6227a31b-7410-4171-9d04-6ab2197f2fe9`（`participantId=5864b062-ad52-49b2-b27c-efc787d27be5`），`appliedPresets` 按 `群主 → 编码员 → 审查员` 顺序返回，三者均如实报告 `omittedTools=["job_output","job_list","job_kill"]`。
  - 独立 `group.list` 读回核实：
    - `群主`（`946040a2-8a03-49da-95d0-6879b320ade5`）：`write_file=false`、`edit_file=false`，`overrides.toolsSubset` 与 `effective.tools` 均为 `[read_file,list_dir,get_current_time,glob_file,grep_file,run_command,read_spill]`，`systemPromptAppend` 长度 60 字；
    - `编码员`（`228f88ae-58b7-4c10-b751-6915857d68f8`）：`write_file=true`、`edit_file=true`，`effective.tools` 含完整 9 项开发工具，`systemPromptAppend` 长度 69 字；
    - `审查员`（`1402829f-4f96-4908-9c87-52efb7dee49f`）：`write_file=false`、`edit_file=false`，`effective.tools` 为 7 项只读+命令工具，`systemPromptAppend` 长度 74 字。
- **本机 Stdio MCP 实测（任务 3.2）**：
  - `aliasagent --profile dev mcp-server`：`initialize` + `tools/list` 退出码 `0`，返回 9 工具，`aliasagent_dev_group_open` 的 `owner.properties.rolePreset` 与 `members.items.properties.rolePreset` 均存在。
  - `aliasagent --profile dev mcp-server --participant-only`：退出码 `0`，严格仅返回 6 个 `aliasagent_participant_*` 工具。
- **唯一开发版可见 GUI 核对（任务 3.3）**：
  - `workspace.show`（`{"target":"groupComposer","id":"6227a31b-7410-4171-9d04-6ab2197f2fe9"}`）返回 `{"requested":true}`，`workspace.inspect` 返回 `matched: true`；
  - 非交互只读截图：`build/history-review/stage-f-delta-role-presets-accept.png`（`73,902` bytes），经目视核对显示 `AliasAgent 开发版` 窗口内选中 `验收·dev-group open 角色预设`（`群协作 · 1 位外部参与者`）及侧栏 `实战·dev-group open 角色预设`，全程 `ALERTS=0`；全部真实验收群保留未删。

## 4. 独立后审与归档

- 独立后审子 agent（`7d984d84`）独立核验源码 diff、单测（`cargo test --bin aliasagent` 17/17，0 警告）、静态门禁、实窗截图与 `execution.md` 数据一致性，给出 **`VERDICT: PASS`**（零阻断项）。

