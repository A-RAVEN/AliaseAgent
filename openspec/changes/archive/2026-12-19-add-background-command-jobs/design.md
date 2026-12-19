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
- 不做群聊并行的全部改造（遵循既有命令并行和文件写锁规则）。
- 不引入魔数：grace 默认/范围、通知预算均配置或有出处。

## Decisions

**D1：grace 到点转后台，不杀。** `run_command` 同步跑全局 grace 期；期内退出→正常同步结果（exit_code/stdout/stderr/spill，快命令不变）；超 grace→把进程 detach 成后台 job，工具立即返回 `{job_id, status:running, 部分输出, spill_ref}`。进程不被杀，输出继续流式落 spill。替代「完全后台」（惩罚快命令、断结果依赖链）与「纯同步杀树」（长命令跑不完）——取其中间。

**D2：grace 归全局用户总控，agent 不传超时。** `run_command` input_schema 去掉 `timeout_ms`；grace 来自全局配置顶层 `command.grace_ms`（像 `spill`/`core.port`）。per-template `command_timeout_ms`/`command_max_timeout_ms` 迁移到全局 grace（旧键读到打废弃告警）。采用原建议的 5000 ms，范围 1–600000 ms，沿用历史上限作为最大同步等待时间。非法配置回落，非法写入拒绝。

**D3：job 登记处在 C++ sidecar，每 context 一份。** 异步 subprocess（起进程即返回句柄，输出持续 drain 到 spill）；job 登记处按 context 句柄归属；**每 context 一个 job object** 把子进程圈进去（修 `in_job=false` 孤儿缺陷）；`dispose_context` 终止本 context 全部 job。业务进程侧 `job_output`/`job_kill`/`job_list` 是薄适配器（调 sidecar 导出），与 DSH `ctx.subagents` 服务同形。

**D4：grace 内流式输出。** 接上 `subprocess::on_stdout_chunk`，grace 期同步跑也实时把输出吐给界面（解「觉得死等」）；转后台后输出继续流式落 spill，`read_spill` 运行中可读。

**D5：完成通知触发轮。** Rust 按所属群、成员与作业标识去重入队。通知不授予任务权限，公开回报遵循群发言顺序。 job 结束→运行时生成一条完成通知（`kind=job-settled`，署名区别于 agent 正文，DSH subagent-settled vs agent-message 先例）：job_id/exit_code/duration/输出 spill ref/status。注入对话作为刺激：agent 空闲→触发新一轮（读结果主动回报）；在跑→排队/边界注入。与用户消息吸收式排序（不丢不拒绝，台账 #28）。**防循环**：通知触发的轮又起 job→又通知…需预算/收敛（复用群聊 reactive 的预算思路，配置或有出处）。

**D6：grace UI 独立设置面。** 不动「恰好两项」菜单；grace 旋钮放独立通用设置面（新 `web-management-ui` 要求）。放在桌面模板管理页的独立全局设置区，使用现有工作区路由。

**D7 并发与授权。** 沿用群聊规格，命令不排队，文件编辑仍走现有写锁。Windows 进程挂起创建，先加入上下文 Job Object 和命令独立子 Job，再运行；加入失败则在运行用户代码前终止。销毁先停止并等待工作线程，再清 spill。双流分别增量落盘，内存预览有界。

**D8 原发送生命周期。** 作业绑定上下文代次、群、成员、原发送、run、call 及执行授权。旧委托单聊不能拥有独立的后续群轮，走同步等待终态并随取消终止，不让孤立子会话继续执行。工具转后台时保留 work_audit.started 和原请求，阻止带在途作业提交。取消、失败、授权失效及清理终止进程树，进程退出且输出收尾后才结束审计。每次查询沿用现行成员准入，作业按执行身份隔离，轮询不得重建上下文。异常重启沿用既有 stopping 核对，不自动重放。

**D9 调度和用户结果。** 主机调度器保留仍有作业的请求，等待期间不消耗轮数、不挡新用户消息。完成后按原成员排队，使用原请求反应预算，忙时合并，终止或预算用尽仍记录结果但不自动续轮。私有运行时通知按作业 ID 去重，带两条流的引用及终态。模型、成员视图保留标识，群总览只给活动摘要。进度不覆盖终态。

## Risks / Trade-offs

- [模型异步管理：忘查/早查/假装成功] → 转后台结果说清「还在跑、job_id、用 job_output 查」+ 完成通知兜底（D5）。
- [中等命令结果依赖：超 grace 转后台后模型要结果仍 job_output(wait) 阻塞] → 如实披露：收益在长命令+有独立工作+可见进度，不消除所有等待。
- [通知触发自主轮循环] → 预算/收敛（D5），配置或有出处。
- [孤儿进程] → 每 context job object（D3）+ dispose 终止；sidecar/test 钉住。
- 同步等待阈值可用全局设置调整。
- [change 偏大（C++ 异步 + job + 通知触发轮 + UI）] → 一个 change 内分组任务按依赖序；通知触发轮是最重一块，单列调度回归，模型行为缺证时不作通过结论。

## Migration Plan

per-template `command_timeout_ms`/`command_max_timeout_ms` → 全局 `command.grace_ms`：读到旧键打废弃告警并映射/忽略；缺省时使用全局默认值，用户明确保存后才写入。`run_command` 去 `timeout_ms` 入参（BREAKING，工具说明与文档同步）。回滚 = 还原同步杀树行为与入参。
