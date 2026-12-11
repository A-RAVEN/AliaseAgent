## REMOVED Requirements

### Requirement: 超时按毫秒计、有上限、终止整棵进程树

**Reason**: 超时不再杀进程。改为「grace 到点转后台 job」——长命令不死、agent 不死等（用户 2026-11-29 拍板；DSH pwsh 已验证「on expiry moves to background instead of being killed」）。
**Migration**: 见 ADDED「grace 超时转后台（不杀）」与 `background-jobs` 能力；旧 per-template `command_timeout_ms` / `command_max_timeout_ms` 迁移到全局 `command.grace_ms`（见 MODIFIED 配置条）。

## ADDED Requirements

### Requirement: grace 超时转后台（不杀）

`run_command` SHALL 先同步执行一个 **grace 期**：grace 期内进程退出 SHALL 返回正常同步结果（`exit_code` / `stdout` / `stderr` / spill 引用，快命令契约不变）；超过 grace 期 SHALL 把该进程 **detach 成后台 job 而非终止**，工具立即返回 `{job_id, status: "running", 部分输出, spill_ref}`，进程继续运行、输出继续流式落 spill。grace 判定精度 SHALL 是毫秒。grace SHALL 来自全局配置 `command.grace_ms`；`run_command` 的 input_schema SHALL NOT 含 `timeout_ms` 入参（agent 不传、不决定时机）。grace 期内 SHALL 流式吐输出（接 `subprocess::on_stdout_chunk`），让用户看见进度。后台 job 的查/停/列与完成通知见 `background-jobs` 能力。

#### Scenario: 快命令同步秒回
- **WHEN** 一条命令在 grace 期内跑完
- **THEN** 返回正常同步结果（exit_code / stdout / stderr / spill），不产生 job，契约与变更前一致

#### Scenario: 长命令转后台不杀
- **WHEN** 一条命令跑得比 grace 久
- **THEN** 工具在 grace 附近返回 `{job_id, status: "running", 部分输出, spill_ref}`，该进程在返回后 SHALL 仍在运行（按进程标识核对），不被终止

#### Scenario: 转后台带出已收集的输出
- **WHEN** 命令先写出一段可识别文本随后超过 grace
- **THEN** 返回的部分输出 SHALL 含那段文本，并带 job_id 与 spill 引用

#### Scenario: grace 毫秒精度
- **WHEN** grace 配成亚秒级（如 500 毫秒），命令必然跑得比它久
- **THEN** 转后台 SHALL 在 grace 附近发生，实测耗时落在秒级以下量级（不被截断成 0 或抬成整秒）

#### Scenario: agent 不传超时参数
- **WHEN** 检视 `run_command` 的 input_schema
- **THEN** 不含 `timeout_ms` 字段；grace 只由全局配置决定

### Requirement: grace 期内流式输出

`run_command` 在 grace 期同步执行时 SHALL 把 stdout/stderr 增量实时交付界面（接 `subprocess::on_stdout_chunk`），MUST NOT 憋到跑完才一次性显示。转后台后输出 SHALL 继续流式落 spill（见 `tool-output-spill`）。

#### Scenario: grace 内可见进度
- **WHEN** 一条命令在 grace 期内持续产出输出
- **THEN** 界面 SHALL 增量看到输出，而非等到命令结束才出现

## MODIFIED Requirements

### Requirement: 四个配置项与缺省值，每次调用随请求带到执行侧

命令工具的交付形状 SHALL 由全局配置决定：**grace 毫秒数 `command.grace_ms`**（顶层 `command` 块，全局用户总控；缺省值待用户定「几秒」、可配范围，不写魔数）与头尾预览长度 `spill.preview_chars`（顶层 `spill` 块下，缺省 1000，见 `tool-output-spill`）。grace SHALL 由核心读全局配置后随请求带到执行侧（执行侧不读配置文件）；请求里缺失或非法 SHALL 回落缺省。`run_command` SHALL NOT 接受 agent 传入的 `timeout_ms`。

- 旧 per-template `command_timeout_ms` / `command_max_timeout_ms` SHALL 视为**已废弃**：读到 SHALL 打一行告警并迁移/忽略（映射到全局 grace 或缺省），行为 SHALL NOT 再受 per-template 超时键控制。`command_max_output_chars` / `command_output_full_chars` 仍废弃（改用 `spill.preview_chars`）。
- 命令工具是否可用 SHALL NOT 依赖搜索服务或浏览器栈；Agent 实例生效配置含 `run_command` 时工具 SHALL 出现在请求工具定义里，模板未含时 SHALL NOT 出现。

#### Scenario: 没有配置项时用缺省值
- **WHEN** 配置里既没有 `command.grace_ms` 也没有 `spill.preview_chars`
- **THEN** 工具 SHALL 用各自缺省值工作（grace 缺省、preview_chars=1000）

#### Scenario: 非法值回落到缺省值
- **WHEN** `command.grace_ms` 或 `spill.preview_chars` 写成零、负数或文字
- **THEN** 非法值 SHALL 回落各自缺省，工具仍能执行命令

#### Scenario: grace 全局生效
- **WHEN** 把全局 `command.grace_ms` 改小再执行一条明显跑得比它久的命令
- **THEN** 该命令 SHALL 更早转后台（grace 真的走到执行侧，而非只被解析）

#### Scenario: 旧 per-template 超时键废弃
- **WHEN** 用户在 `agent_types.general` 段仍写 `command_timeout_ms` / `command_max_timeout_ms`
- **THEN** 解析 SHALL 打废弃告警并迁移/忽略，实际 grace SHALL 以全局 `command.grace_ms` 为准

#### Scenario: 模板未允许时不发送
- **WHEN** 一个 Agent 的实例生效配置不含 `run_command`
- **THEN** 该 Agent 的请求工具定义里 SHALL NOT 出现 `run_command`