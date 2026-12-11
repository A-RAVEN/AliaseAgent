using System.Diagnostics;
using System.Net.Sockets;
using System.Net.WebSockets;
using System.Text;
using System.Text.Json;

namespace AliasAgent.Desktop;

/// <summary>一次 `core.ping` 的结果（探测用，不是证据）。</summary>
public enum CorePingOutcome
{
    /// <summary>`result.ok = true`。</summary>
    Ok,

    /// <summary>超时 / 连不上 / 收发失败：这一路信号算「没应答」。</summary>
    NotResponding,

    /// <summary>核心回了 JSON-RPC 错误（它在答，但不健康，例如停机中）。</summary>
    JsonRpcError,
}

/// <summary>
/// 假死探测用的轻量 `core.ping` 客户端（change `core-health-watchdog` D3 第 1 路信号）。
///
/// 线格式与就绪探测**同一份**（`ws://127.0.0.1:&lt;port&gt;/ws` + `{"method":"core.ping"}`）：
/// 方法名常量复用 <see cref="CoreReadinessProbe.PingMethod"/>，由守卫测试绑死，
/// 不许在这里另写一个字符串。
///
/// 每次探测都是一条**新连接**（与就绪探测同形）：假死时连不上就是连不上，不污染长连接状态。
/// </summary>
public class CorePingClient
{
    /// <summary>核心 WebSocket 路径（与 web 客户端 / 就绪探测一致）。</summary>
    public const string WebSocketPath = CoreReadinessProbe.WebSocketPath;

    /// <summary>探测方法名（与就绪探测同源）。</summary>
    public const string PingMethod = CoreReadinessProbe.PingMethod;

    private readonly Action<string> _log;

    private readonly Func<string?>? _getExpectedLaunchId;

    internal string? LastFailureCategory { get; private set; }

    public CorePingClient(Action<string>? log = null, Func<string?>? getExpectedLaunchId = null)
    {
        _log = log ?? (_ => { });
        _getExpectedLaunchId = getExpectedLaunchId;
    }

    /// <summary>
    /// 探一次。`virtual` 是测试接缝：单测注入「按序列回答」的假客户端，
    /// 不依赖真实端口（也不在测试里开服务）。
    /// </summary>
    public virtual async Task<CorePingOutcome> PingAsync(
        int port, TimeSpan timeout, CancellationToken cancellationToken)
    {
        LastFailureCategory = null;
        var expectedLaunchId = _getExpectedLaunchId?.Invoke();
        using var socket = new ClientWebSocket();
        using var timeoutCts = CancellationTokenSource.CreateLinkedTokenSource(cancellationToken);
        timeoutCts.CancelAfter(timeout);
        try
        {
            await socket.ConnectAsync(new Uri($"ws://127.0.0.1:{port}{WebSocketPath}"), timeoutCts.Token)
                .ConfigureAwait(false);
            var request = $"{{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"{PingMethod}\",\"params\":{{}}}}";
            await socket.SendAsync(Encoding.UTF8.GetBytes(request), WebSocketMessageType.Text, true,
                timeoutCts.Token).ConfigureAwait(false);

            var buffer = new byte[8192];
            using var messageStream = new MemoryStream();
            WebSocketReceiveResult result;
            do
            {
                result = await socket.ReceiveAsync(buffer, timeoutCts.Token).ConfigureAwait(false);
                if (result.MessageType == WebSocketMessageType.Close)
                {
                    LastFailureCategory = "PeerClosed";
                    return CorePingOutcome.NotResponding;
                }
                messageStream.Write(buffer, 0, result.Count);
            } while (!result.EndOfMessage);

            var text = Encoding.UTF8.GetString(messageStream.ToArray());
            using var document = JsonDocument.Parse(text);
            var root = document.RootElement;
            if (root.TryGetProperty("error", out _))
            {
                _log("[shell] watchdog：core.ping 回了 JSON-RPC 错误");
                return CorePingOutcome.JsonRpcError;
            }

            if (root.TryGetProperty("result", out var payload) &&
                payload.ValueKind == JsonValueKind.Object &&
                payload.TryGetProperty("ok", out var ok) &&
                ok.ValueKind == JsonValueKind.True)
            {
                if (CoreReadinessProbe.MatchesLaunch(payload, expectedLaunchId)) return CorePingOutcome.Ok;
                LastFailureCategory = "LaunchIdMismatch";
                return CorePingOutcome.NotResponding;
            }

            _log("[shell] watchdog：core.ping 响应没有 result.ok=true");
            LastFailureCategory = "UnexpectedResponse";
            return CorePingOutcome.NotResponding;
        }
        catch (OperationCanceledException e)
        {
            LastFailureCategory = ClassifyFailure(e);
            return CorePingOutcome.NotResponding;
        }
        catch (Exception e)
        {
            LastFailureCategory = ClassifyFailure(e);
            _log($"[shell] watchdog：core.ping 连接/收发失败：{LastFailureCategory}");
            return CorePingOutcome.NotResponding;
        }
    }

    internal static string ClassifyFailure(Exception error)
    {
        for (Exception? cause = error; cause != null; cause = cause.InnerException)
        {
            if (cause is SocketException socketError) return socketError.SocketErrorCode.ToString();
        }

        return error switch
        {
            OperationCanceledException => "Timeout",
            WebSocketException webSocketError => webSocketError.WebSocketErrorCode.ToString(),
            _ => error.GetType().Name,
        };
    }
}

/// <summary>心跳文件读数（D3 第 2 路信号）。</summary>
public sealed class HeartbeatReading
{
    public HeartbeatReading(bool exists, TimeSpan? age, string detail)
    {
        Exists = exists;
        Age = age;
        Detail = detail;
    }

    public static HeartbeatReading Missing(string detail) => new(false, null, detail);

    /// <summary>读文件的 mtime 算「多久没更新」。</summary>
    public static HeartbeatReading FromFile(string path, DateTime? now = null)
    {
        try
        {
            var info = new FileInfo(path);
            if (!info.Exists) return Missing($"{path} 不存在");
            var current = now ?? DateTime.Now;
            var age = current - info.LastWriteTime;
            if (age < TimeSpan.Zero) age = TimeSpan.Zero;
            return new HeartbeatReading(true, age, $"{path} 最后写入 {info.LastWriteTime:HH:mm:ss.fff}（{age.TotalMilliseconds:F0}ms 前）");
        }
        catch (Exception e)
        {
            return Missing($"{path} 读取失败：{e.GetType().Name}: {e.Message}");
        }
    }

    public bool Exists { get; }

    public TimeSpan? Age { get; }

    public string Detail { get; }

    /// <summary>停更判定：文件不存在，或 mtime 比阈值更旧（阈值 = 3 × 心跳周期，派生）。</summary>
    public bool IsStale(TimeSpan staleAfter) =>
        !Exists || (Age.HasValue && Age.Value > staleAfter);

    public string Describe() =>
        Exists ? $"churnAgeMs={(Age?.TotalMilliseconds ?? -1):F0}" : "heartbeat=缺失";
}

/// <summary>watchdog 的状态（任务 7.1 要求可单测的那张表）。</summary>
public enum CoreHealthState
{
    /// <summary>两路信号都正常。</summary>
    Healthy,

    /// <summary>只有一路信号异常（只记日志，不判假死）。</summary>
    Suspect,

    /// <summary>双信号齐备 ⇒ 判定假死（证据采集与恢复由 supervisor 接手）。</summary>
    Judged,

    /// <summary>恢复中（watchdog 暂停观察，避免把「我们自己在杀/起进程」读成假死）。</summary>
    Recovering,

    /// <summary>cooldown 内第二次假死 / 关闭了自动重启：只证据 + 提示，转显式路径。</summary>
    CooldownDegraded,
}

/// <summary>一次观察的结论。</summary>
public enum WatchdogVerdict
{
    /// <summary>健康。</summary>
    Healthy,

    /// <summary>单信号异常（已记日志，不判假死）。</summary>
    SingleSignal,

    /// <summary>双信号齐备 ⇒ 判假死。</summary>
    JudgedStalled,

    /// <summary>watchdog 暂停中（恢复流程自己造成的不可用，不算）。</summary>
    Suppressed,
}

/// <summary>一次观察的完整读数（日志与测试都读它）。</summary>
public sealed class WatchdogObservation
{
    public WatchdogObservation(
        WatchdogVerdict verdict,
        CoreHealthState state,
        int consecutivePingFailures,
        CorePingOutcome ping,
        HeartbeatReading heartbeat,
        string reason)
    {
        Verdict = verdict;
        State = state;
        ConsecutivePingFailures = consecutivePingFailures;
        Ping = ping;
        Heartbeat = heartbeat;
        Reason = reason;
    }

    public WatchdogVerdict Verdict { get; }

    public CoreHealthState State { get; }

    public int ConsecutivePingFailures { get; }

    public CorePingOutcome Ping { get; }

    public HeartbeatReading Heartbeat { get; }

    public string Reason { get; }

    public string Describe() =>
        $"verdict={Verdict} state={State} reason={Reason} " +
        $"pingFailures={ConsecutivePingFailures} ping={Ping} {Heartbeat.Describe()}";
}

/// <summary>
/// 假死判定的**双信号状态机**（change `core-health-watchdog` D3 / 任务 7.1）。
///
/// 判定规则（spec「假死双信号探测」）：
///   - ping 连续失败 ≥ `core.health.ping_failures`；
///   - **且** 心跳停更超过 `3 × heartbeat_interval_ms`；
///   - 只有一路异常 ⇒ 只记日志（`Suspect`），不判、不恢复（防瞬时 backlog / 文件 I/O 抖动误报）。
///
/// 状态迁移：
///   Healthy ⇄ Suspect（单信号来回）；Suspect/Healthy --双信号--> Judged；
///   Judged --supervisor 开始恢复--> Recovering（观察被抑制）；
///   恢复成功 --> Healthy；cooldown 内第二次 / `auto_restart=false` --> CooldownDegraded。
///
/// 这个类**不做 I/O**（ping 与读心跳由循环喂进来），所以可以按信号序列精确单测。
/// </summary>
public sealed class CoreHealthWatchdog
{
    private readonly CoreHealthConfig _config;
    private readonly Action<string> _log;
    private CoreHealthState _state = CoreHealthState.Healthy;

    public CoreHealthWatchdog(CoreHealthConfig config, Action<string>? log = null)
    {
        _config = config ?? throw new ArgumentNullException(nameof(config));
        _log = log ?? (_ => { });
    }

    public CoreHealthState State => _state;

    public int ConsecutivePingFailures { get; private set; }

    public HeartbeatReading? LastHeartbeat { get; private set; }

    private bool _everSawHeartbeat;
    private bool _graceLogged;

    /// <summary>喂一次观察结果。返回结论（判定 / 单信号 / 抑制）。</summary>
    /// <param name="coreUptime">
    /// 核心已经跑了多久（null = 不知道）。用来给「心跳文件还没出现」一个**刚好等于**
    /// 停更阈值（3 × 心跳周期）的宽限窗：核心刚就绪的头几秒里文件还没落盘不算停更，
    /// 但过了这个窗口仍然没有心跳 = 真的没有心跳（不无限宽限）。
    /// </param>
    public WatchdogObservation Observe(
        CorePingOutcome ping, HeartbeatReading heartbeat, TimeSpan? coreUptime = null)
    {
        LastHeartbeat = heartbeat;
        if (heartbeat.Exists) _everSawHeartbeat = true;

        if (_state is CoreHealthState.Recovering or CoreHealthState.CooldownDegraded)
        {
            return new WatchdogObservation(WatchdogVerdict.Suppressed, _state,
                ConsecutivePingFailures, ping, heartbeat,
                _state == CoreHealthState.Recovering ? "恢复中：观察被抑制" : "已退化到显式路径：观察被抑制");
        }

        if (ping == CorePingOutcome.Ok)
        {
            ConsecutivePingFailures = 0;
        }
        else
        {
            ConsecutivePingFailures++;
        }

        var pingBad = ConsecutivePingFailures >= _config.PingFailures;
        var heartbeatStale = heartbeat.IsStale(_config.HeartbeatStaleAfter);
        if (heartbeatStale && !heartbeat.Exists && !_everSawHeartbeat &&
            coreUptime.HasValue && coreUptime.Value < _config.HeartbeatStaleAfter)
        {
            // 宽限窗：启动至今还没到「3 × 心跳周期」，文件没出现不算停更。
            heartbeatStale = false;
            if (!_graceLogged)
            {
                _graceLogged = true;
                _log($"[shell] watchdog：心跳文件还没出现（核心启动 {coreUptime.Value.TotalMilliseconds:F0}ms " +
                     $"< 停更阈值 {_config.HeartbeatStaleAfter.TotalMilliseconds:F0}ms），本次不算停更");
            }
        }

        if (pingBad && heartbeatStale)
        {
            _state = CoreHealthState.Judged;
            _log($"[shell] 判定核心假死（双信号齐备）：ping 连续失败 {ConsecutivePingFailures} 次" +
                 $"（阈值 {_config.PingFailures}，单次超时 {_config.PingTimeoutMs}ms，间隔 {_config.PingIntervalMs}ms）；" +
                 $"心跳停更超过 {_config.HeartbeatStaleAfter.TotalMilliseconds:F0}ms（3 × {_config.HeartbeatIntervalMs}ms）；" +
                 $"心跳读数：{heartbeat.Detail}");
            return new WatchdogObservation(WatchdogVerdict.JudgedStalled, _state,
                ConsecutivePingFailures, ping, heartbeat,
                $"双信号：pingFailures={ConsecutivePingFailures}/{_config.PingFailures}，" +
                $"heartbeat={heartbeat.Describe()}");
        }

        if (pingBad || heartbeatStale)
        {
            var reason = pingBad
                ? $"仅 ping 异常：连续失败 {ConsecutivePingFailures}/{_config.PingFailures}，心跳仍新鲜（{heartbeat.Describe()}）"
                : $"仅心跳异常：{heartbeat.Describe()}，停更阈值 {_config.HeartbeatStaleAfter.TotalMilliseconds:F0}ms；" +
                  $"本次 ping={ping}，连续失败 {ConsecutivePingFailures}/{_config.PingFailures}";
            var wasSuspect = _state == CoreHealthState.Suspect;
            _state = CoreHealthState.Suspect;
            if (!wasSuspect)
            {
                _log($"[shell] watchdog 疑似（单信号，不判假死）：{reason}");
            }

            return new WatchdogObservation(WatchdogVerdict.SingleSignal, _state,
                ConsecutivePingFailures, ping, heartbeat, reason);
        }

        if (_state != CoreHealthState.Healthy)
        {
            _log($"[shell] watchdog 回到健康（未达到异常阈值）：本次 ping={ping}，" +
                 $"连续失败 {ConsecutivePingFailures}/{_config.PingFailures}");
        }

        _state = CoreHealthState.Healthy;
        return new WatchdogObservation(WatchdogVerdict.Healthy, _state,
            ConsecutivePingFailures, ping, heartbeat,
            $"未达到异常阈值：本次 ping={ping}，连续失败 {ConsecutivePingFailures}/{_config.PingFailures}");
    }

    /// <summary>supervisor 开始抓证据 / 重启：暂停观察（别把自己杀进程读成假死）。</summary>
    public void MarkRecovering()
    {
        _state = CoreHealthState.Recovering;
        _log("[shell] watchdog 进入「恢复中」：暂停判定，避免把重启过程误读成假死");
    }

    /// <summary>恢复成功（或用户显式重启完成）：回到健康，失败计数清零。</summary>
    public void MarkHealthy()
    {
        ConsecutivePingFailures = 0;
        _state = CoreHealthState.Healthy;
        _log("[shell] watchdog 回到健康态");
    }

    /// <summary>退化到显式路径（cooldown 内第二次 / `auto_restart=false`）：观察被抑制。</summary>
    public void MarkCooldownDegraded()
    {
        _state = CoreHealthState.CooldownDegraded;
        _log("[shell] watchdog 进入「已退化」：只抓证据与提示，等待用户显式重启");
    }
}

public sealed record CoreConnectionOutage(
    int Port, DateTime FirstFailureAt, DateTime DetectedAt, string FailureCategory, WatchdogObservation Observation);

/// <summary>
/// 探测循环（change `core-health-watchdog` 任务 7.1 / 7.2）。
///
/// 职责边界：
///   - 按 `core.health.ping_interval_ms` 周期探测 ping + 读心跳文件 mtime；
///   - **自身绝不因异常退出**：ping 抛错 / 读文件抛错都当成「这一路信号异常」继续跑；
///   - **核心进程已退出时主动收摊**：进程死亡归既有的崩溃路径（`CoreLauncher.UnexpectedExit`
///     → 崩溃态），watchdog 不许再报一次假死（任务 7.2：不重复报）。
///
/// 时间相关的量全部由配置来（不另造等待数）：单次 ping 上限 = `ping_timeout_ms`，
/// 两次之间的等待 = `ping_interval_ms - 已耗时`。
/// </summary>
public sealed class CoreHealthWatchdogLoop
{
    private readonly CoreHealthConfig _config;
    private readonly CoreHealthWatchdog _watchdog;
    private readonly CorePingClient _ping;
    private readonly Func<HeartbeatReading> _heartbeat;
    private readonly Func<bool> _coreAlive;
    private readonly Func<DateTime?> _coreStartedAt;
    private readonly Action<string> _log;
    private readonly Func<DateTime> _clock;
    private readonly Action<CoreConnectionOutage>? _onConnectionOutage;
    private readonly Action<DateTime>? _onConnectionRecovered;
    private DateTime? _firstConnectionFailureAt;
    private bool _reportedConnectionOutage;

    public CoreHealthWatchdogLoop(
        CoreHealthConfig config,
        CoreHealthWatchdog watchdog,
        CorePingClient ping,
        Func<HeartbeatReading> heartbeat,
        Func<bool> coreAlive,
        Action<string> log,
        Func<DateTime>? clock = null,
        Func<DateTime?>? coreStartedAt = null,
        Action<CoreConnectionOutage>? onConnectionOutage = null,
        Action<DateTime>? onConnectionRecovered = null)
    {
        _config = config ?? throw new ArgumentNullException(nameof(config));
        _watchdog = watchdog ?? throw new ArgumentNullException(nameof(watchdog));
        _ping = ping ?? throw new ArgumentNullException(nameof(ping));
        _heartbeat = heartbeat ?? throw new ArgumentNullException(nameof(heartbeat));
        _coreAlive = coreAlive ?? throw new ArgumentNullException(nameof(coreAlive));
        _log = log ?? (_ => { });
        _clock = clock ?? (() => DateTime.Now);
        _coreStartedAt = coreStartedAt ?? (() => null);
        _onConnectionOutage = onConnectionOutage;
        _onConnectionRecovered = onConnectionRecovered;
    }

    /// <summary>一次探测（测试可直接调它，按序列断言判定与时机）。</summary>
    public async Task<WatchdogObservation> IterateOnceAsync(int port, CancellationToken cancellationToken)
    {
        var probeStartedAt = _clock();
        CorePingOutcome ping;
        string? failureCategory;
        try
        {
            ping = await _ping.PingAsync(port, _config.PingTimeout, cancellationToken).ConfigureAwait(false);
            failureCategory = _ping.LastFailureCategory;
        }
        catch (OperationCanceledException) when (cancellationToken.IsCancellationRequested)
        {
            throw;
        }
        catch (Exception e)
        {
            // 任务 7.2：ping 客户端异常**不许**让循环退出；这一次算「没应答」。
            _log($"[shell] watchdog：ping 客户端异常（按一次失败计，循环继续）：{e.GetType().Name}");
            ping = CorePingOutcome.NotResponding;
            failureCategory = e.GetType().Name;
        }

        cancellationToken.ThrowIfCancellationRequested();
        HeartbeatReading heartbeat;
        try
        {
            heartbeat = _heartbeat();
        }
        catch (Exception e)
        {
            heartbeat = HeartbeatReading.Missing($"读心跳失败：{e.GetType().Name}");
        }

        var observation = _watchdog.Observe(ping, heartbeat, CurrentUptime());
        if (observation.Verdict == WatchdogVerdict.JudgedStalled && !_coreAlive())
        {
            // 竞态收口（任务 7.2）：判定这一次探测期间进程已经退出 ⇒ 这是**进程死亡**，
            // 归既有崩溃路径（显式重启）。watchdog 不许再报一次假死。
            _log("[shell] watchdog：双信号齐备但核心进程已经退出 —— 这是进程死亡，" +
                 "让位给既有崩溃路径（不重复报假死）");
            return new WatchdogObservation(WatchdogVerdict.Suppressed, _watchdog.State,
                observation.ConsecutivePingFailures, ping, heartbeat,
                "进程已退出：让位给崩溃路径");
        }

        if (observation.Verdict != WatchdogVerdict.Healthy || ping != CorePingOutcome.Ok)
        {
            _log($"[shell] watchdog 观察：{observation.Describe()}");
        }

        if (observation.Verdict != WatchdogVerdict.Suppressed)
        {
            TrackConnectionOutage(port, probeStartedAt, failureCategory, observation);
        }

        return observation;
    }

    private void TrackConnectionOutage(
        int port, DateTime probeStartedAt, string? failureCategory, WatchdogObservation observation)
    {
        if (observation.Ping == CorePingOutcome.Ok)
        {
            var wasReported = _reportedConnectionOutage;
            _reportedConnectionOutage = false;
            _firstConnectionFailureAt = null;
            if (wasReported) _onConnectionRecovered?.Invoke(_clock());
            return;
        }

        if (observation.Ping != CorePingOutcome.NotResponding) return;

        _firstConnectionFailureAt ??= probeStartedAt;
        if (_reportedConnectionOutage ||
            observation.Verdict != WatchdogVerdict.SingleSignal ||
            observation.ConsecutivePingFailures < _config.PingFailures ||
            observation.Heartbeat.IsStale(_config.HeartbeatStaleAfter) ||
            !_coreAlive())
        {
            return;
        }

        _reportedConnectionOutage = true;
        _onConnectionOutage?.Invoke(new CoreConnectionOutage(
            port, _firstConnectionFailureAt.Value, _clock(), failureCategory ?? observation.Ping.ToString(), observation));
    }

    /// <summary>核心已运行多久（拿到起始时刻才给；否则 null = 不知道）。</summary>
    private TimeSpan? CurrentUptime()
    {
        try
        {
            var startedAt = _coreStartedAt();
            if (!startedAt.HasValue) return null;
            var uptime = _clock() - startedAt.Value;
            return uptime < TimeSpan.Zero ? TimeSpan.Zero : uptime;
        }
        catch
        {
            return null;
        }
    }

    /// <summary>
    /// 周期循环：直到取消、或核心进程退出（让位给崩溃路径）。
    ///
    /// [onJudged] 是判定后的处理入口（supervisor 的「抓证据 → 限频恢复」），**必须**在
    /// 循环里 await 完再继续探测：证据先于重启，且恢复期间的观察本来就被抑制。
    /// </summary>
    public async Task RunAsync(
        Func<int> portProvider,
        Func<WatchdogObservation, CancellationToken, Task>? onJudged,
        CancellationToken cancellationToken)
    {
        _log($"[shell] watchdog 启动：间隔 {_config.PingIntervalMs}ms，单次超时 {_config.PingTimeoutMs}ms，" +
             $"连续失败阈值 {_config.PingFailures}，心跳停更阈值 {_config.HeartbeatStaleAfter.TotalMilliseconds:F0}ms");
        while (!cancellationToken.IsCancellationRequested)
        {
            if (!_coreAlive())
            {
                // 进程死亡 = 既有崩溃路径（显式重启）。watchdog 不重复报，也不再判定。
                _log("[shell] watchdog 收摊：核心进程已退出（进程死亡走既有崩溃路径，不重复报假死）");
                return;
            }

            var stopwatch = Stopwatch.StartNew();
            WatchdogObservation observation;
            try
            {
                observation = await IterateOnceAsync(portProvider(), cancellationToken).ConfigureAwait(false);
            }
            catch (OperationCanceledException)
            {
                return;
            }
            catch (Exception e)
            {
                // 兜底：任何未预期异常都不许让监控本身消失。
                _log($"[shell] watchdog 单次探测未预期异常（循环继续）：{e.GetType().Name}: {e.Message}");
                observation = new WatchdogObservation(WatchdogVerdict.Suppressed, _watchdog.State,
                    _watchdog.ConsecutivePingFailures, CorePingOutcome.NotResponding,
                    HeartbeatReading.Missing("未读取"), $"异常：{e.Message}");
            }

            if (observation.Verdict == WatchdogVerdict.JudgedStalled && onJudged != null)
            {
                await onJudged(observation, cancellationToken).ConfigureAwait(false);
            }

            var remaining = _config.PingInterval - stopwatch.Elapsed;
            if (remaining > TimeSpan.Zero)
            {
                try
                {
                    await Task.Delay(remaining, cancellationToken).ConfigureAwait(false);
                }
                catch (OperationCanceledException)
                {
                    return;
                }
            }
        }
    }
}
