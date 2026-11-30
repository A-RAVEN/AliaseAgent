using System.Text.Json;

namespace AliasAgent.Desktop;

/// <summary>
/// 「证据该抓哪个进程」的解析（change `core-health-watchdog` 任务 8.2 / 11.2 的实现修正）。
///
/// 为什么需要它：壳可能经 `cmd.exe /C dart.bat …` 启动核心（本机 `dart` 就是 `dart.bat`），
/// 此时 `CoreLauncher.Process` 是 **cmd.exe 包装进程**，不是 dart VM。抓 cmd.exe 的 dump
/// 拿不到任何 Dart/原生栈，证据阶梯就名存实亡。
///
/// 可靠来源是**核心自己写的两个文件**：`core.vmuri`（`pid` 字段）与 `core.heartbeat`
/// （`pid` 字段）—— 它们由核心进程自己写，天然是 VM 进程的 pid。两者都没有时回落到
/// 启动器给的 pid（并把这个回落写进日志，可归因）。
/// </summary>
public static class CorePidProbe
{
    /// <summary>解析证据目标 pid；返回 (pid, 来源说明)。</summary>
    public static (int Pid, string Source) Resolve(
        CoreHealthPaths paths, int fallbackPid, Action<string>? log = null)
    {
        foreach (var (path, label) in new[]
                 {
                     (paths.VmUriPath, "core.vmuri"),
                     (paths.HeartbeatPath, "core.heartbeat"),
                 })
        {
            var pid = TryReadPid(path);
            if (pid <= 0) continue;
            if (!ProcessExists(pid))
            {
                log?.Invoke($"[shell] {label} 里的 pid={pid} 已经不存在（核心进程已退出？），继续找下一个来源");
                continue;
            }

            log?.Invoke($"[shell] 证据目标 pid={pid}（来源：{label} 的 pid 字段）");
            return (pid, label);
        }

        log?.Invoke(fallbackPid > 0
            ? $"[shell] 证据目标 pid={fallbackPid}（来源：启动器；心跳/URI 文件都没有可用 pid）"
            : "[shell] 没有可用的核心 pid：dump 会被跳过");
        return (fallbackPid, "launcher");
    }

    private static int TryReadPid(string path)
    {
        try
        {
            if (!File.Exists(path)) return -1;
            var text = File.ReadAllText(path).Trim();
            if (text.Length == 0 || !text.StartsWith('{')) return -1;
            using var document = JsonDocument.Parse(text);
            if (document.RootElement.TryGetProperty("pid", out var pidElement) &&
                pidElement.ValueKind == JsonValueKind.Number &&
                pidElement.TryGetInt32(out var pid))
            {
                return pid;
            }
        }
        catch
        {
            // 文件写了一半 / 不是 JSON：当作没有。
        }

        return -1;
    }

    private static bool ProcessExists(int pid)
    {
        try
        {
            using var process = System.Diagnostics.Process.GetProcessById(pid);
            return !process.HasExited;
        }
        catch
        {
            return false;
        }
    }
}
