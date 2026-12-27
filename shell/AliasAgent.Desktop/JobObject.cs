using System.Diagnostics;
using System.Runtime.InteropServices;
using Microsoft.Win32.SafeHandles;

namespace AliasAgent.Desktop;

/// <summary>
/// 防孤儿：把核心子进程放进一个 Job Object，并设置 `KILL_ON_JOB_CLOSE`
/// （change `windows-desktop-shell` D3 第 5 步 / 任务 4.2）。
///
/// 效果：壳进程无论正常退出还是崩溃，最后一个 Job 句柄一关，**内核**直接终止核心
/// 进程树 —— 不会出现「壳崩了，核心成孤儿继续占着固定端口」。
///
/// 句柄作为**字段**持有（与互斥体一样，防 GC 提前回收把兜底提前触发）。
/// 已知限制：若将来给核心进程设置 breakaway 就会脱离这个 Job，本 change 不设。
/// </summary>
public sealed class JobObject : IDisposable
{
    private const int JobObjectExtendedLimitInformation = 9;
    private const int JobObjectBasicAccountingInformation = 1;
    private const int JobObjectBasicProcessIdList = 3;
    private const uint JobObjectLimitKillOnJobClose = 0x2000;

    private sealed class SafeJobHandle : SafeHandleZeroOrMinusOneIsInvalid
    {
        public SafeJobHandle() : base(ownsHandle: true) { }
        public SafeJobHandle(IntPtr preexistingHandle) : base(ownsHandle: true) => SetHandle(preexistingHandle);
        protected override bool ReleaseHandle() => CloseHandle(handle);
    }

    private readonly SafeJobHandle _handle;

    private JobObject(SafeJobHandle handle)
    {
        _handle = handle;
    }

    /// <summary>
    /// 把进程加入新建的 Job Object。失败返回 null（**不**因此拦住启动：那会变成
    /// 「一个可选兜底失败就起不来」；失败必须写日志说明关联结果）。
    /// </summary>
    public static JobObject? TryAttach(Process process, Action<string> log)
    {
        SafeJobHandle? handle = null;
        try
        {
            var raw = CreateJobObjectW(IntPtr.Zero, null);
            if (raw == IntPtr.Zero)
            {
                log($"[shell] Job Object 创建失败（Win32 错误 {Marshal.GetLastWin32Error()}）：" +
                    "核心不使用 KILL_ON_JOB_CLOSE 兜底");
                return null;
            }
            handle = new SafeJobHandle(raw);

            var info = new JobObjectExtendedLimitInformationNative
            {
                BasicLimitInformation = new JobObjectBasicLimitInformation
                {
                    LimitFlags = JobObjectLimitKillOnJobClose,
                },
            };
            var size = Marshal.SizeOf<JobObjectExtendedLimitInformationNative>();
            var infoPointer = Marshal.AllocHGlobal(size);
            try
            {
                Marshal.StructureToPtr(info, infoPointer, false);
                if (!SetInformationJobObject(handle, JobObjectExtendedLimitInformation, infoPointer, (uint)size))
                {
                    log($"[shell] Job Object 设置 KILL_ON_JOB_CLOSE 失败（Win32 错误 " +
                        $"{Marshal.GetLastWin32Error()}）：核心不使用该兜底");
                    handle.Dispose();
                    return null;
                }
            }
            finally
            {
                Marshal.FreeHGlobal(infoPointer);
            }

            if (!AssignProcessToJobObject(handle, process.Handle))
            {
                log($"[shell] 核心加入 Job Object 失败（pid={process.Id}，Win32 错误 " +
                    $"{Marshal.GetLastWin32Error()}）：核心不使用该兜底");
                handle.Dispose();
                return null;
            }

            log($"[shell] 核心已加入 Job Object（pid={process.Id}，KILL_ON_JOB_CLOSE）");
            var job = new JobObject(handle);
            handle = null;
            return job;
        }
        catch (Exception e)
        {
            log($"[shell] Job Object 关联异常：{e.Message}（核心不使用该兜底）");
            handle?.Dispose();
            return null;
        }
    }

    public void Dispose()
    {
        _handle.Dispose();
    }

    internal IReadOnlyList<int> GetProcessIds()
    {
        if (_handle.IsClosed || _handle.IsInvalid) return Array.Empty<int>();
        for (var entries = 8; ; entries = checked(entries * 2))
        {
            var bytes = checked(8 + entries * IntPtr.Size);
            var list = Marshal.AllocHGlobal(bytes);
            try
            {
                if (QueryProcessIdList(_handle, JobObjectBasicProcessIdList, list, (uint)bytes, IntPtr.Zero))
                {
                    var count = Marshal.ReadInt32(list, 4);
                    var pids = new int[count];
                    for (var index = 0; index < count; index++)
                        pids[index] = checked((int)Marshal.ReadIntPtr(list, 8 + index * IntPtr.Size).ToInt64());
                    return pids;
                }
                var error = Marshal.GetLastWin32Error();
                if (error != 234) throw new System.ComponentModel.Win32Exception(error);
            }
            catch (ObjectDisposedException)
            {
                return Array.Empty<int>();
            }
            finally { Marshal.FreeHGlobal(list); }
        }
    }

    internal bool Owns(Process process)
    {
        if (_handle.IsClosed || _handle.IsInvalid) return false;
        try
        {
            if (!IsProcessInJob(process.Handle, _handle, out var belongs))
                throw new System.ComponentModel.Win32Exception(Marshal.GetLastWin32Error());
            return belongs;
        }
        catch (ObjectDisposedException)
        {
            return false;
        }
    }

    internal async Task<bool> TerminateAndWaitAsync(TimeSpan timeout, Action<string> log)
    {
        if (_handle.IsClosed || _handle.IsInvalid) return true;
        var elapsed = Stopwatch.StartNew();
        var terminate = true;
        do
        {
            JobAccountingInformation accounting;
            try
            {
                if (!QueryInformationJobObject(_handle, JobObjectBasicAccountingInformation, out accounting,
                        (uint)Marshal.SizeOf<JobAccountingInformation>(), IntPtr.Zero))
                {
                    log($"[shell] 读取 Job 活跃进程数失败（Win32 错误 {Marshal.GetLastWin32Error()}）");
                    return false;
                }
            }
            catch (ObjectDisposedException)
            {
                return true;
            }
            if (accounting.ActiveProcesses == 0)
            {
                log($"[shell] Job 进程树已退出（检查耗时 {elapsed.ElapsedMilliseconds}ms）");
                return true;
            }
            if (terminate)
            {
                terminate = false;
                try
                {
                    if (!TerminateJobObject(_handle, 1))
                    {
                        log($"[shell] 终止 Job 进程树失败（Win32 错误 {Marshal.GetLastWin32Error()}）");
                        return false;
                    }
                }
                catch (ObjectDisposedException)
                {
                    return true;
                }
            }
            var remaining = timeout - elapsed.Elapsed;
            if (remaining <= TimeSpan.Zero) break;
            await Task.Delay(remaining < TimeSpan.FromMilliseconds(50) ? remaining : TimeSpan.FromMilliseconds(50))
                .ConfigureAwait(false);
        } while (true);
        log("[shell] 未能在限时内确认 Job 进程树退出");
        return false;
    }

    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    private static extern IntPtr CreateJobObjectW(IntPtr attributes, string? name);

    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern bool SetInformationJobObject(
        SafeJobHandle job, int infoClass, IntPtr info, uint length);

    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern bool AssignProcessToJobObject(SafeJobHandle job, IntPtr process);

    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern bool QueryInformationJobObject(SafeJobHandle job, int infoClass,
        out JobAccountingInformation info, uint length, IntPtr returnLength);

    [DllImport("kernel32.dll", EntryPoint = "QueryInformationJobObject", SetLastError = true)]
    private static extern bool QueryProcessIdList(SafeJobHandle job, int infoClass,
        IntPtr info, uint length, IntPtr returnLength);

    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern bool IsProcessInJob(IntPtr process, SafeJobHandle job, out bool result);

    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern bool TerminateJobObject(SafeJobHandle job, uint exitCode);

    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern bool CloseHandle(IntPtr handle);

    [StructLayout(LayoutKind.Sequential)]
    private struct JobAccountingInformation
    {
        public long TotalUserTime;
        public long TotalKernelTime;
        public long ThisPeriodTotalUserTime;
        public long ThisPeriodTotalKernelTime;
        public uint TotalPageFaultCount;
        public uint TotalProcesses;
        public uint ActiveProcesses;
        public uint TotalTerminatedProcesses;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct JobObjectBasicLimitInformation
    {
        public long PerProcessUserTimeLimit;
        public long PerJobUserTimeLimit;
        public uint LimitFlags;
        public UIntPtr MinimumWorkingSetSize;
        public UIntPtr MaximumWorkingSetSize;
        public uint ActiveProcessLimit;
        public UIntPtr Affinity;
        public uint PriorityClass;
        public uint SchedulingClass;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct IoCounters
    {
        public ulong ReadOperationCount;
        public ulong WriteOperationCount;
        public ulong OtherOperationCount;
        public ulong ReadTransferCount;
        public ulong WriteTransferCount;
        public ulong OtherTransferCount;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct JobObjectExtendedLimitInformationNative
    {
        public JobObjectBasicLimitInformation BasicLimitInformation;
        public IoCounters IoInfo;
        public UIntPtr ProcessMemoryLimit;
        public UIntPtr JobMemoryLimit;
        public UIntPtr PeakProcessMemoryUsed;
        public UIntPtr PeakJobMemoryUsed;
    }
}
