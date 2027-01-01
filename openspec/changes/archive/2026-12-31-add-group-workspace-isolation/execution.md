# G1a（`add-group-workspace-isolation`）执行与验收记录

## 前审记录
- **Codex 独立审查（Round 1）**：`gpt-6.3-astra` / `high` / `-s read-only`，发现 B4、B5、M2、M3、M5 及 3 条 Minor，已全部修订并提交至 `637c7c7`。
- **只读子 Agent 前审复核**：`a26390cf-34fa-4963-b5d5-9a516dc705e2` → **`VERDICT: PASS`**（2026-12-31T16:33:32Z）。

## AliasAgent 委派核对表

| 任务项 | 标注归属 | 群 ID | 委托 requestId | 实际执行者 | 说明 / 跳过理由 |
|---|---|---|---|---|---|
| 1.1–1.5 Rust Core 底座 | `[主 Agent]` | — | — | 主 Agent | 跨模块 SQLite 事务、锁、删除/换绑安全门禁、`rpc.rs` 移动端边界与 `chat/model.rs` 核心集成 |
| 2.1–2.2 Rust CLI 与方法契约 | `[主 Agent]` | — | — | 主 Agent | 与 Core RPC 字段强耦合的 CLI 命令与 `route_contract` 契约 |
| 3.1–3.3 Web UI 与 4.2 Vitest | `[AliasAgent 开发群]` | `1cdaaa16-f183-41b5-a9e7-ce7ece068370` | `g1a-web-ui-req-1` | AliasAgent 日常开发群（`项目经理` + `前端编码员`） | 边界清晰的前端协议/界面/单测，已并行委派并由主 Agent 逐项核对 `git diff`、构建与 Vitest 全绿 |
| 4.1 Rust 单元与集成测试 | `[主 Agent]` | — | — | 主 Agent | 紧随 Core/CLI 实现同步补齐并跑通全量 Rust `-D warnings` |
| 4.3 文档与回归同步 | `[主 Agent]` | — | — | 主 Agent | 小范围文档同步（2 个指南文件 + `sync_regression_cases.py`），直接由主 Agent 完成并全绿核验，避免额外在日常版新建/打扰群聊 |
| 5.1–5.3 唯一开发版构建与实窗验收 | `[主 Agent]` | — | — | 主 Agent | 主 Agent 边界：唯一开发版原地构建、实窗只读截图与独立后审 |

## 离线门禁实跑结果
- **Rust Core（`-D warnings`）**：`cargo test --locked --manifest-path rust/core-host/Cargo.toml -- --test-threads=1` → 650/650 通过（含 `g1a_worktree_lifecycle_guards_and_readonly_degradation`、`mobile_gate_allows_status_and_rejects_reclaim_and_isolated_create`；并行高负载下 `fake_app_server_setup` 偶发瞬态错误后单跑 1/1 通过）。
- **Rust CLI（`-D warnings`）**：43/43 通过（含 `dev_group_workspace_isolation_args_and_create_params`、`route_contract`、`offline_discovery`）。
- **Web 构建与单测**：`npm --prefix web run build` exit 0；`npm --prefix web test` 76 文件 / 908 用例全通过（含 `GroupWorkspaceIsolation` 11/11、`tokens.test.ts` 11/11、`protocol.test.ts`）。
- **文档与回归检查**：`python scripts/sync_regression_cases.py --check`（3,083 通过）、`python scripts/check_native_sources.py`（4,906 通过）。

## 唯一开发版真实用户路径验收（独立本地 Git 仓）
- **开发版实例与构建**：`.\run.bat -BuildOnly` 原地构建 exit 0；启动唯一开发版 `E:\Projects\AliasAgent\shell\dist\AliasAgent.Desktop.exe --profile dev`（PID `56088`），`core.ping` 核实：`dataRoot = C:\Users\76956\.aliasagent-dev`，`profile = dev`，worker `pid = 3280`，端口 `16706` 监听，日常正式版 `16705`（PID `67032`）全程未受触碰；`desktop_alerts.ps1` 全程 `desktop.alert == 0`。
- **独立本地 Git 仓**：`E:\Projects\aliasagent-g1a-accept-repo`（初始提交 `16277dd`，`main` 分支，含 `AGENTS.md` + `src/calc.mjs` + `test/calc.test.mjs`）。
- **隔离群与真实模型委托**：
  - `groupId`: `965642a7-9830-43f8-b268-d2ea9aadf3fe`（标题 `G1a实窗验收-Worktree隔离`，保留在 `%USERPROFILE%\.aliasagent-dev` 未删除）
  - 成员：`项目经理`（`74875bea-3bb0-427b-86fc-4504b80b0353`，`Codex·Astra-6.3-High`，`dev-owner`）、`编码员`（`197cd9ef-5561-4e2c-9615-e09b0d7eb38a`，`开发协作 · Max`，`dev-coder`）
  - 隔离工作区：`E:\Projects\aliasagent-g1a-accept-repo-worktrees\g1a-worktree-afeb1a`，分支 `aliasagent/g1a-accept-calc`，`baseRef = main`
  - 活跃态 `prompt.layers.inspect`（`编码员`）：`L1` 实际从 Worktree 根 `E:\Projects\aliasagent-g1a-accept-repo-worktrees\g1a-worktree-afeb1a\AGENTS.md` 加载（`status: "loaded"`, `tokens: 41`）。
  - 真实模型委托：`clientRequestId = g1a-accept-delegate-1`、`requestId = 0775ed50-7152-402e-b76c-6a146237b80a`，工单 `W4c3e91ea-6999-4f5f-83f3-25fe26d28e13`（`state: "done"`，公开 seq `10267, 10269, 10276, 10280`，私有执行含 `read_file` x4、`edit_file` x2、`run_command` x3 全部 `outcome: "ok"`），实跑 `node --test` 2/2 通过。
- **状态、脏树拒删、合并、安全回收与优雅降级**：
  - `dev-group workspace-status`（脏树）：`dirty: true, dirtyCount: 2, dirtyFiles: ["src/calc.mjs","test/calc.test.mjs"]`，源仓 `E:\Projects\aliasagent-g1a-accept-repo` 保持完全干净（`git status --short` 为空）。
  - 非强制 `dev-group workspace-reclaim`：退出码 `4`，确定性拦截 `workspace_dirty`。
  - Worktree 内提交（`d218932`）后重查 `workspace-status`：`ahead: 1, dirty: false`，`branchDiffStat` 正确包含 `src/calc.mjs` 与 `test/calc.test.mjs` 变更摘要；源仓 `git merge --no-ff aliasagent/g1a-accept-calc` 后 `node --test` 2/2 通过。
  - 在开发版可见窗口打开状态下执行 `dev-group workspace-reclaim`：退出码 `0`，`state: "reclaimed"`, `reclaimedAt: 1798737056767`；物理 Worktree 目录已删除（`Test-Path == False`）。
  - 回收后核对：`group.view`（`memberId = 编码员`）与 `prompt.layers.inspect` 均返回 `L1: { status: "skipped", reason: "workspace_unavailable" }`（不再抛 `-32602`），L0/L3/L4 保留；聊天原件（公开 seq `10267..10280`、私有 seq `10265..10279`）与工单 `W4c3e91ea-6999-4f5f-83f3-25fe26d28e13` 完整保留；对已回收群调用 `group.send` 退出码 `4`，确定性返回 `workspace_reclaimed`。
- **同窗只读截图证据**（同一可见窗口 PID `56088`）：
  - 活跃分支态：`build/history-review/g1a-active-badge.png`（头部清晰显示 `隔离分支 · aliasagent/g1a-accept-calc`，侧栏 `切换` 按钮禁用，聊天栏无多余 Git 按钮）。
  - 已回收只读态：`build/history-review/g1a-reclaimed-badge.png`（通过 `group.settings.changed` 实时切换为琥珀色 `工作区已回收（只读历史）`，原群消息与 diff 完整保留，侧栏 `切换` 恢复可用）。
- **清理与端口释放**：关闭本轮开发版进程 `56088` 后核实 `PORT_16706=0`、`PORT_16705=1`，测试群原件保留在 `%USERPROFILE%\.aliasagent-dev`。
- **Android 模拟器补测记录（2027-01-01）**：原记录曾误以「未获用户确认 Android 真机」跳过本机 `rustmobile`（Android 15）模拟器实测，已在 [android-full-test-2027-01-01.md](../../../../Docs/Regression/android-full-test-2027-01-01.md) 完成 `rustmobile` 模拟器实测补录与留证：
  - 本机 `rustmobile` 安装最新 `app-debug.apk`（`1.7.0`, `versionCode=2`）经真实 cpolar HTTPS 隧道（`https://cardinal1995.cpolar.cn`）配对唯一开发版 `16706`（新增配对设备 `L_LeLdcHnwBzly4E`，既有 3 台设备未触碰），冷启动自动重连进入主界面（`mobilePingCount` 0 → 32，全程 `desktop.alert == 0`）；
  - 实屏截图 [android-full-01-coldstart-list.png](../../../../build/history-review/android-full-01-coldstart-list.png) 与 [android-full-03-live-sync.png](../../../../build/history-review/android-full-03-live-sync.png) 核实 G1a 真实群 `G1a实窗验收-Worktree隔离` 在 Android 会话列表正常展示且与桌面端 [desktop-dev-full-sync-compare.png](../../../../build/history-review/desktop-dev-full-sync-compare.png) 一致；
  - 同步实跑 Android 原生 Gradle 单测（`ImageSelectionTest` 4/4 + `PairingAddressTest` 6/6）、Rust Core 移动端门禁/脱敏测试（`mobile` 29/29 + `cross_access` 7/7 + `workspace_isolation` 4/4）与 Web 移动端/隔离组件去重单测（12 个 `web/src/` 入口 / 146 用例全绿）；工作区设置弹窗隐藏回收按钮（`GroupEditors.tsx`）与 RPC 拒绝写操作由上述组件与协议单测覆盖（本轮未在模拟器交互打开设置弹窗）。
  - 边界说明：物理摄像头扫码与权限弹窗（`N01`/`N02`）受限于无实体镜头及禁止 `adb input` 点击自动化，改用仓库内置 `AcceptanceInstrumentation` 完成真实 HTTPS 隧道配对。

## 独立后审记录
- **独立后审子 Agent**：`57531c66-ea1a-447a-b568-acc720bc0c10`（未参与实施，只读核查）。
  - Round 1 指出 2 项缺口（`Docs/user-guide/web-core-shim.md` 漏登记 `group.create`/`group.child.create` 的 `workspaceIsolation` 参数；`usage.txt`/`external_guide.rs` 未同步 `dev-group` 隔离选项与子命令），当场修复并复跑 43/43 CLI 单测与 Core 集成测。
  - Round 2 指出 `web-core-shim.md:264` `group.child.create` 参数与返回签名须对齐 `cross.rs`/`methods.json`，当场修正。
  - Round 3 复核返回 **`VERDICT: PASS`**（2026-12-31T17:19:32Z），准予归档。
