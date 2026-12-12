using AliasAgent.Desktop;
using Xunit;
using Xunit.Abstractions;

namespace AliasAgent.Desktop.Tests;

/// <summary>
/// 由 Cargo 清单和 Web 包清单共同确定源码根目录。
/// </summary>
public class RepoRootLocatorTests
{
    private readonly ITestOutputHelper _output;

    public RepoRootLocatorTests(ITestOutputHelper output)
    {
        _output = output;
    }

    private static string NewTempDir(string prefix)
    {
        var dir = Path.Combine(Path.GetTempPath(), prefix + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(dir);
        return dir;
    }

    [Fact]
    public void FindsTheNearestDirectoryThatLooksLikeTheRepoRoot()
    {
        var root = NewTempDir("aliasagent_reporoot_hit_");
        Directory.CreateDirectory(Path.Combine(root, "web"));
        File.WriteAllText(Path.Combine(root, "web", "package.json"), "{}");
        Directory.CreateDirectory(Path.Combine(root, "rust", "core-host"));
        File.WriteAllText(Path.Combine(root, "rust", "core-host", "Cargo.toml"), "");
        var nested = Path.Combine(root, "shell", "exe", "bin");
        Directory.CreateDirectory(nested);

        var locator = new RepoRootLocator(() => nested);
        var found = locator.Locate();
        _output.WriteLine($"[REPOROOT] 起点={nested}");
        _output.WriteLine($"[REPOROOT] 命中={found}");
        Assert.Equal(root, found);
        Assert.True(RepoRootLocator.IsRepoRoot(found));
    }

    [Fact]
    public void MissingMarkersGivesAnAttributableError()
    {
        var dir = NewTempDir("aliasagent_reporoot_miss_");
        var locator = new RepoRootLocator(() => dir);
        var error = Assert.Throws<RepoRootNotFoundException>(() => locator.Locate());
        _output.WriteLine($"[REPOROOT] 不命中 ⇒ {error.Message}");
        Assert.Contains(dir, error.Message);
        Assert.Contains("web/package.json", error.Message);
        Assert.Contains("Cargo.toml", error.Message);
    }

    [Fact]
    public void DirectoryWithoutCargoManifestIsNotARepoRoot()
    {
        var root = NewTempDir("aliasagent_reporoot_nocargo_");
        Directory.CreateDirectory(Path.Combine(root, "web"));
        File.WriteAllText(Path.Combine(root, "web", "package.json"), "{}");
        Directory.CreateDirectory(Path.Combine(root, "rust", "core-host"));
        // 没有 rust/core-host/Cargo.toml —— 这是「看着像但不是」的夹具。
        var nested = Path.Combine(root, "child");
        Directory.CreateDirectory(nested);

        var locator = new RepoRootLocator(() => nested);
        var error = Assert.Throws<RepoRootNotFoundException>(() => locator.Locate());
        _output.WriteLine($"[REPOROOT] 缺 rust/core-host/Cargo.toml ⇒ {error.Message}");
        Assert.Contains(root, error.Message);
        Assert.False(RepoRootLocator.IsRepoRoot(root));
    }

    [Fact]
    public void FileNamedRustIsNotADirectoryAndCannotBeARepoRoot()
    {
        var root = NewTempDir("aliasagent_reporoot_filerust_");
        Directory.CreateDirectory(Path.Combine(root, "web"));
        File.WriteAllText(Path.Combine(root, "web", "package.json"), "{}");
        // `rust` 是**文件**而不是目录：同名文件不算。
        File.WriteAllText(Path.Combine(root, "rust"), "not a directory\n");

        _output.WriteLine($"[REPOROOT] rust 是文件：IsRepoRoot={RepoRootLocator.IsRepoRoot(root)}");
        Assert.False(RepoRootLocator.IsRepoRoot(root));

        var locator = new RepoRootLocator(() => root);
        Assert.Throws<RepoRootNotFoundException>(() => locator.Locate());
    }
}
