## Context

`run_command` 现纯同步（`command_tool.cpp` 调 `subprocess::run` 阻塞），缺省超时 `command_timeout_ms`=120000、上限 `command_max_timeout_ms`=600000（per-template），到点 `TerminateJobObject` 杀树（`subprocess.cpp`）。`subprocess` 已有 `on_stdout_chunk` 流式回调但 `run_command` 没接。已知缺陷：`in_job=false` 时 `TerminateJobObject` 失效→孤儿进程。DSH 的 pwsh 已验证「grace 到点转后台不杀 + job_output/kill/list + 完成通知」。用户拍板：grace 归全局总控、agent 不传超时、job 完成通知 agent。

**约束**：全局设置菜单被用户明令锁死「恰好两项」（`web-management-ui`「全局设置菜单」条，2026-11-25「我说了要哪些就是哪些」）——grace 旋钮 MUST NOT 塞进那个菜单作第三项，须独立设置面。

## Goals / Non-Goals

**Goals:**
- 快命令同步秒回（契约不变）；长命令 grace 到点转后台不死、agent 继续干别的；grace 内流式吐输出可见进度。
- grace 由用户全局总控，agent 不传超时参数。
- 后台 job 可查/停/列；完成通知触发 agent 主动回报。
- job 归 context、dispose 终止、避孤儿。

**Non-Goals:**
- 不做持久交互式 shell（cd/env 状态）——那是另一条更重的路线。
- 不改「恰好两项」全局设置菜单。
- 不做群聊并行的全部改造（本 change 的写锁只解决命令并发写；群聊并行另 change）。
- 不引入魔数：grace 默认/范围、通知预算均配置或有出处。

## Decisions

**D1：grace 到点转后台，不杀。** `run_command` 同步跑全局 grace 期；期内退出→正常同步结果（exit_code/stdout/stderr/spill，快命令不变）；超 grace→把进程 detach 成后台 job，工具立即返回 `{job_id, status:running, 部分输出, spill_ref}`。进程不被杀，输出继续流式落 spill。替代「完全后台」（惩罚快命令、断结果依赖链）与「纯同步杀树」（长命令跑不完）——取其中间。

**D2：grace 归全局用户总控，agent 不传超时。** `run_command` input_schema 去掉 `timeout_ms`；grace 来自全局配置顶层 `command.grace_ms`（像 `spill`/`core.port`）。per-template `command_timeout_ms`/`command_max_timeout_ms` 迁移到全局 grace（旧键读到打废弃告警）。grace 默认值待用户定（「几秒」，建议 5000ms）+ 可配范围，不写魔数。

**D3：job 登记处在 C++ sidecar，每 context 一份。** 异步 subprocess（起进程即返回句柄，输出持续 drain 到 spill）；job 登记处按 context 句柄归属；**每 context 一个 job object** 把子进程圈进去（修 `in_job=false` 孤儿缺陷）；`dispose_context` 终止本 context 全部 job。业务进程侧 `job_output`/`job_kill`/`job_list` 是薄适配器（调 sidecar 导出），与 DSH `ctx.subagents` 服务同形。

**D4：grace 内流式输出。** 接上 `subprocess::on_stdout_chunk`，grace 期同步跑也实时把输出吐给界面（解「觉得死等」）；转后台后输出继续流式落 spill，`read_spill` 运行中可读。

**D5：完成通知触发轮。** Rust 按所属群、成员与作业标识去重入队。通知不授予任务权限，公开回报遵循群发言顺序。 job 结束→运行时生成一条完成通知（`kind=job-settled`，署名区别于 agent 正文，DSH subagent-settled vs agent-message 先例）：job_id/exit_code/duration/输出 spill ref/status。注入对话作为刺激：agent 空闲→触发新一轮（读结果主动回报）；在跑→排队/边界注入。与用户消息吸收式排序（不丢不拒绝，台账 #28）。**防循环**：通知触发的轮又起 job→又通知…需预算/收敛（复用群聊 reactive 的预算思路，配置或有出处）。

**D6：grace UI 独立设置面。** 不动「恰好两项」菜单；grace 旋钮放独立通用设置面（新 `web-management-ui` 要求）。具体宿主待用户确认；v1 可先 config.json 可编辑 + 文档，UI 随后。

**D7：命令并发写竞争。** 后台 job 在跑时 agent 可能继续发写命令→同工作区并发写。v1 对工作区写类命令加锁（读并行写排队，与群聊并行写锁同形）；或串行化写命令。取舍见 Open Questions。

## Risks / Trade-offs

- [模型异步管理：忘查/早查/假装成功] → 转后台结果说清「还在跑、job_id、用 job_output 查」+ 完成通知兜底（D5）。
- [中等命令结果依赖：超 grace 转后台后模型要结果仍 job_output(wait) 阻塞] → 如实披露：收益在长命令+有独立工作+可见进度，不消除所有等待。
- [通知触发自主轮循环] → 预算/收敛（D5），配置或有出处。
- [孤儿进程] → 每 context job object（D3）+ dispose 终止；sidecar/test 钉住。
- [grace 默认值无出处] → 待用户定「几秒」，配置键 + 范围，不写魔数。
- [change 偏大（C++ 异步 + job + 通知触发轮 + UI）] → 一个 change 内分组任务按依赖序；通知触发轮是最重一块，单列调度回归，模型行为缺证时不作通过结论。

## Migration Plan

per-template `command_timeout_ms`/`command_max_timeout_ms` → 全局 `command.grace_ms`：读到旧键打废弃告警并映射/忽略；首次启动写全局 grace 默认。`run_command` 去 `timeout_ms` 入参（BREAKING，工具说明与文档同步）。回滚 = 还原同步杀树行为与入参。

## Open Questions

- grace 默认值（「几秒」具体几）与范围——待用户定。
- grace UI 宿主（独立通用设置面的具体位置）——待用户确认；v1 可 config-only。
- 写竞争取「工作区写锁」还是「写命令串行」——倾向写锁（与群聊并行一致）。
- 完成通知 v1 是否就做触发轮，还是先 job_output 轮询、触发轮随后——用户已倾向通知，按 D5 做。
