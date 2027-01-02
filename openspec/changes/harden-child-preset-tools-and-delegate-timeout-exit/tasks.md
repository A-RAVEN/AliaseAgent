## 1. `group_create_child` 预设必需工具硬校验与候选模板提示

- [ ] 1.1 在 `rust/core-host/src/native/store/templates.rs` 新增 `preset_required_tools(name)`（`dev-coder`: `write_file`/`edit_file`/`run_command`；`dev-owner` & `dev-reviewer`: `run_command`）并在 `rust/core-host/src/native/store.rs:27` 重导出；在 `templates.rs:399` `coordinator-owner` 提示词与 `rust/core-host/src/native/tool_definitions.json` `group_create_child` 的 `templateName` 描述中补充可写模板提醒。
- [ ] 1.2 在 `rust/core-host/src/native/chat/cross.rs:154-170`（`workspaceMode == "git_worktree"` 合法 `dev-*` 预设求交后、`admin::create` 前）校验 `narrowed` 是否包含全部已注册必需工具；缺失时直接拒绝建群（零子群/零 worktree 残留），报错点名缺失工具并复用 `store::resolved_tools` 附满足条件的候选模板名列表（仅模板名，不按 provider 豁免或排除，不泄露敏感信息）。
- [ ] 1.3 在 `rust/core-host/src/native/store/workspace_isolation.rs`（及 `cross.rs`）补充单元测试：覆盖只读底层统筹模板省略 `templateName` 建 `dev-coder` 被硬拒绝且返回候选模板名、显式传合法网关或 `@local/codex` 可写模板后成功且生效工具齐全、保留既有 `workspace_isolation`（父覆盖只读但底层模板可写）、`participant create` 与 `dev-group open` 测试契约。

## 2. `dev-group` 全链路硬超时、非 TTY 静默等待提示与退出码 `5` 锁定

- [ ] 2.1 修改 `rust/core-host/src/bin/aliasagent/dev_group.rs`：引入 `std::io::IsTerminal`，将 `run_delegate_wait`（`:2066`）、`run_wait`（`:2098`）与 `run_resume`（`:2915`）的等待进度提示收敛为仅 `stderr().is_terminal()` 时输出（保留真实错误、退出码 `7` 未结单诊断与 `--auto-start-background` 回退警告）；在 `wait_for_delegation_with` 将首次 `resolve_receipt` 及每轮 `events`/`receipt` 前重新计算的剩余预算全部纳入 `tokio::time::timeout`。
- [ ] 2.2 更新 `rust/core-host/src/external_guide.rs` 与 `rust/core-host/src/bin/aliasagent/usage.txt`，在退出码说明后追加 Windows PowerShell `-Command` 退出码与 `timedOut: true` 判别提示（保持既有 `external_guide.rs:264-279` 与 `aliasagent/tests.rs` 断言）。
- [ ] 2.3 在 `rust/core-host/src/bin/aliasagent/tests.rs` 补 `wait_for_delegation_with`（首次回执慢响应超时 + 轮询超时）与 `run_resume_with`（可续跑前置态发起新委托超时）退出码 `5` 单测；新增 `rust/core-host/tests/dev_group_cli.rs`（`#[cfg(windows)]`，使用独立临时测试调用者凭据 + RAII `Drop` `CredDeleteW` 清理，走真实 `participant.hello`/签名/`participant.invoke` 通道）实测 `CARGO_BIN_EXE_aliasagent` `delegate-wait`/`wait`/`resume` 超时返回 OS 退出码 `5`、`timedOut: true` 且非 TTY stderr 无进度提示。

## 3. 全量门禁、真实开发版验收与复审归档

- [ ] 3.1 先运行 `python scripts/sync_regression_cases.py` 同步 `Docs/Regression/`，再运行全量 Rust 6-crate `-D warnings` 测试（含 `dev_group_cli`）、`openspec validate --strict`、`sync_regression_cases.py --check`、`check_native_sources.py`。
- [ ] 3.2 原地更新唯一开发版（`16706`）完成真实路径验收（`desktop.alert = 0`）：
  - 在唯一开发版中对绑定有效 Git 仓库且启用 `workspaceIsolationEnabled: true` 的只读底层模板统筹父群，真实调用 `group_create_child(workspaceMode="git_worktree", rolePreset="dev-coder")`（省略 `templateName`）核实被硬拒绝且报错带候选可写模板名，改传合法可写模板后成功建群；
  - 在 Windows PowerShell 下带 `$ErrorActionPreference = 'Stop'` 运行完整命令 `aliasagent --profile dev dev-group delegate-wait --group <gid> --text "<prompt>" --timeout-ms 1500` 对运行中群触发超时，实测 `$LASTEXITCODE -eq 5`、`timedOut: true` 且不因 stderr 等待提示中断。
- [ ] 3.3 派未参与实施的子 Agent 独立复审最终交付并归档。
