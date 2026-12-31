## Context

在前置变更 `add-group-workspace-isolation`（G1a）的基础上，AliasAgent 已具备群级 `group_workspaces` 元数据、同级 Git Worktree 生命周期（创建 / 只读状态 / 安全回收）、`prompt.layers.inspect` 降级修复及纯 CLI/Web 基础入口。

本变更（G1b）进一步补齐**多职能「统筹群」工作流**：用户希望统筹层本身也是多 Agent 群（例如规划/工件员、独立审查员、统筹群主互相制衡，避免单一统筹者独裁），并且由程序硬性保证统筹群只负责需求对齐、出工件、派隔离子群、审查分支、受控合并与回收，**物理上无法越界直接修改主仓业务源码**。

## Goals / Non-Goals

**Goals:**
1. **显式开启，绝不默认**：通过群级开关 `workspaceIsolationEnabled`（默认 `false`）显式控制是否允许该群的成员拉起隔离 Worktree 子群。
2. **100% 物理防越界（不靠提示词）**：
   - 统筹群内置角色预设全员**物理不含通用 `run_command`**，消除通过 shell 绕过文件边界的后门；
   - 通过成员级覆盖层 `writablePaths` 在 Rust 工具执行入口对 `write_file`/`edit_file` 落盘前做规范化真实路径硬拦截（防 `..` 与符号链接逃逸），使规划/工件员只能写文档与工件目录、碰不到业务源码；
   - 统筹群主通过受控工具 `group_workspace_status`、`group_workspace_merge`、`group_workspace_reclaim` 完成巡检、无冲突合并与干净回收，物理无写文件工具。
3. **统筹群内部制衡与严格成员级审计**：所有跨群建子群、查状态、合并与回收调用均写入 `delegation_audit` 留痕，并严格基于成员身份、有效工作授权与未撤销的 `external_participants` 参与关系鉴权，绝不凭单纯的 `parent_group_id` 层级放行管理操作。

**Non-Goals:**
- 不做自动解决 Git 合并冲突（冲突时强制 `git merge --abort` 保持主仓干净，并把冲突文件清单交回统筹群决策）。
- 不做自动 `git push` 或远程 PR 创建。
- 不在统筹群开放通用 `run_command` 沙箱解析或命令行白名单（直接靠物理不配 `run_command` + 受控专用工具解决，避免脆弱的命令字符串解析）。
- 不改变普通未开启 `workspaceIsolationEnabled` 的单人群、多人群或 `dev-owner`/`dev-coder`/`dev-reviewer` 预设行为。

## Decisions

### D1：群级显式开关 `workspaceIsolationEnabled`（默认关闭）
- **决策**：在 `sessions` 扩展字段（或独立的 `group_settings` / `sessions` 布尔列 `workspace_isolation_enabled INTEGER NOT NULL DEFAULT 0`）持久化该群是否允许拉起隔离 Worktree 子群；通过 `group.create` / `group.update` 配置，仅当群已绑定合法 Git 仓库且处于活跃态时允许设为 `true`（配对移动端只读不可改）。
- **门禁**：当成员在群内调用 `group_create_child` 传入 `workspaceMode: "git_worktree"` 时，核心先查来源父群的 `workspace_isolation_enabled == 1`；若未开启，立即确定性拒绝（`workspace_isolation_disabled: 当前群未开启隔离开发子群模式`）并记录 `delegation_audit`。

### D2：`group_create_child` 扩展 `workspaceMode` 与开发子群角色装配（兼容 `shareWorkspace`）
- **决策**：在 `rust/core-host/src/native/chat/cross.rs` 与 `tool_definitions.json` 中将 `group_create_child` 的允许参数扩展为 `title`, `members`, `clientRequestId`, `ownerKind`, `shareWorkspace`, `workspaceMode`, `baseRef`, `branch`：
  - 若同时传入 `shareWorkspace` 与 `workspaceMode` 且语义冲突（如 `shareWorkspace: true` 且 `workspaceMode: "git_worktree"`），直接报参数冲突错误；
  - `workspaceMode` 取值 `"default"` | `"shared"` | `"git_worktree"`；仅 `"git_worktree"` 允许携带 `baseRef` / `branch`；
  - **隔离子群成员开发权限装配（解决零写继承阻塞）**：普通非隔离 `group_create_child` 保持既有 `name_only` 与继承创建者 `toolsSubset` 语义不变；仅当已开启 `workspaceIsolationEnabled` 的父群创建 `workspaceMode = "git_worktree"` 子群时，`members[]` 条目允许附带可选 `rolePreset`（仅限 `"dev-owner"` | `"dev-coder"` | `"dev-reviewer"`）与可选 `templateName`（须为已配置模板，省略时继承创建者模板）。核心按 `role_presets()` 与目标模板生效工具求交生成子群成员覆盖层（不继承 `coordinator-owner` 的零写 `toolsSubset`），使子群能够修改源码、跑单测并提交到子群独立分支；
  - **同统筹群审查员只读参与授权**：在开启 `workspaceIsolationEnabled` 的统筹群创建 `git_worktree` 子群时，除创建者获得 `read+send+delegate` 参与权限外，核心为同父群其余活跃成员自动登记一条只读 `external_participants`（`can_read: true, can_send: false, can_delegate: false`），使 `coordinator-reviewer` 可立即只读查看分支状态，且撤权后立即失效；
  - 调用内部复用 G1a 的 `group.child.create` 与 `workspace_isolation.rs` 同级目录逻辑，保证子群永远落在 `<repo>-worktrees/<slug>`，且返回新子群的 `groupId`、`workspace` 与 `branch`。

### D3：成员级写路径白名单 `writablePaths`（Rust 工具层物理硬拦截 + 全入口防丢失）
- **决策**：
  - 在 `templates::overrides()` 与 `overrides_json` 正式解析并持久化可选字段 `writablePaths: Option<Vec<String>>`（遵循 `agent-instance-overrides` 既有三态语义：字段缺席/`null` = 无额外写路径限制；显式 `[]` = 零可写路径；非空列表 = 仅放行匹配的相对路径/前缀/glob 模式，如 `"openspec/**"`, `"Docs/**"`, `"docs/**"`, `"*.md"`）。
  - 保存时严格校验每一项：必须为非空相对路径模式，禁止绝对路径（如 `C:\...`、`/etc/...`）、禁止包含 `..` 段、禁止非法通配语法。
  - **全入口防覆盖丢失**：Web 端 `GroupView.tsx` 的 `saveOverrides()` 与 `GroupEditors.tsx` 均须完整回填并提交 `writablePaths`，确保编辑成员其他覆盖项（如同伴备注 `peerNotes`、思考强度）时绝不意外清空 `writablePaths`；受限调用者建群入口 `chat/independent.rs` 的 `prepare_member()` 同步应用 `role_presets()` 附带的默认 `writablePaths`；配对移动端在 `native/rpc.rs` 限制修改 `workspaceIsolationEnabled` 与 `writablePaths`。
  - **执行期硬校验**：在统一工具执行入口（同时覆盖内置网关成员和外部 Codex/ACP 工具桥 `external/bridge.rs` → `model::tool()`）处理 `write_file` 与 `edit_file` 时，若当前成员配置了 `Some(patterns)`：
    1. 将目标路径基于 `workspace` 解析为规范相对路径；
    2. 对目标文件（或新建文件时最近的已存在祖先目录）执行 `canonicalize()`，验证真实物理路径仍位于 `canonicalize(workspace)` 之内（彻底阻断符号链接/Junction 逃逸）；
    3. 按统一路径分隔符 `/` 与 `patterns` 匹配，未命中则立即返回可归因权限错误（`writable_paths_denied: 路径 <rel> 不在允许写入的白名单内`），绝不落盘修改任何字节。
  - 生效时机与 `toolsSubset` 一致：编辑成员 `writablePaths` 后通过既有 `edit_member` 销毁并重建实例生效。

### D4：受控跨群工作区工具（零通用 `run_command` 闭环 + 严格成员级鉴权）
- **决策**：新增 3 个跨群工作区工具，在 `chat/model.rs` 的跨群分派名单与 `chat/cross.rs` 同步注册，共享 `authority(&tx, t)` 有效工作授权、`external_participants` 成员级鉴权与 `delegation_audit` 审计（**绝不单凭 `parent_group_id` 放行任何工作区操作**）：
  1. **`group_workspace_status`**（参数：`groupId`）：只读。要求调用成员在目标隔离子群上持有**未撤销且 `can_read == true`** 的 `external_participants` 记录；复用 G1a 的只读状态逻辑，返回分支名、`currentBranch`、`ahead`/`behind`、已提交分支差异 `branchDiffStat`（`git diff --stat <baseRef>...HEAD`）、脏文件清单与未提交 `diffStat`。
  2. **`group_workspace_merge`**（参数：`groupId`, `commitMessage?`；同步暴露本机管理 RPC `group.workspace.merge`）：
     - 权限：Agent 侧要求同时满足 ① 调用成员持有目标隔离子群**未撤销且 `can_read && can_send && can_delegate`** 的 `external_participants` 参与记录、② 持有当前有效工作授权（`authority(&tx, t)`）、③ 来源群已开启 `workspaceIsolationEnabled == true` 且其规范仓库根与目标隔离子群 `source_root` 一致；撤权后立即失效，移动 `parent_group_id` 不会绕过授权。本机管理 RPC 仅限电脑端（`native/rpc.rs` 对配对移动端拒绝）。
     - 前置硬门禁（任一不满足即拒绝，绝不改动任何仓库状态）：
       a. 目标群存在活跃（`state == "active"`）的 `git_worktree` 记录；
       b. 目标子群处于空闲态（无运行中回合、无活跃后台命令）；
       c. 目标子群 Worktree 工作树干净（`git status --porcelain` 为空），且**实际当前分支 `currentBranch` 与 `group_workspaces.branch` 一致**（防止子群切换分支后误合旧分支）；
       d. 源主仓 `source_root` 工作树干净（防止把主仓未提交的文档/工件改动和合并搅在一起；提醒先提交主仓工件再合并）；
       e. 目标分支相对源主仓当前 `HEAD` 存在可合并提交（若已包含则幂等返回 `alreadyMerged: true`）。
     - 执行：在 `source_root` 执行 `git merge --no-ff <branch>`；
       - 成功：返回 `{ merged: true, mergeCommit, branch, sourceRoot, diffStat }`；
       - 冲突：立即执行 `git merge --abort` 恢复主仓干净态，返回 `{ merged: false, conflicted: true, conflictFiles: [...] }`，由统筹群决定派子群基于最新主分支重做/解冲突或交由用户处理。
  3. **`group_workspace_reclaim`**（参数：`groupId`, `deleteBranch?`, `archiveGroup?`）：
     - 沿用与 `group_workspace_merge` 同等的成员级未撤销授权校验；复用 G1a 的 `group.workspace.reclaim`，但 **Agent 工具侧硬编码 `force = false`**（不开放 `force` 参数给模型），确保模型绝不可能绕过脏树保护强删未提交代码！仅当子群空闲且工作树干净时放行回收。

### D5：内置统筹群多职能角色预设（与 `dev-*` 并存、不被 `DEFAULTS` 过滤）
- **决策**：在 `rust/core-host/src/native/store/templates.rs` 的 `role_presets()` 新增三套预设（全员物理不含 `run_command`/`job_*`；预设工具列表按**已注册可用工具目录**生成而非通过 `DEFAULTS` 过滤，避免把默认不开启的 `group_workspace_merge`/`reclaim` 过滤掉，同时保留普通默认模板不自动启用这两个工具以及 CLI `dev-group open` 与目标模板生效工具求交及 `omittedTools` 提示语义）：
  1. `coordinator-owner`（统筹群主）：工具 `read_file`, `list_dir`, `glob_file`, `grep_file`, `find_symbol`, `get_current_time`, `read_spill`, `group_create_child`, `group_external_send`, `group_external_read`, `group_external_decide`, `group_workspace_status`, `group_workspace_merge`, `group_workspace_reclaim`。
  2. `coordinator-planner`（规划与工件员）：工具 `read_file`, `write_file`, `edit_file`, `list_dir`, `glob_file`, `grep_file`, `find_symbol`, `get_current_time`, `read_spill`，并默认附带覆盖层 `writablePaths: ["openspec/**", "Docs/**", "docs/**", "*.md"]`（CLI 可通过可重复参数 `--member-writable-paths "<memberName>:<pattern1>,<pattern2>"` 覆盖或为任意成员指定自定义白名单，适配任意外部工作流目录习惯）。
  3. `coordinator-reviewer`（统筹审查员）：工具 `read_file`, `list_dir`, `glob_file`, `grep_file`, `find_symbol`, `get_current_time`, `read_spill`, `group_external_read`, `group_workspace_status`。
- 同步更新既有测试（`store/tests.rs`、`chat/independent/tests.rs`）：保留全部 3 个 `dev-*` 预设的原有权限断言，并独立断言新增 3 个 `coordinator-*` 预设的禁命令与白名单契约。

### D6：三层视角交互设计（遵循第一原则）
- **普通用户看到什么**：
  - 在群设置里看到一个清晰开关：“允许拉起隔离工作区子群（统筹群模式）”，默认关闭；开启后可一键查看各成员的写入范围摘要（如规划员显示“仅限 `openspec/**, Docs/**, *.md`”）。
  - 在统筹群聊中，用户看到的是规划员起草方案、审查员提出质疑、统筹群主拉起子群并在完成后汇报合并与回收结果——不需要理解 Worktree 路径或 Git 命令；遇到合并冲突时清晰看到冲突文件列表与可选下一步。
- **Agent 怎样协作**：
  - 统筹群内部多角色通过自然对话与工单制衡，统筹群主通过 `group_create_child(workspaceMode="git_worktree")` 拉起隔离开发子群并跨群委托；子群在独立 Worktree 内修改源码、跑测试并提交到子群分支；统筹群审查员用 `group_workspace_status` + 只读查代码复审；统筹群主用 `group_workspace_merge` 合回主仓并用 `group_workspace_reclaim` 清理目录。
- **开发者在哪里查证**：
  - `delegation_audit` 完整记录每一次 `group_create_child`、`group_workspace_status`、`group_workspace_merge`、`group_workspace_reclaim` 的调用、目标群与放行/拒绝码；原群 `message.query` 可逐条核查 `writable_paths_denied` 或合并冲突回执。

## Risks / Trade-offs

- **[Risk] 子群编码员改完代码忘了在子群分支上 `git commit`，导致统筹群调用 `group_workspace_merge` 被脏树拦截** → Mitigation：`group_workspace_merge` 明确返回结构化错误 `child_worktree_dirty` 并附带未提交文件清单，统筹群主据此让子群先提交到子群独立分支后再合并，不会误丢未提交修改。
- **[Risk] 规划员修改了主仓 `openspec/` 文档尚未提交，此时统筹群主调用 `group_workspace_merge` 被主仓脏树拦截** → Mitigation：`group_workspace_merge` 明确返回 `source_repo_dirty` 及主仓未提交文件清单（不擅自替用户把未评审文档提交进 Git），提醒用户或明确流程先提交主仓文档后再合并代码分支。
- **[Risk] 合并后主仓全量测试谁来跑（因统筹群全员无 `run_command`）** → Mitigation：这是选择“100% 物理防越界”的有意权衡——各子群合并前已在各自 Worktree 跑过单测；合并到主仓后的全量回归由用户/外部 CLI 执行，或由统筹群按需拉起一个只读验收子群验证。
- **[Risk] 符号链接 / Windows Junction 绕过 `writablePaths`** → Mitigation：在 Rust 工具层对目标路径或最近已存在父目录做 `std::fs::canonicalize()` 后与 `canonicalize(workspace)` 比对前缀，并重新计算相对路径匹配白名单，拦截所有符号链接逃逸。

## Migration Plan

- `sessions.workspace_isolation_enabled` 默认为 `0`（通过幂等 `ALTER TABLE` 增量补列），既有所有群零影响。
- `overrides_json.writablePaths` 为可选字段，缺席时等价于无限制，完全向后兼容既有成员覆盖层。

## Acceptance & Verification Strategy

- **Rust 单元与集成测试（隔离临时 Git 仓）**：
  - `workspaceIsolationEnabled` 默认关闭门禁（关闭时 `group_create_child(git_worktree)` 被拒并入审计，开启后成功）；
  - `writablePaths` 校验与物理拦截（覆盖合法白名单放行、白名单外 `src/app.rs` 拒绝、`../` 穿越拒绝、Windows Junction/符号链接逃逸拒绝、显式 `[]` 零可写、缺席/`null` 不限制、内置网关与外部工具桥一致生效）；
  - `group_workspace_merge` / `group.workspace.merge` 全路径（正常 `--no-ff` 合并、子群脏树拦截、主仓脏树拦截、运行中子群拦截、冲突时自动 `merge --abort` 恢复主仓干净并返回冲突文件清单、已合并幂等返回、移动端拒绝）；
  - `group_workspace_reclaim` Agent 工具禁止 `force` 绕过脏树保护；
  - 3 个统筹群预设工具子集严格验证（零 `run_command`，`coordinator-owner` 零写文件、`coordinator-planner` 带默认白名单、`coordinator-reviewer` 纯只读）。
- **CLI 与 Web 组件测试**：`dev-group open --allow-worktree-children` 与新预设解析、`dev-group workspace-merge`、`methods` 目录与 `route_contract`、Web 群设置开关与白名单展示/编辑组件测试。
- **唯一开发版真实多角色端到端验收（独立本地 Git 仓）**：
  - 在唯一开发版（`%USERPROFILE%\.aliasagent-dev`，端口 `16706`，独立本地 Git 仓）创建一个真实 3 人统筹群（`coordinator-owner` + `coordinator-planner` + `coordinator-reviewer`，所选模板已显式勾选所需跨群工作区工具，均用获准已登录真实模型），显式开启 `workspaceIsolationEnabled`：
    1. 验证 `coordinator-planner` 可写 `Docs/` 工件，且对源码文件调用 `write_file`/`edit_file` 被 `writable_paths_denied` 拦截；验证此时在主仓脏树状态下调用 `group_workspace_merge` 会按规则返回 `source_repo_dirty` 拒绝；
    2. 由获准外部 CLI 提交经审查的 `Docs/` 主仓工件（恢复主仓干净态），随后由 `coordinator-owner` 通过 `group_create_child(workspaceMode="git_worktree", members=[...rolePreset:"dev-coder"...])` 拉起 2 个真实隔离开发子群并行修改不同源码文件、跑测试并提交到各自子群分支；
    3. 验证 `coordinator-reviewer` 基于只读参与权限调用 `group_workspace_status` 读到非空 `branchDiffStat` 完成复审；
    4. 验证 `coordinator-owner` 调用 `group_workspace_merge` 将两条分支干净合回主仓并调用 `group_workspace_reclaim` 安全回收两处 Worktree，主仓全量测试通过、所有原群与子群聊天记录完整保留、`prompt.layers.inspect` 优雅降级、零 `desktop.alert`，并采集同根可见窗口只读截图。
