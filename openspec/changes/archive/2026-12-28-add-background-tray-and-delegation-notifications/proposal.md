## Why

外部编程 Agent 通过 `aliasagent dev-group` 委托开发群干活时，只要目标桌面壳尚未运行，拉起 `AliasAgent.Desktop.exe` 就会默认最大化弹窗并抢占前台焦点，频繁打断用户当前工作；而裸跑 `aliasagent-core.exe` 又缺少托盘入口、右下角轻量提示、健康监控与随时一键打开查看群聊的体验。用户在 2026-12-28 明确提出：需要桌面壳后台托盘静默运行能力、外部 Agent 派发委托/完成时在右下角弹轻量提示（点击气泡直接打开对应群），以及 `aliasagent dev-group` 显式可选的后台自动拉起能力。

## What Changes

- **桌面壳后台托盘模式与延迟开窗（`desktop-shell`）**：
  - `AliasAgent.Desktop.exe` 新增 `--background` 启动参数（禁止与 `--selftest` 同用）：启动后直接创建托盘图标、起核心、挂载健康监控并进入 `HiddenToTray` 状态，**不创建/不显示主窗口、不抢前台焦点、延迟初始化 WebView2**，仅在右下角弹一条轻量就绪气泡；
  - 若同环境实例已在运行，带 `--background` 的第二实例直接退出 `0` 且**不唤起**已有窗口；
  - 用户双击托盘图标、点托盘「打开窗口」、双击正常快捷方式或点击委托气泡时，按需延迟创建 `MainForm` + 初始化 WebView2（或激活既有窗口）并展示界面。
- **外部委托右下角轻量提示与点击直达目标群（`independent-agent-access`、`desktop-shell`）**：
  - Rust 核心针对独立外部调用者（`source == '@caller'`）的委托发起与结算，广播无正文的瞬态 `delegation.notice` 事件（仅含 `kind`/`groupId`/`groupTitle`/`callerName`/`requestId`/`stopReason?`，不落 `messages` 表、不泄露提示词/私有记录/路径）；
  - 桌面壳新增后台事件订阅与去重策略：窗口隐藏在托盘或非前台焦点时，在右下角弹轻量气泡提示「收到外部委托 / 外部委托已完成 / 外部委托需关注」（绝不误触发 `desktop.alert` 告警），**点击气泡直接拉起主窗口并导航至对应群**（窗口已开走既有 `workspace.show`，冷开窗走一次性 `?openGroup=<groupId>` 并立即清 URL）。
- **CLI / MCP 显式可选后台自动拉起（`agent-management-cli`）**：
  - `aliasagent dev-group` 各子命令新增显式 opt-in 开关 `--auto-start-background`（默认关闭，MCP 完整模式对应可选布尔 `autoStartBackground`，`--participant-only` 不暴露）；
  - 仅在显式开启且本机端口不可达时，按当前 `profile`（`daily` / `dev`）定位同源 `AliasAgent.Desktop.exe` 以 `--background` 独立拉起，等待 `core.ping` 并通过身份核验后继续执行；绝不替换或打扰已在运行的实例，端口冲突或身份不符时立即失败退出 `3`。

## Capabilities

### New Capabilities
- 无（沿用既有 3 份主规格扩展）。

### Modified Capabilities
- `desktop-shell`: 新增 `--background` 后台托盘启动、延迟 WebView2 初始化、第二实例静默退出，以及外部委托右下角气泡提示与点击直达目标群能力。
- `independent-agent-access`: 为应用外独立调用者（`@caller`）的委托派发与结算新增无正文瞬态 `delegation.notice` 广播事件契约。
- `agent-management-cli`: 为 `dev-group` 与完整模式 MCP 新增显式 opt-in `--auto-start-background`（`autoStartBackground`）后台拉起能力及同源定位与安全边界。

## Impact

- **桌面壳（C#）**：`shell/AliasAgent.Desktop/{Program.cs,DesktopOptions.cs,LifecyclePolicies.cs,ShellApplication.cs,MainForm.cs}`，新增 `CoreDelegationWatcher.cs` 与对应 xUnit 单测。
- **核心与 CLI（Rust）**：`rust/core-host/src/native/{mod.rs,chat/group.rs}`、`rust/core-host/src/bin/aliasagent/{dev_group.rs,mcp_server.rs,profile.rs,usage.txt,tests.rs}`（零触碰 `compaction_plan.rs`、`database.rs`）。
- **Web 前端**：`web/src/App.tsx`（冷开窗一次性读取 `?openGroup=<groupId>` 并立即 `replaceState` 清理），零触碰 `web/src/protocol.ts`。
- **文档**：`Docs/user-guide/{desktop-shell.md,external-dev-workflow.md,agent-management-cli.md}`、`Docs/RoadMap.md`、`TODO.md`、`Docs/Regression/`。
