using System.Drawing;

namespace AliasAgent.Desktop;

/// <summary>运行时按实际数据环境选择名称和图标，同一 exe 也可以切换环境。</summary>
internal sealed class DesktopBrand(string name, string iconResource)
{
    internal static readonly DesktopBrand Daily = new("AliasAgent", "AliasAgent.Desktop.app.ico");
    internal static readonly DesktopBrand Dev = new("AliasAgent 开发版", "AliasAgent.Desktop.dev.ico");
    internal static readonly DesktopBrand Test = new("AliasAgent 测试版", Dev.IconResource);

    internal static DesktopBrand ForProfile(string profile) => profile switch
    {
        "daily" => Daily,
        "dev" => Dev,
        "test" => Test,
        _ => throw new ArgumentOutOfRangeException(nameof(profile)),
    };

    internal string Name => name;
    internal string IconResource => iconResource;
    internal string WindowTitle(bool standalone) => standalone ? Name + " · 已连接独立核心" : Name;

    internal string TrayText(ShellState state, bool standalone) => state switch
    {
        ShellState.StartingCore => Name + " 正在启动核心",
        ShellState.WaitingReady => Name + " 正在等待核心就绪",
        ShellState.CoreCrashed => Name + "（核心已退出）",
        _ => WindowTitle(standalone),
    };
}

/// <summary>只缓存资源字节，窗口和托盘各持有自己的原生图标句柄。</summary>
internal static class AppIcon
{
    private static readonly System.Collections.Concurrent.ConcurrentDictionary<string, byte[]> Cache = new();

    internal static Icon Load(DesktopBrand? brand = null)
    {
        var bytes = Cache.GetOrAdd((brand ?? DesktopBrand.Daily).IconResource, resource =>
        {
            using var stream = typeof(AppIcon).Assembly.GetManifestResourceStream(resource);
            if (stream is null)
                throw new InvalidOperationException($"找不到程序图标内嵌资源「{resource}」，请检查 csproj 的 EmbeddedResource 和 LogicalName。");
            using var buffer = new MemoryStream();
            stream.CopyTo(buffer);
            return buffer.ToArray();
        });
        return new Icon(new MemoryStream(bytes, writable: false));
    }
}
