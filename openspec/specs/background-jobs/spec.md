# background-jobs Specification

## Purpose
规定命令转入后台后的作业生命周期、执行上下文隔离和完成通知。成员可在授权范围内查询增量输出、终止作业，并在命令结束后主动向群聊回报结果。

## Requirements
### Requirement: 后台 job 登记处与生命周期

每个上下文句柄 SHALL 拥有一个后台 job 登记处（C++ sidecar）。`run_command` grace 到点 detach 的进程 SHALL 登记为一个 job（稳定 job_id），输出持续流式落 spill。job SHALL 归该上下文所有：**每上下文一个 job object** 把 job 进程及其子进程圈入（修 `in_job=false` 孤儿缺陷）；`dispose_context` SHALL 终止本上下文全部在跑 job 并清理登记处，别的上下文不受影响。后台 job SHALL NOT 被 grace 终止（grace 只决定同步→后台的切换，不是 job 的寿命上限）；job 寿命由自然结束、`job_kill` 或上下文销毁决定。

#### Scenario: job 归上下文且 dispose 终止
- **WHEN** 上下文甲有一个在跑后台 job，`dispose_context(甲)`
- **THEN** 甲的 job 进程树 SHALL 被终止、登记处清空；上下文乙的 job SHALL 不受影响

#### Scenario: 子进程不孤儿
- **WHEN** 后台 job 再起子进程，随后 job 被 kill 或上下文销毁
- **THEN** 子进程 SHALL 一并终止（按进程标识核对不残留），即便宿主已在 job 内（`in_job=false` 路径）

#### Scenario: 后台 job 不被 grace 杀
- **WHEN** 一个后台 job 跑得远超 grace
- **THEN** 它 SHALL 继续运行直到自然结束或被显式终止，不因 grace 到点被杀

### Requirement: job 工具（job_output / job_kill / job_list）

系统 SHALL 提供三个工具：`job_output(job_id, wait?, timeout_ms?)` SHALL 返回该 job 自上次读取以来的增量输出（运行中）或最终结果（已结束，含 exit_code / status / 输出 spill 引用）；`wait=true` SHALL 阻塞到 job 结束或等待超时（超时不杀 job）；`job_kill(job_id)` SHALL 请求终止该 job；`job_list` SHALL 列出本上下文的 job（id / 状态 / 命令摘要）。未知 job_id SHALL 返回可归因错误，MUST NOT 静默成功。这些工具 SHALL 是 sidecar job 服务的薄适配器，进入 Rust 工具目录与模板工具清单，遵守群工作授权和上下文隔离。

#### Scenario: 增量读运行中 job
- **WHEN** 对一个运行中 job 连续两次 `job_output`
- **THEN** 第二次 SHALL 只返回自第一次以来的新增输出，不重复已读部分

#### Scenario: 读已结束 job 拿结果
- **WHEN** job 已结束后 `job_output`
- **THEN** SHALL 返回 exit_code / status（done/failed/killed）与输出 spill 引用

#### Scenario: wait 超时不杀 job
- **WHEN** `job_output(wait=true, timeout_ms=短)` 而 job 仍在跑
- **THEN** SHALL 在等待超时附近返回（job 仍在跑），job SHALL NOT 被终止

#### Scenario: 未知 job_id 可归因
- **WHEN** `job_output` / `job_kill` 给一个不存在的 job_id
- **THEN** SHALL 返回可归因错误，MUST NOT 静默成功

### Requirement: job 完成通知（署名与内容）

job 结束（done / failed / killed）时运行时 SHALL 生成一条**完成通知**，其署名 SHALL 区别于 agent 正文（`kind=job-settled` 的运行时通知，而非 agent 自己写的内容；DSH subagent-settled vs agent-message 先例）。通知内容 SHALL 含 job_id / exit_code / duration / 输出 spill 引用 / status。通知 SHALL 作为刺激注入对话（触发轮的行为见 `agent-runtime`「后台 job 完成通知触发 Agent 轮」）。MUST NOT 把 job 的输出当作 agent 自己写的正文记入历史。

#### Scenario: 完成通知署名区别于正文
- **WHEN** 一个后台 job 结束
- **THEN** 产生的通知 SHALL 标记为运行时通知（job-settled），含 job_id / exit_code / status / 输出引用，且不冒充 agent 正文

#### Scenario: 失败与被杀也通知
- **WHEN** job 以 failed 或被 job_kill 终止
- **THEN** SHALL 同样产生完成通知，status 分别为 failed / killed，不静默
