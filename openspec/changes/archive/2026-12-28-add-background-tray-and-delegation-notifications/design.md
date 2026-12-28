## Context

1. 当前 `AliasAgent.Desktop.exe`（[DesktopOptions.cs](../../../shell/AliasAgent.Desktop/DesktopOptions.cs)、[ShellApplication.cs](../../../shell/AliasAgent.Desktop/ShellApplication.cs)）仅支持默认前台开窗启动与 `--selftest` 无窗口自检；每次启动都会在 `StartupCoreAsync` 固定以 `showWindow: true` 弹出最大化窗口并调用 `Win32SetForegroundWindow` 抢占焦点。
2. 桌面壳状态机（[LifecyclePolicies.cs](../../../shell/AliasAgent.Desktop/LifecyclePolicies.cs)）已具备 `ShellState.HiddenToTray`、托盘菜单与 `NotifyIcon.ShowBalloonTip`；核心侧（[rpc.rs](../../../rust/core-host/src/native/rpc.rs)、[workspace.rs](../../../rust/core-host/src/native/workspace.rs)）已具备 `workspace.show { target: "group", id }`（本地桌面广播，兼容已配对手机/多标签）与 `workspace.show { target: "groupComposer", id }`（支持子群）群跳转能力，前端（[App.tsx](../../../web/src/App.tsx)）已订阅 `onWorkspaceShow`。
3. 外部调用者委托生命周期集中在 [group.rs](../../../rust/core-host/src/native/chat/group.rs)：`independent_send` 校验并进入 `send(...)`（其内部 `admit` 成功后立刻执行 `chain.advance`，可能同步进入 `settle`），`settle` 处理任务终态结算。

## Goals / Non-Goals

- **Goals**：
  - 让外部 Agent 委托开发群任务在后台托盘静默运行，零全屏弹窗、零抢前台焦点、失败也不弹阻塞模态对话框；
  - 后台启动就绪、外部委托派发、委托完成或委托异常结束时，在右下角提供清晰克制的托盘气泡提示，点击气泡直接打开主窗口并切换到对应群；
  - 让 `aliasagent dev-group` 与完整模式 MCP 支持显式 `--auto-start-background` / `autoStartBackground` 按需后台拉起同源桌面壳，默认关闭不擅自启停任何实例；
  - 完整保留现有 Watchdog 健康监控、Job Object 托管、单实例隔离、`desktop.alert` 异常上报与不删聊天红线。
- **Non-Goals**：
  - 不改变不传 `--background` 时的默认双击开窗与失败弹窗行为；
  - 不为普通用户在 GUI 内发起的群聊发送弹出托盘气泡（仅针对 `@caller` 应用外独立调用者的委托）；
  - 不在 `messages` 表持久化任何通知消息，不在通知里携带委托正文、私有工具记录或凭据；
  - 不引入新的 Windows Toast 第三方 NuGet 依赖（直接复用 WinForms `NotifyIcon.ShowBalloonTip` 与 `BalloonTipClicked`）；
  - 不在 `AGENTS.md` 无人值守规则下擅自对 `--profile daily` 自动启用 `--auto-start-background`（外部编程 Agent 无人值守仍只针对 `--profile dev` 使用，除非用户当场明确要求）。

## Decisions

### 1. 桌面壳 `--background` 后台托盘模式、无模态失败退出与单点延迟开窗
- **命令行（`DesktopOptions.cs`）**：
  - 新增 `--background` 布尔标志，同步更新 `Usage` 常量及 `DesktopOptionsTests.UsageMentionsEveryFlagAndTheZeroPortRule`；
  - `--background` 与 `--selftest` 互斥，同时传入抛 `DesktopOptionException`；允许与 `--exit-stdin` 组合。
- **单实例与无模态失败（`Program.cs`、`ShellApplication.cs`）**：
  - 当 `!singleInstance.IsFirst` 时：若 `options.Background` 为 `true`，**不调用** `singleInstance.NotifyExistingInstance()`（不把已在运行的窗口强行唤起到前台），直接记录日志并以 `0` 退出；普通模式保持原有唤起行为。
  - **禁止阻塞模态 `MessageBox.Show`**：在 `Program.cs:70` 预检失败与 `ShellApplication.cs` `ShowStartupFailureDialog` 中，当 `_options.Background` 为 `true`（与 `_options.ExitFromStdin` 同等）时**跳过 `MessageBox.Show`**——照常调用 `DesktopAlert.Report` 写入日志/告警、回收核心与单实例锁并立即以非零码退出，防止后台拉起失败时弹出模态窗抢焦点并死锁单实例互斥体。
- **状态机与后台生命周期（`LifecyclePolicies.cs`、`ShellApplication.cs`）**：
  - 新增 `ShellEvent.CoreReadyBackground`：`WaitingReady --CoreReadyBackground--> HiddenToTray`；
  - **启动期 `PendingOpen` 检测**：在 `CreateTray()` 之后立刻提前启动 `StartSecondInstanceWatcher()`，并在决定进入后台前显式检查 `_state.PendingOpen || _singleInstance.WaitForOpenRequest(TimeSpan.Zero)`（若为真则记录并走开窗路径），确保用户启动期双击快捷方式绝不会先被误发「已在后台运行」气泡；
  - **首次启动与无窗重启（含 Watchdog 自动重启）统一静默**：在 `StartupCoreAsync` 与 `TryOpenStandaloneAsync` 中，当 `_options.Background && _form == null && !_state.PendingOpen` 时（覆盖 `StartupMode.FirstLaunch` 与 `_form == null` 时的 `StartupMode.RestartAfterCrash` / `_automaticRestart`，避免 Watchdog 自动重启把后台壳弹窗到前台）：
    1. 进入 `EnterBackgroundAfterReadyAsync(launcher, isFirstLaunch)`：不创建 `MainForm`、不初始化 WebView2；
    2. 状态迁至 `HiddenToTray`（`RestartOwnedCoreForHealthAsync` 已视 `HiddenToTray` 为重启成功态），订阅 `AttachCoreCrashHandler(launcher)` 并复查 `_exitRequested`（维持 Stage K2 启动停机竞态保护），刷新托盘菜单（`打开窗口 / 退出`）；
    3. 启动/维持 `StartHealthMonitoring()`、`StartSecondInstanceWatcher()` 与 `StartDelegationNotificationWatcher()`；
    4. 仅在 `isFirstLaunch == true` 时通过 `PresentBalloon`（`ToolTipIcon.Info`，不触发 `DesktopAlert.Report`）发一次轻量就绪提示：「`${Brand.Name} 已在后台运行` / `外部 Agent 任务将静默执行；双击托盘图标可随时打开窗口。`」。
- **单点创建 `MainForm` 与按需延迟开窗（`ShellApplication.cs`、`MainForm.cs`）**：
  - 严守 `ShellRestartAndTrayTests.cs`「全文件仅一处 `new MainForm(`」不变量与 `RestartFailureHandlingTests.cs` 守卫：抽取单一工厂方法 `CreateMainForm(string url)`（唯一 `new MainForm(` 位置），`ShowWindowAfterReadyAsync` 在 `TryReuseExistingWindow()` 返回 `false` 后调用 `CreateMainForm(...)`，`OpenWindowAsync` 同样复用该单点，并同步更新 `ShellRestartAndTrayTests.cs` 源码守卫以继续严格守护单点创建与重启复用不变量。
  - 新增 `OpenWindowAsync(string? targetGroupId = null)`，覆盖全部状态边界：
    1. 若 `_exitRequested || _state.State is ShellState.Stopping or ShellState.FatalDialog`：直接返回，绝不建窗；
    2. 若 `_state.State is ShellState.Resolving or ShellState.StartingCore or ShellState.WaitingReady`：按既有语义记 `SecondInstanceOpenRequested`（`PendingOpen = true`）并暂存 `_pendingOpenGroupId`；
    3. 若 `_form != null && !_form.IsDisposed`：直接 `ShowAndActivate()`、`Transition(TrayOpenRequested)`、`RefreshTrayMenu()`；若 `targetGroupId != null`，后台向本机核心发送群跳转 RPC（先发 `workspace.show { target: "group", id: targetGroupId }`——走 `rpc.rs:418-463` 桌面广播，在有配对手机或多标签页时同样成功；若被拒如子群再回退 `workspace.show { target: "groupComposer", id: targetGroupId }`；同时尊重前端 `canShowEditor` 对未保存模态/草稿编辑器的保护）；
    4. 若 `_form == null || _form.IsDisposed`：使用 `_openingWindow` 防重入锁（并发请求只更新 `_pendingOpenGroupId`）：
       - **若当前为 `ShellState.CoreCrashed`**（后台无窗状态下核心已崩溃，用户点托盘「打开窗口」）：调用 `CreateMainForm` 初始化 WebView2 后**不导航到已死端口**，直接调用 `_form.ShowErrorPage(...)` 展示已记录的崩溃退出码与日志路径，显示并激活窗口，同时保持 `ShellState.CoreCrashed` 与托盘「重启核心」可用；
       - **正常后台态（`HiddenToTray`）**：以初始地址 `http://127.0.0.1:<port>/`（若有 `targetGroupId` 则带 `?openGroup=<Uri.EscapeDataString(targetGroupId)>`）调用 `CreateMainForm` 并执行 `InitializeWebView2Async`，复查 `_exitRequested || _form == null || _form.IsDisposed` 后显示激活并切至 `WindowShown`；
       - 若延迟开窗期间 WebView2 初始化失败（核心已在后台稳定服务外部任务）：释放失败的 `_form` 置空、写日志并给出可归因提示（`DesktopAlert.Report` + `PresentBalloon`），**不强杀正在处理外部任务的健康核心**，托盘菜单保留「打开窗口 / 退出」可供重试或退出（非后台首次启动仍严格保持原有回收核心 + 非零退出契约不变）。

### 2. 无正文瞬态 `delegation.notice` 事件与点击气泡直达目标群
- **Rust 核心广播（`rust/core-host/src/native/chat/group.rs`、`rust/core-host/src/native/mod.rs`）**：
  - **严格顺序（`started` 必先于 `settle`）**：在 `group.rs::send(...)` 内、`admit` 事务成功落库之后且 **`chain.advance(core, sid).await` 之前**，检查若本次来源为外部 `@caller` 委托（带有 `requestId`），查询群标题与调用者显示名并广播 `delegation.notice`（`kind: "started"`），确保即使 `advance` 同步结算或 `chain.fail` 触发 `settle`，`started` 永远严格先于终态事件；幂等重放已在 `independent_send` 提前返回，绝不重复广播；
  - **终态结算广播**：在 `group.rs::settle` 事务提交后，查询 `SELECT d.id, s.title, c.name FROM delegations d JOIN sessions s ON s.id = d.target LEFT JOIN independent_callers c ON c.id = d.member WHERE d.id = ?1 AND d.source = '@caller'`，命中时广播 `delegation.notice`（`kind` 取 `task_status`：`completed` / `failed` / `cancelled` / `superseded`，附 `stopReason: task_reason`）；不改动原有 `source <> '@caller'` 跨群父唤醒分支；
  - **本机定向与防背压丢弃（`native/mod.rs`）**：在 `native/mod.rs` 广播路径中，对 `delegation.notice` 仅向本机非配对连接发送（跳过 `peer.device.is_some()` 的配对手机端），并将 `"delegation.notice"` 加入 `terminal` 不丢弃集合（`native/mod.rs:253`），避免高频流式输出背压丢弃通知；
  - **隐私红线**：载荷仅含 `{ kind, groupId, groupTitle, callerName, requestId, stopReason? }`，绝不包含委托正文、回复正文、工具参数/输出、附件路径或凭据；仅走瞬态广播，不写 `messages` 表。
- **桌面壳监听与去重策略（`CoreDelegationWatcher.cs` + `DelegationBalloonPolicy`）**：
  - `CoreDelegationWatcher` 在独立后台任务连接 `ws://127.0.0.1:<port>/ws`，先发 `core.ping`（带 `compactEvents: true` 减少大负载）校验 `launchId` / `profile` 归属（防误连其他实例），随后持续接收服务端推送的 `agent.event`：仅在合理上限（64 KiB）内缓冲并解析候选通知帧，遇到超大非通知帧（如 `context.snapshot` 或大工具结果）时安全排空丢弃而不主动断连（断线指数退避重连，随 `ExitAsync` / `RestartCoreAsync` 取消释放）；
  - 纯函数策略类 `DelegationBalloonPolicy`：
    - 校验事件类型与必需字段（`groupId`/`requestId`/`kind`），按 `(requestId, kind)` 有限集合（上限 256，FIFO 淘汰）去重；
    - 当窗口当前可见且处于系统前台焦点时（`isWindowForeground == true`）抑制重复气泡；
    - 映射简洁中文标题与正文，直接调用 `PresentBalloon(...)`（**绝不走 `DesktopAlert.Report`**，避免把正常业务委托失败误报成桌面壳崩溃告警）；
    - 记录 `_pendingBalloonGroupId = notice.GroupId`；任何非委托气泡弹出前清空 `_pendingBalloonGroupId = null` 防止误跳；
  - `_tray.BalloonTipClicked` 触发时取出并清空 `_pendingBalloonGroupId`，若非空则调用 `_ = OpenWindowAsync(groupId)`。
- **Web 冷开窗一次定位与重连安全（`web/src/App.tsx`）**：
  - 组件挂载时将 `new URLSearchParams(window.location.search).get('openGroup')` 捕获至一次性 `pendingOpenGroupRef`；
  - 在 `loadSessions()` 收到 `session.list` 结果后消费 `pendingOpenGroupRef.current`：先置空 ref 并调用 `window.history.replaceState` 去除 URL 中的 `openGroup` 参数（确保首连 3 秒重连重试不丢目标群，且后续刷新不再重跳），再从 `result.sessions` 中查找 `id === target && kind === 'group'`，命中则 `activateSession(target)`，未命中则优雅回退 `result.sessions[0]`。

### 3. CLI / MCP 显式可选 `--auto-start-background`
- **入口参数（`dev_group.rs`、`mcp_server.rs`、`usage.txt`）**：
  - `aliasagent dev-group open|list|delegate-wait|wait|status|summary` 全部 6 个子命令解析器新增无值布尔开关 `--auto-start-background`（`i += 1`，重复传入报错退出 `2`，默认关闭）；
  - MCP 完整模式 `aliasagent_dev_group_{open,list,delegate_wait,wait,status,summary}` 新增可选布尔字段 `autoStartBackground`（默认 `false`）；`--participant-only` 严守 6 个受限工具且**完全不提供**后台拉起能力。
- **显式参数透传与 TCP 占用守卫（`profile.rs`、`dev_group.rs`）**：
  - 扩展 `Endpoint` 增加 `explicit_port: Option<u16>` 与 `explicit_config: Option<PathBuf>`，用于向拉起的桌面壳精确透传 CLI 显式指定的 `--port` / `--config`；
  - **仅在 TCP 未监听时拉起（严防占用端口误拉）**：在 `auto_start_background == true` 时，先对 `127.0.0.1:<port>` 做短超时 TCP 连接探测（`TcpStream::connect`）：
    - 若 TCP 连接**成功**（端口已有服务监听）：**绝不拉起新进程**，直接走正常 WS `core.ping` + `endpoint.verify(&ping)`，若身份/profile/数据根不匹配或非 AliasAgent 服务则按既有规则退出码 `3`；
    - 仅当 TCP 连接**被拒/不可达**时才触发同源后台拉起；
  - 拒绝 `--profile test` 使用 `--auto-start-background`（输入错误退出码 `2`）；
  - **严格同源定位 `AliasAgent.Desktop.exe`**（绝不跨环境回退）：
    - 打包发布布局（`aliasagent.exe` 同目录同时存在 `AliasAgent.Desktop.exe` 与 `release-manifest.json`）：仅使用同目录 `AliasAgent.Desktop.exe`；
    - 源码开发布局（`dev` 且同仓存在 `shell/dist/AliasAgent.Desktop.exe`）：仅使用同仓 `shell/dist/AliasAgent.Desktop.exe`；
    - 找不到匹配桌面壳时明确返回可操作错误。
  - 以分离进程方式启动 `AliasAgent.Desktop.exe --profile <profile> --background`（若存在 `explicit_port`/`explicit_config` 则原样透传；不传 `--exit-stdin`，不继承父进程标准流管道，CLI 退出后桌面壳继续常驻托盘）；
  - 轮询 `core.ping`（总预算 30s，间隔 300ms），通过 `endpoint.verify(&ping)` 后继续原 `dev-group` 操作；超时返回退出码 `3` 并附桌面壳日志路径提示。

## Risks / Trade-offs

- **Windows 系统勿扰模式**：若系统开启「专注助手 / 勿扰模式」，Windows 可能把 `ShowBalloonTip` 收入通知中心而不弹窗；壳层保持零额外权限与零抢焦点，测试层以 `LastBalloonForTests` + 真实日志与点击回调验证链路。
- **热窗编辑保护**：当用户正在编辑模态对话框或未保存表单时，`web/src/App.tsx` 的 `canShowEditor` 会保护未保存内容不被 `workspace.show` 强行打断，这是既有防丢稿不变量。
- **日常正式版边界**：`--auto-start-background` 虽同时支持 `daily`（供用户本人或显式授权脚本使用）和 `dev`，但外部编程 Agent 无人值守规范仍约束不得擅自对 `--profile daily` 启用，文档将显式注明。

## Acceptance & User Path

- **用户看到什么**：
  1. 外部 Agent 使用 `aliasagent --profile dev dev-group open/delegate-wait --auto-start-background`（或 `AliasAgent.Desktop.exe --background`）时，屏幕**不再弹出全屏窗口、不抢当前输入焦点**；
  2. 系统托盘出现 AliasAgent 图标，右下角弹出简洁气泡提示「已在后台运行」「收到外部委托」「外部委托已完成」；
  3. 用户需要查看时，点击气泡直接打开窗口并自动切换到该群，或双击托盘图标随时打开；平时不点就不受打扰。
- **验证路径与两阶段实证**：
  - **确定性单测（C# + Rust + Web）**：覆盖 `--background` 解析/互斥/无模态失败、`ShellRestartAndTrayTests` 单点建窗守卫、后台 `CoreReadyBackground` / Watchdog 无窗重启 / `CoreCrashed` 延迟开窗、`DelegationBalloonPolicy`（映射/去重/前台抑制/零 `desktop.alert`/点击直达/非委托清空）、Rust `delegation.notice`（`started` 先于 `settle`、零正文、非重放、跳过配对手机、`terminal` 不丢弃）、CLI `--auto-start-background`（布尔开关、`explicit_port`/`explicit_config` 透传、TCP 占用不误拉、`test` 拒绝、同源定位、MCP 12/6）及 Web `?openGroup` 挂载 ref + `loadSessions` 消费清理。
  - **唯一开发版两阶段真实路径验收（Task `4.1`，单实例串行执行）**：
    - **Phase A（分离式 CLI `--auto-start-background` 真实拉起验收）**：确认端口 `16706` 未监听后运行 `aliasagent --profile dev dev-group open ... --auto-start-background`，核实分离拉起的唯一开发版 `AliasAgent.Desktop.exe --profile dev --background` 存活、`core.ping` 就绪、Win32 枚举零可见主窗口，且 `%USERPROFILE%/.aliasagent-dev/logs/desktop-shell.log` 中本次 PID/启动无 `"event":"desktop.alert"` 记录；随后经 `core.shutdown` 礼停并确认端口 `16706` 释放；
    - **Phase B（实时 stderr 监控 `--background --exit-stdin` + 真实委托 + 实窗截图验收）**：以持续读取 stderr 的 `DesktopMonitor` 启动 `E:/Projects/AliasAgent/shell/dist/AliasAgent.Desktop.exe --profile dev --background --exit-stdin`（须 `ALERTS=0`），确认零可见主窗口、二次带 `--background` 启动直接退出 `0` 不弹窗；经真实网关发起 `dev-group delegate-wait`，核对壳日志收到 `delegation.notice`（`started` → `completed`）并触发托盘气泡（零 `desktop.alert`）以及原群 `group.view` + `message.query` 真实上下文；再通过正常无 `--background` 二次启动 + `workspace.show` 唤起同根唯一开发版实窗并以 Windows PowerShell 5.1 `scripts/capture_windows_release_window.ps1` 截存实窗 GUI 截图；最后礼停 `core.shutdown` 释放端口 `16706` 并完整保留所有原群聊天。
- **失败判据**：`--background` 启动弹出可见主窗口/模态弹窗或抢占焦点、后台第二实例唤起已有窗口、后台自动重启意外弹窗、`started` 晚于 `settle`、`delegation.notice` 泄露正文/私有内容或写进 `messages` 表、委托失败误报 `desktop.alert`、未传 `--auto-start-background` 或端口已占用时误拉进程、或任一全量测试集失败，均判整体失败。
