using System.ComponentModel;
using System.Diagnostics;
using System.Runtime.InteropServices;
using Microsoft.Win32.SafeHandles;

namespace AliasAgent.Desktop;

/// <summary>一次 dump 的结果。</summary>
public sealed record MiniDumpResult(bool Ok, bool Skipped, long Bytes, string Detail)
{
    public int? OsError { get; init; }
}

/// <summary>
/// `MiniDumpWriteDump` 的 P/Invoke 包装（change `core-health-watchdog` D2 第 4 级 / 任务 8.2）。
///
/// 为什么需要它：2026-11-29 的机器上**没有任何 dump 工具**（没有 procdump / WinDbg），
/// 而「事件循环死了也能拿到证据」的最后一层必须只依赖**进程句柄** —— dbghelp 是
/// Windows 系统 DLL，P/Invoke 即可，不新增任何依赖、不需要用户安装任何东西。
///
/// dump 类型的取舍（design Open Question #3，实测回填）：
///   - `MiniDumpNormal`：线程列表 + 每个线程的栈（**足以区分**「等锁 / 等管道写 / 等 socket」），
///     体积小（MB 级）；
///   - `MiniDumpWithFullMemory`：整份进程内存（含 api_key 等敏感数据），体积可达数百 MB，
///     而 20 份事件包轮转下会吃掉数 GB 磁盘。
///   - 生产取 <see cref="ProductionDumpType"/> = Normal + WithThreadInfo（线程状态/优先级），
///     实测体积见 FI-B1 的报告；`Write(..., dumpType)` 允许测试用 FullMemory 做对比测量
///     （「体积 vs 信息」的实测结论写进 design，不做静默降级）。
/// </summary>
public sealed class MiniDumpWriter
{
    public const uint MiniDumpNormal = 0x00000000;
    public const uint MiniDumpWithDataSegs = 0x00000001;
    public const uint MiniDumpWithFullMemory = 0x00000002;
    public const uint MiniDumpWithHandleData = 0x00000004;
    public const uint MiniDumpWithUnloadedModules = 0x00000020;
    public const uint MiniDumpWithThreadInfo = 0x00001000;

    /// <summary>生产用的 dump 类型（体积 vs 信息的实测结论见 design Open Question #3）。</summary>
    public const uint ProductionDumpType = MiniDumpNormal | MiniDumpWithThreadInfo;

    private readonly Action<string> _log;

    public MiniDumpWriter(Action<string>? log = null)
    {
        _log = log ?? (_ => { });
    }

    /// <summary>写一份 dump。失败**不抛**（由调用方记原因并继续下一级）。</summary>
    public MiniDumpResult Write(int processId, string path, uint dumpType)
    {
        if (processId <= 0)
        {
            return new MiniDumpResult(false, true, 0, "没有核心 pid：跳过 dump");
        }

        Process process;
        try
        {
            process = Process.GetProcessById(processId);
        }
        catch (Exception e)
        {
            return new MiniDumpResult(false, false, 0,
                $"取不到核心进程（pid={processId}）：{e.GetType().Name}: {e.Message}")
                { OsError = ErrorCode(e) };
        }

        using (process) return Write(process, path, dumpType);
    }

    // Use an already opened process handle when the caller has checked Job membership.
    internal MiniDumpResult Write(Process process, string path, uint dumpType)
    {
        FileStream? stream = null;
        try
        {
            var directory = Path.GetDirectoryName(path);
            if (!string.IsNullOrEmpty(directory)) Directory.CreateDirectory(directory);

            {
                stream = new FileStream(path, FileMode.Create, FileAccess.Write, FileShare.None);
                var handle = process.Handle;
                if (handle == IntPtr.Zero)
                {
                    return new MiniDumpResult(false, false, 0, "核心进程句柄为空");
                }

                var ok = MiniDumpWriteDump(
                    handle,
                    (uint)process.Id,
                    stream.SafeFileHandle,
                    dumpType,
                    IntPtr.Zero,
                    IntPtr.Zero,
                    IntPtr.Zero);
                if (!ok)
                {
                    var error = new Win32Exception(Marshal.GetLastWin32Error());
                    stream.Dispose();
                    stream = null;
                    TryDelete(path);
                    return new MiniDumpResult(false, false, 0,
                        $"MiniDumpWriteDump 失败（type=0x{dumpType:X}）：{error.Message}")
                        { OsError = error.NativeErrorCode };
                }
            }

            stream.Dispose();
            stream = null;
            var bytes = new FileInfo(path).Length;
            if (bytes <= 0)
            {
                TryDelete(path);
                return new MiniDumpResult(false, false, 0, "MiniDumpWriteDump 返回成功但文件是空的");
            }

            _log($"[shell] 已写核心 dump：{path}（{bytes} 字节，type=0x{dumpType:X}）");
            return new MiniDumpResult(true, false, bytes, $"{bytes} 字节（type=0x{dumpType:X}）");
        }
        catch (Exception e)
        {
            stream?.Dispose();
            TryDelete(path);
            return new MiniDumpResult(false, false, 0, $"dump 异常：{e.GetType().Name}: {e.Message}")
                { OsError = ErrorCode(e) };
        }
    }

    private static int? ErrorCode(Exception error) =>
        error is Win32Exception win32 ? win32.NativeErrorCode :
        error is IOException or UnauthorizedAccessException ? error.HResult & 0xffff : null;

    private static void TryDelete(string path)
    {
        try
        {
            if (File.Exists(path)) File.Delete(path);
        }
        catch
        {
            // 删不掉就留着（半截文件比没有更糟，但删除失败不该抛）。
        }
    }

    [DllImport("dbghelp.dll", SetLastError = true)]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool MiniDumpWriteDump(
        IntPtr process,
        uint processId,
        SafeFileHandle file,
        uint dumpType,
        IntPtr exceptionParam,
        IntPtr userStreamParam,
        IntPtr callbackParam);
}
