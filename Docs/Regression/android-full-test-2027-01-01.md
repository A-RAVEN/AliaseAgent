# Android 模拟器全量测试与历史漏测补测任务单与执行报告（2027-01-01）

> **执行环境**：唯一开发版 `E:/Projects/AliasAgent/shell/dist/AliasAgent.Desktop.exe --profile dev`（端口 `16706`，PID `67536`，worker PID `56416`，数据根 `%USERPROFILE%/.aliasagent-dev`，日常正式版 `16705` 全程未触碰）+ 本机 Android 15 模拟器 `rustmobile`（`E:/Projects/AliasAgent/build/rust-android-emulator-37.3.10/emulator/emulator.exe`，`ANDROID_AVD_HOME=E:/Projects/AliasAgent/build/mobile-transport-avd-546fa393/`，序列号 `emulator-5554`）。
> **严格纪律**：所有产品操作经 AliasAgent CLI 与仓库内置 `AcceptanceInstrumentation` 合法入口，零 `adb input` 模拟点击、零 WebView 脚本注入、零凭据复制、零撤销既有配对、零删改聊天记录；截图均为非交互只读采集（Android 端 `adb exec-out screencap -p`，桌面端 Win32 `PrintWindow`）；全部修改先落盘任务再执行，最终交由本地 Codex CLI（`gpt-6.3-astra` / `high` / `-s read-only`）独立审查。

## 1. 历史漏做 Android 模拟器实测变更盘点（逐项补测结论）

核查 `openspec/changes/archive/` 2026-12-29 至 2026-12-31 共 16 个归档变更，其中明确涉及 Web/移动端/跨端同步的共 **12 项（B1–B12）**（其余 4 项未涉及本次移动端/Web 验收范围）。本轮逐项核对结果严格区分 **`rustmobile` 实屏/实时通道已验项**、**仅组件/协议单测已验项** 与 **本轮未实屏项**，不混为一谈：

| # | 归档变更 | 移动端/Android 涉及点 | `rustmobile` 实屏/实时通道已验 | 工程单测已验（协议/组件） | 本轮实屏未覆盖与说明 |
|---|---|---|---|---|---|
| B1 | `2026-12-29-add-isolated-caller-group-lifecycle` | 仅列活跃会话、剥离 `callerId`/`createdByCallerId`/`archivedById`、过滤不可见关联委托、禁止归档/恢复 | 实屏仅列活跃群；对比桌面 [desktop-dev-full-sync-compare.png](../../build/history-review/desktop-dev-full-sync-compare.png)（`6 笔委托`），Android [android-full-04-landscape.png](../../build/history-review/android-full-04-landscape.png) 实测过滤为 `2 笔委托 · 仅电脑可管理`；新建活跃群无刷新同步 [android-full-03-live-sync.png](../../build/history-review/android-full-03-live-sync.png) | Rust `mobile_list_rejects_archive_queries_but_keeps_the_active_list`、`paired_replies_never_carry_internal_caller_identity`、`cross_group_hidden_ancestor`、`cross_group_desktop_only`；Web `SessionList.test.tsx` (11/11) | 未从 `rustmobile` WebView 注入 `group.archive`/`includeArchived=true` 写请求 |
| B2 | `2026-12-29-add-layered-prompts-and-card-assembly`（O1） | `prompt.layers.inspect` 剥离主机绝对路径、禁主机 `workspace` 探测 | 无（本轮未交互点开成员提示词来源或注入 RPC） | Rust `mobile_redaction_removes_absolute_paths_from_metadata_and_hint_text`；Web `PromptLibrary.test.tsx` (22/22) | 仅协议与组件覆盖，无 `rustmobile` 实屏展开页截图 |
| B3 | `2026-12-29-improve-member-retry-visibility-and-skip`（O2） | `runningSteps` 可见但 `canSkip=false`、移动端隐藏跳过按钮、`group.step.skip` 返回 `-32601` | 无（本轮未触发并发卡顿重试过程行） | Rust `live_step_progress_broadcasts_counts_and_hides_skip_from_mobile`、`step_progress_never_offers_skip_to_a_paired_mobile_peer`、`cross_group_desktop_only`；Web `GroupProcessRow.test.tsx` (29/29)、`GroupCorrectionNotice.test.tsx` (15/15) | 仅协议与组件覆盖 |
| B4 | `2026-12-30-add-peer-profiles-and-work-continuation-guidance`（P2） | 同伴备注可编辑但 `template.peerNotes.draft` 按端放行/只读边界、`group.member.update` 保持完整回填 | 无（禁 `adb input` 交互点开成员编辑弹窗） | Rust `mobile_allows_read_only_peer_notes_draft_and_still_rejects_unknown_methods`、`g1b_coordinator_workflow...`（保 `writablePaths` 改 `peerNotes` 放行） | 仅协议覆盖 |
| B5 | `2026-12-30-harden-external-retries-owner-self-claim-and-background-jobs`（Q2） | `backgroundJobs` 无正文可见、`canKill=false`、隐藏停止按钮、`group.job.kill` 返回 `-32601` | 无（本轮未挂长静默后台作业） | Rust `cross_group_desktop_only`（`group.job.kill` `-32601`）、`paired_replies_never_carry_internal_caller_identity`（`canKill=false`）；Web `commandJobs.test.ts` (1/1)、`GroupProcessRow.test.tsx` (29/29)、`tokens.test.ts` (11/11) | 仅协议与组件覆盖 |
| B6 | `2026-12-30-unblock-parallel-owner-and-refresh-external-tools`（P1） | 移动端同步展示会话更新、并发群在途成员与群主回复同屏、拒绝桌面定位 `action="create"` | 仅实屏已验 CLI 新建群 `安卓全量实测-跨端同步验证` 无刷新实时同步置顶 [android-full-03-live-sync.png](../../build/history-review/android-full-03-live-sync.png) | Rust `session_list_workspace_attach_and_activity_mobile_stripping_work_end_to_end`、`cross_group_desktop_only` | **未实屏覆盖** `UI-P1-02` 并发群在途成员与空闲群主回复共存场景 |
| B7 | `2026-12-31-add-external-agent-prompt-and-feedback` | 移动端侧栏隐藏「复制 Agent 提示词」「反馈问题」、RPC 拒绝 `external.guide`/`feedback.*` | 实屏侧栏底部仅显示 `当前电脑`、`设置` 与头像，桌面专属「复制 Agent 提示词」「反馈问题」完全隐藏 [android-full-01-coldstart-list.png](../../build/history-review/android-full-01-coldstart-list.png) | Rust `cross_group_desktop_only`（`external.guide`、`feedback.*` `-32601`）；Web `FeedbackPanel.test.tsx` (2/2) | 侧栏隐藏已实屏核实；RPC 拒斥由协议单测覆盖 |
| B8 | `2026-12-31-add-external-agent-presence-and-direct-chat` | 移动端展示外部直聊房及实时在线/离线圆点、`callerId` 剥离保留 `avatarSeed` | 实屏 `DirectAcceptAgent`（`callerId=54f3a1e5-df21-40aa-8030-0140cabe78cc`）经 CLI 启停 `participant listen` 实测灰→绿→灰实时同步：[android-full-02-presence-online.png](../../build/history-review/android-full-02-presence-online.png) / [android-full-02b-presence-offline.png](../../build/history-review/android-full-02b-presence-offline.png) | Rust `participant_listen_streaming_timeout_refcount_revoke_and_mobile_strip`；Web `directExternal.test.tsx` (6/6) | 实屏未点开直聊房发送消息，仅在侧栏实证在线态推送 |
| B9 | `2026-12-31-add-group-workspace-isolation`（G1a） | 移动端只读展示隔离群、`group.workspace.status` 剥离主机路径、工作区设置隐藏回收按钮、拒绝 `reclaim`/隔离建群 | 实屏仅已验列表正常展示 `G1a实窗验收-Worktree隔离`、`G1实验·Worktree-A·Parser`、`G1实验·Worktree-B·Report` 且与桌面端一致 [android-full-01-coldstart-list.png](../../build/history-review/android-full-01-coldstart-list.png) | Rust `mobile_gate_allows_status_and_rejects_reclaim_and_isolated_create`；Web `src/group/GroupWorkspaceIsolation.test.tsx` (13/13) | **未实屏打开** `GroupEditors.tsx` 工作区设置弹窗核验回收按钮隐藏（由组件与协议单测覆盖） |
| B10 | `2026-12-31-add-coordinator-group-workspace-workflow`（G1b） | 移动端展示统筹群/子群树与只读标识、群/成员设置禁用统筹群开关与 `writablePaths` 编辑、保存其他字段保留 `writablePaths`、拒绝 `merge`/`workspaceIsolationEnabled`/`writablePaths` 篡改 | 实屏已验竖屏与横屏分栏完整渲染 `G1b实窗验收-多职能统筹群` 及子群树（`子群B-text`、`子群A-math`）、子群链接、委托数过滤（`2 笔委托`）与 `仅电脑可管理` 提示，主聊天表格无溢出：[android-full-04-landscape.png](../../build/history-review/android-full-04-landscape.png) / [android-full-05-resumed-portrait.png](../../build/history-review/android-full-05-resumed-portrait.png) | Rust `g1b_coordinator_workflow_child_creation_auth_merge_conflict_and_reclaim`、`g1b_writable_paths_validation_glob_traversal_and_symlink_escape`；Web `src/group/GroupWorkspaceIsolation.test.tsx` (13/13) | **未实屏打开**群设置/成员设置界面验证统筹群开关禁用与 `writablePaths` 只读展示（由组件与协议单测覆盖） |
| B11 | `2026-12-29-fix-group-kv-cache-and-compaction-reliability` | `ContextRing.tsx`、`userError.ts`、`GroupView.tsx` 缓存诊断与用户可读错误展示 | 实屏已验 `GroupView` 正常渲染 G1b 聊天记录无报错 [android-full-04-landscape.png](../../build/history-review/android-full-04-landscape.png) | Web `src/components/ContextRing.test.tsx` (3/3) | **未实屏触发**缓存异常或压缩错误卡片 |
| B12 | `2026-12-30-streamline-delegated-work-and-live-tool-progress`（Q1） | `App.tsx`、`GroupProcessRow.tsx`、`activity.ts` 配对移动端实时工具进度只读展示 | 无（本轮未触发在途工具调用过程行） | Web `src/group/GroupProcessRow.test.tsx` (29/29) | 仅组件测试覆盖，无 `rustmobile` 在途过程行实屏截图 |

## 2. 执行任务清单与核验状态

### T1. 规则防复发与测试前置
- [x] **T1.1** 将 `## 本机 Android 模拟器（凡涉及移动端/Web 改动必测，严禁跳过）` 置顶到 [AGENTS.md](../../AGENTS.md#L1-L8) 第 1 行，移除尾部重复节，降低规则因系统上下文尾部截断而遗漏的风险。
- [x] **T1.2** 核对唯一开发版（`E:/Projects/AliasAgent/shell/dist/AliasAgent.Desktop.exe --profile dev`，PID `67536`，worker PID `56416`，`16706`，`dataRoot=C:\Users\76956\.aliasagent-dev`，`mobile status` `phase=ready`，`origin=https://cardinal1995.cpolar.cn`，既有 3 台配对设备未触碰）与 `rustmobile` 模拟器（`emulator-5554`，Android 15 API 35 x86_64）就绪，日常正式版 `16705` 全程未触碰。
  - **环境排查实录**：`rustmobile` 冷启动后虚拟 `wlan0` 未自动关联 `AndroidWifi`（`Active default network: none`，导致首轮配对 DNS 解析 `cardinal1995.cpolar.cn` 失败）。执行 `adb -s emulator-5554 shell "cmd wifi connect-network AndroidWifi open"` 后立即获得 `10.0.2.16/24`、`Active default network: 100`，`ping cardinal1995.cpolar.cn` 2/2 0% 丢包（9.8ms）。

### T2. 离线原生与跨端自动化全量门禁
- [x] **T2.1** Android 原生 Gradle 构建与单元测试全部通过：
  - 命令：`.\gradlew.bat :app:testDebugUnitTest :app:assembleDebug :app:assembleDebugAndroidTest`（exit 0）及 `:app:testDebugUnitTest --rerun-tasks --info`（exit 0，58s）。
  - JUnit XML 核对：`com.aliasagent.mobile.ImageSelectionTest` **4/4** passed、`com.aliasagent.mobile.PairingAddressTest` **6/6** passed（合计 **10/10**，0 failed / 0 skipped）。
  - Debug APK 元数据实测：`com.aliasagent.mobile` `versionCode=2`, `versionName=1.7.0`, `minSdk=26`, `targetSdk=36`。
- [x] **T2.2** Web 移动端/跨端去重 Vitest 与 Rust Core 移动端门禁/脱敏测试全部通过：
  - **Web Vitest（12 个独立 `web/src/` 测试入口 / 146 条去重用例，单次合跑全绿，exit 0，12.68s）**：
    - `web/src/App.mobile.test.tsx` **2/2**（注：首轮与 Gradle/模拟器并发冷启时 1 项 15s 超时；空闲独立复跑 2/2 6.4s 及本次 12 文件合跑 2/2 7.9s 稳定通过）
    - `web/src/components/MobileAccess.test.tsx` **31/31**
    - `web/src/components/FeedbackPanel.test.tsx` **2/2**
    - `web/src/components/SessionList.test.tsx` **11/11**
    - `web/src/components/PromptLibrary.test.tsx` **22/22**
    - `web/src/components/ContextRing.test.tsx` **3/3**
    - `web/src/group/directExternal.test.tsx` **6/6**
    - `web/src/group/GroupWorkspaceIsolation.test.tsx` **13/13**（注：`src/group/GroupWorkspaceIsolation.test.tsx` 转发导入 `web/test/GroupWorkspaceIsolation.test.tsx`，此处仅计 1 次、不重复计数）
    - `web/src/group/GroupProcessRow.test.tsx` **29/29**
    - `web/src/group/GroupCorrectionNotice.test.tsx` **15/15**
    - `web/src/group/commandJobs.test.ts` **1/1**
    - `web/src/tokens.test.ts` **11/11**（0 违规）
  - **Rust Core（`cargo test --locked --manifest-path rust/core-host/Cargo.toml --bin aliasagent-core ... -- --test-threads=1`）**：
    - `mobile` 过滤：**29/29 passed**
    - `cross_access` 过滤：**7/7 passed**（与 `mobile` 重叠 4 项，覆盖 `cross_group_desktop_only`、`cross_group_hidden_ancestor`、`paired_replies_never_carry_internal_caller_identity` 等）
    - `workspace_isolation` 过滤：**4/4 passed**（与 `mobile` 重叠 1 项，覆盖 G1a/G1b 全部工作区隔离与移动端守卫）
  - **仓库一致性检查**：`python scripts/sync_regression_cases.py --check`（3,083 场景通过）、`python scripts/check_native_sources.py`（4,911 文件通过）。

### T3. `rustmobile` Android 15 模拟器端到端实测（连唯一开发版 `16706`）
- [x] **T3.1 真实 HTTPS 配对与凭据隔离核对（`M01` / `M08` / `S-b9d14512`）**：
  - 安装最新 `app-debug.apk` 与 `app-debug-androidTest.apk` 到 `emulator-5554`；保留未配对首屏截图 [android-full-00-unpaired.png](../../build/history-review/android-full-00-unpaired.png)（显示 `连接 AliasAgent` / `扫码连接电脑`）。
  - 经 `aliasagent --profile dev mobile pair --empty` 获取一次性邀请链接（全程不打印原链接或 Cookie），通过 `AcceptanceInstrumentation` 完成真实 HTTPS 隧道配对（`https://cardinal1995.cpolar.cn`）。
  - 核对结果：`shared_prefs/connection.xml` 仅含 `<string name="origin">https://cardinal1995.cpolar.cn</string>`，零一次性码/Cookie 泄漏；`files/acceptance-invitation` 读取后立即删除；`mobile status` 设备数 `3 → 4`（新增 `L_LeLdcHnwBzly4E`，既有 3 台设备全部保留）。
- [x] **T3.2 APK 冷启动自动重连与心跳持续验证（`N07`；`S-349604b8` 仅覆盖 APK 重启分支）**：
  - `adb -s emulator-5554 shell am force-stop com.aliasagent.mobile` 后经正常用户入口 `am start -n com.aliasagent.mobile/.MainActivity`（无任何 Instrumentation）冷启动；
  - 自动重连至 `https://cardinal1995.cpolar.cn` 进入已配对会话列表（隐藏旧版原生顶栏，底部展示 `当前电脑` + `设置`），`mobilePingCount` 从 `0 → 3 → 4 → 10 → 14 → 27 → 32` 持续递增，截图见 [android-full-01-coldstart-list.png](../../build/history-review/android-full-01-coldstart-list.png)。
  - 未覆盖分支：`S-349604b8` 要求的「PC 端核心独立重启后再连」本轮未执行。
- [x] **T3.3 实屏视觉、外部 Agent 在线态同步、跨端新建群同步与横竖屏/前后台恢复**：
  - **外部 Agent 在线/离线圆点实时同步（B8）**：对 `DirectAcceptAgent`（`id=8f418ecd-55ae-431f-a4d1-79cbc9d5890b`, `callerId=54f3a1e5-df21-40aa-8030-0140cabe78cc`）经 CLI 启停持续 `participant listen` → 实屏灰→绿→灰实时同步：[android-full-02-presence-online.png](../../build/history-review/android-full-02-presence-online.png) / [android-full-02b-presence-offline.png](../../build/history-review/android-full-02b-presence-offline.png)。
  - **跨端新建群无刷新实时同步（`S-c814f7b8` 列表同步分支）**：经 CLI 在开发版新建群 `安卓全量实测-跨端同步验证`（`id=9d873f7d-796b-4e9f-9501-6cd626bac15e`，已保留于 `%USERPROFILE%\.aliasagent-dev`），Android 侧栏无刷新实时同步置顶：[android-full-03-live-sync.png](../../build/history-review/android-full-03-live-sync.png)，与同数据根唯一开发版桌面端同刻只读截图 [desktop-dev-full-sync-compare.png](../../build/history-review/desktop-dev-full-sync-compare.png) 列表树一致（未验证未发送草稿保留分支）。
  - **横屏分栏与前后台恢复（`L06` 旋转布局 / `L05` 会话恢复分支）**：旋转至横屏（`user_rotation=1`）展示左侧会话树 + 右侧 `G1b实窗验收-多职能统筹群` 聊天区双栏布局，实测 `群协作 · 1 位外部参与者 · 2 笔委托 · 仅电脑可管理`（桌面为 `6 笔委托`），见 [android-full-04-landscape.png](../../build/history-review/android-full-04-landscape.png)；切回竖屏、Home 退后台再回前台，原群聊天记录、Markdown 表格与空输入栏完整保留无裁切，见 [android-full-05-resumed-portrait.png](../../build/history-review/android-full-05-resumed-portrait.png)（未验证含未发送草稿的前后台恢复分支）。
- [x] **T3.4 移动端 RPC 脱敏与写拒斥边界核验（如实区分层级）**：
  - **实屏通道直接核实项**：活跃列表仅含未归档群、不可见委托链接过滤（桌面 `6 笔` → 移动 `2 笔`）、`仅电脑可管理` 标识、桌面专属侧栏按钮隐藏（B7）、`DirectAcceptAgent` 在线态推送（B8）、`connection.xml` 零凭据落盘（`S-b9d14512`）。
  - **工程协议层核实项**：严格遵守不复制 `rustmobile` WebView Cookie、不向应用注入脚本、不新增后撤销第 5 台配对设备的安全红线，因此各禁止写 RPC 的精确错误码（`group.workspace.reclaim`、`group.workspace.merge`、`group.step.skip`、`group.job.kill`、`group.archive`、`external.guide`、`feedback.*` 返回 `-32601`；`group.list(includeArchived=true)`、`group.create(workspaceIsolation*)`、`group.update(workspaceIsolationEnabled)`、`group.member.update(修改或清除 writablePaths)` 返回 `-32602`；`prompt.layers.inspect` 路径剥离）通过源码逐行审阅（`rust/core-host/src/native/rpc.rs`）+ Rust Core `mobile` (29/29) / `cross_access` (7/7) / `workspace_isolation` (4/4) 集成与单元测试核验通过，**不伪称为经由 `rustmobile` WebView 实发写请求**。

### T4. 缺陷闭环、记录更新、资源清理与 Codex 独立审查
- [x] **T4.1 缺陷核查**：本轮 T2/T3 测试未发现产品代码回归或 `desktop.alert` 异常弹窗（0 处产品缺陷修复需求）；排查并记录 2 处测试环境细节（`rustmobile` 冷启动需手动关联 `AndroidWifi`；`App.mobile.test.tsx` 在与 Gradle+模拟器并行冷启时偶发 15s 超时，空闲复跑稳定 6.4s–7.9s 通过）。
- [x] **T4.2 归档执行记录补录**：已将本轮 `rustmobile` 实测证据、截图路径与诚实范围边界补录至 G1a [execution.md](../../openspec/changes/archive/2026-12-31-add-group-workspace-isolation/execution.md) 与 G1b [execution.md](../../openspec/changes/archive/2026-12-31-add-coordinator-group-workspace-workflow/execution.md)。
- [x] **T4.3 干净清理本轮运行资源**：
  - `task-13581`（`Invoke-MonitoredDesktop`，PID `67536`）全程 20m53s `desktop.alert == 0`，经 `core.shutdown` 干净退出；
  - `rustmobile` 经 `adb -s emulator-5554 emu kill` 干净关闭（保留已配对 `connection.xml` 与快照，`adb devices` 列表为空）；
  - 最终核验：`PORT_16706=0`、`PORT_16705=1`（日常正式版全程零触碰）、开发版全部既有与新建聊天原件保留在 `%USERPROFILE%\.aliasagent-dev`、`FINAL_DEVICES=4` / `FINAL_PINGS=32`。
- [x] **T4.4 Codex CLI 独立审查执行结果**：
  - Round 1（`gpt-6.3-astra` / `high` / `-s read-only`）返回 `REVISE_REQUIRED`（0 Blocking、4 Major、2 Minor）：指出遗漏 B11/B12、重复计入 `GroupWorkspaceIsolation` 13 条用例、部分手册场景应拆分为已验/未验子项并补列 `M07`/`U01–U12`、G1a/G1b 实屏与组件边界须更严格区分；已逐项修订。
  - Round 2（`gpt-6.3-astra` / `high` / `-s read-only`）复核返回 **`APPROVE`**（0 Blocking、0 Major；M1–M4 与 2 项 Minor 全部闭环；34 处相对链接与 146 条去重 Web 用例计数独立核实无误；并顺手采纳第 8 行 Minor 措辞修正）。

## 3. Android 全量回归手册项（`Docs/Regression/ui.md`）诚实覆盖边界清单

遵循 `AGENTS.md`「整体要求只要有一项未满足，就明确列出未满足的子项与限制，严禁用总数或概括措辞替代缺口」：

| 回归项 | 覆盖状态 | 本轮已验内容 | 本轮未验内容 / 限制说明 |
|---|---|---|---|
| `M01`、`M08`、`N07`、`S-b9d14512` | **模拟器实测通过** | 开发版 `mobile status` 状态核对、真实 HTTPS 隧道配对与 `connection.xml` 零凭据落盘、APK 强停冷启动自动重连与心跳递增（0→32） | 无（`M08` 通过 `AcceptanceInstrumentation` 完成邀请注入，见下 `N01`/`N02`） |
| `L06` | **模拟器实测通过（旋转分支）** | `user_rotation` 横屏双栏分栏与恢复竖屏单页完整显示（[04](../../build/history-review/android-full-04-landscape.png) / [05](../../build/history-review/android-full-05-resumed-portrait.png)） | 未单独测试 Android 多窗口分屏模式 |
| `S-349604b8` | **部分子项已实测（整体未完整闭环）** | APK 强停冷启动自动重连与心跳恢复 | 未执行「PC 核心独立重启后客户端自动重连」分支 |
| `S-c814f7b8` | **部分子项已实测（整体未完整闭环）** | CLI 新建群无刷新实时同步至 Android 列表顶部（[03](../../build/history-review/android-full-03-live-sync.png)） | 未验证阅读位置与未发送输入草稿保留分支 |
| `L05` | **部分子项已实测（整体未完整闭环）** | Home 退后台再回前台恢复当前群聊天记录与界面（[05](../../build/history-review/android-full-05-resumed-portrait.png)） | 截图输入栏为空，未验证未发送草稿保留分支 |
| `D14` | **部分子项已实测（整体未完整闭环）** | Debug APK `applicationId`、`versionCode=2`、`versionName=1.7.0`、`minSdk=26`、`targetSdk=36` 与安装运行核对 | 未覆盖 Release/正式签名渠道构建与跨版本升级兼容 |
| `M07` | **仅组件单测覆盖** | `MobileAccess.test.tsx` (31/31) 覆盖配对码展示与倒计时边界 | 本轮未在桌面端打开配对弹窗做人工核对，且不记录有效二维码凭据 |
| `M02`–`M06`、`M09`–`M12` | **仅工程单测覆盖（未破坏既有隧道/配对）** | `MobileAccess.test.tsx` (31/31) + Rust `mobile` (29/29) | 受 `AGENTS.md` 禁止撤销配对与破坏既有已登录/已配对隧道约束，未在开发版改写/关闭活动隧道 |
| `N01`、`N02` | **未实测（交互入口与实体镜头受限）** | `rustmobile.avd/config.ini` 虽配置后置 `virtualscene`，但无实体扫码镜头且受 `AGENTS.md` 禁止 `adb input` 点击权限弹窗约束 | 改由仓库内置 `AcceptanceInstrumentation` 完成真实 HTTPS 配对，**不宣称相机权限弹窗或扫码识别已验** |
| `N03`–`N06`、`N08`–`N11` | **未实测（禁止 UI 点击自动化）** | 地址校验与选图 MIME/权限纯逻辑由 `PairingAddressTest` (6/6) 与 `ImageSelectionTest` (4/4) 覆盖 | 受 `AGENTS.md` 禁止 `adb input` 模拟点击约束，未在模拟器执行扫码取消/换电脑/错误页重试/系统选图/外链交接的完整 UI 交互流程（`N04`/`N08` 等完整交互流程未被单测覆盖） |
| `U01`–`U12`（`Docs/Regression/ui.md:366-383` 移动端增量） | **部分实测 + 部分单测（整体未全覆盖）** | `U01`（`mobile status` 核对）、`U04`（稳态心跳与退后台回前台）、`U06`（列表与委托过滤/侧栏隐藏）、`U08`（新 Web 切电脑入口隐藏旧顶栏）有部分实屏与单测依据；`U02`/`U03`/`U05`/`U07`/`U09`–`U12` 由对应 Rust `mobile` / Web `MobileAccess` / Android Kotlin 单测覆盖部分逻辑 | `U02`/`U03`/`U05` 涉及断线/失效/隧道变更，`U07`–`U12` 涉及移动端触控导航、选图、对话框与弱网翻页交互，受非破坏性与禁 `adb input` 规则约束未在 `rustmobile` 做端到端交互实测 |
