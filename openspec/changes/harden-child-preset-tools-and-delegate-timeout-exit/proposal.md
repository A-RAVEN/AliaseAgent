## Why

在 1.9.3 统筹群实战中还暴露了另外两处明确的工具与 CLI 坑（GitHub Issues `#6` 与 `#7`）：

1. **`group_create_child` 静默建出“只读编码员”（Issue `#6`）**：
   - 当统筹群主（本身使用只读模板，如 `统筹群主`）调用 `group_create_child(workspaceMode="git_worktree")` 创建子群并给成员指定 `rolePreset: "dev-coder"` 却未显式传入 `templateName` 时，`cross.rs:131` 盲目继承调用者自己的只读模板；随后 `cross.rs:154-169` 取 `template_tools ∩ preset.tools` 时把 `write_file`、`edit_file`、`run_command` 全部静默裁光，既不报错也不提示，导致子群编码员空转多轮后全部受阻撤回、零代码产出。
   - 同时统筹群主没有任何工具可发现有哪些可写模板名，`tool_definitions.json` 与 `coordinator-owner` 提示词也未说明省略 `templateName` 会继承自身模板。
2. **`dev-group` 等待命令的硬超时边界与非 TTY 自动化体验缺口（Issue `#7`）**：
   - 经逐行核对源码，`aliasagent.exe` 在 `dev_group.rs:1834-1848` 与 `aliasagent.rs:521-536` 本身在超时分支确实返回退出码 `5`（`Ok((5, ...))`），但存在三处真实工程缺口：① `wait_for_delegation_with` 首次 `resolve_receipt(...).await?`（`dev_group.rs:1700-1761`）及轮询中的单次 `events`/`receipt` RPC 均未纳入 `--timeout-ms` 硬截止期（底层普通 RPC 超时可达 300s），响应迟缓时会拖超预算甚至返回连接错 `3`；② `dev_group.rs:2066, 2098, 2915` 无条件向 `stderr` 打印人类交互进度提示（`"正在等待委托完成，按 Ctrl+C 可停止等待"` / `"正在等待续跑委托完成，按 Ctrl+C 可停止等待"`），在非 TTY 自动化脚本（如 Windows PowerShell `$ErrorActionPreference = 'Stop'`）中会立刻触发终止错误并折叠退出码为 `1`；③ `dev-group` 缺少超时退出码 `5` 的单测与真实 `CARGO_BIN_EXE_aliasagent` 子进程集成测试，且指南未提示 Windows PowerShell `-Command` 折叠非零退出码为 `1` 的注意事项。

## What Changes

1. **`group_create_child`（`git_worktree` 三个 `dev-*` 预设）必需工具硬校验与候选模板提示（`rust/core-host`）**：
   - 在 `templates.rs` 新增 `preset_required_tools(name)` 并在 `store.rs:27` 重导出：限定作用于 `group_create_child(workspaceMode="git_worktree")` 实际允许的三个开发预设——`dev-coder` 必需 `["write_file", "edit_file", "run_command"]`，`dev-owner` 与 `dev-reviewer` 必需 `["run_command"]`（普通 `default`/`shared` 分支维持既有 `name`-only 与继承语义，不扩大允许的预设范围）。
   - 在 `cross.rs:154-169` 完成 `template_tools ∩ preset.tools` 求交之后、实际建群（`admin::create`）之前：若缺失任一已注册必需工具，**直接拒绝建群**（零子群、零 worktree 残留），报错点名成员名、预设名、当前模板名与缺失工具，并按同一 `store::resolved_tools` 筛选 `cfg["agent_types"]` 中满足全部必需工具的候选模板名称列表（仅模板名，不按 provider 豁免或排除，合法的网关与 `@local/codex` 开发模板一视同仁，绝不暴露 provider/model/凭据）。
   - 同步更新 `tool_definitions.json`（`group_create_child` 的 `templateName` 说明）与 `templates.rs:399`（`coordinator-owner` 角色说明）；不改变既有 `participant create` 与 `dev-group open` 的单测契约。
2. **`dev-group` 全链路硬超时预算、非 TTY 静默进度提示与 Windows 子进程退出码锁定（`rust/core-host`）**：
   - 将 `wait_for_delegation_with` 的首次 `resolve_receipt` 以及轮询内每次 `events`/`receipt` RPC 均纳入剩余 `--timeout-ms` 硬截止期（每次调用前重新计算 `remaining` 并用 `tokio::time::timeout` 约束，到期返回 `Ok((5, ...))` + `timedOut: true` 并保留已有可信请求标识）。
   - 仅当 `std::io::stderr().is_terminal()` 为 `true` 时，才在 `run_delegate_wait`（`:2066`）、`run_wait`（`:2098`）与 `run_resume`（`:2915`）打印等待进度提示；其他真实错误、退出码 `7` 未结单诊断与 `--auto-start-background` 回退警告保持原样不变。
   - 补齐 `aliasagent/tests.rs` 超时退出码 `5` 单测与 `rust/core-host/tests/dev_group_cli.rs`（`#[cfg(windows)]` 使用独立临时 `AliasAgent/test/participant/<uuid>` 本机凭据并在 RAII `Drop` 中彻底删除，零残留、不依赖日常账号），实测 `CARGO_BIN_EXE_aliasagent` 三个等待子命令在超时场景下返回 OS 退出码 `5`、`timedOut: true` 且非 TTY 无进度提示输出。
   - 更新 `external_guide.rs` 与 `usage.txt`，在退出码说明后追加 Windows PowerShell `-Command` 注意事项（建议末尾加 `; exit $LASTEXITCODE` 或同步检查 stdout JSON `timedOut: true`）。

## Capabilities

### Modified Capabilities
- `coordinator-group-workspace-workflow`: `group_create_child(workspaceMode="git_worktree")` 为子群成员应用 `dev-coder`/`dev-owner`/`dev-reviewer` 时执行必需工具硬校验，缺失时拒绝建群并给出满足条件的候选模板名列表。
- `agent-management-cli`: `dev-group delegate-wait`/`wait`/`resume` 全链路（含首次回执查询与每轮轮询）遵守硬超时上限、非 TTY 下静默等待进度提示（保留真实错误/未结单诊断/后台回退警告）、由子进程集成测试锁定超时退出码 `5`，并在指南中补充 Windows PowerShell 退出码提示。

## Impact

- 仅修改 Rust 核心与 CLI：`rust/core-host/src/native/store.rs`、`rust/core-host/src/native/store/templates.rs`、`rust/core-host/src/native/chat/cross.rs`、`rust/core-host/src/native/tool_definitions.json`、`rust/core-host/src/native/store/workspace_isolation.rs`、`rust/core-host/src/bin/aliasagent/{dev_group.rs,usage.txt,tests.rs}`、`rust/core-host/src/external_guide.rs` 与新增 `rust/core-host/tests/dev_group_cli.rs`。
- 零 C++ Sidecar 改动、零 Web 改动、零数据库 schema 变更。
