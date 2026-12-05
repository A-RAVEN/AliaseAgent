using System.ComponentModel;
using System.Runtime.InteropServices;
using System.Security.Cryptography;
using System.Text;
using Microsoft.Win32.SafeHandles;

namespace AliasAgent.Desktop;

internal sealed class RuntimeProfile : IDisposable
{
    public required string Name { get; init; }
    public required string DataRoot { get; init; }
    public required string DailyRoot { get; init; }
    public required string ConfigPath { get; init; }
    public string LockPath => Path.Combine(DataRoot, "core.lock");
    public int DefaultPort => Name == "daily" ? DesktopOptions.DefaultCorePort : DesktopOptions.DevCorePort;
    private bool OwnsDataRoot { get; init; }
    private bool _disposed;

    public string InstanceSuffix => Equal(DataRoot, DailyRoot)
        ? string.Empty
        : "." + Convert.ToHexString(SHA256.HashData(Encoding.UTF8.GetBytes(DataRoot.ToUpperInvariant())));

    public static RuntimeProfile Resolve(DesktopOptions options, LaunchLayout layout, string? home = null)
    {
        home ??= Environment.GetEnvironmentVariable("USERPROFILE") ??
                 Environment.GetFolderPath(Environment.SpecialFolder.UserProfile);
        var name = options.SelfTest ? "test" : options.Profile ?? (layout.IsRelease ? "daily" : "dev");
        if (options.SelfTest && (options.Profile is not (null or "test") || options.ConfigPath != null))
            throw new DesktopOptionException("--selftest 使用 test 环境及专用临时配置。");
        if (options.DataRoot != null && name != "test")
            throw new DesktopOptionException("--data-root 只用于 test 临时父目录。");

        var daily = Canonicalize(Path.Combine(home, ".aliasagent"));
        var dev = Canonicalize(Path.Combine(home, ".aliasagent-dev"));
        var ownsDataRoot = name == "test";
        var root = name == "daily" ? daily : dev;
        if (ownsDataRoot)
        {
            var parent = Canonicalize(options.DataRoot ?? Path.GetTempPath());
            foreach (var protectedRoot in new[] { daily, dev, layout.IsRelease ? layout.Root : null })
            {
                if (protectedRoot != null && (Contains(parent, protectedRoot) || Contains(protectedRoot, parent)))
                    throw new DesktopOptionException($"测试父目录 {parent} 与受保护目录 {protectedRoot} 重叠。");
            }
            root = Path.Combine(parent, "aliasagent-test-" + Guid.NewGuid().ToString("N"));
        }

        if (name != "daily" && (Contains(daily, root) || Contains(root, daily)))
            throw new DesktopOptionException($"数据目录 {root} 与日常目录 {daily} 重叠。");
        if (layout.IsRelease && (Contains(layout.Root, root) || Contains(root, layout.Root)))
            throw new DesktopOptionException($"数据目录 {root} 与发布目录 {layout.Root} 重叠。");

        var requestedConfig = options.ConfigPath ?? Path.Combine(root, "config.json");
        var config = Canonicalize(name == "daily" ? Path.GetFullPath(requestedConfig) : requestedConfig);
        if (name != "daily" && (!Contains(root, config) || Equal(root, config)))
            throw new DesktopOptionException($"配置文件 {config} 必须位于环境目录 {root} 内。");
        if (layout.IsRelease && Contains(layout.Root, config))
            throw new DesktopOptionException($"配置文件 {config} 位于发布目录 {layout.Root}。");

        var lockPath = Canonicalize(Path.Combine(root, "core.lock"));
        if (!Equal(lockPath, Path.Combine(root, "core.lock")))
            throw new DesktopOptionException($"核心锁指向其他路径：{lockPath}");

        if (name != "daily")
        {
            foreach (var relative in new[]
            {
                "logs", "logs/desktop-shell.log", "logs/incidents", "logs/sidecar.log",
                "crashes", "WebView2", "core.heartbeat", "core.vmuri",
            })
            {
                var state = Canonicalize(Path.Combine(root, relative));
                if (!Contains(root, state) || Equal(root, state))
                    throw new DesktopOptionException($"状态路径 {relative} 指向环境目录之外：{state}");
            }
        }

        if (ownsDataRoot) Directory.CreateDirectory(root);
        return new RuntimeProfile
        {
            Name = name, DataRoot = root, DailyRoot = daily, ConfigPath = config,
            OwnsDataRoot = ownsDataRoot,
        };
    }

    public static string NewLaunchId() => Convert.ToHexString(RandomNumberGenerator.GetBytes(24));

    public void Dispose()
    {
        if (!OwnsDataRoot || _disposed) return;
        _disposed = true;
        try
        {
            Directory.Delete(DataRoot, recursive: true);
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException)
        {
            Console.Error.WriteLine($"无法清理测试目录 {DataRoot}：{e.Message}");
        }
    }

    internal static bool Contains(string root, string path) =>
        Equal(root, path) || path.StartsWith(Path.EndsInDirectorySeparator(root)
            ? root : root + Path.DirectorySeparatorChar, StringComparison.OrdinalIgnoreCase);

    private static bool Equal(string first, string second) =>
        string.Equals(first, second, StringComparison.OrdinalIgnoreCase);

    internal static string Canonicalize(string path)
    {
        if (!Path.IsPathFullyQualified(path))
            throw new DesktopOptionException($"路径必须是绝对路径：{path}");
        var fullPath = Path.TrimEndingDirectorySeparator(Path.GetFullPath(path));
        return ResolveExistingAncestor(fullPath);
    }

    private static string ResolveExistingAncestor(string path)
    {
        const uint OpenExisting = 3;
        const uint BackupSemantics = 0x02000000;
        using var handle = CreateFile(path, 0, FileShare.ReadWrite | FileShare.Delete,
            IntPtr.Zero, OpenExisting, BackupSemantics, IntPtr.Zero);
        if (!handle.IsInvalid)
        {
            var buffer = new StringBuilder(32768);
            var size = GetFinalPathNameByHandle(handle, buffer, (uint)buffer.Capacity, 0);
            if (size == 0) throw new Win32Exception(Marshal.GetLastWin32Error(), path);
            if (size >= buffer.Capacity) throw new IOException($"路径过长：{path}");
            var resolved = buffer.ToString();
            return resolved.StartsWith(@"\\?\UNC\", StringComparison.OrdinalIgnoreCase)
                ? @"\\" + resolved[8..]
                : resolved.StartsWith(@"\\?\", StringComparison.Ordinal) ? resolved[4..] : resolved;
        }

        var error = Marshal.GetLastWin32Error();
        if (error is not (2 or 3) || Path.GetDirectoryName(path) is not { } parent)
            throw new Win32Exception(error, path);

        // Refuse dangling junctions/symlinks before treating a child as absent.
        try
        {
            if (File.GetAttributes(path).HasFlag(FileAttributes.ReparsePoint))
                throw new IOException($"无法解析重解析点：{path}");
        }
        catch (FileNotFoundException) { }
        catch (DirectoryNotFoundException) { }

        var name = Path.GetFileName(path);
        if (name != name.TrimEnd(' ', '.') || name.Contains(':'))
            throw new DesktopOptionException($"路径含有不明确的 Windows 名称：{path}");
        return Path.Combine(ResolveExistingAncestor(parent), name);
    }

    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    private static extern SafeFileHandle CreateFile(string fileName, uint access, FileShare sharing,
        IntPtr security, uint disposition, uint flags, IntPtr template);

    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    private static extern uint GetFinalPathNameByHandle(SafeFileHandle handle, StringBuilder path, uint size, uint flags);
}
