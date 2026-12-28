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
    private delegate bool Visit(IntPtr hwnd, IntPtr context);
    [DllImport("user32.dll")] private static extern bool EnumWindows(Visit visit, IntPtr context);
    [DllImport("user32.dll")] private static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint pid);
    [DllImport("user32.dll")] private static extern IntPtr GetWindow(IntPtr hwnd, uint kind);
    [DllImport("user32.dll")] private static extern int GetWindowLong(IntPtr hwnd, int index);
    public static IntPtr FindMain(uint pid) {
        long best = 0;
        IntPtr found = IntPtr.Zero;
        EnumWindows((hwnd, _) => {
            uint owner = 0;
            GetWindowThreadProcessId(hwnd, out owner);
            Rect r = new Rect();
            if (owner == pid && IsWindowVisible(hwnd) && !IsIconic(hwnd)
                && GetWindow(hwnd, 4) == IntPtr.Zero && (GetWindowLong(hwnd, -20) & 0x80) == 0
                && GetWindowRect(hwnd, out r) && r.right-r.left >= 250 && r.bottom-r.top >= 200) {
                var area = (long)(r.right-r.left)*(r.bottom-r.top);
                if (area > best) { best = area; found = hwnd; }
            }
            return true;
        }, IntPtr.Zero);
        return found;
    }
    public struct Rect { public int left, top, right, bottom; }
}
'@
[void][ReleaseWindow]::SetProcessDPIAware()
$process = Get-Process -Id $WindowPid
$window = [ReleaseWindow]::FindMain($WindowPid)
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
