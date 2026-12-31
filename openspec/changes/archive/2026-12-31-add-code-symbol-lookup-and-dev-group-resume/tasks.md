## 1. 轻量代码符号定位工具 `find_symbol`

- [x] 1.1 新增纯 Rust 模块 `rust/core-host/src/native/tools/symbols.rs`：实现 `query` 定义查找与 `path`-only 单文件大纲双模式（`path` 与 `root` 严格互斥），支持 Rust / C / C++ / C# / TypeScript / JavaScript / Python / Go / PowerShell，跳过单行与块级注释、排除常见构建/依赖目录、跳过 >2 MiB 与二进制文件，统一按 `(path, line)` 升序确定性排序，截断时输出返回条数与可照抄提示，并内置按 `(canonical_path, mtime, len)` 的有界文件缓存（上限 4,096 项）
- [x] 1.2 接入工具执行与权限链路：在 `rust/core-host/src/native/tools.rs`、`tool_definitions.json`、`chat/model.rs`（只读并行白名单）、`chat/work.rs`、`chat/work/automatic.rs`（含 `remember_read` 白名单）、`chat/work/proof.rs`（`label` / `auxiliary` / `resource_fields` / `identity` 缺省 `"."` / `sources`）、`store/templates.rs`（`DEFAULTS` 与 `dev-owner` / `dev-coder` / `dev-reviewer` `role_presets`）与 `store/template_fields.json`（`file-read` 工具组）注册并接入 `find_symbol`（保持 `video_tools.rs` 冻结历史快照 `base` 不动）

## 2. 纯 CLI 一键续跑命令 `dev-group resume`

- [x] 2.1 在 `rust/core-host/src/bin/aliasagent/dev_group.rs` 实现 `dev-group resume` 参数解析（含 `--request-id` / `--client-request-id` 别名）、确定性续跑提示拼装（`build_resume_prompt`）、前置守门（运行中或 `backgroundJobs` 非空向 stderr 退出 `4`；全量 `works[]` 存在 `restartBlocked`/`hasUnknownOperation` 或 `pendingDirectOperations` 非空在未结单过滤前向 stderr 退出 `4` 并附带 `resolveHint`；排除 `done`/`cancelled`/`withdrawn`/`rejected`/`failed` 后无未结单且无链错误且无 `--note` 向 stdout 幂等返回 `resumed: false`）、`--dry-run` 预览与正式 `participant delegate` + `wait_for_delegation_with` 等待流，并在 `execute()` 注册子命令（同步未知子命令提示为 7 项）
- [x] 2.2 同步更新 `rust/core-host/src/bin/aliasagent/usage.txt`（7 个子命令及 `resume` 用法）、`rust/core-host/src/external_guide.rs`、`Docs/user-guide/external-dev-workflow.md` 与 `Docs/user-guide/agent-management-cli.md`

## 3. 离线工程回归与静态校验

- [x] 3.1 为 `symbols.rs` 与工具接入补充单元测试（覆盖 7 类语言定义识别、单文件大纲、`path` 与 `root` 互斥、精确与模糊匹配、注释/二进制/构建目录跳过、截断提示、缓存命中与 mtime 变更失效、非法参数错误、只读并行、`proof.rs` `identity`/`sources`、`automatic.rs` `remember_read` 与 `rolePresets` / `file-read` 注册）
- [x] 3.2 为 `dev-group resume` 与 `external_guide` 补充纯 CLI 单元测试（覆盖参数校验、运行中及 `backgroundJobs` 非空拒绝、全量 `works[]` 重启阻塞及 `pendingDirectOperations` 拒绝、仅含 `done`/`cancelled`/`withdrawn`/`rejected`/`failed` 终态工单幂等返回、`--dry-run` 预览、续跑正文拼装、正常/超时/失败退出码及 `usage.txt` / `external_guide` 同步）
- [x] 3.3 运行全量离线校验并确认全绿：`cargo test --manifest-path rust/Cargo.toml`、`python scripts/check_native_sources.py`、`python scripts/sync_regression_cases.py`、`python scripts/sync_regression_cases.py --check`、`openspec validate add-code-symbol-lookup-and-dev-group-resume --strict`

## 4. 唯一开发版真实路径验收（与离线回归分开）

- [x] 4.1 原地构建并启动唯一开发版（`E:/Projects/AliasAgent/shell/dist/AliasAgent.Desktop.exe`，数据根 `%USERPROFILE%/.aliasagent-dev`，实时监听 stderr `desktop.alert`）：
  - **场景 A（真实模型调用 `find_symbol`）**：在开发版开发群内使用已获准网关模型真实触发 `find_symbol`（跨目录查询定义 + 单文件大纲），通过 `group.view` / `context.history` / `message.query` 核对真实工具调用与返回顺序无误、过程摘要记为 `符号定位`，并在同一可见窗口采集只读截图；
  - **场景 B（`dev-group resume` 真实预览、无待续幂等与续跑）**：对开发版已结单空闲群验证 `nothing_to_resume` 幂等零写入；对需续跑的开发版群运行 `aliasagent --profile dev dev-group resume --group <G> --dry-run` 验证只读预览零写入，再真实执行 `dev-group resume` 验证续跑委托送达、群主接手并在原群真实上下文与同窗截图读回（`restartBlocked` / `pendingDirectOperations` / `backgroundJobs` 异常态拦截由任务 `3.2` 离线单测确定性覆盖，不在开发版人为造重启故障）；
  - **失败判据**：任一真实验收出现 `desktop.alert`、工具未命中/顺序漂移、`--dry-run` 或 `nothing_to_resume` 误发消息、或原群上下文缺失即判失败，保留原群不删除，仅关闭本组进程并释放 `16706`。

## 5. 独立复审与归档

- [x] 5.1 实施完成后派未参与实现的独立只读子 Agent（`b41de19c`）复审源码改动、单测结果、唯一开发版原群真实上下文与实窗截图（`VERDICT: PASS`）；复审通过后归档本 change 并更新 `Docs/RoadMap.md` 与 `TODO.md`
