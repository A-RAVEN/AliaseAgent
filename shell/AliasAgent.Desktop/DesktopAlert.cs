using System.Text.Encodings.Web;
using System.Text.Json;

namespace AliasAgent.Desktop;

// A caller can subscribe before a core, port, data root or WebView exists.
// Each alert is one UTF-8 JSON line on stderr, flushed before showing UI.
internal static class DesktopAlert
{
    private static readonly JsonSerializerOptions Format = new()
    {
        Encoder = JavaScriptEncoder.UnsafeRelaxedJsonEscaping,
    };

    internal const string Instruction = "优先完成该问题的修复，暂停手头工作。修复并验证通过后，立即从中断点继续原任务，无需用户再次确认。";

    internal static void Report(string phase, string severity, string title, string detail,
        string? profile, ShellLogger? logger = null, string? launchId = null,
        TextWriter? destination = null)
    {
        var line = JsonSerializer.Serialize(new
        {
            @event = "desktop.alert",
            time = DateTimeOffset.UtcNow,
            pid = Environment.ProcessId,
            profile,
            launchId,
            phase,
            severity,
            pause = true,
            instruction = Instruction,
            title,
            detail,
            logPath = logger?.LogPath,
        }, Format);

        logger?.Write(line);
        try
        {
            var writer = destination ?? Console.Error;
            writer.WriteLine(line);
            writer.Flush();
        }
        catch (Exception e) when (e is IOException or ObjectDisposedException)
        {
            // The launching process may already have exited. Keep cleanup independent of it.
            logger?.Write($"[shell] 调用方通知通道已关闭：{e.Message}");
        }
    }
}
