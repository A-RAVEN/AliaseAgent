## Why

用户讨厌 agent 死等命令行任务不回话（2026-11-29 explore）。现状 `run_command` 纯同步：阻塞到进程退出或超时，缺省 2 分钟、上限 10 分钟，**到点杀整棵进程树**——超过 10 分钟的命令根本跑不完，且跑的时候该成员轮次卡住、界面无进度。DSH 已验证更优机制：先同步跑一个 grace 期，**到点不杀、转后台 job**，配 job 工具收停查、完成时通知 agent。本 change 把这套搬过来，并按用户拍板：**grace 归用户全局总控（agent 不传超时参数）+ 后台 job 完成通知 agent**。

## What Changes

- **grace 超时转后台（不杀）**：`run_command` 先同步跑全局 grace 期；期内跑完→正常同步结果（快命令契约不变）；超 grace→detach 成后台 job，立即返回 `{job_id, status:running, 部分输出, spill_ref}`，进程继续跑。
- **grace 归用户全局总控**：新增全局配置键（顶层 `command` 块，如 `command.grace_ms`），用户在总控设置里拧；**`run_command` 去掉 `timeout_ms` 入参**（agent 不传、不决定时机）。现有 per-template `command_timeout_ms`/`command_max_timeout_ms` 迁移到全局 grace。
- **流式输出**：grace 期内也实时吐输出（接上 subprocess 已有的 `on_stdout_chunk`），用户看得见进度；后台 job 输出持续流式落 spill，`read_spill` 运行中可读。
- **后台 job 登记处与工具**：每 context 一个 job 登记处（C++ sidecar，job object 避孤儿）；新增 `job_output`（增量/结果，可 wait）、`job_kill`、`job_list` 工具；job 归 context 句柄所有，dispose 时终止；后台 job 不被 grace 杀。
- **完成通知触发轮**：job 结束（done/failed/killed）→ 运行时生成一条**署名区别于 agent 正文**的完成通知（job_id/exit_code/duration/输出 ref/status）→ 注入对话作为刺激：agent 空闲则触发新一轮主动回报，在跑则排队/边界注入；与用户消息吸收式排序；防循环（预算/收敛）。
- **grace 总控 UI**：放在**独立通用设置面**（不动用户明令锁死的「恰好两项」全局设置菜单）；具体宿主待用户确认，v1 可先 config 可编辑。
- 同步用户文档与已知行为说明。

## Capabilities

### New Capabilities

- `background-jobs`: 后台命令 job 的登记处、生命周期（context 归属、dispose 终止、job object 避孤儿）、`job_output`/`job_kill`/`job_list` 工具契约、完成通知（署名、内容、触发轮、防循环）。

### Modified Capabilities

- `command-tool`: 超时语义从「到点杀树」改为「grace 到点转后台不杀」；`run_command` 去掉 `timeout_ms` 入参；配置从 per-template 超时改为全局 grace；grace 期内流式输出。
- `tool-output-spill`: `run_command` 输出在运行中持续流式落盘（不只跑完才写），`read_spill` 运行中可读。
- `agent-runtime`: 新增「后台 job 完成通知触发 Agent 轮」——刺激触发轮、空闲/在跑分流、与用户消息吸收排序、防循环、通知署名。
- `web-management-ui`: 新增独立通用设置面承载全局 grace 旋钮（**不修改**「全局设置菜单恰好两项」那条用户明令）。

## Impact

- C++ sidecar：`subprocess`（异步模式 + job object）、`command_tool`（grace 转后台 + 流式）、新增 job 登记处与导出；`spill`（运行中流式写）。
- Dart 核心：job 工具（薄适配器）、grace 全局配置解析与迁移、完成通知触发轮（Agent/单聊刺激机制）。
- web：通用设置面 grace 旋钮（独立于两项菜单）；job 活动/通知的界面呈现。
- 配置：全局 `command.grace_ms`（默认值待用户定「几秒」）；per-template 旧超时键迁移/废弃告警。
- spec：上述 4 改 1 新；测试：sidecar/test（异步 subprocess/job/流式）、test/unit + test/integration（grace 配置/通知触发）、web vitest + puppeteer（设置面/job 呈现）、integration_test live（长命令转后台 + 完成通知）。
- **BREAKING**：`run_command` 超时行为（杀→转后台）与入参（去 timeout_ms）变更；per-template 超时配置迁移。