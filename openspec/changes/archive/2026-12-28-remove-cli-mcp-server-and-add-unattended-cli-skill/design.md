## Context

- `rust/core-host/src/bin/aliasagent/mcp_server.rs` 是在阶段 F3（`2026-12-27`）为 `aliasagent` CLI 的 `dev-group` 与 `participant` 子命令额外包装的本机 stdio MCP 服务端，当前暴露 12 个工具（`--participant-only` 暴露 6 个）。
- 实际使用表明，面向自带终端的外部编程 Agent（Antigravity、Claude Code、Codex 等）派发分钟级开发群任务时，直接调用原生 Rust CLI `aliasagent.exe`（单次启动耗时仅数十毫秒）在速度上与常驻 stdio MCP 无实质差异，且具备零常驻上下文 token 占用、支持 `--text-file` 免引号转义、可直接在终端复现排障、以及 Windows 重编二进制不锁文件等优势；而保留 `mcp-server` 导致后续 4 次 CLI 迭代每次都需要双写 schema、参数解析与单测。
- 另一方面，仓库中 `.agent/skills/` 与 `.claude/skills/` 尚未建立独立的无人值守长任务 Skill（相关约束散落在 `AGENTS.md` 与 `CLAUDE.md` 中），导致阶段 L 实际执行时多项边界清晰的改动被主 Agent 直接修改而未委派给 AliasAgent 开发群。

## Goals / Non-Goals

**Goals:**
- **单一纯 CLI 入口**：彻底删除 `aliasagent mcp-server` 子命令、源码模块、仅由其使用的死代码、帮助文案、相关单测、规格条目与用户文档段落，使外部编程 Agent 协作完全收口于 `aliasagent dev-group`（6 个子命令）与 `aliasagent participant`（6 个受限动作）。
- **固化纯 CLI 无人值守委派机制**：新增镜像同步的 `.agent/skills/unattended-long-task/SKILL.md` 与 `.claude/skills/unattended-long-task/SKILL.md`（并在双端 `openspec-apply-change/SKILL.md` 增加入口提示），把纯 CLI 委派命令模板和三道可核门禁（`tasks.md` 归属标注、`execution.md` 委派核对表、独立后审委派核查）制度化。
- **沉淀防复发决策**：更新 `AGENTS.md`、`CLAUDE.md`、`README.md`、`Docs/user-guide/{external-dev-workflow.md,agent-management-cli.md}`、主规格与回归手册，并在 `Docs/rejected-approaches.md` 追加第 31 条防后续 agent 再次提出给 CLI 套 stdio MCP server。

**Non-Goals:**
- **不动 MCP 客户端能力**：AliasAgent 核心与群成员作为 **MCP 客户端**连接外部 MCP 服务端的能力（`rust/core-host/src/native/mcp/*`、`openspec/specs/mcp-client/spec.md`、`Docs/user-guide/mcp.md`、`mcp_register_*`）完全不在本次移除范围，必须保持 100% 正常。
- **不动外部 harness 内部回环桥**：Codex / Antigravity 外部成员使用的核心内部 `/mcp/codex` Streamable HTTP 工具桥（`rust/core-host/src/native/chat/external*`、`openspec/specs/external-harness-agent/spec.md`）不在本次移除范围。
- **不改写历史归档与无关子系统**：`openspec/changes/archive/*` 保持只读不改；`compaction_plan.rs`、`database.rs`、`shell/`、`web/`、`sidecar/`、`android/` 零修改；不新增任何 GUI 控件。

## Decisions

### 1. 移除 `mcp_server.rs` 与死代码，精确保留 CLI 仍依赖的共享辅助函数
- **选择**：
  - 删除 `rust/core-host/src/bin/aliasagent/mcp_server.rs`；
  - 在 `rust/core-host/src/bin/aliasagent.rs` 删除 `mod mcp_server;`、命令白名单中的 `"mcp-server"` 与对应分支（此后 `aliasagent mcp-server` 自然落入未知子命令路径并返回退出码 `2`）；
  - 在 `rust/core-host/src/bin/aliasagent/dev_group.rs` 删除仅由 `mcp_server.rs` 调用的 `run_delegate_wait_quiet` 与 `run_wait_quiet`（清理 `run_delegate_wait_impl` / `run_wait_impl` 的冗余 `quiet: bool` 分支或保持简洁），确保 `cargo build` / `cargo test` **零编译器警告**；
  - **显式保留** `participant::invoke_action_quiet`（CLI `dev_group.rs` 轮询 `delegate`/`events`/`receipt`/`read` 仍使用它避免每轮轮询重复刷屏 stderr）与 `dev_group::ReceiptKey::Explicit`（`dev_group.rs` `run_delegate_wait` 及 CLI 单元测试仍使用它）。
- **备选方案**：保留 `mcp-server` 但标记为 deprecated。
  - **否决理由**：用户明确裁定不要再维护两套重叠入口；继续保留仍需维护代码、文档、规格和测试，违背减负与零双写目标。

### 2. 无人值守长任务 Skill 的落点与双端同步
- **选择**：
  - 在 `.agent/skills/unattended-long-task/SKILL.md` 创建标准 Skill（YAML frontmatter `name: unattended-long-task`、`description` 清晰写明无人值守长任务 / 批量执行 OpenSpec change 触发条件），并在 `.claude/skills/unattended-long-task/SKILL.md` 保存逐字节一致的镜像副本；
  - 在 `.agent/skills/openspec-apply-change/SKILL.md` 与 `.claude/skills/openspec-apply-change/SKILL.md` 的步骤说明中添加简短指向：执行长任务或批量 OpenSpec change 时，先加载 `unattended-long-task` skill 并遵守其中的纯 CLI 委派门禁；
  - Skill 内容聚焦纯 CLI 实战可执行规则（不照抄整份 `AGENTS.md`）：
    1. **禁止项**：严禁使用/推荐/新增 `aliasagent mcp-server`；严禁未授权启停日常正式版（**严禁对 `--profile daily` 传入 `--auto-start-background`**，`daily` 仅允许只读探测 `core.ping`，未运行绝不拉起）；严禁删藏开发版聊天；无人值守期间严禁触发登录；
    2. **分工与预标注门禁**：实施前在 `tasks.md` 每个实现/单测/文档条目显式标注 `[AliasAgent 开发群]` 或 `[主 Agent：理由]`；凡边界清晰的代码实现、重构、Bug 修复、单测编写、只读代码审查、调研与文档同步默认标 `[AliasAgent 开发群]`；
    3. **纯 CLI 标准操作模板**：说明如何只读探测已运行日常正式版（`--profile daily` 仅复用已运行实例，绝不传 `--auto-start-background`）或使用唯一开发版（后台编码委派可用 `--profile dev --auto-start-background`，异常时查 `logs/desktop-shell.log`；实窗 GUI 验收仍须在 `DesktopMonitor` 实时 stderr 监听下启动可见窗口），以及 `dev-group open`（套用 `dev-owner`/`dev-coder`/`dev-reviewer`）→ UTF-8 无 BOM 文件 `--text-file` + `dev-group delegate-wait` → 超时用 `dev-group wait` / `dev-group status` → `dev-group summary` 与 `git diff` 核查；
    4. **记录与复审门禁**：在 `execution.md` 必填「AliasAgent 委派核对表」（任务项 / 标注归属 / 群 ID / 委托 `requestId` / 实际执行者 / 跳过委派原因）；独立后审子 Agent 必须核对是否存在无正当理由跳过合理委派的情形，缺项或未交代理由时须在复审结论中明确指出；
    5. **主 Agent 边界**：提案/设计/前审修订、跨模块集成与冲突仲裁、唯一开发版原地构建与 `DesktopMonitor` 实时 stderr 告警监控下的实窗 GUI 验收、独立后审与整批终审、经用户授权后的本地 `git commit` 与正式版发布仍由主 Agent 负责。
- **备选方案**：只把规则追加写进 `AGENTS.md`。
  - **否决理由**：`AGENTS.md` 已经较长且承担全仓通用底线，实测阶段 L 已证明仅靠其中一段话容易在长任务实施中被忽略；独立 Skill 既可被 Agent 在长任务启动时显式加载，又能沉淀可直接复制执行的纯 CLI 模板与三道检查表。

### 3. 交互与核查分层（用户 / Agent / 开发者）
- **普通用户看到什么**：界面零变化，不增加按钮、弹窗或配置项；日常使用和阅读文档时只看到清晰的一套 `aliasagent` CLI，不再被多余的 MCP server 配置步骤干扰。
- **Agent 怎样协作**：外部编程 Agent 按 `unattended-long-task` skill 与 `Docs/user-guide/external-dev-workflow.md`，统一使用纯 CLI `aliasagent dev-group` 与 `aliasagent participant` 以真实外部身份在开发群派工、续等与查状态，零 MCP server 配置负担。
- **开发者在哪里查证**：通过 `aliasagent --help`、`cargo test --workspace`、`openspec validate --specs --strict`、`python scripts/sync_regression_cases.py --check`、`python scripts/check_native_sources.py`、双端 skill 逐字节一致性检查，以及唯一开发版原群真实上下文（`group.view` / `message.query` / `dev-group status`）核验。

### 4. 文档、规格与失败方案台账同步
- 修改 `openspec/specs/agent-management-cli/spec.md`（对 4 条含 MCP 措辞的需求执行 `RENAMED` + `MODIFIED`）与 `openspec/specs/user-documentation/spec.md`（`MODIFIED` 外部开发流文档需求）；
- 同步清理 `AGENTS.md`、`CLAUDE.md`、`README.md`、`Docs/user-guide/external-dev-workflow.md`（标题去掉「与本机 MCP 接入」，删去第 4 节 `mcp-server` 并补齐纯 CLI 与 `unattended-long-task` skill 衔接）、`Docs/user-guide/agent-management-cli.md`；
- 在 `Docs/rejected-approaches.md` 末尾按单行 Markdown 表格行格式（内容简明、禁行内换行拆表、禁行号、禁过程叙述）追加第 31 条（仅记实测与用户否决事实，写明「只有当真实目标外部宿主无 shell/CLI 能力且确需 stdio MCP 时才可重新考虑」）；
- 运行 `python scripts/sync_regression_cases.py` 与 `--check` 同步更新 `Docs/Regression/`。

## Risks / Trade-offs

- **[Risk] 误伤 AliasAgent 的 MCP 客户端或外部 harness 内部 `/mcp/codex` 桥** → Mitigation：实现与验收阶段分别核查 `git diff --stat`（确认 `rust/core-host/src/native/mcp/*` 与 `rust/core-host/src/native/chat/external*` 零改动），并运行全量 Rust 6-crate `cargo test --workspace` 验证全部 MCP 客户端与外部 harness 单元测试通过。
- **[Risk] 删除 `mcp_server.rs` 后 `dev_group.rs` / `participant.rs` 出现 `dead_code` 编译警告** → Mitigation：一并清理仅服务于 `mcp_server.rs` 的 `run_delegate_wait_quiet` 与 `run_wait_quiet`，并把 `cargo test --workspace` 零警告作为必过验收项。
- **[Risk] OpenSpec 规格中 `RENAMED` + `MODIFIED` 语法在 `openspec validate` 或归档合并时标题不匹配** → Mitigation：起草后立即运行 `openspec validate remove-cli-mcp-server-and-add-unattended-cli-skill --strict`，归档后再次运行 `openspec validate --specs --strict` 与 `python scripts/sync_regression_cases.py --check`。
- **[Risk] `.agent/skills/` 与 `.claude/skills/` 双副本漂移** → Mitigation：在任务与验证步骤中加入逐字节哈希对比检查（`Get-FileHash`），确保两端 `unattended-long-task/SKILL.md` 与 `openspec-apply-change/SKILL.md` 完全一致。

## Verification Plan

1. **模拟与静态回归（工程层）**：
   - `cargo test --workspace`（全量 6-crate，确认 CLI 单测通过、无 `mcp_server` 残留、0 编译警告；确认 `mcp` 客户端相关单测与 `external` 桥单测全部保持绿灯）；
   - `openspec validate remove-cli-mcp-server-and-add-unattended-cli-skill --strict` 与归档后 `openspec validate --specs --strict`；
   - `python scripts/sync_regression_cases.py --check` 与 `python scripts/check_native_sources.py`；
   - **两段式关键字归零巡检**（词表：`aliasagent mcp-server` / `mcp_server` / `aliasagent_dev_group_` / `aliasagent_participant_` / `--participant-only` / `autoStartBackground`，严格区分不误报受保护的 Codex 桥 `mcp_servers` 与 MCP 客户端 `native/mcp/launch.rs` 的 `mcp-server-filesystem`）：
     - 归档前扫描非测试代码（`rust/` 排除 `bin/aliasagent/tests.rs` 显式负例断言行、`web/`、`shell/`、`sidecar/`、`scripts/`）、双端 skills（`.agent/skills/`、`.claude/skills/`）、规则（`AGENTS.md`、`CLAUDE.md`）与用户指南（`README.md`、`Docs/user-guide/`）确认残留为 `0`（并核对 `tests.rs` 仅剩负例断言）；
     - 归档并同步 `sync_regression_cases.py` 后，对 `openspec/specs/` 与 `Docs/Regression/` 执行同词表归零巡检确认残留为 `0`；
   - 核对 `.agent/skills/unattended-long-task/SKILL.md` 与 `.claude/skills/unattended-long-task/SKILL.md`（以及双端 `openspec-apply-change/SKILL.md`）SHA-256 逐字节一致。
2. **真实用户路径验收（唯一开发版 + 同仓最新编译 `rust/core-host/target/debug/aliasagent.exe`）**：
   - **构建与同源核对**：经 `scripts/start_development.ps1 -BuildOnly`（或 `cargo build --locked --bin aliasagent --manifest-path rust/core-host/Cargo.toml --target-dir rust/core-host/target`）原地更新 `rust/core-host/target/debug/aliasagent.exe`（即 `scripts/aliasagent.cmd` 实际调用路径），记录其 SHA-256（不触碰日常正式版、不删任何开发版聊天）；运行 `scripts/aliasagent.cmd --help`（零 `mcp-server`/`--participant-only`/`autoStartBackground`）、`scripts/aliasagent.cmd --profile dev mcp-server`（exit `2` + stderr JSON）与 `scripts/aliasagent.cmd --profile dev mcp-server --participant-only`（exit `2` + stderr JSON）。
   - **Phase A（新二进制 `--auto-start-background` 冷端口实测）**：确认端口 `16706` 空闲（绝不触碰 `daily` `16705`），使用新编 `scripts/aliasagent.cmd --profile dev dev-group list --workspace E:\Projects\AliasAgent --auto-start-background` 验证同源分离拉起 `E:/Projects/AliasAgent/shell/dist/AliasAgent.Desktop.exe --profile dev --background`、`core.ping` 就绪与 `logs/desktop-shell.log` 零异常，随后 `core.shutdown` 优雅停机并确认 `16706` 释放。
   - **Phase B（`DesktopMonitor` 实时 stderr `ALERTS=0` 实窗验收）**：可见启动唯一开发版 `E:/Projects/AliasAgent/shell/dist/AliasAgent.Desktop.exe --profile dev`（数据根 `%USERPROFILE%\.aliasagent-dev`），使用本轮新编 `scripts/aliasagent.cmd` 执行 `--profile dev call mcp.status --empty`（确认 MCP 客户端能力完好）并实际在 `--profile dev` 以纯 CLI 发起一次新的开发群委托（`dev-group open` 或既有开发群 `dev-group delegate-wait --text-file` + `status` + `summary`，复用已获准网关模型），通过 `group.view` / `message.query` 核对原群真实上下文原件，使用 `scripts/capture_windows_release_window.ps1` 保存只读实窗截图至 `build/history-review/stage-m-dev-accept.png`，经 `core.shutdown` 优雅退出并确认端口 `16706` 释放。
   - 明确阻塞条件：若本机未就绪网关凭据或唯一开发版启动告警，则保留待验/先修弹窗，不以单测或旧二进制执行结果替代新二进制真实路径结论。
