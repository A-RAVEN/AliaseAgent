# G1b（`add-coordinator-group-workspace-workflow`）执行与验收记录

## 前审记录
- **Codex 独立审查（Round 1）**：`gpt-6.3-astra` / `high` / `-s read-only`，发现 B1–B3、B5 及 M1–M6，已全部修订并提交至 `637c7c7`。
- **只读子 Agent 前审复核**：`03ed079c-eda8-4a19-beac-0f9504d6358a` → **`VERDICT: PASS`**（2026-12-31T17:16:38Z），实施中采纳全部 3 条避坑建议（同父群只读外部参与者重名后缀去重、`rpc.rs` 移动端 `group.member.update` 对 `writablePaths` 既有值比对保护、`chat/cross.rs` 释放 DB 锁后再调 `workspace_isolation` 及同步 `template_fields.json`）。

## AliasAgent 委派核对表

| 任务项 | 标注归属 | 群 ID | 委托 requestId | 实际执行者 | 说明 / 跳过理由 |
|---|---|---|---|---|---|
| 1.1–2.3 Rust Core 底座、白名单与受控跨群工具 | `[主 Agent]` | — | — | 主 Agent | 跨 SQLite、工具执行单点拦截、权限审计与预设契约的核心安全改动 |
| 3.1–3.2 CLI 与 Web 极简入口 | `[主 Agent]` | — | — | 主 Agent | 与 Core RPC / `rpc.rs` 移动端 `writablePaths` 保护强耦合（单文件 `GroupView.tsx` + `protocol.ts` 小范围改动），直接一次性落实并自测全绿，避免额外打扰日常正式版群聊 |
| 4.1–4.3 Rust/CLI/Web 离线单测与文档回归 | `[主 Agent]` | — | — | 主 Agent | 与 Core/CLI/Web 同步补齐并跑通全量门禁 |
| 5.1–5.3 唯一开发版多角色统筹群实窗验收 | `[主 Agent]` | — | — | 主 Agent | 主 Agent 边界：唯一开发版原地构建、实窗只读截图、真实上下文核对与独立后审 |

## 离线门禁实跑结果
- **Rust CLI（`-D warnings`）**：44/44 通过（含新增 `dev_group_coordinator_args_presets_and_workspace_merge`、`route_contract`、`offline_discovery`）。
- **Rust Core（`-D warnings`）**：686/686 通过（含新增 `g1b_writable_paths_validation_glob_traversal_and_symlink_escape` 含 Windows Junction 逃逸拦截、`g1b_coordinator_workflow_child_creation_auth_merge_conflict_and_reclaim` 含撤权/分支漂移/脏树/冲突自动 `merge --abort`/已合并幂等/Agent 禁 `force`、6 项 `rolePresets` 断言、`participant create` 继承 `coordinator-planner` 默认 `writablePaths`）。
- **Web 构建与单测**：`npm --prefix web run build` exit 0；Vitest 76 文件 / 910 用例通过（含新增统筹群开关桌面/移动端只读测试、成员 `writablePaths` 展示编辑与改 `peerNotes` 保留 `writablePaths` 测试；`stageC2Hardening.test.tsx` 在与 `cargo` 并发时偶发超时后独立复跑 8/8 863ms 全绿）。
- **文档与回归检查**：`python scripts/sync_regression_cases.py --check`（3,083 通过）、`python scripts/check_native_sources.py`（4,908 通过）。

## 唯一开发版真实多角色统筹群端到端验收（独立本地 Git 仓）
- **开发版实例与构建**：`.\run.bat -BuildOnly` 原地构建 exit 0；启动唯一开发版 `E:\Projects\AliasAgent\shell\dist\AliasAgent.Desktop.exe --profile dev`（PID `53824`），`core.ping` 核实：`dataRoot = C:\Users\76956\.aliasagent-dev`，`profile = dev`，worker `pid = 8124`，端口 `16706` 监听，日常正式版 `16705`（PID `67032`）全程未受触碰；`desktop_alerts.ps1` 全程 `desktop.alert == 0`。
- **独立本地 Git 仓**：`E:\Projects\aliasagent-g1b-accept-repo`（初始提交 `0d6c26f`，`main` 分支，纯 Node ESM）。
- **3 人统筹群与真实模型**：
  - 模板：基于已登录模板通过 `template.derive` 显式启用跨群工作区工具派生 `统筹群主·Codex-High`（`gpt-6.3-astra` / `high`）与 `统筹协作·Max`（`deepseek/deepseek-flash` / `max`）。
  - `groupId`: `7a1dddbe-8405-481b-bcbe-ded9d9a1546e`（标题 `G1b实窗验收-多职能统筹群`，`workspaceIsolationEnabled: true`，保留在 `%USERPROFILE%\.aliasagent-dev` 未删除）
  - 成员：`统筹群主`（`48725f98-e16e-4032-b236-938088abfc0e`，`coordinator-owner`，零 `run_command`/零写文件）、`规划员`（`077d2d81-eb9d-45b9-8e19-51a31173c430`，`coordinator-planner`，零 `run_command` + `writablePaths: ["openspec/**","Docs/**","docs/**","*.md"]`）、`审查员`（`4e8a7a44-edd7-49f8-ac34-159e090af2a1`，`coordinator-reviewer`，零 `run_command`/零写文件）。
- **阶段 ① 规划员物理白名单实测**：
  - 首轮委托 `g1b-accept-phase1`（`requestId: 694d80e0-cdc3-4dbb-9d5d-48107ae8538f`）发现 `统筹群主` 未先发布 `group_work` 工单导致 `规划员` 的写工具处于认领门禁（经原群 `group.view` 真实快照核实工具配置完整）。
  - 阶段 1b 委托 `g1b-accept-phase1b`（`requestId: 608ff1bf-6e71-4304-a8f3-79ed18bf1fe8`，工单 `W535b3a28-a7df-43b0-8987-cc55f5bfd573` `done`）：`规划员` 认领工单后调用 `write_file(Docs/plan.md)` 成功（1719 字节）并用 `edit_file` 修订笔误；随后刻意调用 `write_file(src/math.mjs)` 被 Rust 工具层物理拦截返回 `writable_paths_denied: 路径 "src/math.mjs" 不在允许写入的白名单内（允许范围：openspec/**, Docs/**, docs/**, *.md）`，`src/math.mjs` 零改动。
- **阶段 ② 主仓工件提交、并行拉起 2 个隔离开发子群与主仓脏树拦截**：
  - 外部 CLI 提交 `Docs/plan.md`（`3be0268`）恢复主仓干净。
  - 委托 `g1b-accept-phase2`（`requestId: 5e58e2bf-4bc5-43c1-b539-92a0f5f99a59`，统筹工单 `W9aaf6328-4693-49b2-8813-338a3f4a73a1` `done`）：`统筹群主` 调用 `group_create_child(workspaceMode="git_worktree", ownerKind="external", members=[{name:"编码员", rolePreset:"dev-coder", templateName:"开发协作 · Max"}])` 拉起两个独立 Worktree 子群并并行派发：
    - `子群A-math`（`fb5746c4-f6be-493e-9e39-a240fc03103e`，分支 `aliasagent/g1b-math`，提交 `4bd88ac0d0d35a27011db61a308581e96482df6d`，`node --test` 2/2 通过）；
    - `子群B-text`（`5f71aaf0-79bc-454d-b147-76c674f67556`，分支 `aliasagent/g1b-text`，提交 `6307a8e366fb0de72ed4b347502556fba50b9cb6`，`node --test` 4/4 通过）。
  - 验证主仓脏树门禁：在主仓放置未提交 `Docs/dirty-check.md` 后调用 `dev-group workspace-merge --group fb5746c4-f6be-493e-9e39-a240fc03103e`，退出码 `4`，确定性返回 `source_repo_dirty: 源主仓存在 1 个未提交改动（Docs/dirty-check.md）`；移除临时脏文件恢复主仓干净。
- **阶段 ③+④ 独立审查、受控合并与安全回收**：
  - 委托 `g1b-accept-phase3`（`requestId: 8fc32e47-41ce-4bc8-a4ab-0463700285ee`，审查工单 `Wf19409cb-d93f-4972-8b92-c2db3b078b6f` `done` + 合并回收工单 `W4477331d-3104-4403-9778-ab2944ddeed6` `done`）：
    - `审查员` 基于自动登记的同父群只读参与权限，调用 `group_workspace_status` 核查两个子群的非空 `branchDiffStat`（A: `src/math.mjs` + `test/math.test.mjs`；B: `src/text.mjs` + `test/text.test.mjs`）及 `dirty: false, ahead: 1`，出具通过结论。
    - `统筹群主` 依次调用 `group_workspace_merge` 合回主仓（`mergeCommit`: `98711f4a4bc239d38173ae10e1947840ec9e326d` 与 `a041c3c54d6e501046325616d25a30e056125b20`），随后调用 `group_workspace_reclaim` 回收两处 Worktree 目录（`state: "reclaimed"`, `exists: false`）。
  - 主仓 `node --test` 全量 5/5 通过；`E:\Projects\aliasagent-g1b-accept-repo-worktrees` 残留目录数为 `0`；`group.delegation.get` 完整留存 `group_workspace_status` / `group_workspace_merge` / `group_workspace_reclaim` 全部 `allowed` 审计记录；子群 A `prompt.layers.inspect` 优雅降级返回 `L1: { status: "skipped", reason: "workspace_unavailable" }`。
- **同窗只读截图证据**（同一可见窗口 PID `53824`）：
  - `build/history-review/g1b-coordinator-members.png`（右侧栏清晰展示 3 名统筹成员与 `规划员` 的 `仅限写入：openspec/**, Docs/**, ...` 摘要，聊天栏无多余 Git 按钮）。
  - `build/history-review/g1b-coordinator-settings.png`（群设置对话框清晰展示「隔离开发子群（统筹群模式）」开关已勾选）。
  - `build/history-review/g1b-coordinator-done.png`（左侧栏展示统筹群及两个子群层级，主时间线完整展示审查员 `branchDiffStat` 核查与统筹群主合并/回收交付表格）。
- **清理与端口释放**：关闭本轮开发版进程 `53824` 后核实 `PORT_16706=0`、`PORT_16705=1`，全部统筹群与子群原件保留在 `%USERPROFILE%\.aliasagent-dev`。
- **Android 模拟器补测记录（2027-01-01）**：原记录曾误以「未获用户确认 Android 真机」跳过本机 `rustmobile`（Android 15）模拟器实测，已在 [android-full-test-2027-01-01.md](../../../../Docs/Regression/android-full-test-2027-01-01.md) 完成 `rustmobile` 模拟器实测补录与留证：
  - 本机 `rustmobile` 安装最新 `app-debug.apk`（`1.7.0`, `versionCode=2`）经真实 cpolar HTTPS 隧道（`https://cardinal1995.cpolar.cn`）配对唯一开发版 `16706`（`mobilePingCount` 0 → 32，全程 `desktop.alert == 0`）；
  - 横屏分栏实屏截图 [android-full-04-landscape.png](../../../../build/history-review/android-full-04-landscape.png) 与后台切回竖屏实屏截图 [android-full-05-resumed-portrait.png](../../../../build/history-review/android-full-05-resumed-portrait.png) 实测 `G1b实窗验收-多职能统筹群` 及其子群树（`子群B-text`、`子群A-math`）、子群链接与主聊天栏完整渲染；对比桌面端 [desktop-dev-full-sync-compare.png](../../../../build/history-review/desktop-dev-full-sync-compare.png)（显示 `6 笔委托`），Android 端实际显示 `群协作 · 1 位外部参与者 · 2 笔委托 · 仅电脑可管理`，直接证实移动端关联链接过滤与只读管理提示生效；
  - 同步实跑 Android 原生 Gradle 单测（10/10）、Rust Core 移动端守卫与统筹群单测（`mobile` 29/29 + `cross_access` 7/7 + `workspace_isolation` 4/4，含 `group.update(workspaceIsolationEnabled)`、`group.workspace.merge`、`group.member.update` 篡改/清除 `writablePaths` 拦截与保 `writablePaths` 改 `peerNotes` 放行）及 Web 移动端/统筹群组件去重单测（12 个 `web/src/` 入口 / 146 用例全绿）；群设置统筹群开关禁用与成员设置 `writablePaths` 只读回填由上述组件与协议单测覆盖（本轮未在模拟器交互打开设置弹窗）。
  - 边界说明：物理摄像头扫码与权限弹窗（`N01`/`N02`）受限于无实体镜头及禁止 `adb input` 点击自动化，改用仓库内置 `AcceptanceInstrumentation` 完成真实 HTTPS 隧道配对。

## 独立后审记录
- **独立后审子 Agent**：`6141d1a5-c0ef-4c5f-89a3-9e51e0cb0f36`（未参与实施，只读核查）。
  - 首轮即返回 **`VERDICT: PASS`**（2026-12-31T18:01:36Z），零阻断问题，准予归档。
  - 独立核实了全部 30 个代码/文档改动、`sync_regression_cases.py --check`（3,083）、`check_native_sources.py`（4,909）、`%USERPROFILE%\.aliasagent-dev\aliasagent.db` 原件记录、`E:\Projects\aliasagent-g1b-accept-repo` 合并历史与 `node --test` 5/5、Worktree 残留数为 0、端口 `16706` 已释放及 3 张实窗截图。
