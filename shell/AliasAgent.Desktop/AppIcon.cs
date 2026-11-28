using System.Drawing;

namespace AliasAgent.Desktop;

/// <summary>
/// 品牌程序图标的唯一加载器（change `gui-polish-batch` design D8 / 任务 6.2）。
///
/// 图标以**内嵌资源**随程序集走（自包含发布也不依赖盘上文件），托盘与窗口都用同一个
/// 入口：`CreateTray` 的 `NotifyIcon.Icon` 与 `MainForm.Icon`。
///
/// 两条硬约束：
///   - 资源缺失时**显式失败并点名资源名**（`InvalidOperationException`），MUST NOT 静默
///     回退系统默认图标（壳里已无任何系统图标回退路径）—— 静默回退会让「图标换好了」
///     变成假象；
///   - 缓存的是**字节**，每次调用返回新的 <see cref="Icon"/> 实例（调用方各自持有生命周期，
///     避免共享同一个原生句柄被提前释放）。
/// </summary>
internal static class AppIcon
{
    /// <summary>csproj `EmbeddedResource` 的 `LogicalName`（两边必须同值）。</summary>
    internal const string kResourceName = "AliasAgent.Desktop.app.ico";

    private static byte[]? s_bytes;

    /// <summary>从当前程序集读品牌图标；资源缺失即抛点名异常。</summary>
    internal static Icon Load()
    {
        var bytes = s_bytes ??= ReadResourceBytes();
        return LoadFrom(new MemoryStream(bytes, writable: false));
    }

    /// <summary>
    /// 测试接缝：把任意流解成图标；`null` 时抛与缺资源同一个点名异常。
    ///
    /// 单测直接调 `LoadFrom(null)` 就能命中「缺资源显式失败」，不需要真删资源。
    /// </summary>
    internal static Icon LoadFrom(Stream? stream)
    {
        if (stream is null) throw MissingResourceException();

        using var buffer = new MemoryStream();
        stream.CopyTo(buffer);
        return new Icon(new MemoryStream(buffer.ToArray(), writable: false));
    }

    private static byte[] ReadResourceBytes()
    {
        using var stream = typeof(AppIcon).Assembly.GetManifestResourceStream(kResourceName);
        if (stream is null) throw MissingResourceException();

        using var buffer = new MemoryStream();
        stream.CopyTo(buffer);
        return buffer.ToArray();
    }

    /// <summary>缺资源时的唯一异常（两条路径同一条文案，点名资源名，不静默回退）。</summary>
    private static InvalidOperationException MissingResourceException() =>
        new($"找不到程序图标内嵌资源 \"{kResourceName}\"：csproj 的 " +
            "<EmbeddedResource Include=\"..\\..\\assets\\brand\\alias-agent-icon.ico\" " +
            "LogicalName=\"AliasAgent.Desktop.app.ico\" /> 缺失或改名了。");
}
