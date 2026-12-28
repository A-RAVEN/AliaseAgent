## ADDED Requirements

### Requirement: 后台托盘启动模式（`--background`）与延迟开窗

桌面壳 SHALL 支持 `--background` 命令行选项（可与 `--profile`、`--port`、`--config`、`--repo-root`、`--exit-stdin` 组合，但 MUST 拒绝与 `--selftest` 同时使用）：

1. **后台静默就绪与无模态失败退出**：以 `--background` 首次启动且启动期未收到用户主动开窗请求时，壳 SHALL 照常完成预检、创建托盘图标、启动并托管核心进程树、通过 `core.ping` 就绪核验、挂载永久崩溃监听与健康监控，随后直接进入 `HiddenToTray` 状态，MUST NOT 创建或显示可见主窗口，MUST NOT 抢占前台焦点，且 SHALL 延迟初始化 WebView2 直至首次开窗；同时在右下角托盘弹出一次非告警级（`Info`）就绪提示气泡。在 `--background` 模式下若预检或启动失败，壳 SHALL 记录日志、发出结构化 `desktop.alert`、回收核心与单实例锁并以非零码退出，MUST NOT 弹出阻塞式模态 `MessageBox` 对话框。
2. **后台第二实例不唤起窗口**：同数据根已有壳实例运行时，若新进程带 `--background` 启动，SHALL 记录日志并直接以 `0` 退出，MUST NOT 向已有实例发送唤起前台窗口请求；不带 `--background` 的正常启动保持原有唤起语义不变。
3. **后台重启保持静默与按需延迟开窗**：处于 `--background` 且尚未建窗（`_form == null`）时，Watchdog 自动恢复或显式重启成功后 SHALL 继续停留在 `HiddenToTray`（不弹出主窗口、不重复发首次就绪气泡）；用户双击托盘图标、点击托盘菜单「打开窗口」、触发正常第二实例打开或点击委托提示气泡时，壳 SHALL 经单点窗口创建逻辑按需创建 `MainForm`、初始化 WebView2、显示并激活窗口且迁至 `WindowShown`（若当前已处于 `CoreCrashed` 则直接展示崩溃错误页并保留「重启核心」）；并发开窗请求 SHALL 串行合并而不创建重复窗口；延迟开窗期 WebView2 初始化失败时 SHALL 给出可归因提示并清理失败窗体，MUST NOT 终止正在后台正常服务的核心进程。

#### Scenario: 以 `--background` 启动后静默常驻托盘且无可见窗口

- **WHEN** 用户或外部工具运行 `AliasAgent.Desktop.exe --profile dev --background`
- **THEN** 壳完成核心启动与就绪核验并进入 `HiddenToTray`，托盘菜单包含「打开窗口」与「退出」，右下角弹出一条 `Info` 级就绪气泡，系统无该进程的可见主窗口且前台焦点不被抢占

#### Scenario: `--background` 启动或预检失败时不弹阻塞模态框

- **WHEN** 以 `--background` 启动但目标端口冲突或缺少 Web 产物导致预检/启动失败
- **THEN** 壳写入日志与结构化告警、回收已启动资源并立即以非零码退出，不弹出阻塞式模态 `MessageBox` 对话框

#### Scenario: 同环境已运行时再次以 `--background` 启动不弹窗

- **WHEN** 同一数据根的壳已在托盘运行（窗口隐藏），再次运行 `AliasAgent.Desktop.exe --background`
- **THEN** 第二个进程直接以 `0` 退出，已有实例保持 `HiddenToTray` 且不弹出窗口

#### Scenario: 后台就绪后首次打开窗口按需初始化 WebView2

- **WHEN** 壳以 `--background` 处于 `HiddenToTray` 且尚未创建窗口，用户点击托盘「打开窗口」（或双击托盘图标）
- **THEN** 壳经单点创建主窗口并初始化 WebView2 导航到固定壳地址，显示并激活窗口且状态迁至 `WindowShown`

### Requirement: 外部委托右下角轻量气泡提示与点击直达目标群

桌面壳 SHALL 在核心就绪后通过本机 WebSocket 校验归属并监听来自所托管核心的 `delegation.notice` 瞬态事件，按 `(requestId, kind)` 有界去重后在右下角托盘弹出简洁中文气泡提示（覆盖「收到外部委托」「外部委托已完成」「外部委托需关注」）：

1. **防打扰与零误告警**：当壳主窗口当前可见且处于系统前台焦点时 SHALL 抑制重复气泡；委托类业务通知（含业务失败/取消）SHALL 仅以托盘气泡呈现，MUST NOT 触发 `desktop.alert` 异常告警。
2. **点击气泡直达对应群**：壳 SHALL 记录最近一次委托气泡对应的 `groupId`（非委托类系统气泡弹出时清空该记录防止误跳）；用户点击该气泡时，壳 SHALL 打开并激活主窗口且直接定位到该群（窗口已就绪时优先经 `workspace.show { target: "group", id }` 切换并在被拒时回退 `groupComposer`，不破坏草稿且兼容已配对手机；窗口未创建时冷开窗传入一次性 `?openGroup=<groupId>` 由前端在会话列表载入后定位并立即清除 URL 查询参数）。

#### Scenario: 后台收到外部委托开始与完成事件时弹出气泡且点击直达对应群

- **WHEN** 壳处于 `HiddenToTray` 后台态，外部调用者向某开发群发起委托并最终完成
- **THEN** 壳在右下角依次弹出「收到外部委托」与「外部委托已完成」气泡（零 `desktop.alert`、不自动弹窗抢焦点）；用户点击完成气泡后，主窗口打开并直接切换到该群

#### Scenario: 主窗口已在前台获焦或非委托气泡时不误弹不误跳

- **WHEN** 用户已把主窗口放在前台查看，或系统随后弹出非委托类托盘提示（如隐藏提示或核心崩溃提示）
- **THEN** 前台获焦期间抑制重复委托气泡；非委托气泡清空最近委托目标群记录，点击非委托气泡不会跳转到旧委托群
