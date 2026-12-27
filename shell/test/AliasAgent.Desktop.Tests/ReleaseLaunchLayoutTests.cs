using System.Security.Cryptography;
using System.Text.Json;
using Xunit;

namespace AliasAgent.Desktop.Tests;

public sealed class ReleaseLaunchLayoutTests : IDisposable
{
    private const string HostEntry = "core/aliasagent-core.exe";
    private const string WorkerEntry = "core/aliasagent-worker.exe";
    private readonly string _sandbox = Directory.CreateTempSubdirectory("aliasagent-release-").FullName;
    private string ProgramRoot => Path.Combine(_sandbox, "发布 目录");

    [Theory]
    [InlineData("rust", null, HostEntry, null)]
    [InlineData("rust", HostEntry, null, null)]
    [InlineData("rust", HostEntry, HostEntry, "remove")]
    [InlineData("rust", HostEntry, HostEntry, "tamper")]
    [InlineData("rust", "../aliasagent-core.exe", HostEntry, null)]
    [InlineData("unsupported", HostEntry, HostEntry, null)]
    [InlineData(null, HostEntry, null, null)]
    [InlineData(null, null, HostEntry, null)]
    [InlineData(null, null, null, "unlisted")]
    public void MalformedRustReleaseFailsPreflight(string? transport, string? hostEntry, string? listedHost, string? damage)
    {
        WriteRelease(transport, hostEntry, listedHost);
        var host = Path.Combine(ProgramRoot, "core", "aliasagent-core.exe");
        if (damage == "remove") File.Delete(host);
        if (damage is "tamper" or "unlisted") File.WriteAllText(host, "changed");

        var error = Assert.Throws<DesktopOptionException>(() => LaunchLayout.Resolve(DesktopOptions.Parse([]), ProgramRoot));
        Assert.Contains(LaunchLayout.ManifestName, error.Message);
    }

    [Theory]
    [InlineData("daily", false)]
    [InlineData("daily", true)]
    [InlineData("dev", false)]
    [InlineData("dev", true)]
    [InlineData("test", false)]
    public void NativeWorkerUsesThePackagedExecutableAndIdentity(string expectedProfile, bool customConfig)
    {
        WriteRelease("rust", HostEntry, HostEntry);
        var home = Path.Combine(_sandbox, "测试 用户");
        List<string> args = [];
        if (expectedProfile != "daily") args.AddRange(["--profile", expectedProfile]);
        if (expectedProfile == "test") args.AddRange(["--data-root", Path.Combine(_sandbox, "隔离 测试")]);
        var config = Path.Combine(home, expectedProfile == "dev" ? ".aliasagent-dev" : "自定义", "测试 配置.json");
        if (customConfig) args.AddRange(["--config", config]);
        var options = DesktopOptions.Parse(args.ToArray());
        var layout = LaunchLayout.Resolve(options, ProgramRoot);
        using var profile = RuntimeProfile.Resolve(options, layout, home);
        var command = layout.BuildCommand(profile, 43219, "native-launch-id");
        Assert.True(command.NativeWorker);
        Assert.True(command.WaitForJobAssignment);
        Assert.Equal(ProgramRoot, command.WorkingDirectory);
        Assert.Equal(43219, command.Port);
        Assert.Equal("aliasagent-worker", ShutdownTimeoutEvidence.WorkerName(command));
        Assert.Equal(Path.Combine(ProgramRoot, "core", "aliasagent-core.exe"), command.FileName);
        Assert.Equal(new[]
        {
            "--worker", Path.Combine(ProgramRoot, "core", "aliasagent-worker.exe"),
            "--worker-arg=--native-worker", "--profile", expectedProfile, "--port", "43219",
            "--config", customConfig ? config : Path.Combine(profile.DataRoot, "config.json"),
            "--lock", Path.Combine(profile.DataRoot, "core.lock"),
            "--web-root", Path.Combine(ProgramRoot, "web", "dist"), "--wait-for-shell",
        }, command.ArgumentList);
        Assert.NotNull(command.Environment);
        Assert.Equal(expectedProfile, command.Environment["ALIASAGENT_PROFILE"]);
        Assert.Equal(profile.DataRoot, command.Environment["ALIASAGENT_DATA_ROOT"]);
        Assert.Equal(ProgramRoot, command.Environment["ALIASAGENT_PROGRAM_ROOT"]);
        Assert.Equal("native-launch-id", command.LaunchId);
    }

    [Theory]
    [InlineData("worker-missing")]
    [InlineData("missing-sidecar")]
    [InlineData("missing-web")]
    [InlineData("outside-web")]
    [InlineData("missing-native-flag")]
    [InlineData("legacy-layout")]
    [InlineData("wrong-build")]
    [InlineData("legacy-cli")]
    [InlineData("runtime")]
    [InlineData("unlisted-kernel")]
    [InlineData("unknown-engine")]
    [InlineData("listed-engine")]
    public void MixedOrIncompleteNativeReleaseFailsBeforeStartup(string damage)
    {
        WriteRelease("rust", HostEntry, HostEntry, damage: damage);
        if (damage == "worker-missing") File.Delete(Path.Combine(ProgramRoot, WorkerEntry));
        if (damage == "unlisted-kernel") File.WriteAllText(Path.Combine(ProgramRoot, "core", "old.dill"), "old");
        var error = Assert.Throws<DesktopOptionException>(() => LaunchLayout.Resolve(DesktopOptions.Parse([]), ProgramRoot));
        Assert.Contains(LaunchLayout.ManifestName, error.Message);
    }

    private static string Repository([System.Runtime.CompilerServices.CallerFilePath] string source = "") =>
        Path.GetFullPath(Path.Combine(Path.GetDirectoryName(source)!, "../../.."));

    [Theory]
    [InlineData(null, "", "Verified release")]
    [InlineData("no-decoder", "缺少必需文件", "missing from manifest")]
    [InlineData("moved", "解码器位置", "Misplaced decoder")]
    [InlineData("extra", "解码器位置", "Misplaced decoder")]
    [InlineData("replacement", "解码器来源", "Unexpected decoder digest")]
    [InlineData("unknown", "未知的本机组件", "Unexpected release artifact")]
    public async Task RebuiltInventoryMustPassBothChecks(string? damage, string shellReason, string scriptReason)
    {
        WriteRelease("rust", HostEntry, HostEntry, damage);
        var name = damage == "unknown" ? "extra-tool.exe" : "ffmpeg.exe";
        if (damage == null)
            Assert.True(LaunchLayout.Resolve(DesktopOptions.Parse([]), ProgramRoot).IsRelease);
        else
        {
            var error = Assert.Throws<DesktopOptionException>(() => LaunchLayout.Resolve(DesktopOptions.Parse([]), ProgramRoot));
            Assert.Contains(shellReason, error.Message);
            Assert.Contains(name, error.Message);
        }
        var psExe = (Environment.GetEnvironmentVariable("PATH") ?? "")
            .Split(Path.PathSeparator, StringSplitOptions.RemoveEmptyEntries)
            .Select(dir => Path.Combine(dir, "pwsh.exe"))
            .FirstOrDefault(File.Exists) ?? "powershell.exe";
        var start = new System.Diagnostics.ProcessStartInfo(psExe)
        {
            UseShellExecute = false, RedirectStandardOutput = true, RedirectStandardError = true,
            ArgumentList = { "-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-File", Path.Combine(Repository(), "scripts/test_windows_release.ps1"),
                "-ProgramRoot", ProgramRoot }
        };
        using var check = System.Diagnostics.Process.Start(start)!;
        var stderr = check.StandardError.ReadToEndAsync();
        var output = check.StandardOutput.ReadToEnd() + (await stderr);
        check.WaitForExit();
        Assert.Contains(scriptReason, output);
        Assert.Equal(damage == null, check.ExitCode == 0);
        if (damage != null) Assert.Contains(name, output);
        if (damage == null && Environment.GetEnvironmentVariable("ALIASAGENT_CHECK_RELEASE_DIRECTORY") is { } candidate)
            Assert.True(LaunchLayout.Resolve(DesktopOptions.Parse([]), candidate).IsRelease);
    }

    private void WriteRelease(string? transport, string? hostEntry, string? listedHost,
        string? damage = null)
    {
        var manifest = new Dictionary<string, object>
        {
            ["architecture"] = "win-x64", ["version"] = "1.2.3", ["shell"] = "AliasAgent.Desktop.exe",
            ["cli"] = "aliasagent.exe", ["webRoot"] = "web/dist",
        };
        if (damage == "unknown-engine") manifest["engineVersion"] = "unknown";
        if (transport != null) manifest["transport"] = transport;
        if (hostEntry != null) manifest["host"] = hostEntry;
        var files = new List<string>
        {
            "AliasAgent.Desktop.exe", "aliasagent.exe", "AliasAgent.Desktop.dll",
            "AliasAgent.Desktop.runtimeconfig.json", "AliasAgent.Desktop.deps.json",
            "web/dist/index.html", "web/dist/assets/main.js", "WebView2Loader.dll",
            "native/sidecar.dll", "native/libcurl.dll", "native/zlib1.dll", "native/msvcp140.dll",
            "native/vcruntime140.dll", "native/vcruntime140_1.dll", "tools/rg.exe",
            "scripts/fetch_worker.py", "scripts/browser_worker.py", "scripts/requirements.txt",
        };
        if (damage is not ("no-decoder" or "moved")) files.Add("tools/ffmpeg.exe");
        if (damage is "moved" or "extra") files.Add("bin/ffmpeg.exe");
        if (damage == "unknown") files.Add("tools/extra-tool.exe");
        if (damage == "listed-engine") files.Add("core/old-runtime.exe");
        if (damage == "missing-sidecar") files.Remove("native/sidecar.dll");
        if (damage == "missing-web") files.Remove("web/dist/index.html");
        if (damage == "outside-web") manifest["webRoot"] = "../web/dist";
        if (transport == "rust") files.Add("core/vcruntime140.dll");
        if (listedHost != null) files.Add(listedHost);
        if (damage != "missing-native-flag") manifest["nativeRust"] = true;
        if (damage == "runtime") manifest["runtime"] = "legacy.exe";
        if (damage == "legacy-layout") manifest["core"] = "legacy.dill";
        manifest["worker"] = WorkerEntry;
        files.AddRange([WorkerEntry, "vcruntime140.dll"]);
        manifest["files"] = files.Select(path =>
        {
            var absolute = Path.Combine(ProgramRoot, path);
            Directory.CreateDirectory(Path.GetDirectoryName(absolute)!);
            if (path.EndsWith("/ffmpeg.exe") && damage != "replacement")
            {
                File.Copy(Path.Combine(Repository(), "tools/ffmpeg.exe"), absolute);
                using var stream = File.OpenRead(absolute);
                return new { path, sha256 = Convert.ToHexString(SHA256.HashData(stream)) };
            }
            var bytes = System.Text.Encoding.UTF8.GetBytes(path switch
            {
                WorkerEntry when damage != "wrong-build" => HostEntry,
                "aliasagent.exe" when damage != "legacy-cli" => "aliasagent-native-cli/1",
                _ => path,
            });
            File.WriteAllBytes(absolute, bytes);
            return new { path, sha256 = Convert.ToHexString(SHA256.HashData(bytes)) };
        }).ToArray();
        File.WriteAllText(Path.Combine(ProgramRoot, LaunchLayout.ManifestName), JsonSerializer.Serialize(manifest));
    }

    public void Dispose() => Directory.Delete(_sandbox, recursive: true);
}
