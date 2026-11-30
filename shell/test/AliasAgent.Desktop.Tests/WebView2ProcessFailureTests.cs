using AliasAgent.Desktop;
using Xunit;
using Xunit.Abstractions;

namespace AliasAgent.Desktop.Tests;

/// <summary>
/// 任务 10.1 / 11.5：WebView2 渲染进程失败（FI-F）。
///
/// 覆盖哪几件事（每件坏了都会红）：
///   (a) 失败被记录：日志里含失败类别 `ProcessFailedKind`（不是一行都没有的白屏）；
///   (b) 自动重载被触发；
///   (c) 重载失败（抛错 / 返回 false）⇒ 显示可归因错误页（含日志路径），不留白屏；
///   (d) 接线守卫：`MainForm` 真的订阅了 `ProcessFailed` 并走本类（源码级断言；
///       真实「杀 renderer」属 UI 层人工核，任务 12.4 文档如实标注）。
/// </summary>
public class WebView2ProcessFailureTests
{
    private readonly ITestOutputHelper _output;

    public WebView2ProcessFailureTests(ITestOutputHelper output)
    {
        _output = output;
    }

    [Fact]
    public void FailureIsLoggedAndPageIsReloaded()
    {
        var logs = new List<string>();
        var errors = new List<(string Title, string Detail, string Hint)>();
        var reloads = 0;
        var handler = new WebView2ProcessFailureHandler(
            logs.Add,
            () =>
            {
                reloads++;
                return true;
            },
            (title, detail, hint) => errors.Add((title, detail, hint)),
            () => @"C:\Users\you\.aliasagent\logs\desktop-shell.log");

        var outcome = handler.Handle("RenderProcessExited", "crashed");
        _output.WriteLine($"[11.5] 结局：{outcome}");
        _output.WriteLine($"[11.5] 日志：[{string.Join(" | ", logs)}]");
        Assert.Equal(1, reloads);
        Assert.True(outcome.Reloaded);
        Assert.False(outcome.ErrorPageShown);
        Assert.Empty(errors);
        Assert.Contains(logs, line => line.Contains("RenderProcessExited", StringComparison.Ordinal));
        Assert.Contains(logs, line => line.Contains("WebView2 渲染进程失败", StringComparison.Ordinal));
        Assert.Contains(logs, line => line.Contains("已自动重载页面", StringComparison.Ordinal));
    }

    [Fact]
    public void ReloadFailureShowsAnAttributableErrorPage()
    {
        var logs = new List<string>();
        var errors = new List<(string Title, string Detail, string Hint)>();
        var handler = new WebView2ProcessFailureHandler(
            logs.Add,
            () => throw new InvalidOperationException("重载时 WebView2 已经不可用（11.5 注入）"),
            (title, detail, hint) => errors.Add((title, detail, hint)),
            () => @"C:\Users\you\.aliasagent\logs\desktop-shell.log");

        var outcome = handler.Handle("BrowserProcessExited", null);
        _output.WriteLine($"[11.5] 结局：{outcome}");
        _output.WriteLine($"[11.5] 错误页：{errors.Single()}");
        Assert.False(outcome.Reloaded);
        Assert.True(outcome.ErrorPageShown);
        var page = errors.Single();
        Assert.Contains("渲染进程失败", page.Title, StringComparison.Ordinal);
        Assert.Contains("BrowserProcessExited", page.Detail, StringComparison.Ordinal);
        Assert.Contains("desktop-shell.log", page.Hint, StringComparison.Ordinal);
        Assert.Contains(logs, line => line.Contains("重载失败", StringComparison.Ordinal));
    }

    [Fact]
    public void ReloadReturningFalseAlsoShowsErrorPage()
    {
        var errors = new List<(string, string, string)>();
        var handler = new WebView2ProcessFailureHandler(
            _ => { },
            () => false,
            (title, detail, hint) => errors.Add((title, detail, hint)),
            () => "log");
        var outcome = handler.Handle("RenderProcessUnresponsive", "timeout");
        _output.WriteLine($"[11.5] 结局：{outcome}");
        Assert.False(outcome.Reloaded);
        Assert.True(outcome.ErrorPageShown);
        Assert.Single(errors);
    }

    [Fact]
    public void MainFormActuallySubscribesToProcessFailed()
    {
        var repoRoot = new RepoRootLocator().Locate();
        var path = Path.Combine(repoRoot, "shell", "AliasAgent.Desktop", "MainForm.cs");
        _output.WriteLine($"[11.5] 读 MainForm：{path}");
        Assert.True(File.Exists(path));
        var source = File.ReadAllText(path);
        Assert.Contains("core.ProcessFailed += OnProcessFailed;", source, StringComparison.Ordinal);
        Assert.Contains("new WebView2ProcessFailureHandler(", source, StringComparison.Ordinal);
        Assert.Contains("CoreWebView2ProcessFailedEventArgs", source, StringComparison.Ordinal);
        _output.WriteLine("[11.5] 接线守卫：ProcessFailed 订阅 + 策略实例化 都在");
    }
}
