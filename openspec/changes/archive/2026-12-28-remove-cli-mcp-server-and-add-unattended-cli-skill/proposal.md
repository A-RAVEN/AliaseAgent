## Why

`aliasagent mcp-server` 是在阶段 F3（`2026-12-27`）在 `aliasagent` CLI 之上额外封装的一层本机 stdio MCP 服务端，与 `aliasagent dev-group` / `aliasagent participant` CLI 能力完全重叠。对于自带终端执行能力的外部编程 Agent（Antigravity、Claude Code、Codex 等）派发分钟级开发群任务的真实场景，它没有实质速度优势，反而持续占用宿主工具列表上下文、在 Windows 重编替换二进制时引入进程锁文件与旧版滞留风险，并导致后续 4 次 CLI 迭代（`rolePresets`、H1、K1、L1）每次都被迫双写 schema、实现与单测。

同时，在阶段 L 的无人值守长任务中，由于缺少一份独立可加载的纯 CLI 无人值守长任务 Skill，主 Agent 在多处适合委派给 AliasAgent 开发群的任务上直接动手修改，未能持续落实用 AliasAgent 承接开发任务的约定。用户于 `2026-12-28` 明确裁定将本变更列为**当前最高优先级**：彻底移除 `aliasagent mcp-server`、回归单一纯 CLI 入口，并落地纯 CLI 版无人值守长任务委派规范。

## What Changes

- **BREAKING · 彻底移除对外 `aliasagent mcp-server` 子命令（`rust/core-host/src/bin/aliasagent/`）**：
  - 删除 `rust/core-host/src/bin/aliasagent/mcp_server.rs`；
  - 从 `rust/core-host/src/bin/aliasagent.rs` 移除 `mod mcp_server` 与 `"mcp-server"` 命令分发（调用 `aliasagent mcp-server` 按未知子命令返回输入错误退出码 `2`）；
  - 清理 `rust/core-host/src/bin/aliasagent/dev_group.rs` 中仅由 `mcp_server.rs` 调用的死代码辅助函数（`run_delegate_wait_quiet`、`run_wait_quiet`），同时保留 CLI `dev-group` 全部 6 个子命令与 `participant::invoke_action_quiet`（CLI 等待仍不重复刷屏 stderr）；
  - 更新 `rust/core-host/src/bin/aliasagent/usage.txt` 与 `rust/core-host/src/bin/aliasagent/tests.rs`（移除 `mcp_server` 相关帮助与单测，补充回归断言确认 `usage()` 不再出现 `mcp-server` 且 `aliasagent mcp-server` 被拒绝）。
  - **严格保留边界**：仅移除 CLI 对外暴露的 `aliasagent mcp-server`，**绝不触碰** AliasAgent 核心与群成员作为 **MCP 客户端**连接外部 MCP 工具的能力（`rust/core-host/src/native/mcp/*`、`openspec/specs/mcp-client/spec.md`、`Docs/user-guide/mcp.md`），也**绝不触碰**外部 harness 内部回环桥 `/mcp/codex`（`rust/core-host/src/native/chat/external*`）。
- **落地纯 CLI 版无人值守长任务委派 Skill（`.agent/skills/` & `.claude/skills/`）**：
  - 新建 `.agent/skills/unattended-long-task/SKILL.md` 并同步镜像至 `.claude/skills/unattended-long-task/SKILL.md`；
  - 在 `.agent/skills/openspec-apply-change/SKILL.md` 与 `.claude/skills/openspec-apply-change/SKILL.md` 补充对 `unattended-long-task` 的显式入口引用；
  - 固化纯 CLI 协作模板（`aliasagent --profile <daily|dev> dev-group open/list/delegate-wait/wait/status/summary`、`--auto-start-background`、`--text-file` UTF-8 防转义）与三道可核门禁：① 实施前在 `tasks.md` 逐项标注归属（`[AliasAgent 开发群]` vs `[主 Agent]` + 原因），② 实施中在 `execution.md` 留存委派核对表（群 ID、委托 ID、实际执行者、跳过委派理由），③ 独立后审检查是否存在无合理依据跳过 AliasAgent 委派的情况。
- **同步文档、规则、主规格、失败方案台账与回归手册**：
  - 更新 `AGENTS.md`、`CLAUDE.md`、`README.md`、`Docs/user-guide/external-dev-workflow.md`、`Docs/user-guide/agent-management-cli.md`，全面改为纯 CLI 口径并指向 `unattended-long-task` skill；
  - 在 `Docs/rejected-approaches.md` 末尾追加第 31 条（记录「在已有终端的编程 Agent 场景下对 `aliasagent` CLI 额外封装 stdio `mcp-server`」被用户否决的原因、可核证据及唯一可重新考虑条件）；
  - 通过增量规格更新 `openspec/specs/agent-management-cli/spec.md` 与 `openspec/specs/user-documentation/spec.md`，并同步 `Docs/Regression/`（保留历史 `openspec/changes/archive/` 原件只读不动）。

## User-Facing Outcome & Real Usage Path

- **用户与外部 Agent 默认看到的体验**：对外只保留一套干净、统一的 `aliasagent` CLI（`dev-group` 6 个子命令 + `participant` 6 个受限动作 + `call`/`methods`/`task`/`mobile`），不再出现双轨入口或需要维护的 MCP 配置文件；不新增任何 GUI 按钮、表单或面板。
- **实际使用入口与验收依赖**：
  - 本地编译后的 `aliasagent.exe`（Rust 6-crate workspace 与 `shell/dist/` 同仓唯一开发版）+ 唯一开发版桌面壳 `E:/Projects/AliasAgent/shell/dist/AliasAgent.Desktop.exe --profile dev`（数据根 `%USERPROFILE%\.aliasagent-dev`，复用已有已获准网关模型配置，无需重新登录、不依赖手机真机）；
  - 可观察结果：① `aliasagent --help` 不再列出 `mcp-server`；② `aliasagent --profile dev mcp-server` 返回退出码 `2`；③ 在唯一开发版上用纯 CLI（`--auto-start-background` + `dev-group`）完成真实狗粮流程并核验 `mcp-client` / 常规 `dev-group` / 实窗截图无回退（`ALERTS=0`、零删聊天）；④ 仓库内 `.agent/skills/unattended-long-task/SKILL.md` 与 `.claude/skills/unattended-long-task/SKILL.md` 内容逐字节一致且通过全部仓库校验脚本。

## Capabilities

### New Capabilities
<!-- 本变更不新增独立产品能力规格，所有协议面变化均收口于现有主规格 -->

### Modified Capabilities
- `agent-management-cli`: 移除 `aliasagent mcp-server [--participant-only]` 本地 stdio MCP 模式及全部 `aliasagent_dev_group_*` / `aliasagent_participant_*` MCP 工具契约，保留全部纯 CLI `dev-group`（6 子命令、`rolePresets`、`--text-file`/`--text -`、双 ID `wait`、只读 `status`、`--auto-start-background`）与 `participant` 能力不变。
- `user-documentation`: 更新 `Docs/user-guide/external-dev-workflow.md`、`Docs/user-guide/agent-management-cli.md` 与 `README.md` 为纯 CLI 外部编程 Agent 协作流（移除 `aliasagent mcp-server` 配置与工具清单），保持 `Docs/user-guide/mcp.md`（MCP 客户端）不受影响。

## Impact

- **受影响代码与测试**：`rust/core-host/src/bin/aliasagent.rs`、`rust/core-host/src/bin/aliasagent/mcp_server.rs`（删除）、`rust/core-host/src/bin/aliasagent/dev_group.rs`、`rust/core-host/src/bin/aliasagent/usage.txt`、`rust/core-host/src/bin/aliasagent/tests.rs`。
- **受影响 Skill、规则与文档**：`.agent/skills/unattended-long-task/SKILL.md`（新增）、`.claude/skills/unattended-long-task/SKILL.md`（新增）、`.agent/skills/openspec-apply-change/SKILL.md`、`.claude/skills/openspec-apply-change/SKILL.md`、`AGENTS.md`、`CLAUDE.md`、`README.md`、`Docs/user-guide/external-dev-workflow.md`、`Docs/user-guide/agent-management-cli.md`、`Docs/rejected-approaches.md`、`Docs/Regression/*`。
- **零影响的保护区域**：`rust/core-host/src/native/mcp/*`（MCP 客户端）、`rust/core-host/src/native/chat/external*`（外部 harness 内部回环桥）、`rust/core-host/src/compaction_plan.rs`、`rust/core-host/src/native/store/database.rs`、`shell/`、`web/`、`sidecar/`、`android/` 与 `openspec/changes/archive/*` 均零修改。
