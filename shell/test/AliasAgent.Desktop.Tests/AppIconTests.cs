using System.Drawing;
using System.Xml.Linq;
using AliasAgent.Desktop;
using Xunit;
using Xunit.Abstractions;

namespace AliasAgent.Desktop.Tests;

/// <summary>
/// 品牌程序图标的壳侧守卫（change `gui-polish-batch` 任务 6.1 / design D8）。
///
/// 覆盖四件事（每件坏了都会红）：
///   (a) `AppIcon.Load()` 能读出内嵌资源，像素里有 accent 与深色底、没有成片近白像素
///       —— 三条一起把「系统默认图标」与「默认白底 logo」都排除；
///   (b) 资源缺失时 `AppIcon.Load` 抛**点名资源名**的 `InvalidOperationException`，
///       不静默回退 `SystemIcons.Application`；
///   (c) csproj 的 `<ApplicationIcon>` 指向存在的品牌 ICO，同一文件被声明为内嵌资源；
///   (d) `MainForm.Icon`（窗口 / 任务栏）也走同一个加载器。
///
/// 本文件不显示窗口、不初始化 WebView2（构造 MainForm 不创建句柄）。
/// </summary>
[Collection("WinFormsMessageLoop")]
public class AppIconTests
{
    private readonly ITestOutputHelper _output;

    public AppIconTests(ITestOutputHelper output)
    {
        _output = output;
    }

    private static (int Accent, int Background, int NearWhite) CountBrandPixels(Bitmap bitmap)
    {
        var accent = 0;
        var background = 0;
        var nearWhite = 0;
        for (var y = 0; y < bitmap.Height; y += 1)
        {
            for (var x = 0; x < bitmap.Width; x += 1)
            {
                var pixel = bitmap.GetPixel(x, y);
                if (pixel.A == 0) continue;
                if (Math.Abs(pixel.R - 0x38) <= 10 &&
                    Math.Abs(pixel.G - 0xBD) <= 10 &&
                    Math.Abs(pixel.B - 0xF8) <= 10)
                {
                    accent += 1;
                }

                if (Math.Abs(pixel.R - 0x0F) <= 8 &&
                    Math.Abs(pixel.G - 0x17) <= 8 &&
                    Math.Abs(pixel.B - 0x2A) <= 8)
                {
                    background += 1;
                }

                if (pixel.R > 240 && pixel.G > 240 && pixel.B > 240) nearWhite += 1;
            }
        }

        return (accent, background, nearWhite);
    }

    private void AssertBrandPixels(Bitmap bitmap, string label)
    {
        var (accent, background, nearWhite) = CountBrandPixels(bitmap);
        _output.WriteLine(
            $"[app-icon] {label}: size={bitmap.Width}x{bitmap.Height} " +
            $"accent={accent} background={background} nearWhite={nearWhite}");
        Assert.True(accent > 0, $"{label} 必须有 accent（#38BDF8±）像素：不是品牌图标或不是花图标");
        Assert.True(background > 0, $"{label} 必须有接近 #0F172A 的深色底像素");
        Assert.Equal(0, nearWhite);
    }

    [Fact]
    public void LoadReturnsBrandIconWithAccentAndDarkBackground()
    {
        using var icon = AppIcon.Load();
        Assert.NotNull(icon);
        using var bitmap = icon.ToBitmap();
        AssertBrandPixels(bitmap, "AppIcon.Load()");
    }

    [Fact]
    public void MissingIconThrowsNamedResourceError()
    {
        var missing = new DesktopBrand("Missing", "AliasAgent.Desktop.missing.ico");
        var error = Assert.Throws<InvalidOperationException>(() => AppIcon.Load(missing));
        Assert.Contains(missing.IconResource, error.Message, StringComparison.Ordinal);
        Assert.DoesNotContain("SystemIcons", error.Message, StringComparison.Ordinal);
    }

    [Fact]
    public void CsprojDeclaresBrandIconAsApplicationIconAndEmbeddedResource()
    {
        var repoRoot = TestRepoRoot.Find();
        var csprojPath = Path.Combine(
            repoRoot, "shell", "AliasAgent.Desktop", "AliasAgent.Desktop.csproj");
        Assert.True(File.Exists(csprojPath), $"找不到壳的 csproj：{csprojPath}");
        var document = XDocument.Load(csprojPath);

        var applicationIcon = document.Descendants()
            .FirstOrDefault(element => element.Name.LocalName == "ApplicationIcon")
            ?.Value.Trim();
        _output.WriteLine($"[app-icon] csproj ApplicationIcon={applicationIcon}");
        Assert.Equal(@"..\..\assets\brand\alias-agent-icon.ico", applicationIcon);

        var iconPath = Path.GetFullPath(
            Path.Combine(Path.GetDirectoryName(csprojPath)!, applicationIcon!));
        _output.WriteLine($"[app-icon] 解析后的图标路径={iconPath}");
        Assert.True(File.Exists(iconPath), $"ApplicationIcon 指向的文件不存在：{iconPath}");
        Assert.Contains(@"assets\brand\alias-agent-icon.ico", iconPath, StringComparison.OrdinalIgnoreCase);

        var embedded = document.Descendants()
            .FirstOrDefault(element =>
                element.Name.LocalName == "EmbeddedResource" &&
                string.Equals(
                    element.Attribute("Include")?.Value.Trim(),
                    applicationIcon,
                    StringComparison.OrdinalIgnoreCase));
        Assert.NotNull(embedded);
        var logicalName = embedded!.Attribute("LogicalName")?.Value;
        _output.WriteLine($"[app-icon] 同一文件的 EmbeddedResource LogicalName={logicalName}");
        Assert.Equal("AliasAgent.Desktop.app.ico", logicalName);
    }

    [Fact]
    public void MainFormUsesBrandIcon()
    {
        using var form = new MainForm("http://127.0.0.1:1/", _ => { });
        var icon = form.Icon;
        _output.WriteLine($"[app-icon] MainForm.Icon null={icon is null}");
        Assert.NotNull(icon);
        using var bitmap = icon!.ToBitmap();
        AssertBrandPixels(bitmap, "MainForm.Icon");
    }

    [Theory]
    [InlineData("daily", "AliasAgent", false)]
    [InlineData("dev", "AliasAgent 开发版", true)]
    [InlineData("test", "AliasAgent 测试版", true)]
    public void WindowAndTrayIdentifyTheSelectedProfile(string profile, string title, bool green)
    {
        var brand = DesktopBrand.ForProfile(profile);
        using var form = new MainForm("http://127.0.0.1:1/", _ => { }, brand);
        using var tray = AppIcon.Load(brand);
        Assert.Equal(title, form.Text);
        Assert.Equal(title, brand.TrayText(ShellState.WindowShown, false));
        Assert.Equal(title + " · 已连接独立核心", brand.WindowTitle(true));
        foreach (var state in Enum.GetValues<ShellState>())
            Assert.StartsWith(title, brand.TrayText(state, true));
        Assert.NotEqual(form.Icon!.Handle, tray.Handle);
        using var windowImage = form.Icon.ToBitmap();
        using var trayImage = tray.ToBitmap();
        int greenPixels = 0;
        for (int y = 0; y < windowImage.Height; y++)
        for (int x = 0; x < windowImage.Width; x++)
        {
            var pixel = windowImage.GetPixel(x, y);
            Assert.Equal(pixel, trayImage.GetPixel(x, y));
            if (pixel.A == 255 && pixel.G > 180 && pixel.G > pixel.B + 50) greenPixels++;
        }
        Assert.Equal(green, greenPixels > windowImage.Width * windowImage.Height / 3);
    }
}
