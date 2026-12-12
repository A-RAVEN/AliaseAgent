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
    [InlineData(null, "daily", true)]
    [InlineData(null, "daily", false)]
    [InlineData("dev", "dev", true)]
    [InlineData("test", "test", true)]
    public void ReleaseRustCommandUsesSameIdentityAndLiteralPaths(
        string? requestedProfile, string expectedProfile, bool enableVmService)
    {
        WriteRelease("rust", HostEntry, HostEntry);
        var options = DesktopOptions.Parse(requestedProfile switch
        {
            null => [],
            "test" => ["--profile", "test", "--data-root", Path.Combine(_sandbox, "测试 数据")],
            _ => ["--profile", requestedProfile],
        });
        var layout = LaunchLayout.Resolve(options, ProgramRoot);
        using var profile = RuntimeProfile.Resolve(options, layout, Path.Combine(_sandbox, "测试 用户"));
        var command = layout.BuildCommand(profile, 43219, "candidate-launch-id", enableVmService);

        Assert.Equal(Path.Combine(ProgramRoot, "core", "aliasagent-core.exe"), command.FileName);
        Assert.Equal(ProgramRoot, command.WorkingDirectory);
        Assert.Equal(43219, command.Port);
        Assert.True(command.WaitForJobAssignment);
        Assert.Equal(new[]
        {
            "--worker", Path.Combine(ProgramRoot, "core", "dartvm.exe"),
            "--worker-arg=--no-dds",
            "--worker-arg=" + Path.Combine(ProgramRoot, "core", "alias_agent_core.dill"),
            "--profile", expectedProfile, "--port", "43219", "--config", profile.ConfigPath,
            "--lock", profile.LockPath, "--web-root", Path.Combine(ProgramRoot, "web", "dist"),
            "--wait-for-shell",
        }, command.ArgumentList);
        Assert.NotNull(command.Environment);
        Assert.Equal(expectedProfile, command.Environment["ALIASAGENT_PROFILE"]);
        Assert.Equal(profile.DataRoot, command.Environment["ALIASAGENT_DATA_ROOT"]);
        Assert.Equal("candidate-launch-id", command.Environment["ALIASAGENT_LAUNCH_ID"]);
        Assert.Equal(ProgramRoot, command.Environment["ALIASAGENT_PROGRAM_ROOT"]);
    }

    [Fact]
    public void LegacyManifestRetainsDirectDartCommand()
    {
        WriteRelease(null, null, null);
        var options = DesktopOptions.Parse([]);
        var layout = LaunchLayout.Resolve(options, ProgramRoot);
        using var profile = RuntimeProfile.Resolve(options, layout, Path.Combine(_sandbox, "测试 用户"));
        var command = layout.BuildCommand(profile, 43219, "legacy-launch-id", enableVmService: true);

        Assert.Equal(Path.Combine(ProgramRoot, "core", "dartvm.exe"), command.FileName);
        Assert.NotNull(command.ArgumentList);
        Assert.Equal(new[] { "--enable-vm-service=0", "--no-dds", Path.Combine(ProgramRoot, "core", "alias_agent_core.dill") },
            command.ArgumentList.Take(3));
        Assert.False(command.WaitForJobAssignment);
    }

    [Theory]
    [InlineData("rust", null, HostEntry, null)]
    [InlineData("rust", HostEntry, null, null)]
    [InlineData("rust", HostEntry, HostEntry, "remove")]
    [InlineData("rust", HostEntry, HostEntry, "tamper")]
    [InlineData("rust", "../aliasagent-core.exe", HostEntry, null)]
    [InlineData("dart", HostEntry, HostEntry, null)]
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
    public void NativeWorkerUsesThePackagedExecutableAndNoVmArguments(string expectedProfile, bool customConfig)
    {
        WriteRelease("rust", HostEntry, HostEntry, native: true);
        var home = Path.Combine(_sandbox, "测试 用户");
        List<string> args = [];
        if (expectedProfile != "daily") args.AddRange(["--profile", expectedProfile]);
        if (expectedProfile == "test") args.AddRange(["--data-root", Path.Combine(_sandbox, "隔离 测试")]);
        var config = Path.Combine(home, expectedProfile == "dev" ? ".aliasagent-dev" : "自定义", "测试 配置.json");
        if (customConfig) args.AddRange(["--config", config]);
        var options = DesktopOptions.Parse(args.ToArray());
        var layout = LaunchLayout.Resolve(options, ProgramRoot);
        using var profile = RuntimeProfile.Resolve(options, layout, home);
        var command = layout.BuildCommand(profile, 43219, "native-launch-id", enableVmService: true);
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
    [InlineData("wrong-build")]
    [InlineData("legacy-cli")]
    [InlineData("runtime")]
    [InlineData("unlisted-kernel")]
    public void MixedOrIncompleteNativeReleaseFailsBeforeStartup(string damage)
    {
        WriteRelease("rust", HostEntry, HostEntry, native: true, damage: damage);
        if (damage == "worker-missing") File.Delete(Path.Combine(ProgramRoot, WorkerEntry));
        if (damage == "unlisted-kernel") File.WriteAllText(Path.Combine(ProgramRoot, "core", "old.dill"), "old");
        var error = Assert.Throws<DesktopOptionException>(() => LaunchLayout.Resolve(DesktopOptions.Parse([]), ProgramRoot));
        Assert.Contains(LaunchLayout.ManifestName, error.Message);
    }

    private void WriteRelease(string? transport, string? hostEntry, string? listedHost,
        bool native = false, string? damage = null)
    {
        var manifest = new Dictionary<string, object>
        {
            ["architecture"] = "win-x64", ["version"] = "1.2.3", ["shell"] = "AliasAgent.Desktop.exe",
            ["cli"] = "aliasagent.exe", ["runtime"] = "core/dartvm.exe",
            ["core"] = "core/alias_agent_core.dill", ["webRoot"] = "web/dist",
        };
        if (transport != null) manifest["transport"] = transport;
        if (hostEntry != null) manifest["host"] = hostEntry;
        var files = new List<string>
        {
            "AliasAgent.Desktop.exe", "aliasagent.exe", "core/dartvm.exe", "core/alias_agent_core.dill",
            "web/dist/index.html", "web/dist/assets/main.js", "WebView2Loader.dll", "core/snapshots/dartdev_aot.dart.snapshot",
            "native/sidecar.dll", "native/libcurl.dll", "native/zlib1.dll", "native/msvcp140.dll",
            "native/vcruntime140.dll", "native/vcruntime140_1.dll", "tools/rg.exe",
            "scripts/fetch_worker.py", "scripts/browser_worker.py", "scripts/requirements.txt",
        };
        if (transport == "rust") files.Add("core/vcruntime140.dll");
        if (listedHost != null) files.Add(listedHost);
        if (native)
        {
            manifest["nativeRust"] = true;
            manifest["worker"] = WorkerEntry;
            if (damage != "runtime") manifest.Remove("runtime");
            manifest.Remove("core");
            files.RemoveAll(path => path == "core/dartvm.exe" || path.EndsWith(".dill") || path.EndsWith(".snapshot"));
            files.AddRange([WorkerEntry, "vcruntime140.dll"]);
        }
        manifest["files"] = files.Select(path =>
        {
            var absolute = Path.Combine(ProgramRoot, path);
            Directory.CreateDirectory(Path.GetDirectoryName(absolute)!);
            var bytes = System.Text.Encoding.UTF8.GetBytes(path switch
            {
                WorkerEntry when damage != "wrong-build" => HostEntry,
                "aliasagent.exe" when native && damage != "legacy-cli" => "aliasagent-native-cli/1",
                _ => path,
            });
            File.WriteAllBytes(absolute, bytes);
            return new { path, sha256 = Convert.ToHexString(SHA256.HashData(bytes)) };
        }).ToArray();
        File.WriteAllText(Path.Combine(ProgramRoot, LaunchLayout.ManifestName), JsonSerializer.Serialize(manifest));
    }

    public void Dispose() => Directory.Delete(_sandbox, recursive: true);
}
