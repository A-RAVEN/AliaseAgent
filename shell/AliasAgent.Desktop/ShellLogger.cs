namespace AliasAgent.Desktop;

/// <summary>壳用到的固定路径（change `windows-desktop-shell` D7 / D4）。</summary>
public static class ShellPaths
{
    /// <summary>用户主目录（`%USERPROFILE%`）。</summary>
    public static string UserHome =>
        Environment.GetFolderPath(Environment.SpecialFolder.UserProfile);

    /// <summary>产品配置目录（`~/.aliasagent`，与 Flutter / 核心共用同一份）。</summary>
    internal static RuntimeProfile? CurrentProfile { get; set; }

    public static string ConfigDir => CurrentProfile?.DataRoot ?? Path.Combine(UserHome, ".aliasagent");

    /// <summary>配置文件路径（与 `CorePortResolver.DefaultConfigPath` 同源）。</summary>
    public static string ConfigPath => Path.Combine(ConfigDir, "config.json");

    /// <summary>壳日志路径（与 `sidecar.log` 同目录，产品既有约定）。</summary>
    public static string LogPath => Path.Combine(ConfigDir, "logs", "desktop-shell.log");

    // ------------------------------------------------------------------
    // 异常现场（change `core-health-watchdog` D8 / 任务 12.0）
    //
    // 这四条是**证据地图**的规范位置：既写进 `CLAUDE.md` 的「异常现场地图」，
    // 也写进 `Docs/user-guide/troubleshooting.md`，并由双向守卫测试对照
    // （文档写了代码没有 → 红；代码有而两份文档都没写 → 红）。
    // 新增/改名一个证据位置必须同时改：这里的常量 + 两份文档 + 守卫测试。
    // ------------------------------------------------------------------

    /// <summary>事件包根目录（`~/.aliasagent/logs/incidents/&lt;yyyyMMdd-HHmmss&gt;/`）。</summary>
    public static string IncidentsRoot => Path.Combine(ConfigDir, "logs", "incidents");

    /// <summary>C++ 侧车日志（sidecar 自己写；壳只读它的尾部做快照）。</summary>
    public static string SidecarLogPath => Path.Combine(ConfigDir, "logs", "sidecar.log");

    /// <summary>C++ minidump 目录（crash-diagnostics 既有；壳只读它的目录项做快照）。</summary>
    public static string CrashDumpDir => Path.Combine(ConfigDir, "crashes");

    /// <summary>
    /// 证据地图的**相对路径记号**（相对 `~/.aliasagent`，用 `/` 分隔）。
    ///
    /// 守卫测试拿它做双向核对：每个记号都必须出现在 `CLAUDE.md` 的异常现场地图与
    /// `troubleshooting.md` 的假死条目里；两份文档里出现的 `~/.aliasagent/…` 路径也
    /// 必须落在这些记号之内。它是从上面的常量**派生**的（不另写一份路径字符串）。
    /// </summary>
    public static IReadOnlyList<string> EvidenceRelativePaths { get; } = new[]
    {
        RelativeToConfigDir(IncidentsRoot) + "/",
        RelativeToConfigDir(LogPath),
        RelativeToConfigDir(SidecarLogPath),
        RelativeToConfigDir(CrashDumpDir) + "/",
    };

    /// <summary>
    /// 健康监控的**信号文件**（不是「证据地图」的一部分：它们是核心写给壳看的信号，
    /// 由 troubleshooting 的假死条目解释，但 `CLAUDE.md` 的地图不列它们）。
    ///
    /// 守卫测试对它们只做「文档 → 代码」单向核对（文档里写了就必须在代码里存在），
    /// 不做反向（避免要求两份文档都列内部信号文件）。
    /// </summary>
    public static IReadOnlyList<string> SignalRelativePaths { get; } = new[]
    {
        RelativeToConfigDir(CoreHeartbeatPath),
        RelativeToConfigDir(CoreVmUriPath),
    };

    /// <summary>核心心跳文件（核心写、壳读；`~/.aliasagent/core.heartbeat`）。</summary>
    public static string CoreHeartbeatPath => Path.Combine(ConfigDir, "core.heartbeat");

    /// <summary>VM service URI 文件（核心写、壳读；`~/.aliasagent/core.vmuri`）。</summary>
    public static string CoreVmUriPath => Path.Combine(ConfigDir, "core.vmuri");

    /// <summary>把绝对路径换成相对配置目录的记号（统一用 `/` 分隔）。</summary>
    public static string RelativeToConfigDir(string absolute) =>
        Path.GetRelativePath(ConfigDir, absolute).Replace('\\', '/');

    /// <summary>
    /// daily 沿用本机应用数据下的 WebView2 目录，dev/test 使用各自数据根。
    /// </summary>
    public static string WebView2UserDataFolder =>
        CurrentProfile is { Name: not "daily" } profile
            ? Path.Combine(profile.DataRoot, "WebView2")
            : Path.Combine(
        Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),
        "AliasAgent",
        "WebView2");
}

/// <summary>
/// 壳的日志落点（可注入：生产 = 文件，自检 = 临时目录，测试 = 内存）。
///
/// 事件按行写（解析到的仓库根/端口/配置、实际命令行、就绪探测结果、停机与退出码、
/// 崩溃原因、Job Object 关联结果）。首版不做日志轮转（已写进已知限制）。
/// </summary>
public sealed class ShellLogger : IDisposable
{
    private readonly object _gate = new();
    private readonly StreamWriter? _writer;
    private readonly bool _echoToConsole;
    private bool _disposed;

    public ShellLogger(string logPath, bool echoToConsole = false)
    {
        LogPath = logPath;
        _echoToConsole = echoToConsole;
        try
        {
            var directory = Path.GetDirectoryName(logPath);
            if (!string.IsNullOrEmpty(directory)) Directory.CreateDirectory(directory);
            _writer = new StreamWriter(new FileStream(
                logPath, FileMode.Append, FileAccess.Write, FileShare.ReadWrite))
            {
                AutoFlush = true,
            };
        }
        catch (Exception e)
        {
            // 日志写不了不该挡住壳启动：退回「只写控制台」并声明这件事。
            Console.Error.WriteLine($"无法打开壳日志 {logPath}：{e.Message}");
            _writer = null;
        }
    }

    public string LogPath { get; }

    public void Write(string line)
    {
        var text = $"{DateTime.Now:yyyy-MM-dd HH:mm:ss.fff} {line}";
        lock (_gate)
        {
            if (_disposed) return;
            try
            {
                _writer?.WriteLine(text);
            }
            catch
            {
                // 写失败不抛：日志不是产品路径的一部分。
            }

            if (_echoToConsole) Console.Out.WriteLine(text);
        }
    }

    public void Dispose()
    {
        lock (_gate)
        {
            if (_disposed) return;
            _disposed = true;
            try
            {
                _writer?.Dispose();
            }
            catch
            {
                // 已关闭。
            }
        }
    }
}
