using System.Globalization;
using System.Reflection;
using System.Security.Cryptography;
using System.Text.Json;

namespace AliasAgent.Desktop;

internal sealed class LaunchLayout
{
    internal const string ManifestName = "release-manifest.json";
    // Executable components shipped by the product, .NET and WebView2.
    private static readonly System.Text.RegularExpressions.Regex NativeComponent = new(
        @"^(?:(?:aliasagent(?:\.desktop|-core|-worker)?|createdump|rg)\.exe|(?:aliasagent\.desktop|webview2loader|sidecar|libcurl|zlib1|msvcp140|vcruntime140(?:_1)?|system(?:\..+)?|microsoft\..+|accessibility|windowsbase|netstandard|clretwrc|clrgc(?:exp)?|clrjit|coreclr|hostfxr|hostpolicy|mscordaccore(?:_amd64_amd64_[\d.]+)?|mscordbi|mscorlib|mscorrc|msquic)\.dll)$",
        System.Text.RegularExpressions.RegexOptions.IgnoreCase | System.Text.RegularExpressions.RegexOptions.CultureInvariant);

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
                entry.Split('/', '\\').Any(part => part.Length == 0 || part.EndsWith('.') || part.EndsWith(' ') || part.Contains(':')))
                throw new InvalidDataException($"非法发布路径：{entry}");
            var absolute = RuntimeProfile.Canonicalize(Path.Combine(directory, entry));
            if (!RuntimeProfile.Contains(directory, absolute))
                throw new InvalidDataException($"发布路径越界：{entry}");
            return absolute;
        }

        if (!root.TryGetProperty("nativeRust", out var nativeFlag) || nativeFlag.ValueKind != JsonValueKind.True)
            throw new InvalidDataException("发布清单的 nativeRust 必须为 true。");
        using var inventory = JsonDocument.Parse(typeof(LaunchLayout).Assembly.GetManifestResourceStream("windows_decoder.json")!);
        var decoder = inventory.RootElement.GetProperty("path").GetString()!;
        var expectedDecoder = inventory.RootElement.GetProperty("sha256").GetString();
        var files = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        var hashes = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase);
        foreach (var entry in root.GetProperty("files").EnumerateArray())
        {
            var relative = entry.GetProperty("path").GetString();
            var path = ResolveEntry(relative);
            if (Path.GetFileName(path).Equals("ffmpeg.exe", StringComparison.OrdinalIgnoreCase) && relative != decoder)
                throw new InvalidDataException($"解码器位置不正确：{relative}");
            for (string? component = path; component != directory && component != null; component = Path.GetDirectoryName(component))
                if (Path.Exists(component) && File.GetAttributes(component).HasFlag(FileAttributes.ReparsePoint))
                    throw new InvalidDataException($"发布目录包含链接：{component}");
            if (!files.Add(path) || !File.Exists(path))
                throw new InvalidDataException($"发布文件缺失或重复：{path}");
            using var stream = File.OpenRead(path);
            var hash = Convert.ToHexString(SHA256.HashData(stream));
            if (!hash.Equals(entry.GetProperty("sha256").GetString(), StringComparison.OrdinalIgnoreCase))
                throw new InvalidDataException($"发布文件校验失败：{path}");
            if (relative == decoder && !hash.Equals(expectedDecoder, StringComparison.OrdinalIgnoreCase))
                throw new InvalidDataException($"解码器来源校验失败：{decoder}");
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
        foreach (var field in root.EnumerateObject())
        {
            if (field.Name is not ("version" or "architecture" or "shell" or "cli" or "transport" or
                "nativeRust" or "worker" or "host" or "webRoot" or "files" or "reusedManifestSha256" or "sidecarOverrideSha256"))
                throw new InvalidDataException($"原生发布清单包含未知字段：{field.Name}");
        }
        var rustHost = RequiredFile(RequiredEntry("host", RustHostEntry));
        RequiredFile(ResolveEntry("core/vcruntime140.dll"));
        var worker = RequiredFile(RequiredEntry("worker", NativeWorkerEntry));
        if (hashes[worker] != hashes[rustHost])
            throw new InvalidDataException($"原生业务进程与宿主构建不一致：{worker}");
        RequiredFile(ResolveEntry("vcruntime140.dll"));
        if (File.ReadAllBytes(cli).AsSpan().IndexOf("aliasagent-native-cli/1"u8) < 0)
            throw new InvalidDataException($"缺少原生 CLI 标识：{cli}");
        RequiredFile(ResolveEntry(decoder));
        foreach (var file in Directory.EnumerateFileSystemEntries(directory, "*", new EnumerationOptions
                 { RecurseSubdirectories = true, AttributesToSkip = 0 }))
        {
            var attributes = File.GetAttributes(file);
            if (attributes.HasFlag(FileAttributes.ReparsePoint))
                throw new InvalidDataException($"发布目录包含链接：{file}");
            if (attributes.HasFlag(FileAttributes.Directory)) continue;
            var name = Path.GetFileName(file);
            if (name.Equals(ManifestName, StringComparison.OrdinalIgnoreCase) &&
                Path.GetDirectoryName(file) == directory) continue;
            if (!files.Contains(RuntimeProfile.Canonicalize(file)))
                throw new InvalidDataException($"发布目录包含未登记的文件：{file}");
            var extension = Path.GetExtension(name).ToLowerInvariant();
            if (extension is not ("" or ".txt" or ".md" or ".json" or ".xml" or ".html" or ".js" or
                ".css" or ".svg" or ".py" or ".dll" or ".exe" or ".png" or ".woff2" or ".map") &&
                !Path.GetRelativePath(directory, file).Replace('\\', '/').StartsWith("core/rust-licenses/", StringComparison.Ordinal))
                throw new InvalidDataException($"发布目录包含未知文件类型：{file}");
            if (extension is ".exe" or ".dll" && !NativeComponent.IsMatch(name)
                && Path.GetRelativePath(directory, file).Replace('\\', '/') != decoder)
                throw new InvalidDataException($"发布目录包含未知的本机组件：{file}");
        }
        var webRoot = RequiredEntry("webRoot", "web/dist");
        RequiredFile(RuntimeProfile.Canonicalize(Path.Combine(webRoot, "index.html")));
        var assets = Path.Combine(webRoot, "assets");
        if (!files.Any(path => RuntimeProfile.Contains(assets, path) &&
                               Path.GetExtension(path).Equals(".js", StringComparison.OrdinalIgnoreCase)))
            throw new InvalidDataException($"发布清单缺少 Web JavaScript：{assets}");
        foreach (var component in new[]
        {
            "AliasAgent.Desktop.dll", "AliasAgent.Desktop.runtimeconfig.json", "AliasAgent.Desktop.deps.json",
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

    // Mirror the Rust worker's source layout checks before binding a port.
    private void CheckSourceAssets(List<string> problems)
    {
        var native = Path.Combine(Root, "build", "dev-native");
        var pointer = Path.Combine(native, "current.txt");
        const string repair = "请在仓库根运行 powershell -NoProfile -File scripts/rebuild_sidecar.ps1（或 pwsh）。";
        try
        {
            var web = RuntimeProfile.Canonicalize(WebRoot);
            if (!RuntimeProfile.Contains(Root, web))
                problems.Add($"Web 客户端指向程序目录外的 {web}。请将构建文件放在 {WebRoot} 内。");
            var version = File.Exists(pointer) ? File.ReadAllText(pointer).Trim() : "";
            if (version.Length != 64 || !version.All(char.IsAsciiHexDigit))
            {
                problems.Add($"原生组件版本文件缺失或无效：{pointer}。{repair}");
                return;
            }
            var bundle = Path.Combine(native, version);
            foreach (var name in new[] { "sidecar.dll", "libcurl.dll", "zlib1.dll" })
            {
                var file = Path.Combine(bundle, name);
                if (!File.Exists(file) || !RuntimeProfile.Contains(bundle, RuntimeProfile.Canonicalize(file)))
                    problems.Add($"原生组件缺失或指向版本目录外：{file}。{repair}");
            }
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException)
        {
            problems.Add($"无法读取开发版启动文件：{e.Message}");
        }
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
            CheckSourceAssets(problems);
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
