namespace AliasAgent.Desktop;

/// <summary>自动恢复的结局（测试与日志都读它）。</summary>
public enum AutoRecoveryOutcome
{
    /// <summary>证据已采集 + 自动重启成功（就绪）。</summary>
    Restarted,

    /// <summary>`core.health.auto_restart=false`：只证据 + 提示，转显式路径。</summary>
    EvidenceOnly,

    /// <summary>cooldown 窗内第二次假死：只证据 + 提示，不自动重启。</summary>
    DegradedToExplicit,

    /// <summary>尝试了自动重启但没成功（证据仍在）。</summary>
    RestartFailed,
}

/// <summary>
/// 假死后的「先证据、再限频恢复」（change `core-health-watchdog` D4 / 任务 9.1 / 9.2）。
///
/// 顺序是**产品语义**，不许调换：
///   ① 采集证据（`IncidentRecorder`：VM 栈 / MiniDump / 快照 / incident.json）——**先于进程动作**，
///      这正是「MUST NOT 自动重启（防掩盖）」那条裁定的立法目的所在；
///   ② 决定是否自动重启：`auto_restart=false` ⇒ 不重启；cooldown 窗内 ⇒ 不重启；
///   ③ 重启 = 礼停 → 超时终止进程树 → 重新启动 → 就绪探测 → 窗口重载（由注入的
///      `restartAsync` 完成，生产 = `ShellApplication` 复用显式重启链路）；
///   ④ 托盘气泡告知（文案见 <see cref="CoreHealthText"/>）。
///
/// 「进程死亡」不经过本类：那条路仍是既有的显式重启（`CoreLauncher.UnexpectedExit`
/// → `ShellApplication.HandleCoreCrashed`），本 change 不改它一个字节。
///
/// 防循环：**尝试**一次自动重启就记一次时间（失败也记），所以重启失败不会在下一次判定时
/// 立刻再来一遍。
/// </summary>
public sealed class CoreHealthSupervisor
{
    private readonly CoreHealthConfig _config;
    private readonly CoreHealthPaths _paths;
    private readonly Action<string> _log;
    private readonly Func<IncidentContext> _contextFactory;
    private readonly Func<CancellationToken, Task<bool>> _restartAsync;
    private readonly Action<string, string, bool> _balloon;
    private readonly IncidentRecorder _recorder;
    private readonly Func<DateTime> _clock;
    private readonly CoreHealthWatchdog? _watchdog;

    public CoreHealthSupervisor(
        CoreHealthConfig config,
        CoreHealthPaths paths,
        Action<string> log,
        Func<IncidentContext> contextFactory,
        Func<CancellationToken, Task<bool>> restartAsync,
        Action<string, string, bool> balloon,
        CoreHealthWatchdog? watchdog = null,
        IncidentRecorder? recorder = null,
        Func<DateTime>? clock = null)
    {
        _config = config;
        _paths = paths;
        _log = log ?? (_ => { });
        _contextFactory = contextFactory ?? throw new ArgumentNullException(nameof(contextFactory));
        _restartAsync = restartAsync ?? throw new ArgumentNullException(nameof(restartAsync));
        _balloon = balloon ?? throw new ArgumentNullException(nameof(balloon));
        _watchdog = watchdog;
        _recorder = recorder ?? new IncidentRecorder(paths, config, _log);
        _clock = clock ?? (() => DateTime.Now);
    }

    /// <summary>最近一次事件包（测试与用户文档都能指向它）。</summary>
    public IncidentEvidence? LastEvidence { get; private set; }

    /// <summary>自动重启的次数（成功 + 失败的**尝试**都算，用于诊断重启循环）。</summary>
    public int AutoRestartAttempts { get; private set; }

    /// <summary>最近一次自动重启**尝试**的时刻（cooldown 的起点）。</summary>
    public DateTime? LastAutoRestartAt { get; private set; }

    /// <summary>最近一次的结局。</summary>
    public AutoRecoveryOutcome? LastOutcome { get; private set; }

    /// <summary>cooldown 是否还在生效（测试与日志用）。</summary>
    public bool InCooldown => LastAutoRestartAt.HasValue &&
                              _clock() - LastAutoRestartAt.Value < _config.AutoRestartCooldown;

    /// <summary>
    /// 判定假死之后的完整处理：证据 → 限频恢复 → 气泡。
    ///
    /// **永不抛**：证据采集或重启失败都必须留下可归因的日志与提示（否则用户看到的是
    /// 「什么都没发生」）。
    /// </summary>
    public async Task<AutoRecoveryOutcome> HandleJudgedAsync(CancellationToken cancellationToken)
    {
        _watchdog?.MarkRecovering();
        var context = _contextFactory();

        // ① 证据先于重启。
        IncidentEvidence evidence;
        try
        {
            evidence = await _recorder.CaptureAsync(context, cancellationToken).ConfigureAwait(false);
            LastEvidence = evidence;
            _log($"[shell] 假死事件包已落盘：{evidence.Directory}" +
                 $"（有栈或 dump={evidence.HasStackOrDump}）");
            if (!evidence.HasStackOrDump)
            {
                // 阶梯全失败也要说出来：不许「抓了什么算什么」。
                _log("[shell] 警告：事件包里既没有栈也没有 dump（证据阶梯全部失败）——" +
                     "请把 incident.json 与壳日志一起交给维护者");
            }
        }
        catch (Exception e)
        {
            _log($"[shell] 事件包采集失败（继续恢复流程，不掩盖可用性）：{e.GetType().Name}: {e.Message}");
            evidence = null!;
        }

        // ② 限频判定。
        if (!_config.AutoRestart)
        {
            _log("[shell] 已关闭自动重启（core.health.auto_restart=false）：只抓证据 + 提示，转显式重启路径");
            _balloon(CoreHealthText.AutoRestartDisabledTitle, BuildBody(CoreHealthText.AutoRestartDisabledBody, evidence), false);
            _watchdog?.MarkCooldownDegraded();
            LastOutcome = AutoRecoveryOutcome.EvidenceOnly;
            return LastOutcome.Value;
        }

        if (InCooldown)
        {
            _log($"[shell] 自动恢复退化：距上次自动重启尝试 {(_clock() - LastAutoRestartAt!.Value).TotalMilliseconds:F0}ms，" +
                 $"小于冷却窗 {_config.AutoRestartCooldownMs}ms —— 只抓证据 + 提示，不再自动重启（防重启循环掩盖原因）");
            _balloon(CoreHealthText.CooldownDegradedTitle, BuildBody(CoreHealthText.CooldownDegradedBody, evidence), false);
            _watchdog?.MarkCooldownDegraded();
            LastOutcome = AutoRecoveryOutcome.DegradedToExplicit;
            return LastOutcome.Value;
        }

        // ③ 自动重启（先记时间：失败也进冷却窗，避免每 5 秒锤一次）。
        LastAutoRestartAt = _clock();
        AutoRestartAttempts++;
        _log($"[shell] 开始自动重启核心（第 {AutoRestartAttempts} 次；证据已先落盘）");
        bool restarted;
        try
        {
            restarted = await _restartAsync(cancellationToken).ConfigureAwait(false);
        }
        catch (Exception e)
        {
            _log($"[shell] 自动重启抛错：{e.GetType().Name}: {e.Message}");
            restarted = false;
        }

        if (restarted)
        {
            _log("[shell] 自动重启完成：核心已重新就绪，窗口重新加载");
            _balloon(CoreHealthText.StalledRestartedTitle, BuildBody(CoreHealthText.StalledRestartedBody, evidence), false);
            _watchdog?.MarkHealthy();
            LastOutcome = AutoRecoveryOutcome.Restarted;
            return LastOutcome.Value;
        }

        _log("[shell] 自动重启失败：保持可归因提示（证据包仍在），等用户显式重启");
        _balloon(CoreHealthText.RestartFailedTitle, BuildBody(CoreHealthText.RestartFailedBody, evidence), true);
        _watchdog?.MarkCooldownDegraded();
        LastOutcome = AutoRecoveryOutcome.RestartFailed;
        return LastOutcome.Value;
    }

    private string BuildBody(string body, IncidentEvidence? evidence)
    {
        var directory = evidence?.Directory ?? "(事件包采集失败，详见壳日志)";
        return $"{body}\n\n{CoreHealthText.IncidentLocationLabel}：{directory}\n日志：{_paths.ShellLogPath}";
    }
}
