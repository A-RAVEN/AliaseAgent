using System.Text.RegularExpressions;
using AliasAgent.Desktop;
using Xunit;

namespace AliasAgent.Desktop.Tests;

public class CoreHealthDocumentationTests
{
    private static string Read(string path) =>
        File.ReadAllText(Path.Combine(new RepoRootLocator().Locate(), path));

    [Theory]
    [InlineData("desktop-shell.md")]
    [InlineData("troubleshooting.md")]
    public void UserCanFindEachNotificationAndTheTrayAction(string file)
    {
        var guide = Read("Docs/user-guide/" + file);
        foreach (var title in new[] { CoreHealthText.StalledRestartedTitle, CoreHealthText.AutoRestartDisabledTitle,
                     CoreHealthText.CooldownDegradedTitle, CoreHealthText.RestartFailedTitle })
            Assert.Contains(title, guide);
        Assert.Contains(TrayMenuText.RestartCore, guide);
        Assert.DoesNotContain("已抓现场并重启", guide);
    }

    [Fact]
    public void ConfigurationListsActualHealthKeys()
    {
        var source = Read("shell/AliasAgent.Desktop/CoreHealthConfig.cs");
        var guide = Read("Docs/user-guide/configuration.md");
        var actual = Regex.Matches(source, "Parse\\w+\\(health,\\s*\"(\\w+)\"")
            .Select(m => "core.health." + m.Groups[1].Value).Distinct().Order().ToArray();
        var listed = Regex.Matches(guide, @"(?m)^\| `(core\.health\.\w+)`")
            .Select(m => m.Groups[1].Value).Distinct().Order().ToArray();
        Assert.NotEmpty(actual);
        Assert.Equal(actual, listed);
        Assert.Contains("ParseBool(core, \"debug_hooks\"", source);
        Assert.Contains("`core.debug_hooks`", guide);
    }

    [Fact]
    public void GroupSettingsGuideMatchesTheVisibleControls()
    {
        var guide = Read("Docs/user-guide/group-chat.md");
        var controls = Read("web/src/group/GroupView.tsx");
        foreach (var label in new[] { "允许成员主动接话", "允许多名成员同时处理任务", "最多讨论轮数", "设为群主", "转让群主" })
        {
            Assert.Contains(label, guide);
            Assert.Contains(label, controls);
        }
        Assert.Contains("不做跨成员排队", guide);
        Assert.DoesNotContain("「补设群主」", guide);
        Assert.DoesNotContain("group-owner-routing", guide);
        Assert.DoesNotContain("completed/no_members", guide);
    }
}
