namespace AliasAgent.Desktop;

/// <summary>自动恢复的结局（测试与日志都读它）。</summary>
public enum AutoRecoveryOutcome
{
    /// <summary>服务已就绪。</summary>
    Restarted,

    /// <summary>`core.health.auto_restart=false`：只证据 + 提示，转显式路径。</summary>
    EvidenceOnly,

    /// <summary>cooldown 窗内第二次假死：只证据 + 提示，不自动重启。</summary>
    DegradedToExplicit,

    /// <summary>尝试了自动重启但没成功。</summary>
    RestartFailed,
}

/// <summary>简短的桌面提示与只发给启动方的诊断分别传递。</summary>
public sealed record RecoveryNotice(AutoRecoveryOutcome Outcome, string Title, string Text, string Detail)
{
    public bool IsError => Outcome == AutoRecoveryOutcome.RestartFailed;
}

/// <summary>
/// 双信号判定无响应后先尝试取证，失败也继续处理。自动恢复的间隔从尝试开始计算，
/// 失败也计入。进程退出由桌面壳单独处理，原监控的迟到通知失效。
/// </summary>
public sealed class CoreHealthSupervisor
{
    private readonly CoreHealthConfig _config;
    private readonly CoreHealthPaths _paths;
    private readonly Action<string> _log;
    private readonly Func<IncidentContext> _contextFactory;
    private readonly Func<CancellationToken, Task<bool>> _restartAsync;
    private readonly Action<RecoveryNotice> _balloon;
    private readonly IncidentRecorder _recorder;
    private readonly Func<DateTime> _clock;
    private readonly CoreHealthWatchdog? _watchdog;

    public CoreHealthSupervisor(
        CoreHealthConfig config,
        CoreHealthPaths paths,
        Action<string> log,
        Func<IncidentContext> contextFactory,
        Func<CancellationToken, Task<bool>> restartAsync,
        Action<RecoveryNotice> balloon,
        CoreHealthWatchdog? watchdog = null,
        IncidentRecorder? recorder = null,
        Func<DateTime>? clock = null,
        DateTime? lastAutoRestartAt = null)
    {
        _config = config;
        _paths = paths;
        _log = log ?? (_ => { });
        _contextFactory = contextFactory ?? throw new ArgumentNullException(nameof(contextFactory));
        _restartAsync = restartAsync ?? throw new ArgumentNullException(nameof(restartAsync));
        _balloon = balloon ?? throw new ArgumentNullException(nameof(balloon));
        _watchdog = watchdog;
        _recorder = recorder ?? new IncidentRecorder(paths, config, _log);
        LastAutoRestartAt = lastAutoRestartAt;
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

        // ① 证据先于重启。
        LastEvidence = null;
        IncidentEvidence? evidence;
        string? failure = null;
        try
        {
            var context = _contextFactory();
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
            failure = $"{e.GetType().Name}: {e.Message}";
            evidence = null;
        }

        AutoRecoveryOutcome Notify(AutoRecoveryOutcome outcome, string title, string text)
        {
            LastOutcome = outcome;
            if (outcome == AutoRecoveryOutcome.Restarted) _watchdog?.MarkHealthy();
            else _watchdog?.MarkCooldownDegraded();
            var location = evidence?.Directory ?? $"采集失败（{failure}）";
            var detail = $"{text}\n{CoreHealthText.IncidentLocationLabel}：{location}\n日志：{_paths.ShellLogPath}";
            _balloon(new RecoveryNotice(outcome, title, text, detail));
            return outcome;
        }

        // ② 限频判定。
        if (!_config.AutoRestart)
        {
            _log("[shell] 已关闭自动重启（core.health.auto_restart=false）：只抓证据 + 提示，转显式重启路径");
            return Notify(AutoRecoveryOutcome.EvidenceOnly, CoreHealthText.AutoRestartDisabledTitle, CoreHealthText.AutoRestartDisabledBody);
        }

        if (InCooldown)
        {
            _log($"[shell] 自动恢复退化：距上次自动重启尝试 {(_clock() - LastAutoRestartAt!.Value).TotalMilliseconds:F0}ms，" +
                 $"小于冷却窗 {_config.AutoRestartCooldownMs}ms —— 只抓证据 + 提示，不再自动重启（防重启循环掩盖原因）");
            return Notify(AutoRecoveryOutcome.DegradedToExplicit, CoreHealthText.CooldownDegradedTitle, CoreHealthText.CooldownDegradedBody);
        }

        // ③ 自动重启（先记时间：失败也进冷却窗，避免每 5 秒锤一次）。
        LastAutoRestartAt = _clock();
        AutoRestartAttempts++;
        _log($"[shell] 开始自动重启核心（第 {AutoRestartAttempts} 次；已先尝试取证）");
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
            return Notify(AutoRecoveryOutcome.Restarted, CoreHealthText.StalledRestartedTitle, CoreHealthText.StalledRestartedBody);
        }

        _log("[shell] 自动重启失败：保持可归因提示，等用户显式重启");
        return Notify(AutoRecoveryOutcome.RestartFailed, CoreHealthText.RestartFailedTitle, CoreHealthText.RestartFailedBody);
    }
}
