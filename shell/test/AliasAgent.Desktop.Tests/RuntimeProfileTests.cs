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
        var sourceCore = Directory.CreateDirectory(Path.Combine(_sandbox, "bin")).FullName;
        File.WriteAllText(Path.Combine(_sandbox, "pubspec.yaml"), "");
        File.WriteAllText(Path.Combine(sourceCore, "alias_agent_core.dart"), "");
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

    public void Dispose() => Directory.Delete(_sandbox, recursive: true);
}
