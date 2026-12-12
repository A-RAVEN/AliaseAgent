namespace AliasAgent.Desktop;

/// <summary>
/// 从可执行文件向上找同时包含 Rust 核心和 Web 客户端的仓库。
/// </summary>
public sealed class RepoRootLocator
{
    private readonly Func<string> _startDirectory;

    /// <param name="startDirectory">从哪个目录开始向上找（生产 = 可执行文件目录；测试注入临时树）。</param>
    public RepoRootLocator(Func<string> startDirectory)
    {
        _startDirectory = startDirectory ?? throw new ArgumentNullException(nameof(startDirectory));
    }

    /// <summary>从可执行文件所在目录开始找（双击启动的默认形态）。</summary>
    public RepoRootLocator()
        : this(() => AppContext.BaseDirectory)
    {
    }

    /// <summary>判定某个目录是否仓库根。</summary>
    public static bool IsRepoRoot(string path)
    {
        if (string.IsNullOrWhiteSpace(path)) return false;
        return File.Exists(Path.Combine(path, "rust", "core-host", "Cargo.toml")) &&
               File.Exists(Path.Combine(path, "web", "package.json"));
    }

    /// <summary>向上找仓库根。找不到抛 <see cref="RepoRootNotFoundException"/>（点名找过哪些目录）。</summary>
    public string Locate()
    {
        var start = _startDirectory();
        var searched = new List<string>();
        DirectoryInfo? dir;
        try
        {
            dir = new DirectoryInfo(start);
        }
        catch (Exception e)
        {
            throw new RepoRootNotFoundException(
                $"仓库根定位失败：起点 \"{start}\" 不是有效目录（{e.Message}）。" +
                "用 --repo-root 指定仓库根。", start, new[] { start });
        }

        while (dir != null)
        {
            searched.Add(dir.FullName);
            if (IsRepoRoot(dir.FullName)) return dir.FullName;
            dir = dir.Parent;
        }

        throw new RepoRootNotFoundException(
            $"找不到仓库根：从 \"{start}\" 向上都没有同时含 rust/core-host/Cargo.toml、web/package.json " +
            $"的目录。用 --repo-root 指定仓库根。已检查：{string.Join(" → ", searched)}",
            start,
            searched);
    }
}

/// <summary>仓库根定位失败（可归因：带起点与已检查的目录列表）。</summary>
public sealed class RepoRootNotFoundException : Exception
{
    public RepoRootNotFoundException(string message, string startDirectory, IReadOnlyList<string> searched)
        : base(message)
    {
        StartDirectory = startDirectory;
        Searched = searched;
    }

    public string StartDirectory { get; }

    public IReadOnlyList<string> Searched { get; }
}
