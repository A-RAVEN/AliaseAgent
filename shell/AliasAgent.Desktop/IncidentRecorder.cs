using System.Diagnostics;
using System.Globalization;
using System.Text;
using System.Text.Encodings.Web;
using System.Text.Json;

namespace AliasAgent.Desktop;

/// <summary>
/// 异常现场的全部固定路径（change `core-health-watchdog` D8 / 任务 8.3 / 12.0）。
///
/// 生产 = <see cref="FromShellPaths"/>（与 `ShellPaths` 同源，**不另写第二份路径字符串**）；
/// 测试 = <see cref="ForConfigDir"/>（临时根目录），保证一个字节都不落到用户真实
/// `~/.aliasagent`。
/// </summary>
public sealed class CoreHealthPaths
{
    public CoreHealthPaths(
        string configDir,
        string incidentsRoot,
        string heartbeatPath,
        string vmUriPath,
        string shellLogPath,
        string sidecarLogPath,
        string crashDumpDir)
    {
        ConfigDir = configDir;
        IncidentsRoot = incidentsRoot;
        HeartbeatPath = heartbeatPath;
        VmUriPath = vmUriPath;
        ShellLogPath = shellLogPath;
        SidecarLogPath = sidecarLogPath;
        CrashDumpDir = crashDumpDir;
    }

    public string ConfigDir { get; }
    public string IncidentsRoot { get; }
    public string HeartbeatPath { get; }
    public string VmUriPath { get; }
    public string ShellLogPath { get; }
    public string SidecarLogPath { get; }
    public string CrashDumpDir { get; }

    /// <summary>生产路径（`~/.aliasagent/…` 全套）。</summary>
    public static CoreHealthPaths FromShellPaths() => new(
        ShellPaths.ConfigDir,
        ShellPaths.IncidentsRoot,
        ShellPaths.CoreHeartbeatPath,
        ShellPaths.CoreVmUriPath,
        ShellPaths.LogPath,
        ShellPaths.SidecarLogPath,
        ShellPaths.CrashDumpDir);

    /// <summary>测试路径：全部落在给定的临时根目录下（`&lt;root&gt;` 就是 `.aliasagent` 的替身）。</summary>
    public static CoreHealthPaths ForConfigDir(string configDir) => new(
        configDir,
        Path.Combine(configDir, "logs", "incidents"),
        Path.Combine(configDir, "core.heartbeat"),
        Path.Combine(configDir, "core.vmuri"),
        Path.Combine(configDir, "logs", "desktop-shell.log"),
        Path.Combine(configDir, "logs", "sidecar.log"),
        Path.Combine(configDir, "crashes"));
}

/// <summary>一次假死的判定上下文（incident.json 的输入）。</summary>
public sealed class IncidentContext
{
    public required string Category { get; init; }
    public required int CorePid { get; init; }
    public string? NativePidSource { get; init; }
    public int? LauncherPid { get; init; }
    public required int CorePort { get; init; }
    public required int ConsecutivePingFailures { get; init; }
    public required int PingFailuresThreshold { get; init; }
    public required HeartbeatReading Heartbeat { get; init; }
    public required TimeSpan HeartbeatStaleAfter { get; init; }
    public required DateTime DetectedAt { get; init; }
    public required string JudgmentDetail { get; init; }
    public int PingIntervalMs { get; init; }
    public int PingTimeoutMs { get; init; }
    public int HeartbeatIntervalMs { get; init; }
}

/// <summary>证据阶梯每一级的结果（`incident.json` 里逐级可见）。</summary>
public sealed record IncidentStepResult(string Name, bool Ok, bool Skipped, string Detail, long Bytes);

/// <summary>一次事件的完整产物。</summary>
public sealed class IncidentEvidence
{
    public required string Directory { get; init; }
    public required IncidentStepResult VmService { get; init; }
    public required IncidentStepResult MiniDump { get; init; }
    public required IncidentStepResult Snapshot { get; init; }
    public required IReadOnlyList<string> Timeline { get; init; }
    public required string IncidentJsonPath { get; init; }
    public required string StacksPath { get; init; }
    public required string DumpPath { get; init; }
    public required string SnapshotPath { get; init; }

    /// <summary>「有栈或有 dump」——spec 要求的可归因下限（两种形态都算取证成功）。</summary>
    public bool HasStackOrDump => VmService.Ok || MiniDump.Ok;

    public string Describe() =>
        $"dir={Directory} vm={VmService.Ok}({VmService.Detail}) dump={MiniDump.Ok}({MiniDump.Detail}) " +
        $"snapshot={Snapshot.Ok}({Snapshot.Detail})";
}

/// <summary>
/// 证据阶梯与事件包（change `core-health-watchdog` D2 / 任务 8.3 / 8.4）。
///
/// 阶梯顺序（每一级独立于已失效的层）：
///   ① VM service 全 isolate 栈 → `stacks.txt`（不可得时把**原因**写进文件）；
///   ② MiniDumpWriteDump → `core.dmp`（只要进程句柄在，任何假死都能抓）；
///   ③ 壳侧快照 → `snapshot.txt`（netstat / 线程状态 / 日志尾部 / 心跳读数，无条件可得）；
///   ④ `incident.json`（类别、双信号读数、各级成败、时间线）最后写 —— 它必须能引用
///      前三级的结果。
///
/// 目录：`&lt;incidents&gt;/&lt;yyyyMMdd-HHmmss&gt;/`（时间戳命名，不掺随机串）。同一秒内
/// 第二次事件追加 `-2`、`-3`（仍是时间戳，不是随机名）。
/// 轮转：`core.health.incident_keep`，删最旧。
/// </summary>
public sealed class IncidentRecorder
{
    /// <summary>
    /// 日志尾部取多少行：200 行 ≈ 正常速率下最近几分钟的内容（心跳每 5 秒一行只占
    /// 5 分钟 60 行），足够覆盖「出事前那一下」。它是**内部采样长度**，不是用户可调阈值。
    /// </summary>
    public const int LogTailLines = 200;

    private readonly CoreHealthPaths _paths;
    private readonly CoreHealthConfig _config;
    private readonly Action<string> _log;
    private readonly VmServiceStackClient _vm;
    private readonly MiniDumpWriter _dump;

    public IncidentRecorder(
        CoreHealthPaths paths,
        CoreHealthConfig config,
        Action<string> log,
        VmServiceStackClient? vm = null,
        MiniDumpWriter? dump = null)
    {
        _paths = paths;
        _config = config;
        _log = log;
        _vm = vm ?? new VmServiceStackClient(config.PingTimeout, log);
        _dump = dump ?? new MiniDumpWriter(log);
    }

    /// <summary>采集一次完整事件包。**恢复动作之前**必须 await 完它。</summary>
    public async Task<IncidentEvidence> CaptureAsync(IncidentContext context, CancellationToken cancellationToken)
    {
        var directory = CreateIncidentDirectory(context.DetectedAt);
        var timeline = new List<string>
        {
            $"{DateTime.Now:HH:mm:ss.fff} 判定假死（{context.Category}）",
            $"{DateTime.Now:HH:mm:ss.fff} 事件包目录：{directory}",
        };
        var stacksPath = Path.Combine(directory, "stacks.txt");
        var dumpPath = Path.Combine(directory, "core.dmp");
        var snapshotPath = Path.Combine(directory, "snapshot.txt");

        // ① VM service 栈
        VmServiceStackResult vmResult;
        if (context.NativePidSource != null)
        {
            var reason = $"原生业务进程无 VM service，采集 MiniDump。目标来源 {context.NativePidSource}";
            try { File.WriteAllText(stacksPath, reason); }
            catch (Exception e) when (e is IOException or UnauthorizedAccessException)
            {
                reason += $"。无法写入跳过原因：{e.Message}";
                _log(reason);
            }
            vmResult = new VmServiceStackResult(false, true, stacksPath, 0, 0, reason);
        }
        else
        {
            vmResult = await _vm.CaptureAsync(
                _paths.VmUriPath, stacksPath, cancellationToken, _config.VmService).ConfigureAwait(false);
        }
        timeline.Add($"{DateTime.Now:HH:mm:ss.fff} 第 3 级（VM service 栈）：" +
                     $"{(vmResult.Ok ? "成功" : vmResult.Skipped ? "跳过" : "失败")} —— {vmResult.Detail}");

        // ② MiniDump：**即使第 3 级成功也照抓**（便宜且信息互补）。
        var dumpResult = _dump.Write(context.CorePid, dumpPath, MiniDumpWriter.ProductionDumpType);
        timeline.Add($"{DateTime.Now:HH:mm:ss.fff} 第 4 级（MiniDump）：" +
                     $"{(dumpResult.Ok ? "成功" : dumpResult.Skipped ? "跳过" : "失败")} —— {dumpResult.Detail}");

        // ③ 壳侧快照：无条件。
        var snapshot = WriteSnapshot(snapshotPath, context);
        timeline.Add($"{DateTime.Now:HH:mm:ss.fff} 第 5 级（壳侧快照）：" +
                     $"{(snapshot.Ok ? "成功" : "失败")} —— {snapshot.Detail}");

        var evidence = new IncidentEvidence
        {
            Directory = directory,
            VmService = new IncidentStepResult("vm_service_stack", vmResult.Ok, vmResult.Skipped,
                vmResult.Detail, vmResult.Ok ? new FileInfo(stacksPath).Length : 0),
            MiniDump = new IncidentStepResult("minidump", dumpResult.Ok, dumpResult.Skipped,
                dumpResult.Detail, dumpResult.Bytes),
            Snapshot = snapshot,
            Timeline = timeline,
            IncidentJsonPath = Path.Combine(directory, "incident.json"),
            StacksPath = stacksPath,
            DumpPath = dumpPath,
            SnapshotPath = snapshotPath,
        };

        WriteIncidentJson(evidence, context);
        timeline.Add($"{DateTime.Now:HH:mm:ss.fff} incident.json 已写：{evidence.IncidentJsonPath}");
        Rotate(_paths.IncidentsRoot, _config.IncidentKeep, _log);
        _log($"[shell] 事件包已完整落盘：{evidence.Describe()}");
        return evidence;
    }

    /// <summary>建事件包目录（时间戳命名；同秒冲突追加 -N）。</summary>
    public string CreateIncidentDirectory(DateTime timestamp)
    {
        Directory.CreateDirectory(_paths.IncidentsRoot);
        var stem = timestamp.ToString("yyyyMMdd-HHmmss", CultureInfo.InvariantCulture);
        var candidate = Path.Combine(_paths.IncidentsRoot, stem);
        var suffix = 2;
        while (Directory.Exists(candidate))
        {
            candidate = Path.Combine(_paths.IncidentsRoot, $"{stem}-{suffix}");
            suffix++;
        }

        Directory.CreateDirectory(candidate);
        return candidate;
    }

    public string WriteConnectionOutage(CoreConnectionOutage outage, int launcherPid,
        (int Pid, string Source)? nativeTarget = null)
    {
        var (corePid, pidSource) = nativeTarget ?? CorePidProbe.Resolve(_paths, launcherPid);
        var path = Path.Combine(CreateIncidentDirectory(outage.DetectedAt), "connection.json");
        var observation = outage.Observation;
        var metadata = new
        {
            firstFailureAt = outage.FirstFailureAt,
            detectedAt = outage.DetectedAt,
            port = outage.Port,
            corePid,
            pidSource,
            launcherPid,
            listeners = ObserveListeners(outage.Port),
            pingOutcome = observation.Ping.ToString(),
            failureCategory = outage.FailureCategory,
            consecutivePingFailures = observation.ConsecutivePingFailures,
            pingFailuresThreshold = _config.PingFailures,
            heartbeatExists = observation.Heartbeat.Exists,
            heartbeatAgeMs = observation.Heartbeat.Age?.TotalMilliseconds,
            heartbeatStaleAfterMs = _config.HeartbeatStaleAfter.TotalMilliseconds,
        };
        File.WriteAllText(path, JsonSerializer.Serialize(metadata, new JsonSerializerOptions { WriteIndented = true }));
        Rotate(_paths.IncidentsRoot, _config.IncidentKeep, _log);
        return path;
    }

    public static void WriteConnectionRecovery(string path, DateTime recoveredAt)
    {
        var metadata = System.Text.Json.Nodes.JsonNode.Parse(File.ReadAllText(path))!.AsObject();
        metadata["recoveredAt"] = recoveredAt;
        var temporaryPath = path + ".tmp";
        File.WriteAllText(temporaryPath, metadata.ToJsonString(new JsonSerializerOptions { WriteIndented = true }));
        File.Move(temporaryPath, path, overwrite: true);
    }

    private static object ObserveListeners(int port)
    {
        try
        {
            var endpoints = System.Net.NetworkInformation.IPGlobalProperties.GetIPGlobalProperties()
                .GetActiveTcpListeners()
                .Where(endpoint => endpoint.Port == port)
                .Select(endpoint => endpoint.ToString())
                .ToArray();
            return new { endpoints };
        }
        catch (Exception e)
        {
            return new { error = e.GetType().Name };
        }
    }

    /// <summary>壳侧快照（D2 第 5 级）：netstat、线程状态、两份日志尾部、心跳读数。</summary>
    public IncidentStepResult WriteSnapshot(string path, IncidentContext context)
    {
        var builder = new StringBuilder();
        builder.AppendLine("# 壳侧快照（change core-health-watchdog D2 第 5 级）");
        builder.AppendLine($"# 时间：{DateTime.Now:yyyy-MM-dd HH:mm:ss.fff}");
        builder.AppendLine($"# 核心：pid={context.CorePid} port={context.CorePort}");
        builder.AppendLine($"# 心跳读数：{context.Heartbeat.Detail}（停更阈值 {context.HeartbeatStaleAfter.TotalMilliseconds:F0}ms）");
        builder.AppendLine();

        builder.AppendLine("## 进程与线程");
        try
        {
            using var process = Process.GetProcessById(context.CorePid);
            builder.AppendLine($"进程存在：是（{process.ProcessName}）");
            builder.AppendLine($"总 CPU 时间：{process.TotalProcessorTime.TotalMilliseconds:F0}ms" +
                               "（假死特征：0 CPU）");
            builder.AppendLine($"工作集：{process.WorkingSet64} 字节");
            try
            {
                var threads = process.Threads;
                builder.AppendLine($"线程数：{threads.Count}");
                var index = 0;
                foreach (ProcessThread thread in threads)
                {
                    if (index++ >= 200) break; // 采样上限：只写前 200 个线程
                    var state = "未知";
                    try
                    {
                        state = thread.ThreadState.ToString();
                    }
                    catch
                    {
                        // 跨进程读线程状态可能失败：如实写未知。
                    }

                    var cpu = "?";
                    try
                    {
                        cpu = $"{thread.TotalProcessorTime.TotalMilliseconds:F0}ms";
                    }
                    catch
                    {
                        // 同上。
                    }

                    builder.AppendLine($"  thread {thread.Id} state={state} cpu={cpu} priority={thread.PriorityLevel}");
                }
            }
            catch (Exception e)
            {
                builder.AppendLine($"线程枚举失败：{e.GetType().Name}: {e.Message}");
            }
        }
        catch (Exception e)
        {
            builder.AppendLine($"取不到核心进程（已退出？）：{e.GetType().Name}: {e.Message}");
        }

        builder.AppendLine();
        builder.AppendLine($"## netstat（筛 core 端口 {context.CorePort} 与 pid {context.CorePid}）");
        builder.AppendLine(RunNetstat(context.CorePort, context.CorePid));

        builder.AppendLine("## 核心 URI 文件（不打印内容，避免把 token 复制到第二处）");
        builder.AppendLine(context.NativePidSource == null ? DescribeFile(_paths.VmUriPath)
            : $"原生目标 {context.NativePidSource}，未读取 VM 服务文件");

        builder.AppendLine();
        builder.AppendLine($"## 壳日志尾部（最后 {LogTailLines} 行）：{_paths.ShellLogPath}");
        builder.AppendLine(TailFile(_paths.ShellLogPath, LogTailLines));

        builder.AppendLine();
        builder.AppendLine($"## sidecar 日志尾部（最后 {LogTailLines} 行）：{_paths.SidecarLogPath}");
        builder.AppendLine(TailFile(_paths.SidecarLogPath, LogTailLines));

        builder.AppendLine();
        builder.AppendLine($"## C++ crash dump 目录：{_paths.CrashDumpDir}");
        builder.AppendLine(DescribeDirectory(_paths.CrashDumpDir));

        try
        {
            File.WriteAllText(path, builder.ToString());
            var bytes = new FileInfo(path).Length;
            return new IncidentStepResult("shell_snapshot", true, false, $"{bytes} 字节（netstat/线程/日志尾/心跳）", bytes);
        }
        catch (Exception e)
        {
            var detail = $"写 snapshot.txt 失败：{e.GetType().Name}: {e.Message}";
            _log($"[shell] {detail}");
            return new IncidentStepResult("shell_snapshot", false, false, detail, 0);
        }
    }

    private static string DescribeFile(string path)
    {
        try
        {
            var info = new FileInfo(path);
            return info.Exists ? $"存在，{info.Length} 字节，最后写入 {info.LastWriteTime:HH:mm:ss.fff}" : "不存在";
        }
        catch (Exception e)
        {
            return $"读取失败：{e.GetType().Name}: {e.Message}";
        }
    }

    private static string DescribeDirectory(string path)
    {
        try
        {
            if (!Directory.Exists(path)) return "目录不存在";
            var files = Directory.GetFiles(path);
            if (files.Length == 0) return "目录为空";
            var builder = new StringBuilder($"{files.Length} 个文件：");
            foreach (var file in files.OrderBy(f => f, StringComparer.Ordinal).Take(20))
            {
                builder.Append($" {Path.GetFileName(file)}({new FileInfo(file).Length}B)");
            }

            return builder.ToString();
        }
        catch (Exception e)
        {
            return $"读取失败：{e.GetType().Name}: {e.Message}";
        }
    }

    private static string RunNetstat(int port, int pid)
    {
        try
        {
            using var process = Process.Start(new ProcessStartInfo
            {
                FileName = "netstat.exe",
                Arguments = "-ano",
                RedirectStandardOutput = true,
                RedirectStandardError = true,
                UseShellExecute = false,
                CreateNoWindow = true,
            });
            if (process == null) return "netstat 起不来";
            var output = process.StandardOutput.ReadToEnd();
            process.WaitForExit(5000);
            var lines = output.Split('\n')
                .Where(line => line.Contains($":{port}", StringComparison.Ordinal) ||
                               line.TrimEnd().EndsWith($" {pid}", StringComparison.Ordinal))
                .ToArray();
            return lines.Length == 0
                ? $"（没有与端口 {port} / pid {pid} 相关的连接）"
                : string.Join("\n", lines);
        }
        catch (Exception e)
        {
            return $"netstat 执行失败：{e.GetType().Name}: {e.Message}";
        }
    }

    private static string TailFile(string path, int lines)
    {
        try
        {
            if (!File.Exists(path)) return "（文件不存在）";
            using var stream = new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.ReadWrite);
            using var reader = new StreamReader(stream);
            var all = new Queue<string>();
            while (reader.ReadLine() is { } line)
            {
                all.Enqueue(line);
                if (all.Count > lines) all.Dequeue();
            }

            return all.Count == 0 ? "（空文件）" : string.Join("\n", all);
        }
        catch (Exception e)
        {
            return $"（读取失败：{e.GetType().Name}: {e.Message}）";
        }
    }

    private void WriteIncidentJson(IncidentEvidence evidence, IncidentContext context)
    {
        var payload = new Dictionary<string, object?>
        {
            ["category"] = context.Category,
            ["detectedAt"] = context.DetectedAt.ToString("O", CultureInfo.InvariantCulture),
            ["writtenAt"] = DateTime.Now.ToString("O", CultureInfo.InvariantCulture),
            ["core"] = new Dictionary<string, object?>
            {
                ["pid"] = context.CorePid,
                ["launcherPid"] = context.LauncherPid,
                ["nativePidSource"] = context.NativePidSource,
                ["port"] = context.CorePort,
            },
            ["signals"] = new Dictionary<string, object?>
            {
                ["consecutivePingFailures"] = context.ConsecutivePingFailures,
                ["pingFailuresThreshold"] = context.PingFailuresThreshold,
                ["pingIntervalMs"] = context.PingIntervalMs,
                ["pingTimeoutMs"] = context.PingTimeoutMs,
                ["heartbeatExists"] = context.Heartbeat.Exists,
                ["heartbeatAgeMs"] = context.Heartbeat.Age?.TotalMilliseconds,
                ["heartbeatStaleAfterMs"] = context.HeartbeatStaleAfter.TotalMilliseconds,
                ["heartbeatIntervalMs"] = context.HeartbeatIntervalMs,
                ["heartbeatDetail"] = context.Heartbeat.Detail,
            },
            ["judgment"] = context.JudgmentDetail,
            ["steps"] = new Dictionary<string, object?>
            {
                [evidence.VmService.Name] = Step(evidence.VmService),
                [evidence.MiniDump.Name] = Step(evidence.MiniDump),
                [evidence.Snapshot.Name] = Step(evidence.Snapshot),
            },
            ["hasStackOrDump"] = evidence.HasStackOrDump,
            ["artifacts"] = new Dictionary<string, object?>
            {
                ["stacks"] = Path.GetFileName(evidence.StacksPath),
                ["dump"] = Path.GetFileName(evidence.DumpPath),
                ["snapshot"] = Path.GetFileName(evidence.SnapshotPath),
            },
            ["timeline"] = evidence.Timeline,
        };

        // 中文不转义：这个文件是**给人读的现场记录**（要求用户把事件包发给维护者），
        // `\u5047\u6B7B` 这种形式谁都看不懂。UnsafeRelaxedJsonEscaping 只影响本机文件的可读性。
        var json = JsonSerializer.Serialize(payload, new JsonSerializerOptions
        {
            WriteIndented = true,
            Encoder = JavaScriptEncoder.UnsafeRelaxedJsonEscaping,
        });
        File.WriteAllText(evidence.IncidentJsonPath, json);
    }

    private static Dictionary<string, object?> Step(IncidentStepResult step) => new()
    {
        ["ok"] = step.Ok,
        ["skipped"] = step.Skipped,
        ["detail"] = step.Detail,
        ["bytes"] = step.Bytes,
    };

    /// <summary>按 `incident_keep` 轮转：删最旧，数量回落到上限内。返回被删的目录。</summary>
    public static IReadOnlyList<string> Rotate(string incidentsRoot, int keep, Action<string>? log = null)
    {
        var deleted = new List<string>();
        if (!Directory.Exists(incidentsRoot)) return deleted;
        if (keep < 1) keep = 1;
        var directories = Directory.GetDirectories(incidentsRoot)
            .OrderBy(path => Path.GetFileName(path), StringComparer.Ordinal)
            .ToList();
        var excess = directories.Count - keep;
        for (var i = 0; i < excess; i++)
        {
            var path = directories[i];
            try
            {
                Directory.Delete(path, recursive: true);
                deleted.Add(path);
                log?.Invoke($"[shell] 事件包轮转：删除最旧 {path}（保留 {keep} 份）");
            }
            catch (Exception e)
            {
                log?.Invoke($"[shell] 事件包轮转：删除 {path} 失败（{e.GetType().Name}: {e.Message}）");
            }
        }

        return deleted;
    }
}
