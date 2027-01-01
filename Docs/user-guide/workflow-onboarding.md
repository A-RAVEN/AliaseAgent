# 工作流接入指南：把既有研发/审校流程装配为统筹群

本指南面向需要把已有研发或审校流程接入 AliasAgent 的用户与外部 Agent。AliasAgent 内核保持对具体 Spec 框架中立：无论团队使用 OpenSpec、团队 RFC，还是文档/设计/清单类的非代码审校流程，都复用同一组能力——

- **统筹群**：`coordinator-owner` / `coordinator-planner` / `coordinator-reviewer` 三个角色在主仓协作，全员物理无命令权限，权限互相制衡；
- **物理写边界**：成员 `overrides.writablePaths` 在 Rust 工具入口硬拦截越界写入；
- **并行隔离**：统筹群主对无依赖任务一次并行拉起多个 `git_worktree` 隔离子群；
- **受控闭环**：先完先审、受控合入、安全回收，最后在主仓统一验证。

> 命令口径：开发版使用仓库脚本 `& .\scripts\aliasagent.cmd --profile dev ...`；已安装正式版可直接用 `aliasagent`（默认 `--profile daily`）。外部调用者先按[外部编程 Agent 协作流（纯 CLI）](external-dev-workflow.md) 登记身份并设置 `$env:ALIASAGENT_CALLER`。本文的命令与参数和 `rust/core-host/src/bin/aliasagent/usage.txt` 及现有用户指南一致。

## 1. 三类流程的映射方式

| 流程 | 统筹群内分工 | 隔离子群做什么 | 收尾 |
| --- | --- | --- | --- |
| **OpenSpec change** | 统筹群主拆解 change 或任务切片；规划员在主仓 `openspec/**`、`Docs/**` 维护提案、设计、任务等文档；审查员先完先审 | 把无依赖的 change 或任务切片派给多个 `git_worktree` 子群，各自按白名单并行实现并跑固定验证命令 | 逐个受控合回主仓，主仓统一构建与回归验证 |
| **团队 RFC** | 统筹群主组织评审；规划员在文档白名单（如 `rfc/**,docs/**,*.md`）维护 RFC 草案与评审意见 | 并行子群分别起草互不重叠的章节或配套原型，只改自己的路径 | 审查通过后合入整合，统一复核 |
| **非代码审校流程** | 文档、设计、清单、核对表等无代码任务同样拆成互不重叠的交付切片 | 每个子群靠 `writablePaths` 锁定各自可写路径，沿用先完先审 | 受控合入与回收，聊天与工单原件完整保留 |

框架的目录约定不需要改内核，只需要翻译成两处边界：统筹群成员（尤其规划员）的 `writablePaths`，以及每个子群任务的交付路径与验证命令。

## 2. 装配统筹群

### 2.1 先做模板预授权

角色预设只按 **`preset.tools ∩ 模板 tools`** 收紧，只收紧不越权，不会把模板没有勾选的工具补进来。普通默认模板**不会**自动启用 `group_workspace_status` / `group_workspace_merge` / `group_workspace_reclaim`；如果模板未包含这些工具，它们会进入建群回执 `appliedPresets[].omittedTools`，对应成员实际无法调用。因此建群前先用 `template.derive` 派生专用模板并显式勾选：

- 统筹群主模板：除只读与跨群工具（`group_create_child`、`group_external_send`、`group_external_read`、`group_external_decide`）外，显式包含 `group_workspace_status`、`group_workspace_merge`、`group_workspace_reclaim`；
- 审查员模板：显式包含 `group_workspace_status`（以及 `group_external_read`）；
- 规划员模板：包含 `write_file` / `edit_file`（`writablePaths` 会把它限制在文档与规格目录）。

```powershell
$OutputEncoding = [System.Text.UTF8Encoding]::new($false)
$catalog = & .\scripts\aliasagent.cmd --profile dev call template.list --empty | ConvertFrom-Json
# 把 general 换成实际可用的基础模板名；template.list 返回每个模板的生效 tools
$base = @(($catalog.templates | Where-Object name -eq 'general').tools)
$ownerTools = @($base + 'group_create_child','group_external_send','group_external_read','group_external_decide','group_workspace_status','group_workspace_merge','group_workspace_reclaim' | Select-Object -Unique)
@{ source = 'general'; name = '统筹群主模板'; changes = @{ tools = $ownerTools } } |
  ConvertTo-Json -Depth 5 -Compress |
  & .\scripts\aliasagent.cmd --profile dev call template.derive

$reviewerTools = @($base + 'group_external_read','group_workspace_status' | Select-Object -Unique)
@{ source = 'general'; name = '统筹群审查员模板'; changes = @{ tools = $reviewerTools } } |
  ConvertTo-Json -Depth 5 -Compress |
  & .\scripts\aliasagent.cmd --profile dev call template.derive
```

派生后可用 `template.list` 的 `tools` / `toolStates` 核对生效工具。模型、系统提示词等沿用源模板，需要时再用 `template.patch` 调整。

三个内置统筹群预设的实际权限：

| 角色预设 | 工具范围 | 写文件 / 命令 |
| --- | --- | --- |
| `coordinator-owner`（统筹群主） | 只读文件与检索、`group_create_child`、`group_external_*`、`group_workspace_status`、`group_workspace_merge`、`group_workspace_reclaim` | 无 `write_file` / `edit_file`；物理无 `run_command`、`job_*` |
| `coordinator-planner`（规划员） | 只读文件与检索、`write_file`、`edit_file`；默认附带 `writablePaths: ["openspec/**", "Docs/**", "docs/**", "*.md"]` | 物理无 `run_command`、`job_*`；只能写白名单内路径 |
| `coordinator-reviewer`（审查员） | 只读文件与检索、`group_external_read`、`group_workspace_status` | 零写工具、零命令工具、零派工权 |

### 2.2 创建统筹群（可复制命令）

```powershell
$OutputEncoding = [System.Text.UTF8Encoding]::new($false)
& .\scripts\aliasagent.cmd --profile dev dev-group open `
  --title "项目统筹群" `
  --workspace "E:\Projects\MyRepo" `
  --allow-worktree-children `
  --owner "统筹群主:统筹群主模板:coordinator-owner" `
  --member "规划员:general:coordinator-planner" `
  --member "审查员:统筹群审查员模板:coordinator-reviewer" `
  --group-fragment "共享场景:工作流约束:1" `
  --member-writable-paths "规划员:openspec/**,Docs/**,docs/**,*.md" `
  --caller-id $env:ALIASAGENT_CALLER
```

- 示例中规划员使用 `general` 模板（请先确认模板含 `write_file` / `edit_file`；预设会收窄为规划员工具集）；如已派生专用规划员模板，替换该段模板名即可。
- `--allow-worktree-children` 把群的 `workspaceIsolationEnabled` 设为 `true`，必须同时提供绑定 Git 仓库的 `--workspace <源仓库目录>`；未开启时任何成员都无法用 `group_create_child(workspaceMode="git_worktree")` 拉起隔离开发子群。
- `--member-writable-paths "<成员名>:<模式1,模式2>"` 可重复传入，成员名须匹配 `--owner` 或 `--member` 中的名称；显式传入会覆盖该预设的默认 `writablePaths`（留空模式列表如 `规划员:` 表示零可写路径），同一成员重复指定会报错。等价字段是成员 `overrides.writablePaths`。
- 建群回执中的 `appliedPresets` 逐成员给出 `toolsSubset` 与 `omittedTools`；`omittedTools` 非空说明模板缺工具，先补勾模板再重建，不要带着缺工具建群。
- 子群创建、合并与回收均由**统筹群主**执行；规划员与审查员不新建、不合并、不回收子群。

## 3. L2 共享片段绑定（`sharedFragments`）

把团队流程约束（如“所有改动先开 OpenSpec change”“评审必须核对白名单”）写成场景素材库中 `kind = fragment` 的片段，再绑定到统筹群，使其位于 L1 工作区规则之后、L3 模板/成员层之前，按绑定顺序对全体成员生效：

- 建群时：`dev-group open ... --group-fragment <sceneId>:<itemId>:<revision>`，可重复传入，三段均非空、修订号为正整数；
- 已有群：用 `group.create` / `group.update` 的 `sharedFragments`（有序 `{sceneId, id, revision}` 数组）。`[]` 清空，省略则保留原值。

```powershell
$OutputEncoding = [System.Text.UTF8Encoding]::new($false)
'{"groupId":"<群 ID>","sharedFragments":[{"sceneId":"<场景 ID>","id":"<片段 ID>","revision":1}],"loadWorkspaceInstructions":true}' |
  & .\scripts\aliasagent.cmd --profile dev call group.update
```

- 只接受 `kind = fragment` 的素材；同一群内不允许重复 `id`；已归档条目或无效修订会被拒绝（`-32602`）。
- 工作区规则（L1）默认加载 `AGENTS.md` / `CLAUDE.md`：建群时可加 `--no-workspace-instructions` 关闭（重复传入报错），或用 `group.update` 的 `loadWorkspaceInstructions` 开关。
- 只读核对：`group.view`（`{groupId, memberId}`）与 `group.list` 读回 `sharedFragments` 和 `promptLayers` 摘要；本机 `prompt.layers.inspect` 返回含正文的 L0–L4 明细，其中 L2 条目带 `status`、`sha256` 与 `text`。

```powershell
@{ groupId = '<群 ID>'; memberId = '<成员 ID>' } | ConvertTo-Json -Compress |
  & .\scripts\aliasagent.cmd --profile dev call group.view
@{ groupId = '<群 ID>'; memberId = '<成员 ID>' } | ConvertTo-Json -Compress |
  & .\scripts\aliasagent.cmd --profile dev call prompt.layers.inspect
```

## 4. `writablePaths` 物理白名单

成员写路径白名单放在成员覆盖层 `overrides.writablePaths`，由 Rust 统一工具入口执行（覆盖内置网关与外部 Codex/ACP 工具桥）：

- 支持 `*` 与 `**` glob 模式；路径必须落在工作区内，禁止绝对路径与 `..` 穿越；保存含绝对路径或 `..` 的规则会被保存接口直接拒绝；
- 落盘前对目标路径或最近已存在父目录做 `canonicalize` 并重新计算相对路径匹配，阻断符号链接 / Windows Junction 逃逸；
- 越界写入在落盘前返回 `writable_paths_denied`，目标文件保持不变；
- 三态语义：字段缺席 / `null` = 无额外写限制；显式 `[]` = 零可写路径；非空列表 = 仅放行匹配路径。

规划员只允许文档/规格目录（默认 `openspec/**`、`Docs/**`、`docs/**`、`*.md`），不得写业务源码；团队使用其他目录习惯时，用 `--member-writable-paths "规划员:rfc/**,docs/**,*.md"` 覆盖默认白名单即可。子群执行者按各自任务边界设置更窄路径；子群成员创建后可由本机管理入口 `group.member.update` 收紧 `overrides.writablePaths`——提交前先读回该成员现有 `overrides` 并整层提交（`overrides` 是整层替换，漏掉的 `toolsSubset` 等会被清掉），编辑后按成员重建实例规则生效。

每路交付前用**固定基线完整提交号**自检，确认改动严格落在白名单内：

```powershell
$stage2BaseRef = '<固定基线完整提交号>'
git rev-parse HEAD
git status --porcelain
git diff --no-renames --name-status "${stage2BaseRef}..HEAD"
```

`git status --porcelain` 必须为空（所有改动已提交到本路子群分支）；`git diff --no-renames --name-status` 逐行核对**状态列**与路径：`A` 新增、`M` 修改、`D` 删除；`--no-renames` 会把重命名拆成旧路径 `D` + 新路径 `A`。状态列或路径集合与预期白名单有任何不一致（含 `T`、`R`、`C`、额外或缺失路径）即判失败。

## 5. 无依赖任务一次并行拉起多个 `git_worktree` 子群

**无依赖才并行、有依赖须串行。** 只有交付切片之间文件不重叠、无先后依赖时，才由统筹群主在**同一批次一次并行**调用多个 `group_create_child`（`workspaceMode = "git_worktree"`），不要串行排队等前一个子群结束后再建下一个。

```json
{
  "title": "子群 A｜功能切片 A",
  "clientRequestId": "stage2-child-a",
  "workspaceMode": "git_worktree",
  "baseRef": "<固定基线完整提交号>",
  "branch": "aliasagent/stage2-a",
  "members": [
    { "name": "编码员", "rolePreset": "dev-coder", "templateName": "general" }
  ]
}
```

- 调用前统筹群主须已处于已认领的正式工作内，且父群已开启 `workspaceIsolationEnabled`（`--allow-worktree-children`）；多个子群请求分别使用不同的 `title`、`clientRequestId` 与 `branch`，重试沿用原 `clientRequestId`。
- 隔离 Worktree 位于同级 `<repo>-worktrees/<slug>`，使用独立分支（省略 `branch` 时按默认规则生成 `aliasagent/<slug>`）；`baseRef` 传固定基线完整提交号，不传短哈希或分支名。
- `workspaceMode = "git_worktree"` 时，`members[]` 只接受 `name`、`rolePreset`、`templateName`：`rolePreset` 仅限 `dev-owner` / `dev-coder` / `dev-reviewer`，`templateName` 省略时继承创建者模板（建议显式指定包含编码工具的目标模板）。核心按 `preset.tools ∩ 模板 tools` 为子群成员装配正常开发权限，不受统筹群主零写权限限制。
- 创建隔离 Worktree 子群时，核心自动为同一统筹群的其他活跃成员授予只读参与权限，审查员无需额外授权即可用 `group_workspace_status` 查看子群分支状态。
- 给每个子群的任务写清：本路交付目标、严格文件白名单、固定验证命令与判据、禁区（不改主仓、不推送、不合并、不操作运行实例）；子群内完成实现、验证与自检，只在自己的分支提交。

## 6. 先完先审、受控合入与安全回收

1. **先完先审**：任一子群先完成后即进入审查。审查员用 `group_workspace_status`（参数 `{groupId}`，只读）核对分支、`ahead` / `behind`、已提交分支差异 `branchDiffStat`、脏文件清单与未提交 `diffStat`，对照固定基线 diff 与白名单逐项检查，并核对子群公开汇报中的验证命令、退出码与输出原文。未通过则退回同一子群在白名单内修正并复验，不进入合入。
2. **受控合入**：审查通过且子群空闲、工作树干净、分支未漂移、源主仓干净后，由统筹群主逐个调用 `group_workspace_merge`（参数 `{groupId, commitMessage?}`）以 `git merge --no-ff` 合回主仓。冲突时核心自动执行 `git merge --abort` 保持主仓干净，并返回 `conflicted: true` 与 `conflictFiles`，不得绕过或强制覆盖；分支已完全并入时幂等返回 `alreadyMerged: true`。人类/本机 CLI 等价入口为 `dev-group workspace-merge --group <子群 ID> [--message "…"]`。
3. **安全回收与自主软归档规矩**：合入确认后由统筹群主逐个调用 `group_workspace_reclaim`（参数 `{groupId, deleteBranch?, archiveGroup?}`）；Agent 工具侧硬编码 `force = false`，仅当子群空闲且工作树干净时放行，模型无法丢弃未提交改动。作为统筹工作流的常规规矩（由群主自主判断而非强制写死），在日常统筹中确认隔离子群已合入且不再需要留在活跃列表时，建议同步传入 `archiveGroup: true` 将该旧子群软归档收起以保持侧栏清爽（验收测试群仍遵守测试规则不归档）。人类 CLI 可用 `dev-group workspace-reclaim --group <子群 ID> [--force] [--delete-branch] [--archive]`，只有人类 CLI 才能显式 `--force`。回收与软归档后子群切为只读历史态；**聊天、工具调用与工单原件永久保留，绝不删除群或聊天**，随时可经 `group.restore` 恢复。
4. **主仓统一验收**：全部合入后，在主仓统一重跑各路固定验证命令并做完整回归，再用固定基线执行第 4 节的三条 Git 核对命令，确认主仓 `git status --porcelain` 为空且总 diff 恰好等于各路白名单的并集。

## 7. 防越界自检表（每路交付前逐项核对）

| # | 检查项 | 自检动作 / 判据 |
| --- | --- | --- |
| 1 | 改动路径全部在本人白名单内且状态正确 | 赋值固定 `$stage2BaseRef` 后运行 `git diff --no-renames --name-status "${stage2BaseRef}..HEAD"`，与本路白名单逐项比对（新增为 `A`、修改为 `M`，须与预期状态一致） |
| 2 | 未触碰规划文件、对方文件与共同禁改清单 | 同上；出现任何 `D`/`T`/`R`/`C`、额外路径或缺项即失败（`--no-renames` 会把重命名拆成旧路径 `D` 与新路径 `A`）；同时 `git status --porcelain` 必须为空 |
| 3 | 未改禁改路径（内核、CLI、桌面壳、Web、Android、sidecar、其它脚本/文档） | 同上：固定基线 diff 中不出现这些路径 |
| 4 | 未新增依赖或改动依赖清单 / 锁文件 | 固定基线 diff 中无 `Cargo.toml` / `Cargo.lock` 等依赖文件；如改动 Rust 项目，验证命令保持 `--locked` 且通过 |
| 5 | 未连接或操作任何运行中的 AliasAgent 实例 | 检查测试与命令记录：未连接 daily/dev 实例端口，未对真实实例调用 `core.shutdown` 等写接口 |
| 6 | 未关闭、重启或结束任何 AliasAgent 进程；未操作登录状态 | 命令记录全为本地构建/测试/文档检查；无进程控制命令 |
| 7 | 未删除、归档、隐藏或清空任何群、聊天与工单 | 未调用删除/归档接口，未改写数据根；回收只移除 Worktree 目录，保留全部原件 |
| 8 | 固定验证命令按原文执行并留有结果 | 记录命令原文、退出码、关键输出或失败原文；失败如实上报，不改判据 |
| 9 | 文档/提示词不含虚构命令、参数或未实现接口 | 对照 `usage.txt`、`methods` 输出与 `Docs/user-guide/` 现有内容逐条核对 |
| 10 | 无过度设计 | 仅最小改动解决既定问题，无额外抽象、开关、脚本或依赖 |
| 11 | 交付说明完整 | 列出改动路径清单、运行过的检查与结果、未验证项与限制，供群主与审查员核对 |

## 8. 交叉引用

- [外部编程 Agent 协作流（纯 CLI）](external-dev-workflow.md)：外部调用者登记、`dev-group` 组合命令、群级 Worktree 隔离与统筹群并行节奏。
- [用 CLI 搭建 Agent 模板](agent-management-cli.md)：`dev-group open` 参数、`group.create` / `group.update`、`sharedFragments`、`writablePaths`、`prompt.layers.inspect` 与模板派生示例。
- [群聊指南（会话与成员）](group-chat.md)：五层提示词（L0–L4）、群共享片段、群归档与恢复。
- [Agent 模板](agent-templates.md)：`template.save` / `template.patch` / `template.derive` 与工具勾选规则。
- [Web 管理屏](web-management.md)：群设置中的共享片段、工作区规则开关与成员写白名单展示编辑。
