namespace AliasAgent.Desktop;

/// <summary>
/// 核心健康监控对用户说的话（气泡 / 错误页文案）。
///
/// 单独抽出成常量的理由（任务 12.4）：气泡是用户唯一能看到的行为描述，
/// `Docs/user-guide/troubleshooting.md` 与 `desktop-shell.md` 里写的文案必须与它
/// **逐字**一致 —— 守卫测试直接引用这些常量去文档里找，改一处忘另一处即红。
/// </summary>
public static class CoreHealthText
{
    /// <summary>自动恢复成功后的托盘气泡标题（spec「限频自动恢复」的原文）。</summary>
    public const string StalledRestartedTitle = "检测到核心无响应，已抓现场并重启";

    /// <summary>自动恢复成功的气泡正文（点名事件包位置与日志）。</summary>
    public const string StalledRestartedBody =
        "核心进程还活着但已无响应（假死）。已把现场（栈/dump/快照）抓进事件包，随后自动重启核心。";

    /// <summary>`core.health.auto_restart=false`：只抓证据 + 提示。</summary>
    public const string AutoRestartDisabledTitle = "检测到核心无响应，已抓现场（自动重启已关闭）";
    public const string AutoRestartDisabledBody =
        "core.health.auto_restart=false：只采集证据、不自动重启。请右键托盘菜单点「重启核心」。";

    /// <summary>cooldown 窗内第二次假死：退化到显式路径。</summary>
    public const string CooldownDegradedTitle = "再次检测到核心无响应，已抓现场（冷却窗内不自动重启）";
    public const string CooldownDegradedBody =
        "与上一次自动重启的间隔小于 core.health.auto_restart_cooldown_ms：这次不自动重启，" +
        "以免重启循环掩盖原因。请右键托盘菜单点「重启核心」。";

    /// <summary>自动重启失败。</summary>
    public const string RestartFailedTitle = "检测到核心无响应，已抓现场，但自动重启失败";
    public const string RestartFailedBody =
        "核心没能重新就绪。请右键托盘菜单点「重启核心」重试，或点「退出」。";

    /// <summary>日志里的判定类别词（incident.json 与文档都用它）。</summary>
    public const string CategoryStalled = "假死";

    /// <summary>事件包位置的说明前缀（错误页 / 气泡共用）。</summary>
    public const string IncidentLocationLabel = "事件包";

    /// <summary>排水丢弃计数的日志前缀（D5：砍内容必须可见；文档对这个词的描述要一致）。</summary>
    public const string DrainDroppedReport = "排水丢弃计数";

    /// <summary>WebView2 渲染进程失败日志的前缀（D1-F；文档要能 grep 到同一句）。</summary>
    public const string WebView2ProcessFailed = "WebView2 渲染进程失败";
}
