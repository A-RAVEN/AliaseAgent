## Context

1. **Issue `#6` 源码实查结论**：
   - `cross.rs:99-145` 与 `tool_definitions.json:91, 108-115` 规定：`default`/`shared` 工作区模式仅允许 `name`（禁止传 `rolePreset`）；只有 `workspaceMode == "git_worktree"` 允许 `rolePreset` 与可选 `templateName`，且允许的预设仅限 `dev-owner`、`dev-coder`、`dev-reviewer`。
   - `cross.rs:131`：`let target_template = opt(item, "templateName")?.unwrap_or(template.as_str());` 在 `coordinator-owner` 省略 `templateName` 时继承父群调用者的底层只读模板；`cross.rs:154-169` 直接求交写入 `overrides.toolsSubset`，不检查是否缺少核心写/执行工具。
   - `store.rs:23, 27`：`templates` 是私有模块，`store::resolved_tools`（重导出自 `video_tools::resolve`）从模板原始 `tools` 解析，不会因 `@local/codex` 外部执行器身份移除 `write_file`/`edit_file`/`run_command`（且 `chat/external.rs:225-241` 中群聊 Codex 依赖只读沙箱 + AliasAgent 工具桥获得写入和命令能力），因此网关模板与外部模板完全适用同一套 `resolved_tools` 校验与候选筛选。
   - 必须保留既有契约：`independent/tests.rs:909-920`、`aliasagent/tests.rs:487-494, 2340-2395` 及 `workspace_isolation.rs:1752-1798, 2017-2021`（父成员虽有只读 `overrides`，但底层模板具备开发工具时，子群继承底层模板应正常放行）。
2. **Issue `#7` 源码实查结论**：
   - `aliasagent.rs:521-536` 与 `dev_group.rs:1834-1848, 2985-3013` 已返回退出码 `5`，但存在三处实测与源码缺口：
     1. 首次 `resolve_receipt(...).await?`（`dev_group.rs:1700-1761`）在轮询循环之外，且每轮 `events`/`receipt` 未重新计算剩余预算套 `tokio::time::timeout`，底层普通 RPC 自身超时高达 300s（`aliasagent.rs:207-210`）；
     2. `dev_group.rs:2066, 2098`（`"正在等待委托完成，按 Ctrl+C 可停止等待"`）与 `:2915`（`"正在等待续跑委托完成，按 Ctrl+C 可停止等待"`）无条件写 `stderr`，触发 Windows PowerShell `$ErrorActionPreference = 'Stop'` 中断并折叠退出码为 `1`；
     3. 缺少 `dev-group` 超时退出码 `5` 单测与真实 `CARGO_BIN_EXE_aliasagent` 子进程集成测试（且真实子进程不能共享 `#[cfg(test)]` 内存凭据，在 Windows 下须通过独立临时凭据注册并在测试结束清理以走真实 `participant.hello`/`participant.invoke` 签名路径）。

## Goals / Non-Goals

**Goals:**
- `group_create_child(workspaceMode="git_worktree")` 绝不再静默建出缺少 `write_file`/`edit_file`/`run_command` 的“只读编码员”子群，并在拒绝时直接返回满足条件的候选模板名列表（仅模板名，零敏感字段）。
- `dev-group delegate-wait`/`wait`/`resume` 全链路（含首次 `resolve_receipt` 与每轮 `events`/`receipt`）严守 `--timeout-ms` 硬截止期，非 TTY 下静默等待进度提示，并通过真实子进程集成测试锁定 OS 退出码 `5`。

**Non-Goals:**
- 不扩大 `group_create_child` 允许的预设列表（仍仅限 `git_worktree` 下的 `dev-owner`/`dev-coder`/`dev-reviewer`），不改 `default`/`shared` 分支。
- 不改变 `participant create` / `dev-group open` 的既有收窄交集语义，不替模型自动猜测或静默替换收费模板。

## Decisions

### D1: `git_worktree` 三个 `dev-*` 预设必需工具契约与 `group_create_child` 硬校验
- 在 `rust/core-host/src/native/store/templates.rs` 新增 `pub(crate) fn preset_required_tools(name: &str) -> &'static [&'static str]`，并在 `rust/core-host/src/native/store.rs:27` 的 `pub(crate) use templates::{...}` 中重导出：
  - `"dev-coder"` → `&["write_file", "edit_file", "run_command"]`
  - `"dev-owner"` | `"dev-reviewer"` → `&["run_command"]`
  - 其他 → `&[]`
- 在 `rust/core-host/src/native/chat/cross.rs:154-170`（仅 `workspaceMode == "git_worktree"` 中合法 `dev-*` 预设的求交之后、`cross.rs:209` `admin::create` 之前）：
  - 取 `required` 中当前运行时已注册（`tools::available(t)`）的工具集合，校验其全部包含在 `narrowed`（`template_tools ∩ preset.tools`）中；
  - 若存在缺失工具 `missing`，遍历 `cfg["agent_types"]`，复用同一 `store::resolved_tools(&cfg, tmpl_cfg)` 筛选满足全部 `required` 工具的候选模板名（按名称排序，**仅输出模板名**，不按 provider 豁免或排除，绝不暴露 provider/model/凭据），直接返回 `Err(invalid(...))`：
    - 报错明确点名成员名、预设名、当前模板名与缺失工具列表，并附候选模板名列表（若配置中无满足条件模板，则提示管理员先为开发模板启用对应工具）；
    - 因在 `admin::create` 之前拒绝，天然零子群、零 worktree 残留。
- 同步更新 `rust/core-host/src/native/tool_definitions.json`（`group_create_child` `templateName` 说明）与 `templates.rs:399`（`coordinator-owner` 系统提示），提醒在 `git_worktree` 下为 `dev-coder`/`dev-owner`/`dev-reviewer` 显式传具备对应工具权限的 `templateName`。

### D2: `dev-group` 全链路硬超时、非 TTY 静默进度提示与子进程退出码锁定
- `rust/core-host/src/bin/aliasagent/dev_group.rs`：
  1. 引入 `use std::io::IsTerminal;`，在 `run_delegate_wait`（`:2066`）、`run_wait`（`:2098`）与 `run_resume`（`:2915`）三个生产入口的进度提示回调内仅当 `std::io::stderr().is_terminal()` 为 `true` 时输出等待进度提示（`"正在等待委托完成，按 Ctrl+C 可停止等待"` / `"正在等待续跑委托完成，按 Ctrl+C 可停止等待"`），保留单元测试单次回调断言（`aliasagent/tests.rs:762`）以及所有真实错误、退出码 `7` 未结单诊断和 `--auto-start-background` 回退警告不变。
  2. 在 `wait_for_delegation_with`（`:1742-1878`）参考 `aliasagent.rs:350-371` 的 `wait_task`：
     - 将首次 `resolve_receipt` 纳入同一 `deadline` 硬截止期（若 `resolve_receipt` 在剩余预算内超时，直接返回 `Ok((5, ...))` + `timedOut: true` 并保留已有可信请求标识）；
     - 循环内每次调用 `events` 与每次调用 `receipt` 之前都重新计算 `remaining = deadline.saturating_duration_since(Instant::now())`，剩余为 0 或 `tokio::time::timeout(remaining, ...)` 超时时立即跳出并返回 `Ok((5, ...))` + `timedOut: true`，维持原有非超时错误传播语义。
- 测试补齐：
  1. `rust/core-host/src/bin/aliasagent/tests.rs`：新增 `wait_for_delegation_with`（含首次回执慢响应超时与轮询超时）及 `run_resume_with`（以可续跑前置状态发起新委托后保持 `running` 至超时，避免被 `group_still_running` 退 4）的超时退出码 `5` 单测。
  2. `rust/core-host/tests/dev_group_cli.rs`（`#[cfg(windows)]`，明确非 Windows 当前无本机调用者凭据实现）：启动本地轻量 mock WS 服务（实现 `core.ping`、`group.list`、`group.chain`（返回非运行可续跑态，参照 `tests.rs:2108-2128`）、`group.work.list`、`group.task.get`、`participant.hello` + HMAC 验签 + `participant.invoke`），在测试开始时通过独立临时 UUID 注册 `AliasAgent/test/participant/<uuid>` 本机凭据并配 RAII `Drop` 守卫（`CredDeleteW`）确保无论成败均彻底清理、零残留且绝不触碰日常账号；用 `Command::new(env!("CARGO_BIN_EXE_aliasagent"))` 实跑 `delegate-wait`、`wait` 与 `resume`（基于可续跑前置态）超时场景，断言三者 OS 退出码严格为 `5`、stdout JSON 含 `"timedOut": true`、非 TTY 下 `stderr` 不含等待进度提示。
- 文档同步：
  - 在 `rust/core-host/src/external_guide.rs` 与 `rust/core-host/src/bin/aliasagent/usage.txt` 退出码说明后追加 Windows PowerShell `-Command` 折叠非零退出码注意事项（不修改既有命令示例断言）。

## Risks / Trade-offs

- **风险 1**：Windows 子进程测试若崩溃会否在凭据管理器留垃圾？
  - **缓解**：使用 RAII `Drop` 守卫（`CredDeleteW`）且仅在单个独立测试内创建 1 个临时 UUID，正常或断言失败 panic 均自动删除。
- **风险 2**：为什么不自动为 `group_create_child` 静默换用某个可写模板？
  - **缓解**：不同可写模板对应不同模型/费率，程序擅自替用户选计费模板违反 `AGENTS.md` 原则；明确拒绝并给出候选模板名列表，既彻底根除“只读编码员”空转，又零静默选模型风险。
