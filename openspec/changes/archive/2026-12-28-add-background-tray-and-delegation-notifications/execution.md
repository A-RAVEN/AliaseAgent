# 阶段 L1 执行与验收记录（`add-background-tray-and-delegation-notifications`）

## 1. 实施与自查摘要

- **Rust 核心无正文瞬态通知（2.1）**：
  - `rust/core-host/src/native/chat/group.rs`：在 `send` 内 `admit` 成功后且 `chain.advance` 之前发出 `@caller` 委托 `delegation.notice`（`kind: "started"`），在 `settle` 后发出终态 `delegation.notice`（`completed` / `failed` / `cancelled` / `superseded`，附 `stopReason`）；幂等重放不重复发；载荷仅含 `{kind, groupId, groupTitle, callerName, requestId, stopReason?}`，不携带正文/私有记录/路径且不写 `messages` 表；普通 `group.send` 与跨群子委托不触发。
  - `rust/core-host/src/native/mod.rs`：将 `"delegation.notice"` 加入 `terminal_notification` 控制通道防背压丢弃，并仅向本机非配对连接发送（跳过 `peer.device.is_some()` 的配对手机端）。
- **Desktop Shell 后台托盘模式与延迟开窗（2.2）**：
  - `shell/AliasAgent.Desktop/{DesktopOptions.cs,Program.cs,LifecyclePolicies.cs,MainForm.cs,ShellApplication.cs}`：新增 `--background`（与 `--selftest` 互斥，允许与 `--exit-stdin` 组合）；预检与启动失败在 `--background` 下跳过阻塞模态 `MessageBox.Show`（照常写 `DesktopAlert.Report`、回收退出）；带 `--background` 第二实例直接退出 `0` 且不唤起已有窗口；新增 `ShellEvent.CoreReadyBackground`（`WaitingReady -> HiddenToTray`）；启动期提前开启第二实例监听并检查 `PendingOpen`；后台启动与无窗重启（含 Watchdog 自动重启）进入 `HiddenToTray` 不建窗、不初始化 WebView2，仅首次后台就绪发一次 `Info` 气泡；全类保持单点 `CreateMainForm`，支持防重入按需开窗、`CoreCrashed` 跳过死端口直显错误页、以及延迟开窗 WebView2 失败不杀运行中后台核心。
- **委托监听、托盘气泡与点击直达群（2.3）**：
  - `shell/AliasAgent.Desktop/CoreDelegationWatcher.cs`：连接所托管核心 WS，先 `core.ping { compactEvents: true }` 校验 `launchId` / `profile` 归属；64 KiB 安全排空超大非通知帧不断连；纯函数 `DelegationBalloonPolicy` 实现 `(requestId, kind)` 256 容量 FIFO 去重、主窗口前台获焦抑制、文案映射；直走 `PresentBalloon` 绝不触发 `DesktopAlert.Report`；非委托气泡清空 `_pendingBalloonGroupId`；点击气泡热窗口优先 `workspace.show { target: "group", id }` 回退 `groupComposer`，冷开窗走 `?openGroup=<groupId>`。
  - `web/src/App.tsx`：挂载时将 `?openGroup` 捕获进 `pendingOpenGroupRef`，在 `loadSessions()` 收到 `session.list` 后消费并 `window.history.replaceState` 清除 `openGroup` 参数，命中匹配群即 `activateSession`，无效 ID 回退 `sessions[0]`。
- **CLI / MCP 显式 `--auto-start-background`（2.4）**：
  - `rust/core-host/src/bin/aliasagent/{profile.rs,dev_group.rs,mcp_server.rs,usage.txt}`：扩展 `Endpoint` 记录 `explicit_port` / `explicit_config`；全部 6 个 `dev-group` 子命令解析无值布尔开关 `--auto-start-background`（重复报错退出 `2`）；MCP 完整模式 6 个 `aliasagent_dev_group_*` 工具支持可选布尔 `autoStartBackground`（`--participant-only` 严守 6 工具不暴露）。拒绝 `--profile test`；先探测 TCP `127.0.0.1:<port>`，端口已有监听绝不拉起（保持退出码 `3`）；仅 TCP 不可达时严格同源定位 `AliasAgent.Desktop.exe`，并通过 Windows `CreateProcessW`（`bInheritHandles = FALSE` + `CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW | DETACHED_PROCESS`）分离拉起，彻底避免继承调用方 stdout/stderr 管道句柄导致脚本卡死；轮询 `core.ping` 核验就绪。
  - 同步更新 `Docs/user-guide/{desktop-shell.md,external-dev-workflow.md,agent-management-cli.md}`。

## 2. 确定性测试与不变量核对（3.1 & 3.2）

- **Rust 6-crate 全量 `cargo test --workspace`**：`541 passed, 0 failed, 0 warnings`（`aliasagent` CLI `30/30`、`aliasagent-core` `496/496`、`task_cli` `1/1`、`audio-*`/`music-*` `14/14`）。
- **Desktop Shell `dotnet test shell/AliasAgent.Desktop.sln`**：`220 passed, 0 failed`（含 `BackgroundTrayAndDelegationTests` 9 项、`DesktopOptionsTests`、`ShellRestartAndTrayTests` 单点建窗守卫、`CoreHealthDocumentationTests` 4/4）。
- **Web `tsc --noEmit && npm run build && npm test`**：`69 test files, 771 passed, 0 failed`（含 `App.workspace.test.tsx` `?openGroup` 用例）。
- **不变量核对**：`git diff --stat -- rust/core-host/src/compaction_plan.rs rust/core-host/src/native/store/database.rs web/src/protocol.ts` 输出为空（零改动）。

## 3. 唯一开发版两阶段真实路径验收（4.1）

- **构建制品**：原地执行 `scripts/start_development.ps1 -BuildOnly` 构建 `E:/Projects/AliasAgent/shell/dist/AliasAgent.Desktop.exe`、`rust/core-host/target/debug/{aliasagent-core.exe,aliasagent.exe}`、`web/dist/`；数据根 `%USERPROFILE%/.aliasagent-dev`，所有原群聊天完整保留。
- **验收群与定位**：
  - 原群：`35b62b01-0583-4233-8ee8-f99463ae3ba7`（标题 `阶段L1·后台托盘实测群`），群主成员 `121b1bf1-2099-4d90-9e2c-4150e02b492f`（`开发主程:general:dev-owner`），外部调用者 `92476551-7d34-473d-af25-a3423fda9f28`（`participantId: f738c554-4f47-4061-a6f0-dec4edf2292f`）。
- **Phase A（分离式 CLI `--auto-start-background`）**：
  - 首次试跑中暴露了 Windows `Command::spawn` `bInheritHandles=TRUE` 导致 PowerShell 捕获 stdout 管道不关闭的真实根因，立即改用 `CreateProcessW(..., bInheritHandles=0, ...)` 修复并补单测，随后重跑 Phase A 全通过：
  - `aliasagent --profile dev dev-group open ... --auto-start-background` 退出 `0`（耗时 `3205ms` 立即返回 EOF）；
  - 分离拉起的进程为 `E:\Projects\AliasAgent\shell\dist\AliasAgent.Desktop.exe`（PID `22600`），`core.ping` 返回 `ok=true, profile=dev, dataRoot=C:\Users\76956\.aliasagent-dev`；
  - Win32 `EnumWindows` 实测 `VISIBLE_WINDOW_COUNT=0`；`desktop-shell.log` 新增 `33` 行、`ALERTS=0`，含 `启动完成：已进入后台托盘模式（未创建窗口，WebView2 延迟初始化）` 与 `外部委托通知监听已连接核心（端口 16706）`；
  - `core.shutdown` 礼停返回 `{"ok":true}`，核实 `AFTER_PHASE_A_PROCS=0 PORT_16706=0`。
- **Phase B（`DesktopMonitor` 实时 stderr 监控 + 真实网关委托 + 唤醒实窗截图）**：
  - 以 `[AliasAgent.DesktopMonitor]` 启动 `AliasAgent.Desktop.exe --profile dev --background --exit-stdin`（PID `54220`），实测 `VIS_AFTER_BG_START=0`；
  - 二次启动 `AliasAgent.Desktop.exe --profile dev --background` 退出 `0` 且 `VIS_AFTER_BG2=0`（不唤起窗口）；
  - 经真实网关发起 `dev-group delegate-wait`（`requestId: cc888c20-0ed9-43a6-9dd6-02610c8df4e4`, `clientSendId: 0b0b3aaf-41f7-4841-9e03-07fdc301ef6a`），退出 `0`、`status=completed`，模型实答 `后台托盘与委托气泡已就绪`（`seq: 4960`）；
  - `desktop-shell.log` 逐条记录 `19:22:59.649 收到外部委托通知：kind=started` → `19:23:01.173 收到外部委托通知：kind=completed` → `19:23:02.698 后台模式延迟创建窗口并已显示`，全程 `ALERTS=0`（零 `desktop.alert`）；
  - 原群 `group.view`（`snapshot.attemptId: ab4424db-7408-4b8c-ab85-5a9a01b3f4ee`）与 `message.query`（`publicOnly: true` 2 条、`NOTICE_IN_MESSAGES_COUNT=0`）核对一致；
  - 经无 `--background` 二次启动（`WAKE_EXIT=0`）+ `workspace.show { target: "group", id: "35b62b01-0583-4233-8ee8-f99463ae3ba7" }` 唤起同根唯一开发版可见窗口，用 PowerShell 5.1 `scripts/capture_windows_release_window.ps1` 截存 `build/history-review/stage-l1-dev-accept.png`（`147,241` 字节），视觉复核群标题「阶段L1·后台托盘实测群」及外部委托消息与回复完整清晰；
  - 礼停 `core.shutdown` 后确认 `AFTER_PROCS=0 PORT_16706=0`。
- **验收边界说明**：Windows 系统「专注助手/勿扰模式」下 `NotifyIcon.ShowBalloonTip` 气泡由系统托管至通知中心，无法在无 UI 自动化的只读截图中直接拍摄系统托盘气泡弹层；托盘气泡策略、去重、点击直达与零 `desktop.alert` 由 xUnit 确定性测试 + 真实壳日志 `delegation.notice` 到达记录共同证明。

## 4. 独立交付复审（4.2）

- 独立复审子 Agent `6a6dad20-776b-441d-a7e7-65abbb209a3d`（`Stage L1 Independent Post-Reviewer`）逐项核验了全部源码改动、三端测试（xUnit 32 项、Rust CLI 4 项、Rust Core 7 项、Web Vitest 4 项）、受保护文件零改动不变量、`desktop-shell.log` 142 行原始日志（`ALERTS=0`、`started` → `completed` 严格保序）及实窗截图 `stage-l1-dev-accept.png`，出具明确结论：**`VERDICT: PASS`**。

