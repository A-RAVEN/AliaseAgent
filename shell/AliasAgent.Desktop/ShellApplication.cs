using System.Diagnostics;
using System.Drawing;
using System.Windows.Forms;

namespace AliasAgent.Desktop;

/// <summary>
/// 壳的生命周期接线（change `windows-desktop-shell` D3 / D4 / D5 / 任务 4.2）。
///
/// 启动序列（design 的顺序，不许调换）：
///   解析仓库根与端口 → 预检 → **先建托盘图标**（冷启动期间也看得见壳在跑）→
///   起核心子进程（工作目录 = 仓库根）+ 加入 Job Object → 轮询 `core.ping` →
///   开窗并导航到固定地址。
///
/// 关窗 = 隐藏（<see cref="WindowClosePolicy"/>）；托盘「退出」才真退：礼停（上限
/// 5000ms）→ 超时杀树 → 极端兜底先发气泡 → 释放托盘图标 → 退出 0。
/// </summary>
internal sealed class ShellApplication : ApplicationContext
{
    /// <summary>`ShowBalloonTip` 的必填超时（API 没有无参重载；Vista 之后实际时长由系统控制）。</summary>
    private const int kBalloonTipTimeoutMs = 5000;

    /// <summary>礼停等待上限（design D3 第 2 步）。</summary>
    private static readonly TimeSpan kGracefulStopTimeout = TimeSpan.FromMilliseconds(5000);

    private readonly DesktopOptions _options;
    private readonly LaunchLayout? _layout;
    private readonly RuntimeProfile? _profile;
    private DesktopBrand Brand => DesktopBrand.ForProfile(_profile?.Name ?? _options.Profile ?? "daily");
    private readonly SingleInstance _singleInstance;
    private readonly ShellLogger _logger;
    private readonly ShellStateMachine _state;
    private readonly UiThreadMarshaller _uiMarshaller;
    private readonly Func<Task>? _startupOverride;

    /// <summary>
    /// 启动失败对话框的落点（仅测试注入；生产为 null = 真 `MessageBox.Show`）。
    /// 6.1e 的首次启动回归用例需要在不弹真实窗口的前提下断言「首次启动失败仍退出」。
    /// </summary>
    private readonly Action<string, string>? _startupFailureDialog;

    private readonly CancellationTokenSource _cts = new();

    private NotifyIcon? _tray;
    private MainForm? _form;
    private CoreLauncher? _launcher;
    private Process? _standaloneCore;

    /// <summary>
    /// 当前挂着**永久崩溃订阅**的 launcher（任务 6.1b）。重启会新建 launcher，换订前先把
    /// 旧实例解绑，保证每个 launcher 只留一个订阅、不叠加也不泄漏。
    /// </summary>
    private CoreLauncher? _crashHandlerLauncher;
    private EventWaitHandle? _shutdownSignal;
    private Action<int>? _crashHandler;
    private CoreLauncher? _handledCrashLauncher;
    private Task<(CoreStopReport? Report, bool Confirmed)>? _coreCleanup;

    private JobObject? _job;
    private Task? _secondInstanceWatcher;
    private bool _exitRequested;
    private bool _hiddenHintShown;
    private bool _backgroundReadyHintShown;
    private bool _openingWindow;
    private string? _pendingOpenGroupId;
    private string? _pendingBalloonGroupId;
    private string? _lastCrashExitDetail;
    private readonly DelegationBalloonPolicy _delegationPolicy = new();
    private CancellationTokenSource? _delegationWatcherCts;
    private Task? _delegationWatcherTask;
    private bool _suppressDelegationWatcher;
    private Func<MainForm, WebView2FailurePolicy, string, bool, Task<bool>>? _webViewInitializerForTests;
    private Func<int, string?, string, Task<bool>>? _navigateToGroupForTests;
    private bool _started;
    private int _port;
    private string? _videoWorkspace;
    private DateTime? _coreStartedAt;

    // ------------------------------------------------------------------
    // 核心健康监控（change `core-health-watchdog` 任务 2.1 / 7.1 / 9.1）
    // ------------------------------------------------------------------
    private CoreHealthConfig _healthConfig = CoreHealthConfig.Defaults;
    private CoreHealthPaths _healthPaths = CoreHealthPaths.FromShellPaths();
    private CoreHealthWatchdog? _watchdog;
    private CoreHealthSupervisor? _supervisor;
    private CancellationTokenSource? _healthCts;
    private Task? _healthLoop;
    private DateTime? _lastAutoRestartAt;
    // 每个监控循环只处理自己观察到的故障。实际进程退出和显式重试使其迟到通知失效。
    private long _recoveryGeneration;
    private bool _automaticRestart;
    private string? _restartDiagnostic;

    /// <summary>
    /// 仅测试用：关掉健康监控的接线（测试接缝不碰真实 `~/.aliasagent`）。
    /// </summary>
    private bool _suppressHealthMonitoring;

    public ShellApplication(DesktopOptions options, SingleInstance singleInstance, ShellLogger logger)
        : this(options, singleInstance, logger, startupOverride: null, startupFailureDialog: null)
    {
    }

    internal ShellApplication(DesktopOptions options, SingleInstance singleInstance, ShellLogger logger,
        LaunchLayout layout, RuntimeProfile profile)
        : this(options, singleInstance, logger, startupOverride: null, startupFailureDialog: null)
    {
        _layout = layout;
        _profile = profile;
    }

    /// <summary>
    /// 测试接缝（`InternalsVisibleTo` 给测试工程）：把真实启动序列换成空实现，用来在一条真实
    /// 消息循环里验「捕获点 + Post 送达」这段接线（任务 6.1a），不真的起核心 / 开窗。
    ///
    /// <paramref name="startupFailureDialog"/> 同为本工程测试接缝（任务 6.1e）：只替换
    /// 「首次启动失败对话框」这一个外部副作用，生产不传 = 真 `MessageBox.Show`；
    /// 这样「重启失败不许走首次启动退出路径」可以在无窗口测试里被断言。
    /// </summary>
    internal ShellApplication(
        DesktopOptions options,
        SingleInstance singleInstance,
        ShellLogger logger,
        Func<Task>? startupOverride,
        Action<string, string>? startupFailureDialog = null)
    {
        _options = options;
        _singleInstance = singleInstance;
        _logger = logger;
        _startupOverride = startupOverride;
        _startupFailureDialog = startupFailureDialog;
        _state = new ShellStateMachine(line => _logger.Write(line));
        // 注意：**这里不许捕获 SynchronizationContext**。构造发生在 Program.Main 的
        // Application.Run 之前，此时 Current 是 null（6.2(g) 的根因）；捕获点见 StartOnce。
        _uiMarshaller = new UiThreadMarshaller(log: line => _logger.Write(line));
        // 消息循环起来之后再启动（async 续体会回到 UI 线程）。
        Application.Idle += StartOnce;
    }

    protected override void Dispose(bool disposing)
    {
        if (disposing) Application.Idle -= StartOnce;
        base.Dispose(disposing);
    }

    /// <summary>
    /// 本次启动序列的上下文（任务 6.1e）。
    ///
    /// 首次启动失败必须「回收 + 非零退出」；崩溃后的显式重启失败则**不许退出**：
    /// 壳要留在 `CoreCrashed`、给出可归因提示并保持「重启核心」可用
    /// （spec「显式重启恢复」）。两条路共用同一段启动序列，但失败处置必须分流。
    /// </summary>
    private enum StartupMode
    {
        FirstLaunch,
        RestartAfterCrash,
    }

    /// <summary>仅测试用：暴露给 xunit 断言「消息循环起来之后才捕获」的接缝。</summary>
    internal UiThreadMarshaller UiMarshallerForTests => _uiMarshaller;

    /// <summary>
    /// 仅测试用：读状态机 / 把状态摆到某个前置态（任务 6.1b 的行为用例要验「运行态」下的
    /// 崩溃迁移；生产里的状态迁移只由事件驱动）。
    /// </summary>
    internal ShellStateMachine StateMachineForTests => _state;

    /// <summary>
    /// 仅测试用：装一个**不显示、不初始化 WebView2** 的 <see cref="MainForm"/>，让
    /// `HandleCoreCrashed` 的错误页那条路径可被断言（它只读 `_webView.CoreWebView2`，未初始化
    /// 时为 null，不会创建窗口）。生产路径在 `StartupCoreAsync` 里创建真窗口并 `Show()`。
    /// </summary>
    internal void SetFormForTests(MainForm form)
    {
        _form = form ?? throw new ArgumentNullException(nameof(form));
    }

    private void StartOnce(object? sender, EventArgs e)
    {
        Application.Idle -= StartOnce;
        if (_started) return;
        _started = true;

        // 捕获点必须在这里：Application.Run 已经在跑，WindowsFormsSynchronizationContext 已安装。
        // 第二实例的监听线程只有经它 Post，才能把「打开窗口」请求送回 UI 线程（任务 6.1a）。
        if (!_uiMarshaller.Capture())
        {
            // 极端兜底：消息循环已在跑但宿主没装同步上下文时，显式装一个。否则监听线程的
            // Post 会一直丢弃，第二实例请求永远到不了 UI 线程（不静默退化）。
            SynchronizationContext.SetSynchronizationContext(new WindowsFormsSynchronizationContext());
            _uiMarshaller.Capture();
        }

        _ = StartupAsync();
    }

    private void Log(string line)
    {
        _logger.Write(line);
    }

    private async Task StartupAsync()
    {
        if (_startupOverride != null)
        {
            // 测试接缝：只验「消息循环起来 → 捕获 → Post 送达」这段接线。
            await _startupOverride().ConfigureAwait(true);
            return;
        }

        try
        {
            await StartupCoreAsync(StartupMode.FirstLaunch).ConfigureAwait(true);
            if (_options.ExitFromStdin && !_exitRequested && Console.IsInputRedirected)
                _ = ListenForExitAsync();
        }
        catch (Exception e)
        {
            Log($"[shell] 启动序列未预期异常：{e}");
            await FailStartupAsync(StartupMode.FirstLaunch, "启动失败", $"未预期异常：{e.Message}",
                includeCoreDetails: true).ConfigureAwait(true);
        }
    }

    // The launching harness owns this pipe. EOF, a disconnected driver and a
    // mismatched PID are never authorization to shut down the application.
    internal bool ProbeExitAlert { get; private set; }

    private async Task ListenForExitAsync()
    {
        try
        {
            var line = await Task.Run(Console.ReadLine).ConfigureAwait(true);
#if !ALIASAGENT_RELEASE
            // Controlled delivery probes use the same redirected test pipe and
            // reporter as real alerts. Never accept arbitrary content or an exit
            // request without the normal PID check.
            if (!_exitRequested && _profile?.Name == "test" && _layout?.IsRelease == false)
            {
                if (line == $"probe-runtime {Environment.ProcessId}")
                {
                    DesktopAlert.Report("runtime", "warning", "验收通知链路检查", "受控运行期告警",
                        _profile.Name, _logger, _launcher?.Command.LaunchId);
                    line = await Task.Run(Console.ReadLine).ConfigureAwait(true);
                }
                if (line == $"probe-tail {Environment.ProcessId}")
                {
                    ProbeExitAlert = true;
                    line = await Task.Run(Console.ReadLine).ConfigureAwait(true);
                }
            }
#endif
            if (_exitRequested || line != $"exit {Environment.ProcessId}")
            {
                ProbeExitAlert = false;
                return;
            }
            Log("[shell] 启动方请求验收窗口礼停");
            await ExitAsync().ConfigureAwait(true);
        }
        catch (Exception e)
        {
            Log($"[shell] 验收退出通道异常：{e.GetType().Name}: {e.Message}");
        }
    }

    private async Task StartupCoreAsync(StartupMode mode)
    {
        LaunchLayout layout;
        RuntimeProfile? fallbackProfile = null;
        try
        {
            layout = _layout ?? LaunchLayout.Resolve(_options);
            if (_profile == null) fallbackProfile = RuntimeProfile.Resolve(_options, layout);
        }
        catch (Exception e) when (e is DesktopOptionException or RepoRootNotFoundException)
        {
            await FailStartupAsync(mode, "启动失败：环境不满足", e.Message, includeCoreDetails: false)
                .ConfigureAwait(true);
            return;
        }

        using var fallbackLifetime = fallbackProfile;
        var profile = _profile ?? fallbackProfile!;
        _videoWorkspace = LocalVideoInput.DefaultWorkspace(profile.Name, profile.DataRoot);
        Log($"[shell] 环境={profile.Name} 数据目录={profile.DataRoot} 程序目录={layout.Root}");

        var configPath = profile.ConfigPath;
        var resolver = new CorePortResolver(Log, profile.DefaultPort);
        _port = _options.CliPort ?? resolver.Resolve(configPath);
        Log($"[shell] 端口={_port}（来源：{(_options.CliPort.HasValue ? "--port 显式参数" : "配置/默认")}；" +
            $"配置文件={configPath}）");

        // ②.5 健康监控配置（change `core-health-watchdog` 1.2 / 2.1）：与核心共享配置。
        // 键盘在壳启动时读一次（改完重启壳生效，与 `tool.parallel_max` 同口径）。
        _healthConfig = CoreHealthConfig.Load(configPath, Log);
        _healthPaths = CoreHealthPaths.FromShellPaths();
        Log($"[shell] 健康监控配置：ping={_healthConfig.PingIntervalMs}/{_healthConfig.PingTimeoutMs}ms " +
            $"failures={_healthConfig.PingFailures} heartbeat={_healthConfig.HeartbeatIntervalMs}ms " +
            $"autoRestart={_healthConfig.AutoRestart} cooldown={_healthConfig.AutoRestartCooldownMs}ms " +
            $"debugHooks={_healthConfig.DebugHooks}");

        CoreCommand command;
        var launchId = RuntimeProfile.NewLaunchId();
        try
        {
            command = layout.BuildCommand(profile, _port, launchId);
            try
            {
                CorePortResolver.EnsureAvailable(_port);
            }
            catch (DesktopOptionException)
            {
                if (await TryOpenStandaloneAsync(profile, layout, mode)) return;
                if (_exitRequested) return;
                throw;
            }
        }
        catch (Exception e) when (e is DesktopOptionException or System.Net.Sockets.SocketException)
        {
            await FailStartupAsync(mode, "启动失败：环境不满足", e.Message, includeCoreDetails: false)
                .ConfigureAwait(true);
            return;
        }

        // ④ 先建托盘图标（核心还没起来），让冷启动等待可见。
        CreateTray();
        StartSecondInstanceWatcher();
        _state.Transition(ShellEvent.StartCoreRequested);
        RefreshTrayMenu();

        // ⑤ 按经过校验的发布清单启动核心。
        var shutdownSender = new WebSocketCoreShutdownSender(Log, launchId);
        var launcher = new CoreLauncher(
            command,
            Log,
            gracefulStop: shutdownSender.RequestShutdownAsync,
            gracefulStopTimeout: kGracefulStopTimeout,
            killTimeout: kGracefulStopTimeout);
        _launcher = launcher;
        Process process;
        try
        {
            _shutdownSignal = new EventWaitHandle(false, EventResetMode.ManualReset,
                $@"Local\AliasAgent.CoreShutdown.{launchId}");
            process = launcher.Start();
        }
        catch (Exception e)
        {
            Log($"[shell] 核心启动失败：{e.Message}");
            await FailStartupAsync(mode, "启动失败：核心进程起不来", e.Message, includeCoreDetails: false)
                .ConfigureAwait(true);
            return;
        }

        // 重启会为本次核心新建 Job Object；上一次核心的句柄先释放，避免每次重启泄漏一个
        // Job 句柄（旧核心此时已退出，KILL_ON_JOB_CLOSE 不会误伤新进程——它尚未入 Job）。
        _job?.Dispose();
        try
        {
            _job = launcher.AttachToJob(process);
        }
        catch (Exception error) when (error is IOException or InvalidOperationException)
        {
            await FailStartupAsync(mode, "启动失败：无法托管 Rust 核心", error.Message,
                includeCoreDetails: false).ConfigureAwait(true);
            return;
        }
        _coreStartedAt = DateTime.Now;
        _state.Transition(ShellEvent.CoreProcessStarted);
        RefreshTrayMenu();

        // ⑥ 就绪探测与「子进程已退出」同时监听，先到者决定结果。
        using var readinessLifetime = CancellationTokenSource.CreateLinkedTokenSource(_cts.Token);
        var exitTask = process.WaitForExitAsync(readinessLifetime.Token);
        var probe = new CoreReadinessProbe(Log, expectedLaunchId: launchId);
        var readyTask = probe.WaitUntilReadyAsync(_port, readinessLifetime.Token);
        await Task.WhenAny(readyTask, exitTask).ConfigureAwait(true);
        await readinessLifetime.CancelAsync().ConfigureAwait(true);
        if (_exitRequested) return;

        if (process.HasExited)
        {
            if (await TryOpenStandaloneAsync(profile, layout, mode)) return;
            var exitCode = process.ExitCode;
            var lastLine = _launcher.LastOutputLine ?? "(无输出)";
            Log($"[shell] 核心在就绪前退出（exit={exitCode}）：{lastLine}");
            await FailStartupAsync(
                mode,
                "启动失败：核心在就绪前退出",
                $"核心进程退出码 {exitCode}。",
                includeCoreDetails: true).ConfigureAwait(true);
            return;
        }

        bool ready;
        try
        {
            ready = await readyTask.ConfigureAwait(true);
        }
        catch (Exception e)
        {
            Log($"[shell] 就绪探测异常：{e.Message}");
            ready = false;
        }

        if (!ready)
        {
            Log($"[shell] 核心在 {CoreReadinessProbe.TotalBudgetMs}ms 内没有响应 core.ping");
            await FailStartupAsync(
                mode,
                "启动失败：核心没有就绪",
                $"core.ping 未确认此核心（端口冲突或未在 {CoreReadinessProbe.TotalBudgetMs} 毫秒内应答）。\n" +
                $"端口：{_port}\n日志：{_logger.LogPath}",
                includeCoreDetails: true).ConfigureAwait(true);
            return;
        }

        // ⑦ 就绪后接线：后台模式（且启动期间无显式开窗请求、且当前无既有窗口）直入托盘，否则开窗/复用窗口。
        if (_singleInstance.WaitForOpenRequest(TimeSpan.Zero))
        {
            _state.Transition(ShellEvent.SecondInstanceOpenRequested);
        }

        if (_options.Background && _form == null && !_state.PendingOpen && _pendingOpenGroupId == null)
        {
            EnterBackgroundAfterReady(launcher, showReadyBalloon: mode == StartupMode.FirstLaunch && !_backgroundReadyHintShown);
            return;
        }

        if (!await ShowWindowAfterReadyAsync(launcher, showWindow: true, mode).ConfigureAwait(true))
        {
            return;
        }

        // ⑧ 确保第二实例监听已启动。
        StartSecondInstanceWatcher();
        Log(_state.State == ShellState.CoreCrashed
            ? "[shell] 窗口初始化期间核心已退出：显示崩溃状态"
            : "[shell] 启动完成：窗口已显示");
    }

    private async Task<bool> TryOpenStandaloneAsync(RuntimeProfile profile, LaunchLayout layout, StartupMode mode)
    {
        var core = await StandaloneCore.FindAsync(profile, layout, _port, Log, _cts.Token);
        if (core == null) return false;
        if (_exitRequested) { core.Dispose(); return true; }

        // Only a launcher we created can ever receive shutdown or enter a Job.
        var cleanup = await StopCoreAndReleaseJobAsync("切换至独立核心");
        if (!cleanup.Confirmed) { core.Dispose(); return false; }
        // 自动恢复由监控循环发起，切到独立核心时不等待自己的回调。
        await StopHealthMonitoringAsync(waitForLoop: !_automaticRestart);
        StopDelegationNotificationWatcher();
        if (_exitRequested) { core.Dispose(); return true; }
        _standaloneCore = core;
        CreateTray();
        StartSecondInstanceWatcher();
        if (_state.State != ShellState.WaitingReady)
        {
            _state.Transition(ShellEvent.StartCoreRequested);
            _state.Transition(ShellEvent.CoreProcessStarted);
        }
        Log($"[shell] 已验证开发版独立核心 pid={core.Id}，退出桌面窗口时保留核心");
        if (_singleInstance.WaitForOpenRequest(TimeSpan.Zero))
        {
            _state.Transition(ShellEvent.SecondInstanceOpenRequested);
        }
        if (_options.Background && _form == null && !_state.PendingOpen && _pendingOpenGroupId == null)
        {
            EnterBackgroundAfterReady(null, showReadyBalloon: mode == StartupMode.FirstLaunch && !_backgroundReadyHintShown);
            if (!_exitRequested && ReferenceEquals(core, _standaloneCore))
            {
                core.Exited += OnStandaloneExited;
                core.EnableRaisingEvents = true;
            }
            return true;
        }
        if (await ShowWindowAfterReadyAsync(null, showWindow: true, mode) &&
            !_exitRequested && ReferenceEquals(core, _standaloneCore))
        {
            core.Exited += OnStandaloneExited;
            core.EnableRaisingEvents = true;
            StartSecondInstanceWatcher();
        }
        return true;
    }

    private void OnStandaloneExited(object? sender, EventArgs args) => _uiMarshaller.Post(() =>
    {
        if (_exitRequested || _standaloneCore == null || !ReferenceEquals(sender, _standaloneCore)) return;
        var code = _standaloneCore.ExitCode;
        DetachStandalone();
        HandleCoreCrashed(code);
    });

    private void DetachStandalone()
    {
        if (_standaloneCore == null) return;
        _standaloneCore.Exited -= OnStandaloneExited;
        _standaloneCore.Dispose();
        _standaloneCore = null;
    }

    /// <summary>
    /// 核心已就绪之后的真实接线（启动与重启共用；任务 6.1c / 6.1d）。
    ///
    /// 顺序：
    ///   1. 状态迁到 `WindowShown`（从这一刻起菜单模型是「打开窗口 + 退出」）；
    ///   2. **重启时复用既有窗口**（6.1d）：旧窗口还在就不新建，只重新导航回壳地址；
    ///      只有首次启动或旧窗口已释放才新建 MainForm 并初始化 WebView2；
    ///   3. 显示窗口（生产 true；测试 false，避免在用户桌面弹窗）；
    ///   4. 运行态崩溃永久订阅（6.1b）后**刷新托盘菜单**（6.1c）——窗口已经显示，
    ///      菜单必须从启动期的「只有退出」切到正常态。
    ///
    /// 返回 false 表示 WebView2 初始化失败。首次启动走「回收 + 退出」，重启走
    /// <see cref="FailRestartAsync"/>「回收本次核心 + 回崩溃态、壳不退出」（任务 6.1e）；
    /// 两种情况下调用方都不许继续写 pid / 开监听。
    /// </summary>
    private string BuildShellUrl(string? openGroupId = null) =>
        string.IsNullOrWhiteSpace(openGroupId)
            ? $"http://127.0.0.1:{_port}/"
            : $"http://127.0.0.1:{_port}/?openGroup={Uri.EscapeDataString(openGroupId)}";

    /// <summary>全类唯一创建 <see cref="MainForm"/> 的工厂方法（供首次启动与后台延迟开窗共用）。</summary>
    private MainForm CreateMainForm(string url)
    {
        var form = new MainForm(url, Log, Brand, _videoWorkspace);
        form.FormClosing += OnFormClosing;
        return form;
    }

    private Task<bool> InitializeFormWebView2Async(
        MainForm form,
        WebView2FailurePolicy policy,
        bool navigateOnInit)
    {
        if (_webViewInitializerForTests != null)
            return _webViewInitializerForTests(form, policy, ShellPaths.WebView2UserDataFolder, navigateOnInit);
        return form.InitializeWebView2Async(policy, ShellPaths.WebView2UserDataFolder, navigateOnInit);
    }

    private void EnterBackgroundAfterReady(CoreLauncher? launcher, bool showReadyBalloon)
    {
        _state.Transition(ShellEvent.CoreReadyBackground);
        if (launcher != null) AttachCoreCrashHandler(launcher);
        if (_exitRequested) return;
        RefreshTrayMenu();
        if (launcher != null && !ReferenceEquals(_handledCrashLauncher, launcher)) StartHealthMonitoring();
        StartDelegationNotificationWatcher();
        StartSecondInstanceWatcher();
        if (showReadyBalloon)
        {
            _backgroundReadyHintShown = true;
            PresentBalloon(
                $"{Brand.Name} 已在后台运行",
                "外部 Agent 任务将静默执行；双击托盘图标可随时打开窗口。",
                ToolTipIcon.Info);
        }
        Log("[shell] 启动完成：已进入后台托盘模式（未创建窗口，WebView2 延迟初始化）");
    }

    internal void EnterBackgroundAfterReadyForTests(CoreLauncher? launcher, bool showReadyBalloon = true)
    {
        _suppressHealthMonitoring = true;
        _suppressDelegationWatcher = true;
        EnterBackgroundAfterReady(launcher, showReadyBalloon);
    }

    private async Task<bool> ShowWindowAfterReadyAsync(
        CoreLauncher? launcher,
        bool showWindow,
        StartupMode mode)
    {
        _state.Transition(ShellEvent.CoreReady);

        // 6.1d：重启会重走这里。旧窗口还在就复用（重新导航），不许再 new 一个留在屏幕上。
        var reused = TryReuseExistingWindow();
        var pendingGroup = _pendingOpenGroupId;
        _pendingOpenGroupId = null;
        if (!reused)
        {
            // 首次启动（或旧窗口已释放）：WebView2 初始化失败要**先回收**（停核心 + 放锁）
            // 再弹可归因对话框；重启路径则回崩溃态、壳继续运行（6.1e）。
            _form = CreateMainForm(BuildShellUrl(pendingGroup));
            var policy = new WebView2FailurePolicy(() =>
                throw new InvalidOperationException("生产路径用异步初始化（见 MainForm.InitializeWebView2Async）"));
            var webViewOk = await InitializeFormWebView2Async(_form, policy, navigateOnInit: true)
                .ConfigureAwait(true);
            if (_exitRequested || _form == null || _form.IsDisposed) return false;
            if (!webViewOk)
            {
                var abort = _form.AbortDecision;
                Log($"[shell] WebView2 初始化失败，开始回收：{abort?.Describe()}");
                if (mode == StartupMode.RestartAfterCrash)
                {
                    // 重启路径：不许整壳退出（6.1e）。错误页可能也显示不了（WebView2 本身失败），
                    // 但气泡 + 日志仍把原因、日志路径与「重启核心」的入口给出去。
                    await FailRestartAsync("WebView2 初始化失败",
                        abort?.Message ?? "初始化 WebView2 失败。", includeCoreDetails: false)
                        .ConfigureAwait(true);
                    return false;
                }

                await RecycleAfterWebView2FailureAsync().ConfigureAwait(true);
                ShowStartupFailureDialog("启动失败", abort?.Message ?? "初始化 WebView2 失败。");
                Environment.ExitCode = abort?.ExitCode ?? WebView2FailurePolicy.StartupFailureExitCode;
                ExitThread();
                return false;
            }
        }
        else if (!string.IsNullOrWhiteSpace(pendingGroup))
        {
            _ = NavigateHotWindowToGroupAsync(pendingGroup);
        }

        if (_exitRequested || _form == null || _form.IsDisposed) return false;
        MainForm = _form;
        _form.Text = Brand.WindowTitle(_standaloneCore != null);
        // Subscribe and then check for exits during WebView2 initialization.
        if (launcher != null) AttachCoreCrashHandler(launcher);
        if (_exitRequested || _form == null || _form.IsDisposed) return false;
        if (showWindow)
        {
            _form!.Show();
            _form.ShowAndActivate();
            if (_state.ConsumePendingOpen())
            {
                // 第二实例在启动期就请求过打开：窗口一就绪直接显示（不丢请求）。
                _form.ShowAndActivate();
            }
        }

        // 6.1c：窗口显示后必须刷新托盘菜单。最后一次刷新停在 `CoreProcessStarted`
        // （`WaitingReady` 态只有「退出」），不补这一次，启动完成后的右键菜单就会缺
        // 「打开窗口」，要等首次关窗/开窗才恢复。启动与重启都经过这里。
        RefreshTrayMenu();

        // 自动重启仍在原监控循环中。显式重启从旧监控退出后重新接线。
        if (launcher != null && !ReferenceEquals(_handledCrashLauncher, launcher)) StartHealthMonitoring();
        StartDelegationNotificationWatcher();
        return true;
    }

    /// <summary>
    /// 起双信号监控 + 限频恢复（change `core-health-watchdog` 任务 7.1 / 9.1）。
    ///
    /// 自动恢复复用原监控，手动重试重新接线。循环里的
    /// `alive` 与 `port` 读的都是「当前」的壳状态，所以重启后自动对准新核心。
    ///
    /// 监控只在运行态（WindowShown / HiddenToTray）有意义：其它状态（启动中、崩溃态、
    /// 停机中）由循环里的 alive 判定与 watchdog 的抑制态兜住。
    /// </summary>
    private void StartHealthMonitoring()
    {
        if (_watchdog != null || _exitRequested) return;
        if (_suppressHealthMonitoring)
        {
            Log("[shell] 测试接缝：不启动健康监控（不读真实心跳、不写真实事件包）");
            return;
        }

        _watchdog = new CoreHealthWatchdog(_healthConfig, Log);
        var ping = new CorePingClient(Log, () => _launcher?.Command.LaunchId);
        var recorder = new IncidentRecorder(_healthPaths, _healthConfig, Log);
        string? connectionIncidentPath = null;
        var loop = new CoreHealthWatchdogLoop(
            _healthConfig,
            _watchdog,
            ping,
            () => HeartbeatReading.FromFile(_healthPaths.HeartbeatPath),
            () => _launcher?.Process is { HasExited: false },
            Log,
            coreStartedAt: () => _coreStartedAt,
            onConnectionOutage: outage =>
            {
                Log($"[shell] 本地核心连接异常：firstFailureAt={outage.FirstFailureAt:O} " +
                    $"port={outage.Port} {outage.Observation.Describe()}");
                try
                {
                    connectionIncidentPath = recorder.WriteConnectionOutage(outage, _launcher?.Process?.Id ?? -1,
                        _launcher?.NativeEvidenceTarget());
                    Log($"[shell] 本地核心连接现场：{connectionIncidentPath}");
                }
                catch (Exception e)
                {
                    Log($"[shell] 本地核心连接现场写入失败：{e.GetType().Name}");
                }

                var location = connectionIncidentPath ?? _healthPaths.ShellLogPath;
                var detail = $"请右键托盘图标选择「退出」，再打开同一版本的 AliasAgent。日志：{location}";
                ReportConnectionOutageBalloon(detail);
            },
            onConnectionRecovered: recoveredAt =>
            {
                var path = connectionIncidentPath;
                connectionIncidentPath = null;
                Log($"[shell] 本地核心连接已恢复：recoveredAt={recoveredAt:O}");
                if (path == null) return;
                try
                {
                    IncidentRecorder.WriteConnectionRecovery(path, recoveredAt);
                }
                catch (Exception e)
                {
                    Log($"[shell] 本地核心连接恢复时刻写入失败：{e.GetType().Name}");
                }
            });
        var generation = ++_recoveryGeneration;
        var supervisor = _supervisor = new CoreHealthSupervisor(
            _healthConfig,
            _healthPaths,
            Log,
            contextFactory: BuildStallContext,
            restartAsync: RestartCoreForHealthAsync,
            balloon: notice => ReportRecovery(notice, generation),
            watchdog: _watchdog,
            lastAutoRestartAt: _lastAutoRestartAt);

        _healthCts = new CancellationTokenSource();
        _healthLoop = loop.RunAsync(
            () => _port,
            async (observation, token) =>
            {
                if (token.IsCancellationRequested || !ReferenceEquals(_supervisor, supervisor)) return;
                LastStallObservationForTests = observation;
                Log($"[shell] 判定假死，开始采集证据：{observation.Describe()}");
                await supervisor.HandleJudgedAsync(token).ConfigureAwait(true);
            },
            _healthCts.Token);
        Log("[shell] 核心健康监控已启动（WS ping + 心跳文件双信号；判定后先抓证据再限频恢复）");
    }

    /// <summary>仅测试用：最近一次判定假死的观察读数（生产里由日志承载）。</summary>
    internal WatchdogObservation? LastStallObservationForTests { get; private set; }

    /// <summary>仅测试用：当前 watchdog / supervisor（null = 还没就绪）。</summary>
    internal CoreHealthWatchdog? WatchdogForTests => _watchdog;

    internal CoreHealthSupervisor? HealthSupervisorForTests => _supervisor;

    /// <summary>判定上下文（incident.json 的输入）：双信号读数 + 进程身份。</summary>
    private IncidentContext BuildStallContext()
    {
        var observation = LastStallObservationForTests;
        var watchdog = _watchdog;
        // 原生进程按本次作业与路径定位。
        var native = _launcher?.NativeEvidenceTarget();
        var (pid, pidSource) = native ?? (-1, "native-unavailable");
        Log($"[shell] 假死证据的目标进程：pid={pid}（来源 {pidSource}）");
        return new IncidentContext
        {
            Category = CoreHealthText.CategoryStalled,
            CorePid = pid,
            LauncherPid = _launcher?.Process?.Id,
            NativePidSource = pidSource,
            CorePort = _port,
            ConsecutivePingFailures = observation?.ConsecutivePingFailures ??
                                      watchdog?.ConsecutivePingFailures ?? 0,
            PingFailuresThreshold = _healthConfig.PingFailures,
            Heartbeat = observation?.Heartbeat ??
                        HeartbeatReading.FromFile(_healthPaths.HeartbeatPath),
            HeartbeatStaleAfter = _healthConfig.HeartbeatStaleAfter,
            DetectedAt = DateTime.Now,
            JudgmentDetail = observation?.Describe() ??
                             "双信号齐备（观察读数不可得：见壳日志）",
            PingIntervalMs = _healthConfig.PingIntervalMs,
            PingTimeoutMs = _healthConfig.PingTimeoutMs,
            HeartbeatIntervalMs = _healthConfig.HeartbeatIntervalMs,
        };
    }

    /// <summary>
    /// 假死恢复的重启入口（任务 9.1）：礼停 → 超时终止进程树 → 重新启动 → 就绪 →
    /// 窗口重载（复用显式重启链路 `StartupCoreAsync(RestartAfterCrash)`）。
    ///
    /// 返回 true 表示「核心已重新就绪」（窗口回到正常态）。失败时 `FailRestartAsync`
    /// 保留手动重试入口与诊断，由监督器统一告知结果。
    /// </summary>
    private Task<bool> RestartCoreForHealthAsync(CancellationToken cancellationToken)
    {
        var completion = new TaskCompletionSource<bool>(TaskCreationOptions.RunContinuationsAsynchronously);
        if (!_uiMarshaller.Post(async () =>
        {
            try
            {
                completion.TrySetResult(await RestartOwnedCoreForHealthAsync(cancellationToken).ConfigureAwait(true));
            }
            catch (Exception error)
            {
                completion.TrySetException(error);
            }
        })) completion.TrySetResult(false);
        return completion.Task;
    }

    internal async Task<bool> RestartOwnedCoreForHealthAsync(CancellationToken cancellationToken)
    {
        if (_exitRequested || cancellationToken.IsCancellationRequested ||
            _state.State is not (ShellState.WindowShown or ShellState.HiddenToTray)) return false;
        // 与显式重启共用回收及确认逻辑。自动恢复在监控循环中等待，不能反过来等待该循环。
        await RestartCoreAsync(automatic: true).ConfigureAwait(true);
        var ok = _state.State is ShellState.WindowShown or ShellState.HiddenToTray;
        Log($"[shell] 假死恢复：重启结果={(ok ? "成功（核心已就绪）" : "失败（停在崩溃态，等用户显式重启）")}");
        return ok;
    }

    /// <summary>退出/停机前停掉监控（先停监控再动进程，避免把「我们自己的停机」读成假死）。</summary>
    private async Task StopHealthMonitoringAsync(bool waitForLoop = true)
    {
        var cts = _healthCts;
        _healthCts = null;
        if (cts != null)
        {
            try
            {
                cts.Cancel();
            }
            catch
            {
                // 已经取消。
            }
        }

        var loop = _healthLoop;
        _healthLoop = null;
        if (loop != null && waitForLoop)
        {
            try
            {
                await loop.WaitAsync(TimeSpan.FromSeconds(5)).ConfigureAwait(true);
            }
            catch
            {
                // 循环没停下来不影响收尾（后台任务，不会阻止进程退出）。
            }
        }

        if (!waitForLoop && loop != null && cts != null)
            _ = loop.ContinueWith(_ => cts.Dispose(), TaskScheduler.Default);
        else cts?.Dispose();
        _lastAutoRestartAt = _supervisor?.LastAutoRestartAt ?? _lastAutoRestartAt;
        _watchdog = null;
        _supervisor = null;
    }

    /// <summary>
    /// 重启时处置旧窗口（任务 6.1d）：旧窗口还在就复用并重新导航回壳地址，返回 true。
    ///
    /// 为什么不能直接 `Close()` 旧窗口：`MainForm` 挂着 `FormClosing += OnFormClosing`，
    /// 非退出态下该处理会 `e.Cancel = true` + `Hide()` —— 直接关只会把它藏起来，旧错误页
    /// 窗口仍然存在。复用同一实例既避免两个窗口，也省掉第二个 WebView2 的初始化。
    /// </summary>
    private bool TryReuseExistingWindow()
    {
        var form = _form;
        if (form == null || form.IsDisposed) return false;
        Log("[shell] 重启：复用既有窗口（不新建第二个），重新导航回壳地址");
        form.ReloadShellPage($"http://127.0.0.1:{_port}/");
        return true;
    }

    /// <summary>
    /// 仅测试用：走「核心已就绪 → 窗口/托盘/崩溃订阅」这段真实生产接线，但不 `Show()` 窗口
    /// （xunit 不许在用户桌面弹窗）。测试用 `SetFormForTests` 预装窗口以走复用路径，
    /// 因此也不会真的初始化 WebView2。
    ///
    /// **同时关掉健康监控**：监控会用真实 `~/.aliasagent` 路径（读心跳 / 写事件包），
    /// 单测不该在用户真实目录上产生任何副作用（任务 6.2 的教训：测试隔离优先）。
    /// </summary>
    internal void SetShutdownSignalForTests(EventWaitHandle? signal) => _shutdownSignal = signal;

    internal Task<bool> ShowWindowAfterReadyForTestsAsync(
        CoreLauncher launcher,
        bool restartAfterCrash = false,
        bool showWindow = false)
    {
        _suppressHealthMonitoring = true;
        _suppressDelegationWatcher = true;
        return ShowWindowAfterReadyAsync(
            launcher,
            showWindow: showWindow,
            mode: restartAfterCrash ? StartupMode.RestartAfterCrash : StartupMode.FirstLaunch);
    }

    internal void ConfigureLazyWindowTests(
        int port,
        Func<MainForm, WebView2FailurePolicy, string, bool, Task<bool>>? webViewInitializer = null,
        Func<int, string?, string, Task<bool>>? navigateToGroup = null)
    {
        _port = port;
        _suppressHealthMonitoring = true;
        _suppressDelegationWatcher = true;
        _webViewInitializerForTests = webViewInitializer;
        _navigateToGroupForTests = navigateToGroup;
    }

    internal MainForm? CurrentFormForTests => _form;
    internal string? PendingBalloonGroupIdForTests => _pendingBalloonGroupId;
    internal string? PendingOpenGroupIdForTests => _pendingOpenGroupId;
    internal Task OpenWindowForTestsAsync(string? targetGroupId = null, bool showWindow = false) =>
        OpenWindowAsync(targetGroupId, showWindow);
    internal void HandleDelegationNoticeForTests(DelegationNotice notice, bool isForeground) =>
        HandleDelegationNotice(notice, isForegroundOverride: isForeground);
    internal void HandleGroupCompletionNoticeForTests(GroupCompletionNotice notice, bool isForeground) =>
        HandleGroupCompletionNotice(notice, isForegroundOverride: isForeground);
    internal void SimulateBalloonClickedForTests() => OnBalloonTipClicked();
    internal void ShowNonDelegationBalloonForTests(string title, string text, ToolTipIcon icon = ToolTipIcon.Info) =>
        PresentBalloon(title, text, icon);

    private void StartDelegationNotificationWatcher()
    {
        if (_suppressDelegationWatcher || _exitRequested || _port <= 0) return;
        StopDelegationNotificationWatcher();
        var cts = CancellationTokenSource.CreateLinkedTokenSource(_cts.Token);
        _delegationWatcherCts = cts;
        var watcher = new CoreDelegationWatcher(
            _port,
            _launcher?.Command.LaunchId,
            _profile?.Name ?? _options.Profile,
            notice => _uiMarshaller.Post(() => HandleDelegationNotice(notice)),
            Log,
            onCompletionNotice: completion => _uiMarshaller.Post(() => HandleGroupCompletionNotice(completion)));
        _delegationWatcherTask = watcher.RunAsync(cts.Token);
    }

    private void StopDelegationNotificationWatcher()
    {
        var cts = _delegationWatcherCts;
        _delegationWatcherCts = null;
        _delegationWatcherTask = null;
        if (cts == null) return;
        try { cts.Cancel(); } catch { }
        cts.Dispose();
    }

    private void HandleDelegationNotice(DelegationNotice notice, bool? isForegroundOverride = null)
    {
        if (_exitRequested) return;
        Log($"[shell] 收到外部委托通知：kind={notice.Kind} group={notice.GroupId} request={notice.RequestId}");
        var isForeground = isForegroundOverride ??
            (_form != null && !_form.IsDisposed && _form.IsForegroundWindow());
        var balloon = _delegationPolicy.Evaluate(notice, isForeground);
        if (balloon == null) return;
        // 业务委托通知直走 PresentBalloon，绝不调用 ShowBalloon / DesktopAlert.Report。
        PresentBalloon(balloon.Title, balloon.Text, balloon.Icon, delegationGroupId: balloon.GroupId);
    }

    private void HandleGroupCompletionNotice(GroupCompletionNotice notice, bool? isForegroundOverride = null)
    {
        if (_exitRequested) return;
        Log($"[shell] 收到群完成通知：kind={notice.Kind} group={notice.GroupId} dedupe={notice.DedupeKey} viewed={notice.ViewedInActiveDesktop}");
        var isForeground = isForegroundOverride ??
            (_form != null && !_form.IsDisposed && _form.IsForegroundWindow());
        var balloon = _delegationPolicy.EvaluateCompletion(notice, isForeground);
        if (balloon == null) return;
        // 业务群完成通知直走 PresentBalloon，绝不调用 ShowBalloon / DesktopAlert.Report。
        PresentBalloon(balloon.Title, balloon.Text, balloon.Icon, delegationGroupId: balloon.GroupId);
    }

    private void OnBalloonTipClicked()
    {
        var groupId = _pendingBalloonGroupId;
        _pendingBalloonGroupId = null;
        if (string.IsNullOrWhiteSpace(groupId)) return;
        Log($"[shell] 用户点击委托提示气泡，打开并定位群 {groupId}");
        _ = OpenWindowAsync(groupId);
    }

    private async Task NavigateHotWindowToGroupAsync(string groupId)
    {
        if (string.IsNullOrWhiteSpace(groupId) || _exitRequested || _port <= 0) return;
        if (_navigateToGroupForTests != null)
        {
            await _navigateToGroupForTests(_port, _launcher?.Command.LaunchId, groupId).ConfigureAwait(true);
            return;
        }
        await CoreDelegationWatcher.NavigateToGroupAsync(
            _port,
            _launcher?.Command.LaunchId,
            groupId,
            Log,
            _cts.Token).ConfigureAwait(true);
    }

    // ---------------------------------------------------------------------
    // 托盘
    // ---------------------------------------------------------------------

    private void CreateTray()
    {
        if (_tray != null) return;
        _tray = new NotifyIcon
        {
            // 品牌程序图标（change `gui-polish-batch` D8）：与窗口同一图案，
            // 资源缺失时 AppIcon 抛点名异常，不静默回退系统默认图标。
            Icon = AppIcon.Load(Brand),
            Text = Brand.TrayText(ShellState.StartingCore, false),
            Visible = true,
        };
        _tray.DoubleClick += (_, _) => OnOpenWindowRequested();
        _tray.BalloonTipClicked += (_, _) => OnBalloonTipClicked();
        RefreshTrayMenu();
        Log("[shell] 托盘图标已创建（启动期可见）");
    }

    /// <summary>
    /// 仅测试用：最近一次刷新出的托盘菜单模型（生产里由 `NotifyIcon.ContextMenuStrip` 渲染）。
    /// 6.1c 的行为用例要能断言「启动完成后菜单确实被刷成了正常态」，而不是只读菜单模型类。
    /// </summary>
    internal IReadOnlyList<TrayMenuItem> LastTrayMenuForTests { get; private set; } =
        Array.Empty<TrayMenuItem>();

    /// <summary>
    /// 仅测试用：最近一次发出的托盘气泡（任务 6.1e 要断言「重启失败给了可归因提示」）。
    ///
    /// 生产里由 `NotifyIcon.ShowBalloonTip` 显示；测试不建托盘，但仍经同一个
    /// <see cref="ShowBalloon"/> 入口记录，保证「有没有提示」不是靠日志猜的。
    /// </summary>
    internal (string Title, string Text, ToolTipIcon Icon)? LastBalloonForTests { get; private set; }

    // 与进程退出事件在 UI 线程串行处理，先通知启动方再显示对应的托盘提示。
    internal void ReportRecovery(RecoveryNotice notice, long generation)
    {
        if (!_uiMarshaller.Post(() =>
        {
            if (_exitRequested || generation != _recoveryGeneration)
            {
                Log($"[shell] 已退出或故障已由其他路径处理，保留原诊断：{notice.Detail}");
                return;
            }
            var detail = notice.IsError && _restartDiagnostic != null
                ? $"{notice.Detail}\n{_restartDiagnostic}" : notice.Detail;
            DesktopAlert.Report("runtime", notice.IsError ? "error" : "warning",
                notice.Title, detail, _profile?.Name ?? _options.Profile, _logger, _launcher?.Command.LaunchId);
            RefreshTrayMenu();
            PresentBalloon(notice.Title, notice.Text, notice.IsError ? ToolTipIcon.Error : ToolTipIcon.Warning);
        }))
        {
            DesktopAlert.Report("runtime", "error", notice.Title, $"无法显示恢复通知。{notice.Detail}",
                _profile?.Name ?? _options.Profile, _logger, _launcher?.Command.LaunchId);
        }
    }

    private void ShowBalloon(string title, string text, ToolTipIcon icon)
    {
        if (icon is ToolTipIcon.Error or ToolTipIcon.Warning)
            DesktopAlert.Report("runtime", icon == ToolTipIcon.Error ? "error" : "warning",
                title, text, _profile?.Name ?? _options.Profile, _logger, _launcher?.Command.LaunchId);
        PresentBalloon(title, text, icon);
    }

    private void PresentBalloon(string title, string text, ToolTipIcon icon, string? delegationGroupId = null)
    {
        _pendingBalloonGroupId = delegationGroupId;
        LastBalloonForTests = (title, text, icon);
        _tray?.ShowBalloonTip(kBalloonTipTimeoutMs, title, text, icon);
    }

    internal void ReportConnectionOutageBalloon(string detail)
    {
        if (!_uiMarshaller.Post(() => ShowBalloon("本地核心连接异常", detail, ToolTipIcon.Warning)))
        {
            DesktopAlert.Report("runtime", "warning", "本地核心连接异常", detail,
                _profile?.Name ?? _options.Profile, _logger, _launcher?.Command.LaunchId);
        }
    }

    internal void AttachTrayForTests(NotifyIcon tray) => _tray = tray;

    internal void RefreshTrayMenuForTests() => RefreshTrayMenu();

    private void RefreshTrayMenu()
    {
        var items = TrayMenuModel.Build(_state.State, _watchdog?.State);
        // 先记模型再渲染：托盘对象不存在时（测试）也能观察「这次刷新到底给了什么菜单」。
        LastTrayMenuForTests = items;
        Log($"[shell] 托盘菜单已刷新：{_state.State} ⇒ " +
            $"[{string.Join(" / ", items.Select(item => item.Text))}]");
        if (_tray == null) return;

        var menu = new ContextMenuStrip();
        foreach (var item in items)
        {
            var menuItem = new ToolStripMenuItem(item.Text) { Enabled = item.Enabled };
            menuItem.Click += (_, _) => OnTrayMenuClicked(item.Text);
            menu.Items.Add(menuItem);
        }

        var previousMenu = _tray.ContextMenuStrip;
        _tray.ContextMenuStrip = menu;
        if (previousMenu != null && !ReferenceEquals(previousMenu, menu))
        {
            // Defer disposal to the next UI message tick so RefreshTrayMenu() invoked
            // synchronously from ToolStripMenuItem.Click never disposes the active menu mid-unwind.
            if (!_uiMarshaller.Post(() => previousMenu.Dispose()))
            {
                previousMenu.Dispose();
            }
        }
        _tray.Text = Brand.TrayText(_state.State, _standaloneCore != null);
    }

    private void OnTrayMenuClicked(string text)
    {
        switch (text)
        {
            case TrayMenuText.OpenWindow:
                OnOpenWindowRequested();
                break;
            case TrayMenuText.RestartCore:
                _ = RestartCoreAsync();
                break;
            case TrayMenuText.Exit:
                _ = ExitAsync();
                break;
        }
    }

    // ---------------------------------------------------------------------
    // 关窗 / 打开 / 第二实例
    // ---------------------------------------------------------------------

    private void OnFormClosing(object? sender, FormClosingEventArgs e)
    {
        var decision = WindowClosePolicy.Decide(_exitRequested);
        if (decision == WindowCloseDecision.Allow) return;
        e.Cancel = true;
        _form?.Hide();
        _state.Transition(ShellEvent.UserClosedWindow);
        RefreshTrayMenu();
        Log("[shell] 窗口已隐藏到托盘（核心继续常驻）");
        if (!_hiddenHintShown && _tray != null)
        {
            _hiddenHintShown = true;
            // 防「幽灵进程」困惑的唯一可见信号。
            ShowBalloon($"{Brand.Name} 仍在后台运行",
                "双击托盘图标可重新打开，右键菜单可退出。", ToolTipIcon.Info);
        }
    }

    private void OnOpenWindowRequested(string? targetGroupId = null) =>
        _ = OpenWindowAsync(targetGroupId);

    private async Task OpenWindowAsync(string? targetGroupId = null, bool showWindow = true)
    {
        if (_exitRequested || _state.State is ShellState.Stopping or ShellState.FatalDialog)
        {
            return;
        }

        if (_state.State is ShellState.StartingCore or ShellState.WaitingReady or ShellState.Resolving)
        {
            _state.Transition(ShellEvent.SecondInstanceOpenRequested);
            if (!string.IsNullOrWhiteSpace(targetGroupId)) _pendingOpenGroupId = targetGroupId;
            Log($"[shell] 打开窗口请求先记下（窗口未就绪，pendingOpen={_state.PendingOpen}）");
            return;
        }

        if (_form != null && !_form.IsDisposed)
        {
            _state.Transition(ShellEvent.TrayOpenRequested);
            RefreshTrayMenu();
            if (showWindow) _form.ShowAndActivate();
            _state.ConsumePendingOpen();
            if (!string.IsNullOrWhiteSpace(targetGroupId))
                await NavigateHotWindowToGroupAsync(targetGroupId).ConfigureAwait(true);
            Log("[shell] 窗口已从托盘显示并激活");
            return;
        }

        if (_openingWindow)
        {
            if (!string.IsNullOrWhiteSpace(targetGroupId)) _pendingOpenGroupId = targetGroupId;
            Log("[shell] 窗口正在延迟初始化，已合并本次打开请求");
            return;
        }

        _openingWindow = true;
        try
        {
            var groupId = !string.IsNullOrWhiteSpace(targetGroupId) ? targetGroupId : _pendingOpenGroupId;
            _pendingOpenGroupId = null;
            var wasCrashed = _state.State == ShellState.CoreCrashed;
            var form = CreateMainForm(BuildShellUrl(wasCrashed ? null : groupId));
            _form = form;
            var policy = new WebView2FailurePolicy(() =>
                throw new InvalidOperationException("生产路径用异步初始化（见 MainForm.InitializeWebView2Async）"));
            var webViewOk = await InitializeFormWebView2Async(form, policy, navigateOnInit: !wasCrashed)
                .ConfigureAwait(true);
            if (_exitRequested || _form == null || _form.IsDisposed) return;
            if (!webViewOk)
            {
                var abort = form.AbortDecision;
                var detail = abort?.Message ?? "初始化 WebView2 失败。";
                Log($"[shell] 延迟开窗 WebView2 初始化失败（保留后台核心继续运行）：{abort?.Describe()}");
                _form = null;
                MainForm = null;
                try { form.Dispose(); } catch { }
                DesktopAlert.Report("runtime", "error", $"{Brand.Name} 无法打开窗口", detail,
                    _profile?.Name ?? _options.Profile, _logger, _launcher?.Command.LaunchId);
                PresentBalloon($"{Brand.Name} 无法打开窗口",
                    $"{detail} 后台核心仍在运行；日志：{_logger.LogPath}",
                    ToolTipIcon.Error);
                RefreshTrayMenu();
                return;
            }

            MainForm = form;
            form.Text = Brand.WindowTitle(_standaloneCore != null);
            if (wasCrashed || _state.State == ShellState.CoreCrashed)
            {
                form.ShowErrorPage(
                    "核心已退出",
                    _lastCrashExitDetail ?? "核心进程非预期退出。",
                    $"日志：{_logger.LogPath}。右键托盘菜单点「重启核心」重试。");
                if (showWindow)
                {
                    form.Show();
                    form.ShowAndActivate();
                }
                RefreshTrayMenu();
                Log("[shell] 已在崩溃态按需打开错误页窗口（保持 CoreCrashed 与重启入口）");
                return;
            }

            _state.Transition(ShellEvent.TrayOpenRequested);
            if (showWindow)
            {
                form.Show();
                form.ShowAndActivate();
            }
            _state.ConsumePendingOpen();
            RefreshTrayMenu();
            Log("[shell] 后台模式延迟创建窗口并已显示");

            if (!string.IsNullOrWhiteSpace(_pendingOpenGroupId))
            {
                var queuedGroup = _pendingOpenGroupId;
                _pendingOpenGroupId = null;
                await NavigateHotWindowToGroupAsync(queuedGroup).ConfigureAwait(true);
            }
        }
        finally
        {
            _openingWindow = false;
        }
    }

    private void StartSecondInstanceWatcher()
    {
        if (_secondInstanceWatcher != null) return;
        _secondInstanceWatcher = Task.Run(() =>
        {
            while (!_cts.IsCancellationRequested)
            {
                try
                {
                    if (_singleInstance.WaitForOpenRequest(TimeSpan.FromMilliseconds(200)))
                    {
                        // 监听线程 → 消息循环起来之后捕获的 UI 上下文 → OnOpenWindowRequested。
                        // 未捕获时 Post 返回 false 并写日志（不静默丢；6.2(g) 的教训）。
                        if (!_uiMarshaller.Post(() =>
                        {
                            if (_profile?.Name == "dev" && _state.State == ShellState.CoreCrashed) _ = RestartCoreAsync();
                            else OnOpenWindowRequested();
                        }))
                        {
                            Log("[shell] 第二实例的打开请求没有投递到 UI 线程（见上一条日志）");
                        }
                    }
                }
                catch (ObjectDisposedException)
                {
                    return;
                }
                catch (Exception e)
                {
                    Log($"[shell] 等待「打开窗口」事件失败：{e.Message}");
                    return;
                }
            }
        });
    }

    // ---------------------------------------------------------------------
    // 崩溃 / 重启
    // ---------------------------------------------------------------------

    /// <summary>
    /// 运行态：把「核心非预期退出」**永久**订阅到 UI 线程的崩溃处理（任务 6.1b）。
    ///
    /// 订阅点必须是就绪成功 + 窗口已显示之后：启动期只为「就绪前退出」判定临时订阅
    /// `UnexpectedExit`（见 `StartupCoreAsync` 的就绪等待），两者若同时生效，同一次退出会
    /// 既走启动失败对话框又进崩溃态。6.2(f) 的现场正是「启动完成后没有任何永久处理者」：
    /// `CoreLauncher` 的 `UnexpectedExit` 照常触发，但没有订阅者 ⇒ 壳什么都不做。
    ///
    /// 重启会再走一遍启动序列并**新建** `CoreLauncher`，所以换订前先解绑旧实例：
    /// 每个 launcher 只留一个订阅（不叠加、不泄漏旧实例）。
    /// </summary>
    internal void AttachCoreCrashHandler(CoreLauncher launcher)
    {
        ArgumentNullException.ThrowIfNull(launcher);
        if (_crashHandlerLauncher != null && _crashHandler != null)
        {
            _crashHandlerLauncher.UnexpectedExit -= _crashHandler;
        }

        _crashHandlerLauncher = launcher;
        _crashHandler = code => OnCoreUnexpectedExit(launcher, code);
        launcher.UnexpectedExit += _crashHandler;
        Log("[shell] 运行态：核心非预期退出已永久订阅（经 UI 同步上下文进入崩溃态）");
        if (launcher.Process is { HasExited: true } exited)
            ObserveOwnedCoreExit(launcher, exited.ExitCode);
    }

    /// <summary>
    /// `CoreLauncher` 的 `Exited` 在**线程池线程**触发；托盘菜单、气泡、WebView2 错误页都
    /// 必须在 UI 线程。未捕获 UI 上下文时 `Post` 返回 false 并已写日志，这里再点名退出码，
    /// 让「崩溃处理没到 UI 线程」在日志里可归因（不静默丢）。
    /// </summary>
    private void OnCoreUnexpectedExit(CoreLauncher source, int exitCode)
    {
        if (!_uiMarshaller.Post(() => ObserveOwnedCoreExit(source, exitCode)))
        {
            Log($"[shell] 核心非预期退出（exit={exitCode}）没有投递到 UI 线程：崩溃态未处理");
        }
    }

    internal static bool IsRequestedShutdown(int exitCode, EventWaitHandle? signal) =>
        exitCode == 0 && signal?.WaitOne(0) == true;

    private void ObserveOwnedCoreExit(CoreLauncher source, int exitCode)
    {
        if (!ReferenceEquals(source, _crashHandlerLauncher) ||
            (_launcher != null && !ReferenceEquals(source, _launcher)) ||
            ReferenceEquals(source, _handledCrashLauncher) || _exitRequested) return;
        _handledCrashLauncher = source;
        if (IsRequestedShutdown(exitCode, _shutdownSignal))
        {
            Log("[shell] 收到本次启动的 core.shutdown 信号，核心正常退出，关闭桌面壳");
            _ = ExitAsync();
            return;
        }
        _ = StopCoreAndReleaseJobAsync("核心异常退出");
        HandleCoreCrashed(exitCode);
    }

    internal void HandleCoreCrashed(int exitCode)
    {
        if (_exitRequested) return;
        ++_recoveryGeneration;
        _lastCrashExitDetail = $"核心进程非预期退出（退出码 {exitCode}）。";
        StopDelegationNotificationWatcher();
        _state.Transition(ShellEvent.CoreUnexpectedExit);
        RefreshTrayMenu();
        Log($"[shell] 核心非预期退出（exit={exitCode}）：进入崩溃态（不自动重启）");
        ShowBalloon($"{Brand.Name} 核心已退出",
            $"退出码 {exitCode}。日志：{_logger.LogPath}。右键托盘菜单可「重启核心」。",
            ToolTipIcon.Error);
        _form?.ShowErrorPage(
            "核心已退出",
            $"核心进程非预期退出（退出码 {exitCode}）。",
            $"日志：{_logger.LogPath}。右键托盘菜单点「重启核心」重试。");
    }

    /// <summary>
    /// 崩溃后用户点「重启核心」（spec「显式重启恢复」/ 任务 6.1e）。
    ///
    /// 重新走启动序列时必须带 <see cref="StartupMode.RestartAfterCrash"/>：该模式的失败
    /// 只回收本次起的核心、回崩溃态并给提示，**不退出壳**。另外这里兜住启动序列的
    /// 未预期异常——生产里本方法由托盘点击 `_ = RestartCoreAsync()` 触发，异常若逃出去
    /// 就是「点了没反应」且状态卡在 StartingCore（菜单连「重启核心」都没有），
    /// 正是 spec 禁止的静默无响应。
    /// </summary>
    private async Task RestartCoreAsync(bool automatic = false)
    {
        if (_exitRequested || _automaticRestart) return;
        if (automatic || TrayMenuModel.CanRestartStalled(_state.State, _watchdog?.State))
        {
            if (_state.State is not (ShellState.WindowShown or ShellState.HiddenToTray) ||
                _standaloneCore != null) return;
            _state.Transition(ShellEvent.CoreUnexpectedExit);
        }
        if (_state.State != ShellState.CoreCrashed) return;
        if (!automatic) ++_recoveryGeneration;
        _automaticRestart = automatic;
        _restartDiagnostic = null;
        Log(automatic ? "[shell] 假死恢复：自动重启核心" : "[shell] 用户要求重启核心");
        _state.Transition(ShellEvent.RestartCoreRequested);
        RefreshTrayMenu();
        try
        {
            // 手动重启时旧循环可能已退出或处于抑制状态。就绪后重建并延续冷却计时。
            if (!automatic) await StopHealthMonitoringAsync().ConfigureAwait(true);
            StopDelegationNotificationWatcher();
            if (_exitRequested) return;
            var previous = await StopCoreAndReleaseJobAsync("重启前回收").ConfigureAwait(true);
            if (_exitRequested) return;
            if (!previous.Confirmed)
            {
                _state.Transition(ShellEvent.RestartFailed);
                RefreshTrayMenu();
                _restartDiagnostic = $"旧核心进程树尚未确认退出。日志：{_logger.LogPath}";
                Log($"[shell] 无法重启核心：{_restartDiagnostic}");
                if (!automatic) ShowBalloon("无法重启核心", _restartDiagnostic, ToolTipIcon.Error);
                return;
            }
            // 重新走启动序列里「起核心 → 等就绪 → 导航」这一段。
            await StartupCoreAsync(StartupMode.RestartAfterCrash).ConfigureAwait(true);
        }
        catch (Exception e)
        {
            Log($"[shell] 重启核心时未预期异常：{e}");
            try
            {
                // 未预期异常可能发生在起核心之前（例如命令构造失败），此时 `_launcher`
                // 还可能是上次崩溃的旧实例；不要把旧核心的「最后一行输出」当成这次的原因。
                await FailRestartAsync("未预期异常", e.Message, includeCoreDetails: false)
                    .ConfigureAwait(true);
            }
            catch (Exception notifyFailure)
            {
                // 提示本身也失败时至少留日志，不许静默消失在启动态。
                Log($"[shell] 重启失败提示未能完成：{notifyFailure.Message}");
            }
        }
        finally
        {
            _automaticRestart = false;
        }
    }

    /// <summary>
    /// 仅测试用：走真实的「重启核心」入口（含真实的失败分流），不模拟失败。
    /// 6.1e 的行为用例要断言「重启失败后壳还在、状态回崩溃态、菜单仍有重启核心」。
    /// </summary>
    internal Task RestartCoreForTestsAsync() => RestartCoreAsync();

    // ---------------------------------------------------------------------
    // 退出：礼停 → 杀树 → （极端兜底气泡）→ 释放托盘 → 退出 0
    // ---------------------------------------------------------------------

    private async Task ExitAsync()
    {
        if (_exitRequested) return;
        _exitRequested = true;
        _state.Transition(ShellEvent.ExitRequested);
        RefreshTrayMenu();
        _cts.Cancel();
        var wasAttached = _standaloneCore != null;
        DetachStandalone();
        // 先停监控再礼停核心：否则「我们自己让核心停」会被双信号读成假死。
        await StopHealthMonitoringAsync().ConfigureAwait(true);
        StopDelegationNotificationWatcher();
        Log(wasAttached ? "[shell] 桌面壳退出，保留独立运行的核心" : "[shell] 用户要求退出：先礼停核心");

        var shutdown = await StopCoreAndReleaseJobAsync("退出").ConfigureAwait(true);
        if (shutdown.Report is { } report)
        {
            Log($"[shell] 停机报告：{report.Describe()}");
            if (report.ExitCode == 3)
            {
                // 壳自己要求的停机：有告警但不是崩溃（spec 明确这条不许当崩溃）。
                Log("[shell] 核心停机有告警（exit=3），已写日志");
            }

            if (!shutdown.Confirmed && _tray != null)
            {
                // 极端兜底：**气泡先发**，再释放图标（否则用户什么都看不到）。
                ShowBalloon("未能终止核心",
                    "未能在限时内确认核心进程树退出，壳将退出。" +
                    $"详见日志：{_logger.LogPath}",
                    ToolTipIcon.Warning);
            }
        }

        _job?.Dispose();
        _job = null;

        if (_tray != null)
        {
            _tray.Visible = false;
            var menu = _tray.ContextMenuStrip;
            _tray.ContextMenuStrip = null;
            menu?.Dispose();
            _tray.Dispose();
            _tray = null;
        }

        try
        {
            _singleInstance.Dispose();
        }
        catch
        {
            // 已经释放。
        }

        // 放行关窗并结束消息循环（关窗策略此时返回 Allow）。
        _form?.Close();
        Environment.ExitCode = 0;
        Log("[shell] 壳退出（exit=0）");
        ExitThread();
    }

    // ---------------------------------------------------------------------
    // 启动失败
    // ---------------------------------------------------------------------

    /// <summary>
    /// 启动序列失败的统一入口（任务 6.1e：按上下文分流）。
    ///
    /// - 首次启动失败：回收（停核心 + 释放托盘/单实例锁）→ 可归因对话框 → 非零退出。
    ///   这条是 spec「启动失败的资源回收」要求的，不变。
    /// - 崩溃后的显式重启失败：**只**回收本次起的核心与 Job 句柄，壳继续运行、回崩溃态、
    ///   给可归因提示并保持「重启核心」可用（见 <see cref="FailRestartAsync"/>）。
    /// </summary>
    private async Task FailStartupAsync(
        StartupMode mode,
        string title,
        string detail,
        bool includeCoreDetails)
    {
        if (mode == StartupMode.RestartAfterCrash)
        {
            await FailRestartAsync(title, detail, includeCoreDetails).ConfigureAwait(true);
            return;
        }

        var lastLine = includeCoreDetails ? (_launcher?.LastOutputLine ?? "(无输出)") : null;
        var text = detail;
        if (includeCoreDetails)
        {
            text = $"{detail}\n\n最后一行输出：{lastLine}";
        }

        text = $"{text}\n\n日志：{_logger.LogPath}";
        Log($"[shell] 启动失败（{title}）：{text}");
        await RecycleAfterWebView2FailureAsync().ConfigureAwait(true);
        ShowStartupFailureDialog(title, text);
        Environment.ExitCode = WebView2FailurePolicy.StartupFailureExitCode;
        ExitThread();
    }

    /// <summary>
    /// 首次启动失败对话框的唯一出口（任务 6.1e 的测试接缝）。
    /// 生产不注入 = 真 `MessageBox.Show`；测试注入记录器，避免在用户桌面弹窗。
    /// </summary>
    private void ShowStartupFailureDialog(string title, string text)
    {
        var fullTitle = $"{Brand.Name} {title}";
        DesktopAlert.Report("startup", "error", fullTitle, text, _profile?.Name ?? _options.Profile,
            _logger, _launcher?.Command.LaunchId);
        if (_options.ExitFromStdin || _options.Background) return;
        if (_startupFailureDialog != null)
        {
            _startupFailureDialog(fullTitle, text);
            return;
        }

        MessageBox.Show(text, fullTitle, MessageBoxButtons.OK, MessageBoxIcon.Error);
    }

    /// <summary>
    /// 崩溃后显式重启失败的处置（任务 6.1e / spec「显式重启恢复」）。
    ///
    /// 与首次启动失败的关键区别：壳**本来就在运行**，托盘图标与壳的单实例锁必须继续持有。
    /// 所以这里只做三件事：
    ///   ① 停掉本次尝试起的核心并释放 Job 句柄（不放托盘、不放壳锁）；
    ///   ② 状态迁回 `CoreCrashed` 并刷新托盘菜单（「重启核心」保持可用）；
    ///   ③ 给可归因提示：托盘气泡 + 窗口错误页 + 日志（点名原因与日志路径）。
    /// 任一启动失败分支（仓库根/预检、核心起不来、就绪前退出、预算耗尽、WebView2 失败）
    /// 都经这里收口，绝不 `ExitThread`。
    /// </summary>
    private async Task FailRestartAsync(string title, string detail, bool includeCoreDetails)
    {
        // 启动序列里的标题统一是「启动失败：…」；重启语境下改成原因本身，避免
        // 出现「重启核心失败（启动失败：…）」的叠词。只剥固定前缀，不做模糊替换。
        const string startupPrefix = "启动失败：";
        var summary = title.StartsWith(startupPrefix, StringComparison.Ordinal)
            ? title[startupPrefix.Length..]
            : title;

        var lastLine = includeCoreDetails ? (_launcher?.LastOutputLine ?? "(无输出)") : null;
        var text = detail;
        if (includeCoreDetails)
        {
            text = $"{detail}\n\n最后一行输出：{lastLine}";
        }

        text = $"{text}\n\n日志：{_logger.LogPath}";
        Log($"[shell] 重启核心失败（{summary}）：{text}");

        if (_exitRequested)
        {
            // 用户在重启过程中已经点了「退出」：不要再用失败提示打断收尾。
            Log("[shell] 已要求退出：重启失败不再给提示，按退出流程收尾");
            await RecycleForRestartFailureAsync().ConfigureAwait(true);
            return;
        }

        Log("[shell] 重启核心失败：壳保持运行（不退出），回到 CoreCrashed，「重启核心」仍可用");
        await RecycleForRestartFailureAsync().ConfigureAwait(true);

        _state.Transition(ShellEvent.RestartFailed);
        RefreshTrayMenu();

        if (_automaticRestart)
        {
            _restartDiagnostic = $"{summary}。{text}";
            return;
        }
        ShowBalloon(
            $"{Brand.Name} 重启核心失败",
            $"{summary}。日志：{_logger.LogPath}。修好原因后右键托盘菜单可再次点「重启核心」，或点「退出」。",
            ToolTipIcon.Error);
        _form?.ShowErrorPage(
            "重启核心失败",
            $"{summary}。{detail}",
            $"日志：{_logger.LogPath}。修好原因后，右键托盘菜单点「重启核心」重试；也可以点「退出」。");
    }

    /// <summary>
    /// 重启失败的资源回收：停本次起的核心 + 释放 Job 句柄。
    ///
    /// **不释放托盘图标、不释放壳单实例锁**：壳还要继续运行，用户要能再点「重启核心」
    /// 或「退出」；释放它们等于把壳伪装成已退出（再加一次双击就会起第二个壳）。
    /// 核心自身的锁文件由核心进程退出时释放。
    /// </summary>
    private async Task RecycleForRestartFailureAsync()
    {
        var result = await StopCoreAndReleaseJobAsync("重启失败回收").ConfigureAwait(true);
        if (result.Report is { } report)
            Log($"[shell] 重启失败回收：停机报告 {report.Describe()}");
        if (!result.Confirmed) Log("[shell] 重启失败回收：旧核心进程树未确认退出");
    }

    /// <summary>
    /// 两条启动失败路径共用的核心回收：停本次起的核心 + 释放 Job 句柄。
    ///
    /// **只碰核心资源**：托盘图标与壳单实例锁是否释放由调用方决定——首次启动失败要释放
    /// （壳正在退出），重启失败必须保留（壳要继续运行，见 <see cref="FailRestartAsync"/>）。
    /// </summary>
    private Task<(CoreStopReport? Report, bool Confirmed)> StopCoreAndReleaseJobAsync(string context)
    {
        if (_coreCleanup is { IsCompleted: false }) return _coreCleanup;
        return _coreCleanup = StopCoreAndReleaseJobCoreAsync(context);
    }

    private async Task<(CoreStopReport? Report, bool Confirmed)> StopCoreAndReleaseJobCoreAsync(string context)
    {
        DetachStandalone();
        var launcher = _launcher;
        if (_crashHandlerLauncher != null && _crashHandler != null)
            _crashHandlerLauncher.UnexpectedExit -= _crashHandler;
        _crashHandlerLauncher = null;
        _crashHandler = null;
        _shutdownSignal?.Dispose();
        _shutdownSignal = null;
        CoreStopReport? report = null;
        if (launcher != null)
        {
            try
            {
                report = await launcher.StopAsync().ConfigureAwait(true);
            }
            catch (Exception e)
            {
                Log($"[shell] {context}时停核心出错：{e.Message}");
            }
        }

        var confirmed = _job is { } job
            ? await job.TerminateAndWaitAsync(kGracefulStopTimeout, Log).ConfigureAwait(true)
            : launcher == null || report?.Exited == true;
        if (confirmed)
        {
            _job?.Dispose();
            _job = null;
            _launcher = null;
        }
        return (report, confirmed);
    }

    /// <summary>启动路径上失败后的资源回收：停核心 + 放单实例锁（不留孤儿核心）。</summary>
    private async Task RecycleAfterWebView2FailureAsync()
    {
        await StopCoreAndReleaseJobAsync("失败回收").ConfigureAwait(true);
        _job?.Dispose();
        _job = null;
        if (_tray != null)
        {
            _tray.Visible = false;
            var menu = _tray.ContextMenuStrip;
            _tray.ContextMenuStrip = null;
            menu?.Dispose();
            _tray.Dispose();
            _tray = null;
        }

        try
        {
            _singleInstance.Dispose();
        }
        catch
        {
            // 已经释放。
        }
    }
}
