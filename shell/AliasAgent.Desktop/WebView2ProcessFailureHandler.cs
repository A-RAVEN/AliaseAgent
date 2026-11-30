namespace AliasAgent.Desktop;

/// <summary>一次渲染进程失败的处置结果（日志 + 测试共用）。</summary>
public sealed record WebView2ProcessFailureOutcome(
    string Kind,
    bool Reloaded,
    bool ErrorPageShown,
    string Detail);

/// <summary>
/// WebView2 渲染进程失败的处置（change `core-health-watchdog` D1-F / 任务 10.1 / 11.5）。
///
/// 缺陷现场：今天渲染进程死掉就是一块**白屏**，日志里连一行都没有 —— 用户只能报「界面
/// 不动了」，而维护者没有任何现场。这里把处置抽成可单测的策略：
///   ① 记日志（含失败类别 `ProcessFailedKind`）；
///   ② 自动重载页面；
///   ③ 重载失败 ⇒ 就地显示可归因错误页（含日志路径），**不**把白屏留给用户。
///
/// 为什么策略是独立类：`CoreWebView2ProcessFailedEventArgs` 不能被测试构造（框架内部
/// ctor），所以「事件注入」只能注入到这一层。真实事件订阅的接线由一条源码守卫断言
/// （`MainForm` 必须有 `ProcessFailed +=` 且调用本类），这是本任务能做到的最强证据 ——
/// 「杀 renderer」本身属于 UI 层人工核（任务 12.4 文档如实标注）。
/// </summary>
public sealed class WebView2ProcessFailureHandler
{
    private readonly Action<string> _log;
    private readonly Func<bool> _reload;
    private readonly Action<string, string, string> _showError;
    private readonly Func<string> _logPath;

    public WebView2ProcessFailureHandler(
        Action<string> log,
        Func<bool> reload,
        Action<string, string, string> showError,
        Func<string> logPath)
    {
        _log = log ?? (_ => { });
        _reload = reload ?? throw new ArgumentNullException(nameof(reload));
        _showError = showError ?? throw new ArgumentNullException(nameof(showError));
        _logPath = logPath ?? (() => "(未知日志路径)");
    }

    /// <summary>处置一次失败。<paramref name="kind"/> 是 `ProcessFailedKind` 的文本。</summary>
    public WebView2ProcessFailureOutcome Handle(string kind, string? reason)
    {
        _log($"[shell] {CoreHealthText.WebView2ProcessFailed}（kind={kind}，reason={reason ?? "(未提供)"}）：尝试自动重载页面");
        bool reloaded;
        string detail;
        try
        {
            reloaded = _reload();
            detail = reloaded ? "已自动重载页面" : "重载页面返回失败";
        }
        catch (Exception e)
        {
            reloaded = false;
            detail = $"重载页面抛错：{e.GetType().Name}: {e.Message}";
            _log($"[shell] WebView2 重载失败：{detail}");
        }

        if (reloaded)
        {
            _log($"[shell] WebView2 已自动重载页面（kind={kind}）");
            return new WebView2ProcessFailureOutcome(kind, true, false, detail);
        }

        var logPath = SafeLogPath();
        try
        {
            _showError(
                "界面渲染进程失败",
                $"WebView2 渲染进程失败（{kind}），自动重载也失败了，界面当前不可用。",
                $"日志：{logPath}。可以关掉窗口再从托盘打开重试；仍失败请把日志发给维护者。");
            _log($"[shell] WebView2 渲染进程失败且重载失败：已显示可归因错误页（日志 {logPath}）");
        }
        catch (Exception e)
        {
            _log($"[shell] WebView2 失败后连错误页都显示不出来：{e.GetType().Name}: {e.Message}");
        }

        return new WebView2ProcessFailureOutcome(kind, false, true, detail);
    }

    private string SafeLogPath()
    {
        try
        {
            return _logPath();
        }
        catch
        {
            return "(日志路径不可得)";
        }
    }
}
