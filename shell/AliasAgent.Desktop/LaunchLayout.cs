using System.Globalization;
using System.Reflection;
using System.Security.Cryptography;
using System.Text.Json;

namespace AliasAgent.Desktop;

internal sealed class LaunchLayout
{
    internal const string ManifestName = "release-manifest.json";
    private const string RustHostEntry = "core/aliasagent-core.exe";
    private const string NativeWorkerEntry = "core/aliasagent-worker.exe";
    private static readonly bool IsReleaseBuild = typeof(LaunchLayout).Assembly
        .GetCustomAttributes<AssemblyMetadataAttribute>()
        .Any(attribute => attribute.Key == "AliasAgentReleaseLayout" && attribute.Value == "true");

    public required string Root { get; init; }
    public required bool IsRelease { get; init; }
    private string? RustHost { get; init; }
    private string? NativeWorker { get; init; }
    private string? ReleaseWebRoot { get; init; }
    public string WebRoot => ReleaseWebRoot ?? Path.Combine(Root, "web", "dist");

    public static LaunchLayout Resolve(DesktopOptions options, string? executableDirectory = null)
    {
        var directory = RuntimeProfile.Canonicalize(executableDirectory ?? AppContext.BaseDirectory);
        var manifest = Path.Combine(directory, ManifestName);
        if (IsReleaseBuild || File.Exists(manifest) || Directory.Exists(manifest))
        {
            if (options.RepoRoot != null)
                throw new DesktopOptionException("发布版不支持 --repo-root。");
            try
            {
                return ReadRelease(directory, manifest);
            }
            catch (Exception e) when (e is not DesktopOptionException)
            {
                throw new DesktopOptionException($"发布目录预检失败：{manifest}。请重新解压完整版本。{e.Message}");
            }
        }

        var root = RuntimeProfile.Canonicalize(options.RepoRoot ?? new RepoRootLocator(() => directory).Locate());
        if (!RepoRootLocator.IsRepoRoot(root))
            throw new DesktopOptionException($"找不到有效仓库根：{root}。请用 --repo-root 指定仓库的绝对路径。");
        return new LaunchLayout { Root = root, IsRelease = false };
    }

    private static LaunchLayout ReadRelease(string directory, string manifest)
    {
        using var document = JsonDocument.Parse(File.ReadAllBytes(manifest));
        var root = document.RootElement;
        if (root.GetProperty("architecture").GetString() != "win-x64" ||
            string.IsNullOrWhiteSpace(root.GetProperty("version").GetString()))
            throw new InvalidDataException("发布版本或体系结构无效。");

        string ResolveEntry(string? entry)
        {
            if (string.IsNullOrWhiteSpace(entry) || Path.IsPathRooted(entry) ||
                entry.Split('/', '\\').Any(part => part is "" or "." or ".." || part.Contains(':')))
                throw new InvalidDataException($"非法发布路径：{entry}");
            var absolute = RuntimeProfile.Canonicalize(Path.Combine(directory, entry));
            if (!RuntimeProfile.Contains(directory, absolute))
                throw new InvalidDataException($"发布路径越界：{entry}");
            return absolute;
        }

        if (!root.TryGetProperty("nativeRust", out var nativeFlag) || nativeFlag.ValueKind != JsonValueKind.True)
            throw new InvalidDataException("发布清单的 nativeRust 必须为 true。");
        var files = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        var hashes = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase);
        foreach (var entry in root.GetProperty("files").EnumerateArray())
        {
            var path = ResolveEntry(entry.GetProperty("path").GetString());
            if (!files.Add(path) || !File.Exists(path))
                throw new InvalidDataException($"发布文件缺失或重复：{path}");
            using var stream = File.OpenRead(path);
            var hash = Convert.ToHexString(SHA256.HashData(stream));
            if (!hash.Equals(entry.GetProperty("sha256").GetString(), StringComparison.OrdinalIgnoreCase))
                throw new InvalidDataException($"发布文件校验失败：{path}");
            hashes.Add(path, hash);
        }

        string RequiredFile(string path)
        {
            if (!files.Contains(path))
                throw new InvalidDataException($"发布清单缺少必需文件：{path}");
            return path;
        }

        string RequiredEntry(string key, string expected)
        {
            var entry = root.TryGetProperty(key, out var value) ? value.GetString() : null;
            if (entry != expected)
                throw new InvalidDataException($"发布清单的 {key} 应为 {expected}，实际为 {entry}。");
            return ResolveEntry(entry);
        }

        RequiredFile(RequiredEntry("shell", "AliasAgent.Desktop.exe"));
        var cli = RequiredFile(RequiredEntry("cli", "aliasagent.exe"));
        if (!root.TryGetProperty("transport", out var transport) || transport.GetString() != "rust")
            throw new InvalidDataException("发布清单的 transport 应为 rust。");
        if (root.TryGetProperty("core", out _) || root.TryGetProperty("runtime", out _) ||
            root.TryGetProperty("dartVersion", out _))
            throw new InvalidDataException("原生发布清单不能引用旧运行时或内核。");
        var rustHost = RequiredFile(RequiredEntry("host", RustHostEntry));
        RequiredFile(ResolveEntry("core/vcruntime140.dll"));
        var worker = RequiredFile(RequiredEntry("worker", NativeWorkerEntry));
        if (hashes[worker] != hashes[rustHost])
            throw new InvalidDataException($"原生业务进程与宿主构建不一致：{worker}");
        RequiredFile(ResolveEntry("vcruntime140.dll"));
        if (File.ReadAllBytes(cli).AsSpan().IndexOf("aliasagent-native-cli/1"u8) < 0)
            throw new InvalidDataException($"缺少原生 CLI 标识：{cli}");
        foreach (var file in Directory.EnumerateFiles(directory, "*", new EnumerationOptions
                 { RecurseSubdirectories = true, AttributesToSkip = FileAttributes.ReparsePoint }))
        {
            var name = Path.GetFileName(file);
            if (name.ToLowerInvariant() is "dart.exe" or "dartvm.exe" or "dartaotruntime.exe" or
                "dart.dll" or "dartvm.dll" or "dartaotruntime.dll" ||
                Path.GetExtension(name).ToLowerInvariant() is ".dart" or ".dill" or ".snapshot" or ".aot")
                throw new InvalidDataException($"原生目录包含 Dart 产物：{file}");
        }
        var webRoot = RequiredEntry("webRoot", "web/dist");
        RequiredFile(RuntimeProfile.Canonicalize(Path.Combine(webRoot, "index.html")));
        var assets = Path.Combine(webRoot, "assets");
        if (!files.Any(path => RuntimeProfile.Contains(assets, path) &&
                               Path.GetExtension(path).Equals(".js", StringComparison.OrdinalIgnoreCase)))
            throw new InvalidDataException($"发布清单缺少 Web JavaScript：{assets}");
        foreach (var component in new[]
        {
            "WebView2Loader.dll",
            "native/sidecar.dll", "native/libcurl.dll", "native/zlib1.dll", "native/msvcp140.dll",
            "native/vcruntime140.dll", "native/vcruntime140_1.dll", "tools/rg.exe",
            "scripts/fetch_worker.py", "scripts/browser_worker.py", "scripts/requirements.txt",
        })
            RequiredFile(ResolveEntry(component));
        return new LaunchLayout
        {
            IsRelease = true, Root = directory,
            RustHost = rustHost, NativeWorker = worker, ReleaseWebRoot = webRoot,
        };
    }

    public CoreCommand BuildCommand(RuntimeProfile profile, int port, string launchId)
    {
        var host = RustHost ?? Path.Combine(Root, "rust", "core-host", "target", "debug", "aliasagent-core.exe");
        if (!IsRelease)
        {
            var problems = new List<string>();
            if (!File.Exists(host))
                problems.Add($"缺少 Rust 核心：{host}。请运行 cargo build --locked --manifest-path rust/core-host/Cargo.toml");
            if (!File.Exists(Path.Combine(WebRoot, "index.html")))
                problems.Add($"缺少 Web 客户端：{WebRoot}。请在 web 目录运行 npm ci 和 npm run build");
            if (problems.Count > 0)
                throw new DesktopOptionException(string.Join(Environment.NewLine, problems));
        }

        // A source build uses one executable for both roles. The release manifest
        // pins the worker copy to exactly the same hash as its host.
        List<string> args = [
            "--worker", NativeWorker ?? host, "--worker-arg=--native-worker",
            "--profile", profile.Name, "--port", port.ToString(CultureInfo.InvariantCulture),
            "--config", profile.ConfigPath, "--lock", profile.LockPath, "--web-root", WebRoot,
            "--wait-for-shell",
        ];
        return new CoreCommand
        {
            FileName = host, ArgumentList = args, WorkingDirectory = Root, Port = port,
            Environment = new Dictionary<string, string>
            {
                ["ALIASAGENT_PROFILE"] = profile.Name,
                ["ALIASAGENT_DATA_ROOT"] = profile.DataRoot,
                ["ALIASAGENT_LAUNCH_ID"] = launchId,
                ["ALIASAGENT_PROGRAM_ROOT"] = Root,
            },
            PreviewText = host + " " + string.Join(" ", args),
            WaitForJobAssignment = true,
        };
    }
}
