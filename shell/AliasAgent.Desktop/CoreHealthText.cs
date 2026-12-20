namespace AliasAgent.Desktop;

/// <summary>
/// 核心健康监控对用户说的话（托盘通知 / 错误页文案）。
///
/// 四组标题和正文只说明服务状态与下一步。路径和取证结果单独发送给启动方。
/// </summary>
public static class CoreHealthText
{
    public const string StalledRestartedTitle = "服务已恢复";
    public const string StalledRestartedBody =
        "现在可以继续使用。请回到刚才的对话，检查回复是否完整。";

    public const string AutoRestartDisabledTitle = "核心无响应，自动重启已关闭";
    public const string AutoRestartDisabledBody =
        "请右键点击托盘图标，选择「重启核心」。重启后到对话里检查回复。";

    public const string CooldownDegradedTitle = "核心短时间内再次无响应";
    public const string CooldownDegradedBody =
        "为避免反复重启，这次不会自动重启。请右键点击托盘图标，选择「重启核心」，再检查对话里的回复。";

    public const string RestartFailedTitle = "自动重启失败，服务尚未恢复";
    public const string RestartFailedBody =
        "请右键点击托盘图标，选择「重启核心」重试。恢复后请检查对话里的回复。";

    /// <summary>内部判定类别词（诊断记录与文档共用的既有取值；不用于四组用户通知文案）。</summary>
    public const string CategoryStalled = "假死";

    /// <summary>诊断说明前缀（错误页与提示共用；保留既有取值与用途）。</summary>
    public const string IncidentLocationLabel = "事件包";

    /// <summary>排水丢弃计数的报告前缀（保留既有取值与用途；不用于用户通知文案）。</summary>
    public const string DrainDroppedReport = "排水丢弃计数";

    /// <summary>WebView2 渲染进程失败的诊断前缀（保留既有取值与用途；不用于用户通知文案）。</summary>
    public const string WebView2ProcessFailed = "WebView2 渲染进程失败";
}
