using System.Diagnostics;
using AliasAgent.Desktop;
using Xunit;

namespace AliasAgent.Desktop.Tests;

public sealed class RuntimeProfileTests : IDisposable
{
    private readonly string _sandbox = Directory.CreateTempSubdirectory("aliasagent-shell-").FullName;

    [Fact]
    public void SourceAndReleaseUseSeparateDefaultsAndPreserveDailyConfig()
    {
        var home = Directory.CreateDirectory(Path.Combine(_sandbox, "user")).FullName;
        var daily = Directory.CreateDirectory(Path.Combine(home, ".aliasagent")).FullName;
        File.WriteAllText(Path.Combine(daily, "config.json"), "legacy");

        using var release = RuntimeProfile.Resolve(DesktopOptions.Parse([]), Layout(release: true), home);
        using var source = RuntimeProfile.Resolve(DesktopOptions.Parse([]), Layout(), home);
        using var compatible = RuntimeProfile.Resolve(DesktopOptions.Parse(["--profile", "daily"]), Layout(), home);

        Assert.Equal("daily", release.Name);
        Assert.Equal("legacy", File.ReadAllText(release.ConfigPath));
        Assert.Equal(release.DataRoot, compatible.DataRoot);
        Assert.Empty(release.InstanceSuffix);
        Assert.Empty(compatible.InstanceSuffix);
        Assert.Equal("dev", source.Name);
        Assert.Equal(Path.Combine(home, ".aliasagent-dev"), source.DataRoot);
        Assert.False(File.Exists(source.ConfigPath));
        Assert.NotEqual(release.LockPath, source.LockPath);
        Assert.NotEqual(release.DefaultPort, source.DefaultPort);
    }

    [Theory]
    [InlineData(false)]
    [InlineData(true)]
    public void RejectsNestedProgramDataBeforeStateCreation(bool release)
    {
        var layout = Layout(release);
        var nested = Path.Combine(layout.Root, "build", "review", "devHome");
        var args = DesktopOptions.Parse(["--profile", "dev", "--exit-stdin"]);
        var error = Assert.Throws<DesktopOptionException>(() => RuntimeProfile.Resolve(args, layout, nested));
        Assert.Contains("重叠", error.Message);
        Assert.False(Directory.Exists(nested));
        var test = DesktopOptions.Parse(["--profile", "test", "--data-root", nested]);
        Assert.Throws<DesktopOptionException>(() => RuntimeProfile.Resolve(test, layout, Path.Combine(_sandbox, "user")));
        using var safe = RuntimeProfile.Resolve(args, layout, Path.Combine(_sandbox, "qa"));
        Assert.Equal("dev", safe.Name);
    }

    [Fact]
    public void TestRootsCoexistAndCleanupOwnDataOnly()
    {
        var home = Directory.CreateDirectory(Path.Combine(_sandbox, "user")).FullName;
        var parent = Directory.CreateDirectory(Path.Combine(_sandbox, "test-parent")).FullName;
        var callerFile = Path.Combine(parent, "caller-owned.txt");
        File.WriteAllText(callerFile, "keep");
        var options = DesktopOptions.Parse(["--profile", "test", "--data-root", parent]);
        using var first = RuntimeProfile.Resolve(options, Layout(), home);
        using var second = RuntimeProfile.Resolve(options, Layout(), home);

        File.WriteAllText(first.ConfigPath, "first");
        File.WriteAllText(second.ConfigPath, "second");
        using var firstShell = OpenInstance(first);
        using var secondShell = OpenInstance(second);
        using var firstAgain = OpenInstance(first);
        Assert.True(firstShell.IsFirst);
        Assert.True(secondShell.IsFirst);
        Assert.False(firstAgain.IsFirst);
        firstAgain.NotifyExistingInstance();
        Assert.True(firstShell.WaitForOpenRequest(TimeSpan.FromSeconds(1)));
        Assert.False(secondShell.WaitForOpenRequest(TimeSpan.Zero));

        first.Dispose();
        Assert.False(Directory.Exists(first.DataRoot));
        Assert.Equal("second", File.ReadAllText(second.ConfigPath));
        Assert.Equal("keep", File.ReadAllText(callerFile));
    }

    [Fact]
    public void ExplicitRustTestLaunchUsesMarkedRootAndFixedPortWithoutStartingProcesses()
    {
        var home = Directory.CreateDirectory(Path.Combine(_sandbox, "isolated home")).FullName;
        var parent = Directory.CreateDirectory(Path.Combine(_sandbox, "test parent")).FullName;
        var root = Directory.CreateDirectory(Path.Combine(parent, "aliasagent-test-evidence")).FullName;
        var layout = new LaunchLayout { Root = Path.Combine(_sandbox, "source checkout"), IsRelease = false };
        var webRoot = Directory.CreateDirectory(layout.WebRoot).FullName;
        File.WriteAllText(Path.Combine(webRoot, "index.html"), "fixture");
        var host = Path.Combine(layout.Root, "rust", "core-host", "target", "debug", "aliasagent-core.exe");
        Directory.CreateDirectory(Path.GetDirectoryName(host)!);
        File.WriteAllText(host, "fixture");
        var native = Path.Combine(layout.Root, "build", "dev-native");
        var version = new string('a', 64);
        var bundle = Directory.CreateDirectory(Path.Combine(native, version)).FullName;
        File.WriteAllText(Path.Combine(native, "current.txt"), version);
        foreach (var dll in new[] { "sidecar.dll", "libcurl.dll", "zlib1.dll" })
            File.WriteAllText(Path.Combine(bundle, dll), "fixture");
        string? Read(string key) => key == "ALIASAGENT_TEST_RUST_ROOT" ? root : null;
        var options = DesktopOptions.Parse(["--profile", "test", "--data-root", parent, "--port", "55224"]);
        Assert.Throws<DesktopOptionException>(() => RuntimeProfile.Resolve(options, layout, home, Read));
        File.WriteAllText(Path.Combine(root, RuntimeProfile.RustRootMarker), RuntimeProfile.RustRootVersion);
        Assert.Throws<DesktopOptionException>(() => RuntimeProfile.Resolve(
            DesktopOptions.Parse(["--profile", "test"]), layout, home, Read));
        using var profile = RuntimeProfile.Resolve(options, layout, home, Read);
        using var reopened = RuntimeProfile.Resolve(options, layout, home, Read);
        Assert.Equal(root, profile.DataRoot);
        Assert.Equal(profile.InstanceSuffix, reopened.InstanceSuffix);
        var command = layout.BuildCommand(profile, options.CliPort!.Value, "test-launch-id");
        Assert.Equal(host, command.FileName);
        Assert.True(command.WaitForJobAssignment);
        Assert.Equal(layout.Root, command.Environment!["ALIASAGENT_PROGRAM_ROOT"]);
        Assert.Equal(55224, command.Port);
        Assert.Equal(new[] { "--worker", host, "--worker-arg=--native-worker",
            "--profile", "test", "--port", "55224", "--config", profile.ConfigPath,
            "--lock", profile.LockPath, "--web-root", webRoot, "--wait-for-shell" }, command.ArgumentList);
        Assert.Equal(root, command.Environment!["ALIASAGENT_DATA_ROOT"]);
        Assert.Equal("test", command.Environment["ALIASAGENT_PROFILE"]);
        Assert.Equal("test-launch-id", command.LaunchId);
        Assert.Equal(command.ArgumentList,
            layout.BuildCommand(profile, 55224, "other-launch-id").ArgumentList);

        using var sourceDev = RuntimeProfile.Resolve(DesktopOptions.Parse([]), layout, home, Read);
        using var sourceDaily = RuntimeProfile.Resolve(DesktopOptions.Parse(["--profile", "daily"]), layout, home, Read);
        using var packaged = RuntimeProfile.Resolve(options, Layout(release: true), home, Read);
        using var defaultTest = RuntimeProfile.Resolve(options, layout, home, _ => null);
        Assert.NotEqual(root, sourceDev.DataRoot);
        Assert.NotEqual(root, sourceDaily.DataRoot);
        Assert.NotEqual(root, packaged.DataRoot);
        Assert.NotEqual(root, defaultTest.DataRoot);
        reopened.Dispose();
        profile.Dispose();
        Assert.True(Directory.Exists(root));
    }

    [Fact]
    public void MissingDevArtifactsAreNamedBeforeLaunch()
    {
        var layout = Layout();
        using var profile = RuntimeProfile.Resolve(DesktopOptions.Parse([]), layout, _sandbox);
        var error = Assert.Throws<DesktopOptionException>(() => layout.BuildCommand(profile, 43219, "test"));
        Assert.Contains("aliasagent-core.exe", error.Message);
        Assert.Contains("cargo build", error.Message);
        Assert.Contains(layout.WebRoot, error.Message);
        Assert.Contains("npm run build", error.Message);
        Assert.Contains("current.txt", error.Message);
        Assert.Contains("rebuild_sidecar.ps1", error.Message);
    }

    [Fact]
    public void SourceRejectsBrokenNativeSelectionBeforeStartingCore()
    {
        var layout = Layout();
        using var profile = RuntimeProfile.Resolve(DesktopOptions.Parse([]), layout, _sandbox);
        var native = Directory.CreateDirectory(Path.Combine(layout.Root, "build", "dev-native")).FullName;
        var pointer = Path.Combine(native, "current.txt");
        File.WriteAllText(pointer, "../native");
        Assert.Contains(pointer, Assert.Throws<DesktopOptionException>(
            () => layout.BuildCommand(profile, 43219, "test")).Message);
        File.WriteAllText(pointer, new string('a', 64));
        var error = Assert.Throws<DesktopOptionException>(() => layout.BuildCommand(profile, 43219, "test"));
        Assert.Contains("sidecar.dll", error.Message);
        Assert.Contains("libcurl.dll", error.Message);
        Assert.Contains("zlib1.dll", error.Message);
    }

    [Fact]
    public void InvalidProfileAndPathAliasesFailBeforeCreatingData()
    {
        Assert.Throws<DesktopOptionException>(() => DesktopOptions.Parse(["--profile", "staging"]));
        var home = Directory.CreateDirectory(Path.Combine(_sandbox, "user")).FullName;
        var daily = Directory.CreateDirectory(Path.Combine(home, ".aliasagent")).FullName;
        var legacyConfig = Path.Combine(daily, "config.json");
        File.WriteAllText(legacyConfig, "legacy");

        Assert.Throws<DesktopOptionException>(() => RuntimeProfile.Resolve(
            DesktopOptions.Parse(["--profile", "test", "--data-root", "relative"]), Layout(), home));
        Assert.Throws<DesktopOptionException>(() => RuntimeProfile.Resolve(
            DesktopOptions.Parse(["--profile", "dev", "--config", Path.Combine(home, ".", ".ALIASAGENT", "config.json")]),
            Layout(), home));

        var junction = Path.Combine(home, ".aliasagent-dev");
        CreateJunction(junction, daily);

        try
        {
            Assert.Equal(RuntimeProfile.Canonicalize(daily), RuntimeProfile.Canonicalize(junction));
            Assert.Throws<DesktopOptionException>(() => RuntimeProfile.Resolve(DesktopOptions.Parse([]), Layout(), home));
            Assert.Throws<DesktopOptionException>(() => RuntimeProfile.Resolve(
                DesktopOptions.Parse(["--profile", "test", "--data-root", junction]), Layout(), home));
            Assert.Equal(new[] { legacyConfig }, Directory.GetFiles(daily));
        }
        finally
        {
            Directory.Delete(junction);
        }
    }

    [Theory]
    [InlineData("logs")]
    [InlineData("WebView2")]
    public void DiagnosticDirectoriesCannotResolveOutsideTheProfile(string relativePath)
    {
        var home = Directory.CreateDirectory(Path.Combine(_sandbox, "user")).FullName;
        var daily = Directory.CreateDirectory(Path.Combine(home, ".aliasagent")).FullName;
        var dev = Directory.CreateDirectory(Path.Combine(home, ".aliasagent-dev")).FullName;
        var marker = Path.Combine(daily, "sentinel.txt");
        File.WriteAllText(marker, "daily");
        var junction = Path.Combine(dev, relativePath);
        CreateJunction(junction, daily);

        try
        {
            var error = Assert.Throws<DesktopOptionException>(() =>
                RuntimeProfile.Resolve(DesktopOptions.Parse([]), Layout(), home));
            Assert.Contains(relativePath, error.Message);
            Assert.Equal(new[] { marker }, Directory.GetFiles(daily));
            Assert.Equal("daily", File.ReadAllText(marker));
        }
        finally
        {
            Directory.Delete(junction);
        }
    }

    private static void CreateJunction(string junction, string target)
    {
        using var mklink = Process.Start(new ProcessStartInfo("cmd.exe", $"/D /C mklink /J \"{junction}\" \"{target}\"")
        {
            UseShellExecute = false,
            CreateNoWindow = true,
            RedirectStandardOutput = true,
        })!;
        Assert.True(mklink.WaitForExit(5000), "mklink did not exit.");
        Assert.True(mklink.ExitCode == 0, mklink.StandardOutput.ReadToEnd());
    }

    [Fact]
    public void BrokenReleaseManifestDoesNotFallBackToRepository()
    {
        var sourceCore = Directory.CreateDirectory(Path.Combine(_sandbox, "rust", "core-host")).FullName;
        var web = Directory.CreateDirectory(Path.Combine(_sandbox, "web")).FullName;
        File.WriteAllText(Path.Combine(web, "package.json"), "{}");
        File.WriteAllText(Path.Combine(sourceCore, "Cargo.toml"), "");
        var release = Layout(release: true);
        Directory.CreateDirectory(release.Root);
        Assert.False(LaunchLayout.Resolve(DesktopOptions.Parse([]), release.Root).IsRelease);
        File.WriteAllText(Path.Combine(release.Root, LaunchLayout.ManifestName), "{");
        var error = Assert.Throws<DesktopOptionException>(() =>
            LaunchLayout.Resolve(DesktopOptions.Parse([]), release.Root));
        Assert.Contains(LaunchLayout.ManifestName, error.Message);
    }

    private LaunchLayout Layout(bool release = false) => new()
    {
        IsRelease = release,
        Root = Path.Combine(_sandbox, release ? "release" : "source"),
    };

    private static SingleInstance OpenInstance(RuntimeProfile profile) => new(
        _ => { }, new NoOpActivator(),
        SingleInstance.DefaultMutexName + profile.InstanceSuffix,
        SingleInstance.DefaultEventName + profile.InstanceSuffix,
        SingleInstance.DefaultStateName + profile.InstanceSuffix);

    private sealed class NoOpActivator : IWindowActivator
    {
        public bool AllowSetForegroundWindow(int pid) => true;
    }

    [Fact]
    public void TestRootCleanupWaitsForProfileLock()
    {
        var parent = Directory.CreateDirectory(Path.Combine(_sandbox, "ephemeral")).FullName;
        using var profile = RuntimeProfile.Resolve(
            DesktopOptions.Parse(["--profile", "test", "--data-root", parent]),
            Layout(), _sandbox, _ => null);
        var folder = Directory.CreateDirectory(Path.Combine(profile.DataRoot, "WebView2"));
        using var file = File.Open(Path.Combine(folder.FullName, "lockfile"),
            FileMode.CreateNew, FileAccess.Write, FileShare.None);
        var release = new Thread(() => { Thread.Sleep(130); file.Dispose(); });
        release.Start();
        profile.Dispose();
        release.Join();
        Assert.False(Directory.Exists(profile.DataRoot));
    }

    public void Dispose() => Directory.Delete(_sandbox, recursive: true);
}
