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
    private string? Runtime { get; init; }
    private string? Core { get; init; }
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

        var native = root.TryGetProperty("nativeRust", out var nativeFlag);
        if (native && nativeFlag.ValueKind != JsonValueKind.True)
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
        var rustHostPath = ResolveEntry(RustHostEntry);
        string? rustHost = null;
        if (root.TryGetProperty("transport", out var transport))
        {
            if (transport.ValueKind != JsonValueKind.String || transport.GetString() != "rust")
                throw new InvalidDataException("发布清单的 transport 应为 rust。");
            rustHost = RequiredFile(RequiredEntry("host", RustHostEntry));
            RequiredFile(ResolveEntry("core/vcruntime140.dll"));
        }
        else if (root.TryGetProperty("host", out _) || files.Contains(rustHostPath) ||
                 Path.Exists(rustHostPath))
        {
            throw new InvalidDataException("包含 Rust 宿主的发布目录必须声明 transport: rust。");
        }
        string? worker = null, runtime = null, core = null;
        if (native)
        {
            if (rustHost == null || root.TryGetProperty("core", out _) || root.TryGetProperty("runtime", out _) ||
                root.TryGetProperty("dartVersion", out _))
                throw new InvalidDataException("原生发布清单须声明 Rust 宿主，不能引用 Dart 运行时或内核。");
            worker = RequiredFile(RequiredEntry("worker", NativeWorkerEntry));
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
        }
        else
        {
            if (root.TryGetProperty("worker", out _) || Path.Exists(ResolveEntry(NativeWorkerEntry)))
                throw new InvalidDataException("原生业务进程须声明 nativeRust: true。");
            runtime = RequiredFile(RequiredEntry("runtime", "core/dartvm.exe"));
            core = RequiredFile(RequiredEntry("core", "core/alias_agent_core.dill"));
            RequiredFile(ResolveEntry("core/snapshots/dartdev_aot.dart.snapshot"));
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
            IsRelease = true, Root = directory, Runtime = runtime, Core = core,
            RustHost = rustHost, NativeWorker = worker, ReleaseWebRoot = webRoot,
        };
    }

    public CoreCommand BuildCommand(RuntimeProfile profile, int port, string launchId, bool enableVmService = false)
    {
        var environment = new Dictionary<string, string>
        {
            ["ALIASAGENT_PROFILE"] = profile.Name,
            ["ALIASAGENT_DATA_ROOT"] = profile.DataRoot,
            ["ALIASAGENT_LAUNCH_ID"] = launchId,
            ["ALIASAGENT_PROGRAM_ROOT"] = IsRelease ? Root : string.Empty,
        };
        CoreCommand BuildRustCommand(string host, string worker, string? kernel, bool waitForJobAssignment = false)
        {
            List<string> args = ["--worker", worker];
            if (kernel == null) args.Add("--worker-arg=--native-worker");
            else args.AddRange(["--worker-arg=--no-dds", $"--worker-arg={kernel}"]);
            args.AddRange(["--profile", profile.Name,
                "--port", port.ToString(CultureInfo.InvariantCulture), "--config", profile.ConfigPath,
                "--lock", profile.LockPath, "--web-root", WebRoot]);
            if (waitForJobAssignment) args.Add("--wait-for-shell");
            return new CoreCommand
            {
                FileName = host, ArgumentList = args, WorkingDirectory = Root,
                Port = port, Environment = environment, PreviewText = host + " " + string.Join(" ", args),
                WaitForJobAssignment = waitForJobAssignment,
            };
        }

        if (!IsRelease)
        {
            if (profile.Name == "test" && profile.RustTest is { } rust)
            {
                if (!File.Exists(Path.Combine(WebRoot, "index.html")))
                    throw new DesktopOptionException($"web 客户端构建产物不存在：{WebRoot}。");
                return BuildRustCommand(rust.Host, rust.Vm, rust.Kernel);
            }
            var dart = new DartExecutableResolver().Resolve();
            var preflight = new Preflight().Check(new PreflightInputs { RepoRoot = Root, Dart = dart });
            if (!preflight.Ok)
                throw new DesktopOptionException(string.Join("\n\n", preflight.Problems));
            return CoreCommandBuilder.Build(dart, Root, port, profile.ConfigPath, environment, profile.LockPath,
                enableVmService);
        }

        if (RustHost is { } host)
            return BuildRustCommand(host, NativeWorker ?? Runtime!, Core, waitForJobAssignment: true);

        var args = new List<string>();
        if (enableVmService) args.AddRange(["--enable-vm-service=0", "--no-dds"]);
        args.AddRange([Core!, "--port", port.ToString(CultureInfo.InvariantCulture), "--config", profile.ConfigPath,
            "--lock", profile.LockPath, "--web-root", WebRoot]);
        return new CoreCommand
        {
            FileName = Runtime!, ArgumentList = args, WorkingDirectory = Root, Port = port,
            Environment = environment, PreviewText = Runtime + " " + string.Join(" ", args),
        };
    }
}
