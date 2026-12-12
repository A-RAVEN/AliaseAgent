using System.Diagnostics;
using System.Globalization;
using System.Text;

namespace AliasAgent.Desktop;

/// <summary>要启动的核心进程（命令行已拼好、工作目录已定）。</summary>
public sealed class CoreCommand
{
    /// <summary>进程可执行文件：`dart.exe` 直启，或批处理分支的 `cmd.exe`。</summary>
    public required string FileName { get; init; }

    /// <summary>`cmd.exe /C` 分支的整段命令（直启分支为 null）。</summary>
    public string? Arguments { get; init; }

    /// <summary>直启分支的逐参数清单（由运行时负责引号；`cmd` 分支为 null）。</summary>
    public IReadOnlyList<string>? ArgumentList { get; init; }

    /// <summary>工作目录（必须是仓库根：sidecar 以裸名字加载）。</summary>
    public required string WorkingDirectory { get; init; }

    /// <summary>日志里记录的**实际命令行**（只记录、不执行，便于事后核对引号）。</summary>
    public required string PreviewText { get; init; }

    /// <summary>核心将监听的端口（礼停请求用它）。</summary>
    public required int Port { get; init; }

    internal bool WaitForJobAssignment { get; init; }
    internal bool NativeWorker => ArgumentList?.Contains("--worker-arg=--native-worker") == true;

    /// <summary>
    /// 传给子进程的运行环境，包括 profile、数据目录和启动标识。
    /// </summary>
    public IReadOnlyDictionary<string, string>? Environment { get; init; }

    internal string? LaunchId => Environment?.GetValueOrDefault("ALIASAGENT_LAUNCH_ID");
}

/// <summary>
/// 构造核心启动命令（change `windows-desktop-shell` D3 / 任务 3.7）。
///
/// 两条分支（`cmd.exe /C` 会把后整段再解析一次，这是唯一容易静默出错的地方）：
///   - 直启（`dart.exe`）：用 `ArgumentList` 逐个加参，引号交给运行时；
///   - 批处理（`dart.bat` / `dart.cmd`）：`cmd.exe /C ""&lt;dart 路径&gt;" run … "&lt;路径&gt;""`
///     —— **外层再多一层引号**（`/C` 的特例规则），含空格的路径各自加引号。
///
/// 我们传给核心的路径在拼接前先断言**不含双引号**：出现即报错退出，宁可不启动，
/// 也不要拼出一条没被验证过的命令行。
/// </summary>
public static class CoreCommandBuilder
{
    /// <summary>核心入口脚本（相对仓库根）。</summary>
    public const string CoreScriptRelative = "bin/alias_agent_core.dart";

    public static CoreCommand Build(
        DartExecutable dart,
        string repoRoot,
        int port,
        string configPath,
        IReadOnlyDictionary<string, string>? environment = null,
        string? lockPath = null,
        bool enableVmService = false)
    {
        if (dart == null) throw new ArgumentNullException(nameof(dart));
        RejectDoubleQuote("仓库根", repoRoot);
        RejectDoubleQuote("配置文件路径", configPath);
        if (lockPath != null) RejectDoubleQuote("单实例锁路径", lockPath);

        var portText = port.ToString(CultureInfo.InvariantCulture);
        var arguments = new List<string> { "run" };
        if (enableVmService)
        {
            // 实测（change `core-health-watchdog` 任务 2.1，`dart run --help` + 实起进程）：
            // `--enable-vm-service=0` 放在 `run` 之后可用，端口 0 = 自动端口、只绑 localhost。
            // 它让核心有一个**独立于主 isolate 的** VM service 线程，假死时才有第 3 级证据。
            arguments.Add("--enable-vm-service=0");
        }

        arguments.AddRange(new[]
        {
            CoreScriptRelative,
            "--port",
            portText,
            "--config",
            configPath,
        });
        if (lockPath != null)
        {
            arguments.Add("--lock");
            arguments.Add(lockPath);
        }

        if (!dart.RequiresCmdWrapper)
        {
            var preview = dart.Path + " " +
                          string.Join(" ", arguments.Select(QuoteIfNeeded));
            return new CoreCommand
            {
                FileName = dart.Path,
                ArgumentList = arguments,
                WorkingDirectory = repoRoot,
                PreviewText = preview,
                Port = port,
                Environment = environment,
            };
        }

        // `cmd.exe /C` 分支：整段命令外面再加一层引号。
        var trailing = lockPath == null
            ? Array.Empty<string>()
            : new[] { "--lock", QuoteIfNeeded(lockPath) };
        var batchArguments = new List<string> { "run" };
        if (enableVmService) batchArguments.Add("--enable-vm-service=0");
        batchArguments.AddRange(new[]
        {
            CoreScriptRelative,
            "--port",
            portText,
            "--config",
            QuoteIfNeeded(configPath),
        });
        batchArguments.AddRange(trailing);
        var inner = QuoteIfNeeded(dart.Path) + " " + string.Join(" ", batchArguments);
        var commandLine = "/C \"" + inner + "\"";
        return new CoreCommand
        {
            FileName = "cmd.exe",
            Arguments = commandLine,
            WorkingDirectory = repoRoot,
            PreviewText = "cmd.exe " + commandLine,
            Port = port,
            Environment = environment,
        };
    }

    private static string QuoteIfNeeded(string value) =>
        value.Contains(' ') ? "\"" + value + "\"" : value;

    private static void RejectDoubleQuote(string what, string value)
    {
        if (value.Contains('"'))
        {
            throw new CoreCommandException(
                $"{what}含双引号，拒绝拼命令行（无法验证引号是否正确）：\"{value}\"。" +
                "把它换成一个不含双引号的路径。");
        }
    }
}

/// <summary>命令行无法安全构造（例如路径里含双引号）。</summary>
public sealed class CoreCommandException : Exception
{
    public CoreCommandException(string message) : base(message)
    {
    }
}

/// <summary>
/// 核心输出解码（任务 3.7）：按行切、按 **UTF-8** 解码。
///
/// Windows 控制台默认代码页会把中文打成乱码，所以必须显式 UTF-8；而 `cmd.exe`
/// 自己的本地化错误行是 GBK —— 解码失败走 `allowMalformed` 兜底并**在该行标注
/// 「解码失败已替换」**，不许静默丢行（丢行等于日志不可观察）。
/// </summary>
public sealed class CoreOutputDecoder
{
    /// <summary>非法字节序列的可见标记（测试与用户文档都读它）。</summary>
    public const string ReplacementMarker = "（解码失败已替换）";

    private static readonly UTF8Encoding Strict = new(encoderShouldEmitUTF8Identifier: false, throwOnInvalidBytes: true);
    private static readonly UTF8Encoding Lenient = new(encoderShouldEmitUTF8Identifier: false, throwOnInvalidBytes: false);

    private readonly List<byte> _pending = new();

    /// <summary>吃一段字节，返回已经完整（以 `\n` 结尾）的行。</summary>
    public IReadOnlyList<string> Push(byte[] buffer, int offset, int count)
    {
        var lines = new List<string>();
        for (var i = 0; i < count; i++)
        {
            var value = buffer[offset + i];
            if (value == (byte)'\n')
            {
                lines.Add(DecodeLine());
                _pending.Clear();
            }
            else
            {
                _pending.Add(value);
            }
        }

        return lines;
    }

    /// <summary>收尾：把没有换行符的最后一行也吐出来（非空才吐）。</summary>
    public IReadOnlyList<string> Flush()
    {
        if (_pending.Count == 0) return Array.Empty<string>();
        var line = DecodeLine();
        _pending.Clear();
        return new[] { line };
    }

    private string DecodeLine()
    {
        var bytes = _pending.ToArray();
        var length = bytes.Length;
        if (length > 0 && bytes[length - 1] == (byte)'\r') length--;
        try
        {
            return Strict.GetString(bytes, 0, length);
        }
        catch (DecoderFallbackException)
        {
            return Lenient.GetString(bytes, 0, length) + ReplacementMarker;
        }
    }
}

/// <summary>停止核心的结果（正常路径 / 礼停超时杀树 / 极端兜底都在这里可见）。</summary>
public sealed class CoreStopReport
{
    /// <summary>是否发过礼停请求。</summary>
    public bool GracefulRequested { get; set; }

    /// <summary>进程是否已经退出。</summary>
    public bool Exited { get; set; }

    /// <summary>是否动用了 `Kill(entireProcessTree: true)`。</summary>
    public bool KilledTree { get; set; }

    /// <summary>极端兜底：礼停与杀树都失败，进程仍活着。</summary>
    public bool ExtremeFallback { get; set; }

    /// <summary>极端兜底时的 pid（气泡与日志要点名它）。</summary>
    public int? StillRunningPid { get; set; }

    /// <summary>进程退出码（拿不到时为 null）。</summary>
    public int? ExitCode { get; set; }

    public string Describe() =>
        $"GracefulRequested={GracefulRequested} Exited={Exited} KilledTree={KilledTree} " +
        $"ExtremeFallback={ExtremeFallback} Pid={StillRunningPid} ExitCode={ExitCode}";
}

/// <summary>
/// 核心子进程启动器（change `windows-desktop-shell` D3 / 任务 3.7）。
///
/// 职责：按 <see cref="CoreCommand"/> 起进程（工作目录 = 仓库根）、把 stdout/stderr
/// 按 UTF-8 逐行写日志、`StopAsync()` **先礼停、超时再杀进程树**。
///
/// 接缝：命令、超时、日志落点、礼停发送器全部注入 —— 测试用假 WS + 短超时 + 长命
/// 子进程（`ping -n 30`）验证「停止后进程确实没了」。
/// </summary>
public sealed class CoreLauncher
{
    private readonly Action<string> _log;
    private readonly Func<int, TimeSpan, CancellationToken, Task<bool>>? _gracefulStop;
    private readonly TimeSpan _gracefulStopTimeout;
    private readonly TimeSpan _killTimeout;
    private readonly List<Task> _pumps = new();
    private bool _stopRequested;
    private CoreOutputDrain? _drain;

    public CoreLauncher(
        CoreCommand command,
        Action<string> log,
        Func<int, TimeSpan, CancellationToken, Task<bool>>? gracefulStop = null,
        TimeSpan? gracefulStopTimeout = null,
        TimeSpan? killTimeout = null,
        CoreOutputDrain? drain = null)
    {
        Command = command;
        _log = log ?? throw new ArgumentNullException(nameof(log));
        _gracefulStop = gracefulStop;
        _gracefulStopTimeout = gracefulStopTimeout ?? TimeSpan.FromMilliseconds(5000);
        _killTimeout = killTimeout ?? TimeSpan.FromMilliseconds(5000);
        _drain = drain;
    }

    public CoreCommand Command { get; }

    /// <summary>
    /// 核心输出的排水器（任务 6.1）：读取线程只入队，写盘在专用后台线程。
    /// 只有 `Start()` 之后才非 null（测试可注入慢消费 / 抛错落点）。
    /// </summary>
    public CoreOutputDrain? Drain => _drain;

    /// <summary>已启动的子进程（未启动为 null）。</summary>
    public Process? Process { get; private set; }
    private JobObject? _job;
    private string? _shutdownEvidence;
    internal Func<Process, string, uint, MiniDumpResult>? ShutdownDumpWriter { get; init; }

    /// <summary>
    /// 核心输出的最后一行（启动失败对话框要写它：一行，不是阈值）。
    /// 只记录 stdout/stderr 的解码结果，不含 `[core:*]` 前缀。
    /// </summary>
    public string? LastOutputLine { get; private set; }

    /// <summary>非预期退出（不是我们要求停的）：4.2 的崩溃态用它。</summary>
    public event Action<int>? UnexpectedExit;

    /// <summary>启动核心子进程（重定向输出、按 UTF-8 逐行进日志）。</summary>
    public Process Start()
    {
        var startInfo = new ProcessStartInfo
        {
            FileName = Command.FileName,
            WorkingDirectory = Command.WorkingDirectory,
            UseShellExecute = false,
            CreateNoWindow = true,
            RedirectStandardInput = Command.WaitForJobAssignment,
            RedirectStandardOutput = true,
            RedirectStandardError = true,
        };
        if (Command.ArgumentList != null)
        {
            foreach (var argument in Command.ArgumentList) startInfo.ArgumentList.Add(argument);
        }
        else
        {
            startInfo.Arguments = Command.Arguments ?? string.Empty;
        }

        if (Command.Environment != null)
        {
            foreach (var pair in Command.Environment)
            {
                if (pair.Key == "ALIASAGENT_PROGRAM_ROOT" && pair.Value.Length == 0)
                    startInfo.Environment.Remove(pair.Key);
                else
                    startInfo.Environment[pair.Key] = pair.Value;
            }
        }

        _log($"[shell] 启动核心：{Command.PreviewText}（工作目录={Command.WorkingDirectory}）");
        var process = new Process { StartInfo = startInfo, EnableRaisingEvents = true };
        process.Exited += (_, _) =>
        {
            var exitCode = TryGetExitCode(process);
            _log($"[shell] 核心进程已退出（pid={SafePid(process)}，exit={exitCode}）");
            if (!_stopRequested) UnexpectedExit?.Invoke(exitCode ?? -1);
        };
        if (!process.Start())
        {
            throw new InvalidOperationException($"核心进程启动失败：{Command.PreviewText}");
        }

        Process = process;
        _log($"[shell] 核心 pid={process.Id}");
        // 排水链路（任务 6.1）：读线程只解码 + 入队；写盘在专用后台线程。
        // 生产落点 = 壳日志；测试可注入慢消费 / 抛错落点。
        _drain ??= new CoreOutputDrain(_log, selfLog: _log);
        _pumps.Add(PumpAsync(process.StandardOutput.BaseStream, "out"));
        _pumps.Add(PumpAsync(process.StandardError.BaseStream, "err"));
        return process;
    }

    internal JobObject? AttachToJob(Process process)
    {
        var job = JobObject.TryAttach(process, _log);
        if (!Command.WaitForJobAssignment) return _job = job;
        try
        {
            // The Rust host waits here before creating any children. Assigning
            // an existing process to a job does not enroll its existing children.
            using var gate = process.StandardInput.BaseStream;
            if (job == null)
                throw new InvalidOperationException("无法将 Rust 宿主加入桌面壳的进程组。");
            gate.WriteByte(1);
            return _job = job;
        }
        catch
        {
            job?.Dispose();
            throw;
        }
    }

    /// <summary>
    /// 停止核心：先礼停（`core.shutdown`），在 <see cref="_gracefulStopTimeout"/> 内没退出
    /// 就 `Kill(entireProcessTree: true)`，再等 <see cref="_killTimeout"/> 确认。
    /// </summary>
    public async Task<CoreStopReport> StopAsync(CancellationToken cancellationToken = default)
    {
        _stopRequested = true;
        var report = new CoreStopReport();
        var process = Process;
        if (process == null)
        {
            report.Exited = true;
            return report;
        }

        if (process.HasExited)
        {
            if (_gracefulStop != null && !await WaitForWorkerExitAsync(_gracefulStopTimeout).ConfigureAwait(false))
                CaptureShutdownTimeout(null, "desktop");
            report.Exited = true;
            report.ExitCode = TryGetExitCode(process);
            await FinishDrainAsync().ConfigureAwait(false);
            return report;
        }

        var stopwatch = Stopwatch.StartNew();
        bool? accepted = null;
        if (_gracefulStop != null)
        {
            report.GracefulRequested = true;
            try
            {
                using var timeoutCts = CancellationTokenSource.CreateLinkedTokenSource(cancellationToken);
                timeoutCts.CancelAfter(_gracefulStopTimeout);
                accepted = await _gracefulStop(Command.Port, _gracefulStopTimeout, timeoutCts.Token)
                    .ConfigureAwait(false);
                _log($"[shell] 礼停请求已发出（accepted={accepted}，上限={_gracefulStopTimeout.TotalMilliseconds}ms）");
            }
            catch (Exception e)
            {
                _log($"[shell] 礼停请求失败或超时：{e.Message}");
            }
        }

        var remaining = _gracefulStopTimeout - stopwatch.Elapsed;
        if (remaining < TimeSpan.Zero) remaining = TimeSpan.Zero;
        if (await WaitForExitAsync(process, remaining).ConfigureAwait(false))
        {
            remaining = _gracefulStopTimeout - stopwatch.Elapsed;
            if (_gracefulStop != null && !await WaitForWorkerExitAsync(remaining).ConfigureAwait(false))
                CaptureShutdownTimeout(accepted, "desktop");
            report.Exited = true;
            report.ExitCode = TryGetExitCode(process);
            _log($"[shell] 核心已礼停退出（pid={SafePid(process)}，exit={report.ExitCode}）");
            await FinishDrainAsync().ConfigureAwait(false);
            return report;
        }

        _log($"[shell] 核心在礼停上限 {_gracefulStopTimeout.TotalMilliseconds}ms 内没有退出，" +
             $"终止进程树（pid={SafePid(process)}）");
        if (_gracefulStop != null)
            CaptureShutdownTimeout(accepted, "desktop");
        try
        {
            process.Kill(entireProcessTree: true);
            report.KilledTree = true;
        }
        catch (Exception e)
        {
            _log($"[shell] 终止进程树失败（pid={SafePid(process)}）：{e.Message}");
        }

        if (await WaitForExitAsync(process, _killTimeout).ConfigureAwait(false))
        {
            report.Exited = true;
            report.ExitCode = TryGetExitCode(process);
            _log($"[shell] 进程树已终止（pid={SafePid(process)}）");
            await FinishDrainAsync().ConfigureAwait(false);
            return report;
        }

        report.ExtremeFallback = true;
        report.StillRunningPid = SafePid(process);
        _log($"[shell] 未能终止核心（pid={SafePid(process)}，礼停上限={_gracefulStopTimeout.TotalMilliseconds}ms，" +
             $"杀树确认上限={_killTimeout.TotalMilliseconds}ms）：按极端兜底退出");
        await FinishDrainAsync().ConfigureAwait(false);
        return report;
    }

    // A previous version may have left a VM URI or heartbeat in this profile.
    // For native builds only a live member of this launch's job can be the worker.
    internal (int Pid, string Source)? NativeEvidenceTarget()
    {
        if (!Command.NativeWorker) return null;
        var job = _job;
        var expected = ShutdownTimeoutEvidence.WorkerPath(Command);
        if (job != null && expected != null)
        {
            try
            {
                foreach (var id in job.GetProcessIds())
                {
                    try
                    {
                        using var candidate = System.Diagnostics.Process.GetProcessById(id);
                        if (job.Owns(candidate) && !candidate.HasExited &&
                            string.Equals(candidate.MainModule?.FileName, expected, StringComparison.OrdinalIgnoreCase))
                            return (id, "native-worker-job");
                    }
                    catch (SystemException e)
                    {
                        _log($"[shell] 原生业务进程核验失败 pid={id}：{e.Message}");
                    }
                }
            }
            catch (SystemException e)
            {
                _log($"[shell] 原生进程树枚举失败：{e.Message}");
            }
        }
        return Process is { HasExited: false } host ? (host.Id, "native-host-fallback") : (-1, "native-unavailable");
    }

    internal async Task<bool> WaitForWorkerExitAsync(TimeSpan timeout)
    {
        var job = _job;
        var worker = ShutdownTimeoutEvidence.WorkerName(Command);
        if (job == null || worker == null) return true;
        var timer = Stopwatch.StartNew();
        do
        {
            try
            {
                var found = false;
                foreach (var id in job.GetProcessIds())
                {
                    try
                    {
                        using var member = System.Diagnostics.Process.GetProcessById(id);
                        if (job.Owns(member) && !member.HasExited &&
                            string.Equals(member.ProcessName, worker, StringComparison.OrdinalIgnoreCase))
                        {
                            found = true;
                            break;
                        }
                    }
                    catch (ArgumentException) { } // Process exited before opening.
                    catch (InvalidOperationException) { } // Process exited while checking the handle.
                }
                if (!found) return true;
            }
            catch (System.ComponentModel.Win32Exception) { } // Ownership could not be confirmed.
            var remaining = timeout - timer.Elapsed;
            if (remaining <= TimeSpan.Zero) return false;
            await Task.Delay(remaining < TimeSpan.FromMilliseconds(50) ? remaining : TimeSpan.FromMilliseconds(50))
                .ConfigureAwait(false);
        } while (true);
    }

    internal string? CaptureShutdownTimeout(bool? acknowledged, string origin)
    {
        if (_shutdownEvidence != null || Process == null) return _shutdownEvidence;
        try
        {
            _shutdownEvidence = ShutdownTimeoutEvidence.Capture(Command, Process, _job, acknowledged, origin,
                ShutdownDumpWriter);
            _log($"[shell] 关停超时证据：{_shutdownEvidence}");
        }
        catch (Exception e)
        {
            _log($"[shell] 关停超时取证失败：{e.GetType().Name}（错误码 0x{e.HResult:X8}）");
        }
        return _shutdownEvidence;
    }

    /// <summary>
    /// 停机收尾：把排水器里剩下的行写完再关。**不**因写盘慢卡住停机（有上限）。
    /// </summary>
    private async Task FinishDrainAsync()
    {
        var drain = _drain;
        if (drain == null) return;
        _drain = null;
        try
        {
            await drain.FlushAsync(TimeSpan.FromMilliseconds(_killTimeout.TotalMilliseconds))
                .ConfigureAwait(false);
        }
        catch
        {
            // 排空失败不影响停机结论。
        }

        drain.Dispose();
    }

    private static async Task<bool> WaitForExitAsync(Process process, TimeSpan timeout)
    {
        if (process.HasExited) return true;
        if (timeout <= TimeSpan.Zero) return process.HasExited;
        using var cts = new CancellationTokenSource(timeout);
        try
        {
            await process.WaitForExitAsync(cts.Token).ConfigureAwait(false);
            return true;
        }
        catch (OperationCanceledException)
        {
            return process.HasExited;
        }
    }

    private async Task PumpAsync(Stream stream, string channel)
    {
        var decoder = new CoreOutputDecoder();
        var buffer = new byte[4096];
        try
        {
            while (true)
            {
                var read = await stream.ReadAsync(buffer, 0, buffer.Length).ConfigureAwait(false);
                if (read == 0) break;
                foreach (var line in decoder.Push(buffer, 0, read))
                {
                    Publish(line, channel);
                }
            }

            foreach (var line in decoder.Flush())
            {
                Publish(line, channel);
            }
        }
        catch (Exception e)
        {
            _log($"[shell] 读取核心 {channel} 输出失败：{e.Message}");
        }
    }

    /// <summary>
    /// 一行输出：先更新「最后一行」（启动失败对话框要它，与写盘速度无关），再**入队**。
    ///
    /// 这里 MUST NOT 直接写日志：写盘慢会把读取线程拖住，管道写满后核心的 print 就堵死
    /// 事件循环 —— 那正是 2026-11-29 假死的候选机制之一（D5 要消类而不是缓解）。
    /// </summary>
    private void Publish(string line, string channel)
    {
        LastOutputLine = line;
        _drain?.Enqueue($"[core:{channel}] {line}");
    }

    private static int? TryGetExitCode(Process process)
    {
        try
        {
            return process.HasExited ? process.ExitCode : null;
        }
        catch
        {
            return null;
        }
    }

    private static int SafePid(Process process)
    {
        try
        {
            return process.Id;
        }
        catch
        {
            return -1;
        }
    }
}
