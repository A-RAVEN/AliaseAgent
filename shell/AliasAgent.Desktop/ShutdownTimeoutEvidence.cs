using System.ComponentModel;
using System.Diagnostics;
using System.Net;
using System.Net.NetworkInformation;
using System.Text.Json;

namespace AliasAgent.Desktop;

internal static class ShutdownTimeoutEvidence
{
    internal static string Capture(
        CoreCommand command, Process root, JobObject? job, bool? acknowledged, string origin,
        Func<Process, string, uint, MiniDumpResult>? writeDump = null)
    {
        var directory = Directory.CreateTempSubdirectory("AliasAgent-shutdown-").FullName;
        var arguments = command.ArgumentList;
        var worker = WorkerName(command);
        var lockPath = ValueAfter("--lock", arguments);
        var observations = new List<ProcessEvidence>();
        writeDump ??= new MiniDumpWriter().Write;
        string? enumerationError = null;
        int? enumerationOsError = null;
        IReadOnlyList<int> ids = [];
        if (job != null)
        {
            try { ids = job.GetProcessIds(); }
            catch (Win32Exception e)
            {
                enumerationError = nameof(Win32Exception);
                enumerationOsError = e.NativeErrorCode;
            }
        }
        else enumerationError = "job-unavailable";

        var rootId = root.Id;
        var listener = ObservePort(command.Port);
        var lockState = ObserveLock(lockPath);
        foreach (var pid in ids.Prepend(rootId).Distinct())
        {
            var role = pid == rootId ? worker == null ? "core" : "host" : "job-child";
            try
            {
                using var other = pid == rootId ? null : Process.GetProcessById(pid);
                var process = other ?? root;
                if (process.HasExited)
                {
                    observations.Add(new(pid, role, "exited", null, null, null, null, 0));
                    continue;
                }
                if (job == null || !job.Owns(process))
                {
                    observations.Add(new(pid, role, "ownership-unverified", null, null, null, null, 0));
                    continue;
                }
                if (pid != rootId)
                {
                    if (!string.Equals(process.ProcessName, worker, StringComparison.OrdinalIgnoreCase))
                        continue;
                    if (command.NativeWorker && !string.Equals(process.MainModule?.FileName,
                            WorkerPath(command), StringComparison.OrdinalIgnoreCase))
                    {
                        observations.Add(new(pid, role, "worker-path-mismatch", null, null, null, null, 0));
                        continue;
                    }
                    role = "worker";
                }
                DateTime? started = null;
                try { started = process.StartTime.ToUniversalTime(); }
                catch (SystemException) { }
                var file = $"{role}-{pid}.dmp";
                var result = writeDump(process, Path.Combine(directory, file), MiniDumpWriter.ProductionDumpType);
                observations.Add(new(pid, role, "observed-alive", started, result.Ok ? file : null,
                    result.Ok ? "written" : result.Skipped ? "skipped" : "failed", result.OsError, result.Bytes));
            }
            catch (Exception exception)
            {
                observations.Add(new(pid, role, "unavailable", null, null, exception.GetType().Name,
                    exception is Win32Exception win32 ? win32.NativeErrorCode : null, 0));
            }
        }

        var summary = new
        {
            observedAtUtc = DateTime.UtcNow,
            origin,
            classification = acknowledged == true ? "shutdown-acknowledged-exit-timeout" : "shutdown-exit-timeout",
            acknowledged,
            port = command.Port,
            loopbackListener = listener,
            lockState,
            enumerationError,
            enumerationOsError,
            processes = observations,
        };
        File.WriteAllText(Path.Combine(directory, "incident.json"),
            JsonSerializer.Serialize(summary, new JsonSerializerOptions { WriteIndented = true }));
        return directory;
    }

    internal static string? WorkerPath(CoreCommand command) => ValueAfter("--worker", command.ArgumentList);

    internal static string? WorkerName(CoreCommand command) => Path.GetFileNameWithoutExtension(WorkerPath(command));

    private static string? ValueAfter(string option, IReadOnlyList<string>? arguments)
    {
        if (arguments == null) return null;
        for (var index = 0; index < arguments.Count - 1; index++)
            if (arguments[index] == option) return arguments[index + 1];
        return null;
    }

    private static string ObservePort(int port)
    {
        try
        {
            return IPGlobalProperties.GetIPGlobalProperties().GetActiveTcpListeners()
                .Any(endpoint => endpoint.Port == port && IPAddress.IsLoopback(endpoint.Address))
                ? "listening" : "not-listening";
        }
        catch (NetworkInformationException) { return "unavailable"; }
    }

    private static string ObserveLock(string? path)
    {
        if (path == null) return "unavailable";
        try
        {
            using var stream = new FileStream(path, FileMode.Open, FileAccess.ReadWrite, FileShare.ReadWrite);
            stream.Lock(0, 1);
            stream.Unlock(0, 1);
            return "available";
        }
        catch (FileNotFoundException) { return "missing"; }
        catch (IOException e) when ((e.HResult & 0xffff) is 32 or 33) { return "held-or-shared-denied"; }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException) { return "unavailable"; }
    }

    private sealed record ProcessEvidence(int Pid, string Role, string State, DateTime? StartedAtUtc,
        string? Dump, string? DumpStatus, int? OsError, long Bytes);
}
