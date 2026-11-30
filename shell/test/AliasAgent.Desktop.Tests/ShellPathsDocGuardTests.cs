using System.Text.RegularExpressions;
using AliasAgent.Desktop;
using Xunit;
using Xunit.Abstractions;

namespace AliasAgent.Desktop.Tests;

/// <summary>
/// 任务 12.0（壳侧）：现场路径**常量化**与「文档 ↔ 代码常量」双向一致。
///
/// 这一条验的是**真正的常量值**（不是源码里的字符串）：`ShellPaths` 的每个证据位置都
/// 必须落在 `~/.aliasagent/` 下，并且
///   (a) 代码定义的每个证据位置都写进了 `CLAUDE.md` 的异常现场地图与 `troubleshooting.md`；
///   (b) 两份文档里写到的每个 `~/.aliasagent/…` 路径都能在代码常量里找到。
///
/// 为什么值得一条会失败的守卫：用户 2026-11-29 的原话是「只要我说有异常时你应该立刻知道
/// 去哪里找问题」—— 文档与常量一旦漂移，助手就会去翻一个不存在的目录。
/// </summary>
public class ShellPathsDocGuardTests
{
    private readonly ITestOutputHelper _output;

    public ShellPathsDocGuardTests(ITestOutputHelper output)
    {
        _output = output;
    }

    private static string RepoRoot() => new RepoRootLocator().Locate();

    private static string ReadRepoFile(string relative)
    {
        var path = Path.Combine(RepoRoot(), relative.Replace('/', Path.DirectorySeparatorChar));
        Assert.True(File.Exists(path), $"仓库里找不到 {relative}（路径：{path}）");
        return File.ReadAllText(path);
    }

    /// <summary>从文档里抽出所有 `~/.aliasagent/...` 与 `%USERPROFILE%\.aliasagent\...` 路径。</summary>
    private static HashSet<string> DocumentedPaths(string markdown)
    {
        var set = new HashSet<string>(StringComparer.Ordinal);
        var patterns = new[]
        {
            new Regex(@"~[/\\]\.aliasagent[/\\]([^\s`\)\]]+)"),
            new Regex(@"%USERPROFILE%[/\\]\.aliasagent[/\\]([^\s`\)\]]+)"),
        };
        foreach (var pattern in patterns)
        {
            foreach (Match match in pattern.Matches(markdown))
            {
                var rest = match.Groups[1].Value;
                rest = Regex.Replace(rest, "<[^>]*>", string.Empty);
                rest = Regex.Replace(rest, @"[，。；、,;:）)】\]`]+$", string.Empty);
                rest = rest.TrimStart('/', '\\').Replace('\\', '/');
                rest = Regex.Replace(rest, "/+$", string.Empty);
                var kept = new List<string>();
                foreach (var segment in rest.Split('/'))
                {
                    if (segment.Length == 0) continue;
                    if (!Regex.IsMatch(segment, @"^[A-Za-z0-9_.\-*<>]+$")) break;
                    kept.Add(segment);
                }

                if (kept.Count > 0) set.Add(string.Join('/', kept));
            }
        }

        return set;
    }

    [Fact]
    public void EvidencePathsAreConstantsUnderTheConfigDirectory()
    {
        var configDir = ShellPaths.ConfigDir;
        _output.WriteLine($"[12.0] 配置目录：{configDir}");
        foreach (var token in ShellPaths.EvidenceRelativePaths)
        {
            _output.WriteLine($"[12.0] 证据位置记号：{token}");
        }

        Assert.Equal(
            new[] { "logs/incidents/", "logs/desktop-shell.log", "logs/sidecar.log", "crashes/" },
            ShellPaths.EvidenceRelativePaths.ToArray());
        Assert.Equal(new[] { "core.heartbeat", "core.vmuri" }, ShellPaths.SignalRelativePaths.ToArray());

        // 每个证据位置都必须真的落在配置目录下（不是散落的第二份路径）。
        foreach (var (token, path) in new[]
                 {
                     ("logs/incidents/", ShellPaths.IncidentsRoot),
                     ("logs/desktop-shell.log", ShellPaths.LogPath),
                     ("logs/sidecar.log", ShellPaths.SidecarLogPath),
                     ("crashes/", ShellPaths.CrashDumpDir),
                     ("core.heartbeat", ShellPaths.CoreHeartbeatPath),
                     ("core.vmuri", ShellPaths.CoreVmUriPath),
                 })
        {
            _output.WriteLine($"[12.0] {token} ⇒ {path}");
            Assert.StartsWith(ShellPaths.ConfigDir, path, StringComparison.OrdinalIgnoreCase);
            Assert.Equal(token.TrimEnd('/'), ShellPaths.RelativeToConfigDir(path).TrimEnd('/'));
        }

        // 事件包目录是 `<ConfigDir>/logs/incidents`（不是别处、也不是第二个根）。
        Assert.Equal(Path.Combine(ShellPaths.ConfigDir, "logs", "incidents"), ShellPaths.IncidentsRoot);
    }

    [Fact]
    public void EveryCodeEvidencePathIsWrittenInBothDocuments()
    {
        var claude = ReadRepoFile("CLAUDE.md");
        var troubleshooting = ReadRepoFile("Docs/user-guide/troubleshooting.md");
        foreach (var token in ShellPaths.EvidenceRelativePaths)
        {
            var normalised = token.TrimEnd('/');
            var inClaude = claude.Contains(normalised, StringComparison.Ordinal);
            var inTroubleshooting = troubleshooting.Contains(normalised, StringComparison.Ordinal);
            _output.WriteLine($"[12.0] {normalised}: CLAUDE.md={inClaude} troubleshooting={inTroubleshooting}");
            Assert.True(inClaude,
                $"代码定义了证据位置 {normalised}，但 CLAUDE.md 的「异常现场地图」没写它");
            Assert.True(inTroubleshooting,
                $"代码定义了证据位置 {normalised}，但 troubleshooting 的假死条目没写它");
        }

        // 信号文件（核心写给壳看的）至少要写进 troubleshooting（CLAUDE.md 的地图不列它们）。
        foreach (var token in ShellPaths.SignalRelativePaths)
        {
            _output.WriteLine($"[12.0] 信号文件 {token}: troubleshooting=" +
                              $"{troubleshooting.Contains(token, StringComparison.Ordinal)}");
            Assert.Contains(token, troubleshooting, StringComparison.Ordinal);
        }
    }

    [Fact]
    public void EveryPathWrittenInTheDocumentsExistsAsAConstant()
    {
        var known = new HashSet<string>(ShellPaths.EvidenceRelativePaths.Select(t => t.TrimEnd('/')),
            StringComparer.Ordinal);
        foreach (var token in ShellPaths.SignalRelativePaths) known.Add(token);
        // 配置文件同样是壳的路径常量（不在证据地图里，但文档正文会写到）。
        known.Add(ShellPaths.RelativeToConfigDir(ShellPaths.ConfigPath));

        var unknown = new List<string>();
        foreach (var (name, text) in new[]
                 {
                     ("CLAUDE.md", ReadRepoFile("CLAUDE.md")),
                     ("troubleshooting.md", ReadRepoFile("Docs/user-guide/troubleshooting.md")),
                 })
        {
            var documented = DocumentedPaths(text);
            _output.WriteLine($"[12.0] {name} 里的路径：{string.Join(", ", documented.OrderBy(x => x, StringComparer.Ordinal))}");
            foreach (var path in documented)
            {
                var matched = known.Any(token =>
                    path == token || path.StartsWith(token + "/", StringComparison.Ordinal));
                if (!matched) unknown.Add($"{name}: {path}");
            }
        }

        _output.WriteLine($"[12.0] 文档里写了、代码里没有的路径：{string.Join(" | ", unknown)}");
        Assert.Empty(unknown);
    }

    [Fact]
    public void IncidentDirectoryAndJsonNamesMatchTheDocumentedShape()
    {
        // incident.json / snapshot.txt / stacks.txt / core.dmp 是用户文档承诺的文件名；
        // 从实现里直接读出它们（不是手抄）。
        var source = ReadRepoFile("shell/AliasAgent.Desktop/IncidentRecorder.cs");
        foreach (var anchor in new[] { "incident.json", "snapshot.txt", "stacks.txt", "core.dmp" })
        {
            _output.WriteLine($"[12.0] 实现里出现 {anchor}: {source.Contains(anchor, StringComparison.Ordinal)}");
            Assert.Contains(anchor, source, StringComparison.Ordinal);
        }

        var troubleshooting = ReadRepoFile("Docs/user-guide/troubleshooting.md");
        foreach (var anchor in new[] { "incident.json", "snapshot.txt", "stacks.txt", "core.dmp" })
        {
            Assert.Contains(anchor, troubleshooting, StringComparison.Ordinal);
        }

        // 时间戳目录名格式（用户文档与实现同一份）。
        Assert.Contains("yyyyMMdd-HHmmss", source, StringComparison.Ordinal);
        Assert.Contains("yyyyMMdd-HHmmss", troubleshooting, StringComparison.Ordinal);
    }
}
