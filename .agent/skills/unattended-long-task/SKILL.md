---
name: unattended-long-task
description: 无人值守长任务与批量推进 OpenSpec change 的纯 CLI 协作流程。当需要连续多步实施、无人值守跑完一批任务，或把边界清晰的实现、重构、Bug 修复、单测、只读代码审查、调研与文档同步交给 AliasAgent 开发群时使用；含纯 CLI 委派命令模板、三道可核门禁与主 Agent 把关边界。
license: MIT
metadata:
  author: aliasagent
  version: "1.0"
---

# 无人值守长任务：用纯 CLI 委派 AliasAgent 开发群

用于多步骤长任务 / 批量推进 OpenSpec change 的无人值守执行。目标只有一个：**边界清晰的工作先交给 AliasAgent 开发群，且每一次委派或跳过都可核**。

**Input**：待实施的任务清单（通常是某个 OpenSpec change 的 `tasks.md`）。**Output**：产物 + 可核委派记录。

## 硬禁令（违反即返工）

1. **唯一入口是纯 CLI**：严禁使用、推荐或重新引入本机 stdio MCP 服务端（`mcp-server` 子命令）。`aliasagent` 只走 `dev-group` 与 `participant` 两条命令行入口。
2. **严禁对 `--profile daily` 传入 `--auto-start-background`**：日常正式版（`--profile daily`，数据根 `%USERPROFILE%\.aliasagent`）只允许只读探测 `core.ping` —— 已运行才复用，未运行绝不拉起。
3. **严禁删除、清空、隐藏、归档或迁移开发版聊天**：测试群、真实提问、失败与重试记录都必须留在唯一开发版（`--profile dev`，数据根 `%USERPROFILE%\.aliasagent-dev`）。
4. **无人值守期间严禁触发用户登录或任何弹窗**：需要凭据、授权或前台交互时停下来如实报告，绝不代替用户确认。
5. **严禁无保护异步等待（防 Agent 静默卡死）**：不得改动应用自身合理的阻塞/stdin 语义来掩盖 Agent 问题；Agent 侧必须守住三条铁律：① 所有非 daemon `run_command` 一律显式传入 `NotificationTimeoutSeconds`（短命令 30–60 秒、构建/测试 180–300 秒）；② 凡调用读取 stdin 的 CLI 且无正文时，一律显式传 `--empty` 或管道输入（如 `'{}' |`）；③ 凡结束回合等待任何后台命令或子 Agent 时，必须同时挂一个 `schedule(DurationSeconds=180..300, TimerCondition="any")` 一次性看门狗定时器（正常返回自动取消，异常卡死则在 3–5 分钟内强制唤醒核查并止损）。

## 纯 CLI 标准委派模板

### 1. 选环境

- 日常正式版**已在运行** → 直接复用：`--profile daily dev-group …`（先只读探测 `core.ping` 成功才继续）。
- 否则用唯一开发版 `--profile dev`。后台编码委派可加 `--auto-start-background`（仅 `daily`/`dev`，拒绝 `--profile test`；目标端口已有监听时绝不新起进程）；异常排查看 `%USERPROFILE%\.aliasagent-dev\logs\desktop-shell.log`。
- **GUI 实窗验收不属于无人值守**：必须在 `DesktopMonitor` 实时 stderr 监听下启动可见窗口（见 `AGENTS.md`），不得用后台托盘实例冒充。

### 2. 建群

```powershell
& .\scripts\aliasagent.cmd --profile dev dev-group open `
  --title "<任务主题>" --workspace "E:\Projects\AliasAgent" `
  --owner "开发群主:general:dev-owner" `
  --member "开发编码员:general:dev-coder" `
  --member "代码审查员:general:dev-reviewer" `
  --caller-id $env:ALIASAGENT_CALLER
```

角色预设 `dev-owner` / `dev-coder` / `dev-reviewer` 取自 `template.list` 的 `rolePresets`；配套使用**已获准网关模型或已登录 Codex 模板**，不用本地小模型。

#### 推荐成员构成与调用者策略

- **调用者身份清晰**：统一使用独立的 `Antigravity` 外部调用者（`caller.register`），不要借用与群成员模型重名的历史调用者（如 `Codex`）。
- **混合分层配员（`codex.auth.status = signedIn` 时优先）**：
  - `开发群主`（`dev-owner`）与 `代码审查员`（`dev-reviewer`）：优先使用高推理强度 Codex 模板（如 `Codex·Astra-6.3-High`），负责需求拆解、质量门禁与只读代码审查；
  - `开发编码员`（`dev-coder`）：常规 Web UI、文档、回归同步与普通单测优先使用高性价比网关模板（如 `general`）；
  - `核心编码员`（`dev-coder`，按需选配）：涉及核心 Rust 并发/状态机/锁、复杂异步测试夹具，或普通编码员在同一审查项连续返工时，改由/增派强模型模板（如 `Codex·Astra-6.3-High`）直接承担核心攻坚与深坑修复，避免强群主反复拆步骤带弱编码员耗费数十轮。
- **派工前置提示**：凡涉及 Rust 编译/测试的委派正文，直接附带项目内固定工具链路径（`CARGO_HOME=E:\Projects\AliasAgent\build\rust-toolchain\cargo`、`RUSTUP_HOME=E:\Projects\AliasAgent\build\rust-toolchain\rustup`），避免群内编码员耗时全盘扫描 `cargo.exe`。

### 2.5 并行多子群开发（Git Worktree / 多职能统筹群）

当一批任务中存在 **2 个及以上无强依赖、文件边界不重叠的模块或独立变更** 时，不再排队串行，改走 Git Worktree 隔离开发或统筹群并行子群：

- **单模块独立分支隔离**：`dev-group open` 追加 `--isolate git-worktree [--base-ref master] [--branch <分支名>]`，系统在源仓同级 `<repo>-worktrees/` 创建独立工作树（共享 `.git` 对象库，不重复克隆）；交付后经 `dev-group workspace-status` / `workspace-merge` / `workspace-reclaim` 合入并回收目录（聊天原件永久保留）。
- **多职能统筹群并行推进**：`dev-group open` 追加 `--allow-worktree-children` 并套用 `coordinator-owner` / `coordinator-planner` / `coordinator-reviewer` 预设（统筹群主模板须显式启用 `group_workspace_status`/`merge`/`reclaim`，审查员模板须显式启用 `group_workspace_status`）。先在统筹群定好接口契约与文件边界，再由统筹群主一次并行拉起多个 `git_worktree` 子群、先完先审、逐个受控合回主仓并回收；日常统筹中确认隔离子群已合入且无需继续留在活跃列表时，统筹群主可自主在 `group_workspace_reclaim` 传 `archiveGroup: true` 软归档旧子群（保留全部原件，开发版验收群除外）；全部合入后，再由主仓统一跑集成构建与唯一开发版实窗/Android 模拟器验收。

### 3. 派工并等待

需求正文写入 **UTF-8 无 BOM** 文件（`$OutputEncoding = [System.Text.UTF8Encoding]::new($false)`），再用 `--text-file` 提交，避免 Windows 终端的引号转义问题：

```powershell
& .\scripts\aliasagent.cmd --profile dev dev-group delegate-wait `
  --group $groupId --text-file .\requirement.txt --timeout-ms 600000
```

退出码 `5` 只是等待超时，委托**没有被撤销**：继续等，绝不重发委托。

```powershell
& .\scripts\aliasagent.cmd --profile dev dev-group wait --group $groupId --request-id $requestId --timeout-ms 600000
& .\scripts\aliasagent.cmd --profile dev dev-group status --group $groupId --request-id $requestId
```

`--request-id` 传回执里的 `clientRequestId` 或服务端 `requestId` 任一即可（CLI 先按 `clientRequestId` 查，仅在精确 not-found 时回退 `requestId`）；`status` 给出 `restartBlocked` / `hasUnknownOperation` 与标准 `group.work.resolve` 模板。

### 4. 核查交付

`dev-group summary --group <G> --request-id <ID>` 读正式工作与公开交付，叠加本地 `git diff` 与测试输出核对 —— 群内文字宣称不能代替实物。

## 三道可核门禁

1. **实施前预标注（`tasks.md`）**：每个实现 / 单测 / 文档条目都显式标 `[AliasAgent 开发群]` 或 `[主 Agent：具体理由]`。边界清晰的代码实现、重构、Bug 修复、单测编写、只读代码审查、调研与文档同步**默认**标 `[AliasAgent 开发群]`。
2. **实施中留账（`execution.md`）**：必填「AliasAgent 委派核对表」，逐项列出：任务项 / 标注归属 / 群 ID / 委托 `requestId` / 实际执行者 / 若跳过委派的具体原因。
3. **实施后复审**：独立后审子 Agent 必须核查是否存在**无合理依据跳过 AliasAgent 委派**的情形；核对表缺失或无故跳过，须在复审结论中明确指出。

## 主 Agent 边界（不委派）

OpenSpec 提案 / 设计 / 前审修订；跨模块集成与冲突仲裁；全仓门禁验证（全量测试、规格校验、同步脚本）；唯一开发版原地构建与实窗 GUI 验收；独立后审与整批终审；经用户授权后的本地 `git commit` 与正式版发布。

## 相关

- `AGENTS.md`（协作与验收红线）、`CLAUDE.md`（OpenSpec 分工）
- `Docs/user-guide/external-dev-workflow.md`（命令详解、退出码与 JSON 输出）
