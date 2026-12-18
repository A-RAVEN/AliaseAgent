## 1. C++ 异步 subprocess + job 登记处（design D3）

- [ ] 1.1 `sidecar/src/subprocess` 增异步模式：起进程即返回句柄、输出持续 drain；**每 context 一个 job object** 圈住 job 进程树（修 `in_job=false` 孤儿）。`sidecar/test` 用例：异步起进程即返回、job object 终止时子进程不残留（含 in_job=false 路径）。判据：去掉 job object 子进程残留用例红。
- [ ] 1.2 job 登记处（per-context，C++）：登记/查询/终止 job；`dispose_context` 终止本 context 全部 job 并清登记处。`sidecar/test` 用例：dispose 终止本 context job、别 context 不受影响、后台 job 不被 grace 杀。
- [ ] 1.3 运行中流式落 spill：job 输出持续写 spill 文件；`read_spill` 运行中可读已写字节。`sidecar/test` 用例：运行中读已写部分、结束后全文等于完整输出。

## 2. command_tool grace 转后台（design D1/D4）

- [ ] 2.1 `sidecar/src/command_tool.cpp`：同步 grace 期→期内退出返回正常同步结果；超 grace detach 成 job、返回 `{job_id, status:running, 部分输出, spill_ref}`（不杀）；接 `on_stdout_chunk` grace 内流式。`sidecar/test` 用例：快命令同步秒回、长命令转后台不杀（进程标识核对仍在跑）、转后台带部分输出、grace 毫秒精度。判据：还原「到点杀树」长命令用例红。
- [ ] 2.2 在 `rust/core-host/src/native/tool_definitions.json` 与 `native/tools.rs` 的命令分发路径移除模型可传的 `timeout_ms`。核心只传生效的全局 grace，并回归旧参数不能覆盖它。

## 3. 全局配置与迁移（D2）

- [ ] 3.1 在 `native/store/config.rs` 接入 `command.grace_ms`，记录默认值和范围的依据。用 Rust 测试覆盖缺省、非法、有效值及旧模板 `command_timeout_ms`、`command_max_timeout_ms` 的迁移和告警。旧键不能继续控制命令。
- [ ] 3.2 从 Rust 请求调用实际 C++ 执行层，在两种 grace 下运行相同的本机受控命令，核对同步返回和转后台的分界。执行层不读配置文件。

## 4. 作业工具（D3）

- [ ] 4.1 在 Rust 工具目录、模板和 sidecar 分发中接入 `job_output`、`job_kill`、`job_list`。回归增量无重复、最终退出码、等待超时仍运行、未知 ID 和不同上下文隔离。群工作授权失效后拒绝未获准的访问。

## 5. 完成通知（D5）

- [ ] 5.1 对成功、失败和终止各生成一次 `job-settled`，携带 job_id、状态、退出码、耗时和输出引用。Rust 测试验证系统署名、重复回执去重及所属群和成员。
- [ ] 5.2 接入群调度队列。验证空闲唤醒、忙时不打断、用户消息不丢失、通知触发预算和授权过期。通知不能自动认领任务或绕过发言顺序。固定响应仅验证调度。

## 6. 设置与界面（D6）

- [ ] 6.1 在独立通用设置面提供 grace，保持原菜单两项。扩展 `config.get` 并提供只更新 grace 的 CLI 写入口，避免覆盖供应商表。扩展 `native/workspace.rs` 及 `workspace.show`、`workspace.inspect` 支持此设置面。
- [ ] 6.2 Web 组件测试覆盖设置回显、越界拒绝、运行中输出和完成通知。区分组件渲染与真实窗口结果。

## 7. 文档与分层验收

- [ ] 7.1 更新 `Docs/user-guide/tools-command.md`、`Docs/user-guide/configuration.md` 和 README 索引，说明转后台、输出、作业工具、通知和配置。
- [ ] 7.2 对照实际工具清单、配置键和 CLI 帮助检查文档。执行相关 Rust、C++、Web 回归和 OpenSpec 严格校验，分开记录证据。
- [ ] 7.3 在当前 PC 独立开发根用 AliasAgent CLI 修改、读回 grace 并打开设置面，按同一操作只读截图。值不一致、旧配置丢失或窗口缺失均失败。核对 3.2 的作业标识、输出、退出码和进程回收，单列本机执行层结果。

## 证据边界

目前未确认目标模型服务与账号条件。真实成员自主启动命令、收到通知后主动回报及对应群聊展示尚无验收结论。本机命令和组件测试无法证明此行为。
