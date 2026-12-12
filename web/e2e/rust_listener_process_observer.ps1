$ErrorActionPreference = 'Stop'
[Console]::InputEncoding = [Text.UTF8Encoding]::new($false)
[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)

Add-Type -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.ComponentModel;
using System.Globalization;
using System.Runtime.InteropServices;
using System.Text;
using Microsoft.Win32.SafeHandles;

public static class ListenerProcessObserver {
    private const uint QueryLimitedInformation = 0x1000;
    private const uint Synchronize = 0x00100000;
    private const uint Terminate = 0x0001;
    private const uint WaitTimeout = 258;

    [StructLayout(LayoutKind.Sequential)]
    private struct BasicInformation {
        public IntPtr Reserved, PebAddress, Reserved2, Reserved3, ProcessId, ParentProcessId;
    }

    public sealed class Identity {
        public int ProcessId { get; set; }
        public long ParentProcessId { get; set; }
        public string ExecutablePath { get; set; }
        public string CreationDate { get; set; }
    }

    private sealed class TrackedProcess {
        public Identity Identity;
        public SafeProcessHandle Handle;
    }

    private static readonly Dictionary<int, TrackedProcess> Workers = new Dictionary<int, TrackedProcess>();

    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern SafeProcessHandle OpenProcess(uint access, bool inherit, int pid);
    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern uint WaitForSingleObject(SafeProcessHandle process, uint milliseconds);
    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern bool GetProcessTimes(SafeProcessHandle process, out long creation,
        out long exit, out long kernel, out long user);
    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    private static extern bool QueryFullProcessImageName(SafeProcessHandle process, uint flags,
        StringBuilder path, ref int size);
    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern bool TerminateProcess(SafeProcessHandle process, uint exitCode);
    [DllImport("ntdll.dll")]
    private static extern int NtQueryInformationProcess(SafeProcessHandle process, int informationClass,
        out BasicInformation information, int size, out int returnedSize);

    public static Identity Inspect(int pid) {
        using (var process = Open(pid, 0)) {
            return process == null ? null : Read(process, pid);
        }
    }

    public static Identity TrackWorker(int pid) {
        var process = Open(pid, Terminate);
        if (process == null) return null;
        try {
            var current = Read(process, pid);
            if (current == null) return null;
            Workers.Add(pid, new TrackedProcess { Identity = current, Handle = process });
            process = null;
            return current;
        } finally {
            if (process != null) process.Dispose();
        }
    }

    // A signalled retained handle observes the original process, even while Windows
    // refuses to open another handle to its PID during termination.
    public static bool WorkerRunning(int pid, long parentPid, string executable, string creationDate) {
        return IsRunning(FindWorker(pid, parentPid, executable, creationDate));
    }

    public static bool TerminateWorker(int pid, long parentPid, string executable, string creationDate) {
        var process = FindWorker(pid, parentPid, executable, creationDate);
        if (!IsRunning(process)) return false;
        if (TerminateProcess(process, 1)) return true;
        var error = new Win32Exception();
        if (!IsRunning(process)) return false;
        throw error;
    }

    private static SafeProcessHandle FindWorker(int pid, long parentPid, string executable, string creationDate) {
        TrackedProcess tracked;
        if (!Workers.TryGetValue(pid, out tracked) || tracked.Identity.ParentProcessId != parentPid ||
            tracked.Identity.CreationDate != creationDate ||
            !String.Equals(tracked.Identity.ExecutablePath, executable, StringComparison.OrdinalIgnoreCase)) {
            throw new InvalidOperationException("Worker identity did not match the retained process handle");
        }
        return tracked.Handle;
    }

    private static SafeProcessHandle Open(int pid, uint extraAccess) {
        if (pid <= 0) throw new ArgumentOutOfRangeException("pid");
        var handle = OpenProcess(QueryLimitedInformation | Synchronize | extraAccess, false, pid);
        int error = Marshal.GetLastWin32Error();
        if (!handle.IsInvalid) return handle;
        handle.Dispose();
        if (error == 87) return null; // ERROR_INVALID_PARAMETER: PID is no longer assigned.
        throw new Win32Exception(error);
    }

    private static bool IsRunning(SafeProcessHandle process) {
        uint result = WaitForSingleObject(process, 0);
        if (result == 0) return false;
        if (result == WaitTimeout) return true;
        throw new Win32Exception();
    }

    private static Identity Read(SafeProcessHandle process, int pid) {
        if (!IsRunning(process)) return null;
        long creation, exit, kernel, user;
        if (!GetProcessTimes(process, out creation, out exit, out kernel, out user)) {
            var error = new Win32Exception();
            if (!IsRunning(process)) return null;
            throw error;
        }
        var path = new StringBuilder(32768);
        int length = path.Capacity;
        if (!QueryFullProcessImageName(process, 0, path, ref length)) {
            var error = new Win32Exception();
            if (!IsRunning(process)) return null;
            throw error;
        }
        BasicInformation information;
        int returnedSize;
        int status = NtQueryInformationProcess(process, 0, out information,
            Marshal.SizeOf(typeof(BasicInformation)), out returnedSize);
        if (!IsRunning(process)) return null;
        if (status != 0 || returnedSize != Marshal.SizeOf(typeof(BasicInformation)) ||
            information.ProcessId.ToInt64() != pid || creation <= 0 || length <= 0) {
            throw new InvalidOperationException("Incomplete Windows process identity; NTSTATUS " + status.ToString("X8"));
        }
        return new Identity {
            ProcessId = pid,
            ParentProcessId = information.ParentProcessId.ToInt64(),
            ExecutablePath = path.ToString(),
            CreationDate = creation.ToString(CultureInfo.InvariantCulture),
        };
    }
}
'@

[Console]::WriteLine('{"ready":true}')
while ($null -ne ($line = [Console]::ReadLine())) {
    $request = $null
    try {
        $request = ConvertFrom-Json -InputObject $line
        $value = switch ($request.operation) {
            'inspect' { [ListenerProcessObserver]::Inspect([int]$request.pid) }
            'track' { [ListenerProcessObserver]::TrackWorker([int]$request.pid) }
            'running' {
                [ListenerProcessObserver]::WorkerRunning([int]$request.pid, [long]$request.parentPid,
                    [string]$request.executable, [string]$request.creationDate)
            }
            'terminate' {
                [ListenerProcessObserver]::TerminateWorker([int]$request.pid, [long]$request.parentPid,
                    [string]$request.executable, [string]$request.creationDate)
            }
            default { throw 'Unknown process observer operation' }
        }
        [Console]::WriteLine((ConvertTo-Json -InputObject @{ id = $request.id; value = $value } -Compress))
    } catch {
        [Console]::WriteLine((ConvertTo-Json -InputObject @{ id = $request.id; error = $_.Exception.Message } -Compress))
    }
}
