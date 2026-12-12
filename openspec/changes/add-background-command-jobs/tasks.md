## 1. C++ 异步 subprocess + job 登记处（design D3）

- [ ] 1.1 `sidecar/src/subprocess` 增异步模式：起进程即返回句柄、输出持续 drain；**每 context 一个 job object** 圈住 job 进程树（修 `in_job=false` 孤儿）。`sidecar/test` 用例：异步起进程即返回、job object 终止时子进程不残留（含 in_job=false 路径）。判据：去掉 job object 子进程残留用例红。
- [ ] 1.2 job 登记处（per-context，C++）：登记/查询/终止 job；`dispose_context` 终止本 context 全部 job 并清登记处。`sidecar/test` 用例：dispose 终止本 context job、别 context 不受影响、后台 job 不被 grace 杀。
- [ ] 1.3 运行中流式落 spill：job 输出持续写 spill 文件；`read_spill` 运行中可读已写字节。`sidecar/test` 用例：运行中读已写部分、结束后全文等于完整输出。

## 2. command_tool grace 转后台（design D1/D4）

- [ ] 2.1 `sidecar/src/command_tool.cpp`：同步 grace 期→期内退出返回正常同步结果；超 grace detach 成 job、返回 `{job_id, status:running, 部分输出, spill_ref}`（不杀）；接 `on_stdout_chunk` grace 内流式。`sidecar/test` 用例：快命令同步秒回、长命令转后台不杀（进程标识核对仍在跑）、转后台带部分输出、grace 毫秒精度。判据：还原「到点杀树」长命令用例红。
- [ ] 2.2 `lib/services/tool_bootstrap.dart` 去掉 `run_command` 的 `timeout_ms` 入参；grace 由核心读全局配置随请求传入（与 preview_chars 同形）。

## 3. Dart 全局 grace 配置 + 迁移（design D2）

- [ ] 3.1 全局 `command.grace_ms` 解析（缺省/非法回落/范围，缺省值待用户定「几秒」）；per-template `command_timeout_ms`/`command_max_timeout_ms` 废弃告警 + 迁移/忽略。`test/unit` 配置解析用例（有值/缺席/非法回落/旧键告警）。判据：旧键仍控制行为则红。
- [ ] 3.2 grace 随请求带到执行侧；执行侧不读配置文件。`test/integration` 用例：改全局 grace → 转后台时机跟着变。

## 4. job 工具（Dart 薄适配器，design D3）

- [ ] 4.1 `job_output`（增量/结果，wait 超时不杀）/`job_kill`/`job_list` 进 ToolCatalog 与模板清单，调 sidecar 导出；未知 job_id 可归因。`test/integration` job 工具用例：增量读不重复、已结束拿 exit_code/status、wait 超时 job 仍活、未知 id 报错。

## 5. 完成通知触发轮（design D5，最重一块）

- [ ] 5.1 job 结束生成 `job-settled` 完成通知（署名区别于 agent 正文；job_id/exit_code/duration/输出 ref/status；failed/killed 也通知）。`test/unit` 通知署名/内容用例。判据：把通知当 agent 正文记历史则红。
- [ ] 5.2 单聊刺激触发轮：空闲→触发新轮主动回报；在跑→排队/轮边界注入不打断在途工具轮；与用户消息吸收式排序（不拒绝）；防循环预算（配置或有出处）。`test/integration` 用例：空闲触发回报、在跑不打断、通知+用户消息都吸收、通知触发轮受预算约束。判据：去掉防循环则无限循环用例红。

## 6. web 通用设置面 + 呈现（design D6）

- [ ] 6.1 独立通用设置面承载 grace 旋钮（**不动「恰好两项」菜单**）；v1 config.json 编辑兜底。web vitest + puppeteer 用例：grace 旋钮不在两项菜单、通用面可改 grace 生效、config 编辑兜底。判据：把 grace 塞进两项菜单则红。
- [ ] 6.2 通过 AliasAgent CLI 的 `agent.send` 发起受控长命令轮次，从同一数据根的实际界面核对运行中 job 和完成通知并截图。保留现有 Puppeteer 界面断言。

## 7. 文档同步与验证清单

- [ ] 7.1 用户文档：`Docs/user-guide/tools-command.md`（grace 转后台、job 工具、流式输出）、`Docs/user-guide/configuration.md`（`command.grace_ms` 键 + 缺省/范围）、通用设置面说明；`README.md` 索引同步。
- [ ] 7.2 文档守卫：user-guide 文案/配置键与代码 grep 一致（能失败的验收）。
- [ ] 7.3 验证清单逐层跑并贴实际输出：`flutter analyze`（改动文件无新增问题）→ `scripts/sync_sidecar_dll.ps1` 后全量 `flutter test`（含 3.1/4.1/5.x 与 `test/unit/openspec_proposal_test.dart` 守卫）→ `cmake --build sidecar/build/windows` + `ctest`（1.x/2.1 的 `sidecar/test`）→ web vitest + puppeteer（6.x）+ 截图视觉验收 → `integration_test` live（长命令转后台 + 完成通知主动回报，`--tags live`，截图 `read_image` 验收）→ `openspec validate` 通过。
