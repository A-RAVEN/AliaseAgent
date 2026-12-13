param(
    [Parameter(Mandatory)][int]$WindowPid,
    [Parameter(Mandatory)][string]$ShellPath,
    [Parameter(Mandatory)][string]$Dest
)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing
Add-Type @'
using System;
using System.Runtime.InteropServices;
public static class ReleaseWindow {
    [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
    [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr hwnd, IntPtr dc, uint flags);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr hwnd, out Rect rect);
    public struct Rect { public int left, top, right, bottom; }
}
'@
[void][ReleaseWindow]::SetProcessDPIAware()
$process = Get-Process -Id $WindowPid
$window = $process.MainWindowHandle
if ($process.Path -ine (Resolve-Path -LiteralPath $ShellPath).Path -or $window -eq 0 -or
    ![ReleaseWindow]::IsWindowVisible($window) -or [ReleaseWindow]::IsIconic($window)) {
    throw "The owned release window is not visible. pid=$WindowPid path=$($process.Path) expected=$ShellPath hwnd=$window visible=$([ReleaseWindow]::IsWindowVisible($window)) minimized=$([ReleaseWindow]::IsIconic($window))"
}
if (Test-Path -LiteralPath $Dest) { throw 'Evidence file already exists.' }
$rect = New-Object ReleaseWindow+Rect
if (![ReleaseWindow]::GetWindowRect($window, [ref]$rect)) { throw 'Window bounds not available.' }
$image = New-Object Drawing.Bitmap(($rect.right - $rect.left), ($rect.bottom - $rect.top))
try {
    $graphics = [Drawing.Graphics]::FromImage($image)
    try {
        $dc = $graphics.GetHdc()
        try {
            if (![ReleaseWindow]::PrintWindow($window, $dc, 2)) { throw 'Window capture failed.' }
        } finally { $graphics.ReleaseHdc($dc) }
    } finally { $graphics.Dispose() }
    $image.Save($Dest, [Drawing.Imaging.ImageFormat]::Png)
} finally { $image.Dispose() }
