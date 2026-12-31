## Context

AliasAgent 当前以群为基本工作区单位（`sessions.workspace` 由群内全部成员共享），且支持父子群协作（`group.child.create`）、软归档保留聊天历史（`group.archive`）与纯 CLI 外部协作（`dev-group`）。但此前缺少「群级隔离工作区」的统一生命周期管理：用户或外部 Agent 想让两个开发群并行修改同一仓库时，必须手工执行 `git worktree add`、拼接目录路径、建群、逐个检查 `git status`/`diff` 与手工 `git worktree remove`。

我们在独立实验仓 `E:\Projects\aliasagent-g1-worktree-exp` 上完成了双 Worktree 并行实战实验（见本次会话实验报告 `04-experiment-report.md`），验证了以下关键事实：
1. 现有 `sessions.workspace`、L1 `AGENTS.md` 根路径解析（内部成员经 `prompt_layers.rs` 加载各自 Worktree 根，Codex 外部执行器走 `external_harness_native_discovery`）、双群并发工具调用与 Worktree `.git` 指针文件只读命令（`git status`/`git diff`）均运行正常，零 `.git/index.lock` 冲突；
2. 在 Windows 上，即使开发版核心与桌面壳保持运行，对空闲群的干净 Worktree 执行 `git worktree remove` 也不会被 AliasAgent 句柄锁占，且 `group.view`、`dev-group summary`、`message.query` 仍可完整读回历史；
3. 实验同时暴露出一个真实产品缺口：`chat/model.rs` 的 `Config::load` / `load_with` / `load_from` 在加载群配置时硬校验 `workspace.is_dir()`，导致 Worktree 被回收后，共用 `chat::prompt_layers_for` 的只读诊断接口 `prompt.layers.inspect` 直接返回 RPC `-32602: 工作路径不可用`，`group.view` 也把 `promptLayers` 吞为空数组 `[]` 而丢掉 L0/L2/L3/L4 元数据。

## Goals / Non-Goals

**Goals:**
1. 建立**后端中性**的群级隔离工作区元数据表 `group_workspaces`，一期实现 `git_worktree` 后端，覆盖「创建 → 只读状态摘要 → 安全回收」三段生命周期。
2. 保持隔离粒度为**群（而非成员）**：同一开发群内群主、编码员、审查员共享同一个 Worktree，零群内合并冲突；不同并行任务通过新建群或子群物理隔离。
3. **显式汇合、安全回收、永久保留聊天历史**：系统只提供只读分支/脏树状态摘要，绝不静默自动 `git merge`；回收工作区严格与聊天记录、工具记录、摘要、工单解耦，绝不删改或隐藏历史会话。
4. 修复只读诊断路径（`prompt.layers.inspect` 与 `group.view`）对已回收或缺失工作区目录的降级行为，并返回 `reclaimed` 态的清晰写保护提示。
5. 提供纯 CLI 完整闭环（`dev-group open --isolate git-worktree`、`dev-group workspace-status`、`dev-group workspace-reclaim` 及底层 RPC）与极简 Web 入口（建子群三选一、头部紧凑分支/回收标记、群设置一处状态与安全回收入口）。

**Non-Goals:**
- 不实现自动 `git merge`、`git rebase`、冲突解决或远程 `git push`。
- 不实现“文件快照 + 一键回滚”。
- 一期不实现非 Git 目录的 `isolated_dir` 目录拷贝与提升（仅在 schema 与接口枚举预留，传入时返回清晰未支持错误）。
- 一期不强行接管大型项目的 `CARGO_TARGET_DIR` 或 `node_modules` 构建缓存共享（避免并发编译锁冲突，待后续按真实大型项目实测评估）。
- 不新增 `mcp-server` 或向聊天栏/附件菜单堆砌 Git 命令按钮。

## Decisions

### D1：核心元数据表 `group_workspaces`（与 `sessions` 解耦、后端中性）
- **决策**：在 `store/database.rs` 新增幂等建表 `group_workspaces`：
  ```sql
  CREATE TABLE IF NOT EXISTS group_workspaces (
    session_id TEXT PRIMARY KEY REFERENCES sessions(id) ON DELETE CASCADE,
    mode TEXT NOT NULL,            -- 'git_worktree' (一期支持); 预留 'isolated_dir'
    source_root TEXT NOT NULL,     -- 源仓库根（规范化绝对路径，git rev-parse --show-toplevel）
    workspace_path TEXT NOT NULL,  -- 实际绑定到 sessions.workspace 的隔离目录绝对路径
    branch TEXT,                   -- git_worktree 对应的分支名（如 aliasagent/<slug>）
    base_ref TEXT,                 -- 创建时的基线引用/提交（如 main 或 HEAD SHA）
    state TEXT NOT NULL,           -- 'active' | 'reclaimed'
    created_at INTEGER NOT NULL,
    reclaimed_at INTEGER
  );
  ```
- **理由**：普通共享工作区的群无需写此表（零迁移、零负担）；采用独立表而非往 `sessions` 塞大量 Git 专用列，既向后兼容，又为未来非代码目录 `isolated_dir` 复用同一套 `state`（`active`/`reclaimed`）和生命周期事件打好基础。
- **替代方案**：把 `branch`/`base_ref` 直接加到 `sessions` 表。放弃原因：会把核心会话表和 Git 概念永久耦合，且非隔离群全是 NULL 冗余列。

### D2：Worktree 目录布局与分支命名约定
- **决策**：
  - 当 `workspaceIsolation.mode == "git_worktree"` 时，核心先校验 `sourceRoot`（`group.create` 取传入 `workspace`，`group.child.create` 可继承父群的 `source_root` 或 `sessions.workspace`）位于合法 Git 仓库内，并经 `git rev-parse --show-toplevel` 归一化为 `source_root`。
  - 默认目标目录建在**仓库同级目录** `<parent>/<repo-name>-worktrees/<slug>`（其中 `<slug>` 由群标题清洗的短 ASCII 标识 + 6 位随机短串构成，保证唯一、无路径穿越、不污染主仓 `git status` 且不被主仓搜索/构建误扫）。
  - 默认分支名为 `aliasagent/<slug>`（允许调用方通过 `branch` 显式指定，创建前校验不与现有分支/worktree 冲突）；`baseRef` 默认取源仓库当前 `HEAD`（若在具名分支上则记录该分支名，否则记录 `HEAD` SHA）。
  - **事务与回滚**：先完成源仓库与参数预检（要求 Git ≥ 2.17），再执行 `git worktree add -b <branch> <workspace_path> <base_ref>`；若 `git worktree add` 中途失败（如 `post-checkout` 钩子报错）或后续 SQLite 建群事务失败，均检查本次已创建的目录与分支并立即执行 `git worktree remove --force <workspace_path>` 与 `git branch -D <branch>` 清理残留（若清理本身失败则明确报告残留路径，绝不静默吞错）。
- **替代方案**：把 worktree 放在 `<repo>/.aliasagent-worktrees/` 并修改 `.git/info/exclude`。放弃原因：部分 IDE、测试扫描器与用户手工 `rg`/`glob` 仍可能误扫子目录，同级目录更干净（也在本次独立实验中验证无问题）。

### D3：三层视角交互设计（遵循第一原则）
- **普通用户看到什么**：
  1. 在 `GroupLinks` 点“建子群”时，若父群工作区属于 Git 仓库，看到清晰三选一单选组：**应用默认目录 / 共享父群目录 / 新建隔离工作区（Git Worktree）**（无冗余 Git 参数输入框；需要指定分支/基线的高级用法留在 CLI）。
  2. 隔离群头部显示紧凑标识：活跃态显示分支名（如 `分支 aliasagent/parser-a1b2c3`），回收态显示 `工作区已回收（只读历史）`。
  3. 群设置/工作区区域对活跃隔离群提供一处“查看分支状态与回收”入口：展开后读取 `group.workspace.status` 展示改动文件数、领先/落后提交数与变更文件摘要，以及“安全回收工作区”按钮（检测到未提交改动时明确警示并要求二次勾选“放弃未提交改动并强制回收”；可选联动“同时归档此群”）。移动端保持只读提示“仅电脑端可管理”。
- **Agent 怎样协作**：
  - 群内所有成员无需知道 Worktree 内部细节，照常在绑定的 `sessions.workspace` 内读写与执行命令；父群或外部统筹 Agent 通过纯 CLI（`dev-group open --isolate git-worktree` / `dev-group workspace-status` / `dev-group workspace-reclaim`）完成并行开群、状态巡检、显式合并决策与收尾回收。
- **开发者在哪里查证**：
  - `group.list` / `group.view` 返回可选 `workspaceIsolation` 摘要字段（`mode`, `state`, `branch`, `baseRef`, `sourceRoot`, `workspacePath`, `reclaimedAt`；配对移动端照例剥离主机绝对路径 `sourceRoot`/`workspacePath`）。
  - `group.workspace.status` 返回实时 Git 只读状态快照（同时包含已提交分支差异 `git diff --stat <baseRef>...HEAD` 与未提交工作区变更摘要 `dirty`/`dirtyFiles`）；`prompt.layers.inspect` 即使在回收后也能正常返回完整层诊断（内部成员且开启工作区规则时 L1 标 `skipped: workspace_unavailable`）。

### D4：安全回收与 `reclaimed` 态写保护
- **决策**：
  - `group.workspace.reclaim`（参数：`groupId`, `force?: bool`, `deleteBranch?: bool`, `archiveGroup?: bool`）按固定顺序执行：
    1. 校验该群存在 `group_workspaces` 记录；若已为 `reclaimed`，幂等返回已回收结果（不报错、不重复操作）。
    2. 校验群处于空闲态（复用 `core.is_busy(id)`、`check_stopping`、`chat::idle(id)`，运行中直接拒绝返回 `busy:` 错误）；若传 `archiveGroup: true` 且群尚未归档，**在移除目录前**先复用 `archive_ready` 预检归档条件，不满足直接拒绝且不删目录。
    3. 检查 `workspace_path`：若目录仍存在，未传 `force: true` 时必须确保 `git status --porcelain` 为空，否则拒绝并返回脏文件数与提示（不误删未提交代码）；干净或 `force: true` 时执行 `git -C <source_root> worktree remove [--force] <workspace_path>`。若目录已被用户手工删除，则执行 `git -C <source_root> worktree prune` 清理 Git 内部元数据并继续完成状态转换。
    4. 目录成功移除后，**立即提交数据库事务**：将 `group_workspaces.state = 'reclaimed', reclaimed_at = now_ms()`，若 `archiveGroup: true` 同事务写入软归档（绝不允许后续可选删分支失败导致目录已删但库仍 `active`）。
    5. 若 `deleteBranch: true`，在库状态落盘后执行分支删除：非 `force` 用 `git branch -d`，传 `force: true` 用 `git branch -D`；若安全删除 `-d` 因分支未合并失败，保留分支、不回滚 `reclaimed`，并在返回 JSON 中附带明确 `branchDeleteWarning`。
    6. 发送现有 Web 监听事件 `group.settings.changed`（联动归档时同步发送 `session.list.changed`）刷新可见窗口。**严禁删除或修改** `sessions`、`messages`、`group_work`、`summaries` 或任何历史记录。
  - **写保护与换绑边界**：对 `state = 'reclaimed'` 的群发起新的群聊发送/模型执行（`chat.send` / `group.send` / 外部委托）时，在入队前确定性拒绝并返回清晰指引（“该群隔离工作区已回收，当前仅保留只读历史；如需继续开发，请先通过 `group.setWorkspace` 重新绑定可用工作区”）。对 `state = 'active'` 的活跃隔离群调用 `group.setWorkspace` 或单成员兼容入口 `session.setWorkspace` 切换到其他目录时，确定性拒绝并提示先安全回收工作区（避免实际工作目录与 `group_workspaces` 脱节）；当对 `reclaimed` 群显式调用 `group.setWorkspace` 绑定新目录时，在同一数据库事务中更新 `sessions.workspace` 并解除旧的 `reclaimed` 隔离限制，恢复可写。
  - **群删除边界**：在 `sessions::delete` / `sessions::handle` 共用删除入口按会话实际隔离状态统一拦截 `group.delete` 与兼容入口 `session.delete`——只要该群存在 `state = 'active'` 隔离工作区，均拒绝直接删库并提示先安全回收工作区（防止 `ON DELETE CASCADE` 删记录却留下孤儿 Worktree 与未提交代码丢失）。

### D5：修复 `prompt.layers.inspect` 与 `group.view` 的缺失工作区降级
- **决策**：在 `rust/core-host/src/native/chat/model.rs` 的 `Config::load` / `load_with` / `load_from` 中将工作区目录校验拆分为两种模式：`require_workspace_dir: true`（用于真实发消息/执行模型回合，保持原有严格拦截）与 `require_workspace_dir: false`（供 `chat.rs::prompt_layers_for` 只读诊断共用，目录不存在时仍允许构造 `Config` 并交给 `prompt_layers.rs:162-181` 按既有优先级自然产出结果：外部执行器与已关闭工作区规则的成员保持原专有原因，内部成员且开启工作区规则时返回 `L1: skipped (workspace_unavailable)`，同时保留 L0/L2/L3/L4 全部层结果）。
- **理由**：直接消除实验 C7 暴露的真实缺陷，改动极小、不弱化运行期安全校验，同时让 `group.view` 在回收后不再把 `promptLayers` 吞成空数组 `[]`。

### D6：外部调用者边界、移动端准入与 CLI 组合
- `dev-group open` 新增 `--isolate git-worktree`（及可选 `--base-ref <ref>`、`--branch <name>`）：若传 `--isolate git-worktree` 但未传 `--workspace`，直接报输入错（exit `2`）；构造 `group.create` 请求体中的 `workspaceIsolation` 字段，核心返回实际创建好的 Worktree 路径与分支信息并回传给 CLI JSON 输出。
- `dev-group workspace-status --group <id>` 与 `dev-group workspace-reclaim --group <id> [--force] [--delete-branch] [--archive]` 直接调用 `group.workspace.status` / `group.workspace.reclaim` 并以清晰 JSON 输出，无需外部 Agent 手拼底层 RPC。
- **配对移动端边界（`native/rpc.rs` + Store 双处落实）**：在 `native/rpc.rs` 白名单中只读放行 `group.workspace.status`（并在响应侧剥离 `sourceRoot`、`workspacePath` 等本机绝对路径），拒绝 `group.workspace.reclaim` 以及在 `group.create`/`group.child.create` 传入 `workspaceIsolation`，同步在 `group.list`/`group.view` 移动端投影中剥离本机绝对路径。

## Risks / Trade-offs

- **[Risk] Windows 文件句柄短暂占用导致 `git worktree remove` 失败** → Mitigation：回收前强制校验群空闲且无活跃后台 `run_command` 作业；若仍遇外部进程（如用户打开的终端/编辑器）占锁，原样返回可读错误并保持 `group_workspaces.state = 'active'` 不破坏状态一致性，方便用户关掉占用窗口后重试。
- **[Risk] `group.create` 幂等重放（相同 `clientRequestId`）可能重复创建 Worktree** → Mitigation：在执行 `git worktree add` 之前先查既有 `clientRequestId` 幂等记录；若已存在则直接返回原创建结果，绝不二次调用 Git。
- **[Risk] 大型 Rust/Node 仓库冷建 Worktree 带来磁盘与首次编译开销** → Mitigation：一期明确不自动共享 `CARGO_TARGET_DIR`（避免并发编译锁排队/损坏），在文档和状态信息里如实展示 Worktree 路径以便高级用户按需自行配置环境变量；后续再单独评估缓存策略。
- **[Risk] 用户在仓库外手工删除了 Worktree 目录或分支** → Mitigation：`group.workspace.status` 如实报告 `exists: false` 而不崩；`group.workspace.reclaim` 检测到目录缺失时自动 `git worktree prune` 并正常转入 `reclaimed` 态。

## Migration Plan

- SQLite `group_workspaces` 为纯增量建表（`CREATE TABLE IF NOT EXISTS`），对现有所有会话与群零破坏；未写入记录的既有群自动视为 `shared` 模式。
- 回滚策略：不删数据表即可回退到旧版本核心（既有群的 `sessions.workspace` 仍是合法普通路径，聊天历史不受任何影响）。

## Acceptance & Verification Strategy

- **Rust 单元与集成测试（隔离临时 Git 仓）**：覆盖 `group_workspaces` 建表、合法 Git 仓创建 Worktree + 失败自动回滚 + `clientRequestId` 幂等不重创、非 Git 目录拒绝、只读 `group.workspace.status`（干净/脏树/ahead-behind/手工删目录）、`group.workspace.reclaim`（运行中拒绝、脏树无 `force` 拒绝、干净回收、强制回收、幂等重放、`deleteBranch` 与 `archiveGroup`、回收后写保护与 `group.setWorkspace` 恢复）、`prompt.layers.inspect` 与 `group.view` 回收后优雅降级（`L1: skipped, workspace_unavailable` + L0/L2/L3/L4 保留）、以及移动端路径剥离与写拒绝。
- **CLI 与协议契约回归**：`dev-group open --isolate git-worktree` / `workspace-status` / `workspace-reclaim` 参数校验与 JSON 输出测试、`methods` 目录登记与 `route_contract` 校验。
- **Web Vitest 组件测试**：`GroupLinks` 三选一模式与禁用/回退逻辑、`GroupView` 头部紧凑分支/已回收标识、`GroupEditors` 状态摘要展示与二次确认强制回收流程、移动端只读限制。
- **唯一开发版真实产品验收（`E:\Projects\AliasAgent\shell\dist\AliasAgent.Desktop.exe` + `%USERPROFILE%\.aliasagent-dev`，独立本地 Git 验收仓）**：
  - 使用唯一开发版真实可见窗口 + 配套 CLI，在独立本地 Git 仓执行真实闭环：`dev-group open --isolate git-worktree` 建群 → 真实模型（获准已登录账号）修改代码并测试 → `dev-group workspace-status` 核对真实分支/脏树摘要 → 提交并合并回主分支 → 在开发版运行中执行 `dev-group workspace-reclaim` → 核对 Worktree 目录消失、原群聊天记录完整、真实窗口展示“已回收”标识且 `prompt.layers.inspect` 返回 `workspace_unavailable` 降级，零 `desktop.alert`，保留开发版真实群聊原件与只读窗口截图。
  - 若验收时本机缺少已登录模型账号，明确标记模型实跑项受阻并保留待验，不以模拟响应替代。

## Confirmed Design Decisions (Closed)

1. **隔离目录默认放置位置**：默认放在源仓库同级目录 `<parent>/<repo>-worktrees/<slug>`（干净隔离、不污染主仓 `git status` 与搜索）。
2. **回收工作区时的默认联动**：默认仅回收 Worktree 目录、群保留在列表中并显示“工作区已回收（只读历史）”，将“同时软归档此群”保留为显式勾选项（`archiveGroup` / `--archive`）。
3. **删除活跃隔离群的行为**：对仍处于 `state = "active"` 隔离工作区的群调用 `group.delete` 时先拦截并提示安全回收工作区，绝不静默删除未提交代码或留孤儿目录。
4. **分期衔接**：本 change（G1a）专注群级隔离工作区底座、`prompt.layers.inspect` 降级修复、纯 CLI 与极简 Web 入口；紧接的第二个 change **`add-coordinator-group-workspace-workflow`（G1b）** 将在此底座之上实现「统筹群显式开关 + `group_create_child` 扩展 `git_worktree` + 成员 `writablePaths` 写白名单 + 受控 `group_workspace_status`/`merge`/`reclaim` 工具与统筹群角色预设」。
