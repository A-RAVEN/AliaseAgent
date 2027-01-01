# Tasks: fix-coordinator-handoff-and-daily-shutdown-guard

> **委派约定**：遵守 `.agent/skills/unattended-long-task/SKILL.md`，每项均已预标注归属。前两项 Core 修复互不依赖、文件零交集，可由统筹群并行拉起两个 `git_worktree` 子群同步推进；试跑成果合回、统一门禁、唯一开发版实窗验收与关闭 GitHub Issue 由主 Agent 把关。

## 1. Rust Core 修复（并行无依赖两路，文件零交集）

- [x] 1.1 `[AliasAgent 统筹群 / 并行子群 A]` 修复 Issue #2（`work_turn_conflict` 单向化）：修改 `rust/core-host/src/native/chat/work.rs`（仅在 `action == "claim"` 时拒绝同 `turn_key` 内已有 `publish`），移除 `rust/core-host/src/native/chat/tests.rs:894-899` 过时的逆向断言（保留 `next-step` 既有 `member_busy` / `list` 长度 / `release` 重领断言不变），并新增独立单测覆盖 `claim(W1) -> publish(W2)` 放行与 `claim(W1) -> publish(W2) -> claim(W2)` 仍拒 `work_turn_conflict`；实跑 `cargo test --locked --manifest-path rust/core-host/Cargo.toml --bin aliasagent-core work_`（`-D warnings`）全绿。
- [x] 1.2 `[AliasAgent 统筹群 / 并行子群 B]` 修复 Issue #3（同父群只读 `group_external_read(requestId)`）：修改 `rust/core-host/src/native/chat/cross.rs`（`public_read` 放行同父群非 `@caller` 未撤销参与者按 `requestId` 定向只读查询同一目标子群的委托状态与公开消息，不放宽 `jobs` 管理权限），并补齐正反例单测（同父群只读审查员通过、跨父群/`@caller`/已撤销发起方/已撤销调用方仍拒 `invalid_reference`）；实跑 `cargo test --locked --manifest-path rust/core-host/Cargo.toml --bin aliasagent-core cross`（`-D warnings`）全绿。

## 2. 合入方案 B 试跑成果（CLI 日常版关停保护 + G1c 工作流接入指南）

- [x] 2.1 `[主 Agent：精准挑拣已验通提交，避免误带临时规划文档]` 将 `E:\Projects\AliasAgent-Work\AliasAgent` 中已验证的两笔成果合回正式主仓 `E:\Projects\AliasAgent`（仅包含 `063388a4` 的 5 个文件：`rust/core-host/src/bin/aliasagent.rs`、`usage.txt`、`tests.rs`、`external_guide.rs`、`scripts/install_windows_release.ps1`，以及 `7b8f8310` 的 `Docs/user-guide/workflow-onboarding.md`；明确**不合入**临时规划文件 `Docs/trial-plan-parallel-workflow.md`，并**同步删除 `Docs/user-guide/workflow-onboarding.md` 第 179 行指向 `../trial-plan-parallel-workflow.md` 的断链条目**，确认全文无残留引用）。

## 3. 全仓离线门禁与规格同步

- [x] 3.1 `[主 Agent：全仓门禁]` 运行 `RUSTFLAGS='-D warnings' cargo test --locked --manifest-path rust/core-host/Cargo.toml -- --test-threads=1`（覆盖 Core 全量 + CLI 48+ 用例），确认 0 失败、0 警告。
- [x] 3.2 `[主 Agent：规格与回归同步]` 运行 `openspec validate fix-coordinator-handoff-and-daily-shutdown-guard --strict`、`python scripts/sync_regression_cases.py`（及 `--check`）与 `python scripts/check_native_sources.py`，确认全部通过。

## 4. 唯一开发版真实用户路径验收、独立后审与关闭 Issue

- [x] 4.1 `[主 Agent：唯一开发版实窗验收]` 原地执行 `.\run.bat -BuildOnly` 构建唯一开发版 `E:\Projects\AliasAgent\shell\dist\AliasAgent.Desktop.exe`，在 `desktop_alerts.ps1` 实时 stderr 监听下启动 `--profile dev`（`16706`，`%USERPROFILE%/.aliasagent-dev`，日常正式版 `16705` 零触碰）：
  - 实测新编 `aliasagent.exe --profile daily call core.shutdown --empty` 在连接前直接返回退出码 `2`（零触碰 `16705`）；
  - 在唯一开发版真实统筹群中验证：① 统筹群主在认领/推进既有工单的同轮内直接发布新工单不再触发 `work_turn_conflict`；② 同父群只读审查员调用 `group_external_read(groupId, requestId)` 按委托 `requestId` 成功读回子群公开交付（非 `invalid_reference`）；从原群 `group.view` / `message.query` 核对真实工具调用原件，采集非交互只读窗口截图，确认 `desktop.alert == 0` 后经 `dev` `core.shutdown` 礼停并核验 `PORT_16706=0`、`PORT_16705=1`。
- [x] 4.2 `[主 Agent：独立后审与收尾]` 派独立未参与实施的只读子 Agent 复审代码 diff、实跑证据与原群原件，返回 `VERDICT: PASS` 后落盘 `execution.md`、归档 change，并通过 `gh issue close`（或反馈说明）关闭 [Issue #2](https://github.com/A-RAVEN/AliaseAgent/issues/2) 与 [Issue #3](https://github.com/A-RAVEN/AliaseAgent/issues/3)（附修复提交与验证摘要）。
