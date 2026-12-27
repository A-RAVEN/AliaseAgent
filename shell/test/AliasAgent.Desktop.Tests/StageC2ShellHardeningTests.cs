using System.Diagnostics;
using System.Net;
using System.Net.Sockets;
using System.Net.WebSockets;
using System.Text;
using System.Text.Json;
using System.Windows.Forms;
using AliasAgent.Desktop;
using Xunit;

namespace AliasAgent.Desktop.Tests;

[Collection("WinFormsMessageLoop")]
public sealed class StageC2ShellHardeningTests
{
    private static int FreePort()
    {
        using var listener = new TcpListener(IPAddress.Loopback, 0);
        listener.Start();
        return ((IPEndPoint)listener.LocalEndpoint).Port;
    }

    private static async Task RunMockWsServerAsync(
        int port,
        Func<WebSocket, Task> handler,
        CancellationToken ct)
    {
        using var http = new HttpListener();
        http.Prefixes.Add($"http://127.0.0.1:{port}/");
        http.Start();
        using var reg = ct.Register(() => { try { http.Stop(); } catch { } });
        var ctx = await http.GetContextAsync().ConfigureAwait(false);
        var wsCtx = await ctx.AcceptWebSocketAsync(null).ConfigureAwait(false);
        using var ws = wsCtx.WebSocket;
        await handler(ws).ConfigureAwait(false);
    }

    private static async Task<string> ReceiveTextAsync(WebSocket ws, CancellationToken ct)
    {
        var buf = new byte[4096];
        using var ms = new MemoryStream();
        WebSocketReceiveResult r;
        do
        {
            r = await ws.ReceiveAsync(buf, ct).ConfigureAwait(false);
            ms.Write(buf, 0, r.Count);
        } while (!r.EndOfMessage);
        return Encoding.UTF8.GetString(ms.ToArray());
    }

    [Fact]
    public async Task CoreReadinessProbe_SkipsInterleavedAgentEventNotifications_AndMatchesId()
    {
        var port = FreePort();
        using var cts = new CancellationTokenSource(TimeSpan.FromSeconds(10));
        var server = RunMockWsServerAsync(port, async ws =>
        {
            var req = await ReceiveTextAsync(ws, cts.Token);
            Assert.Contains("\"core.ping\"", req);
            // Push two server notifications BEFORE replying to id=1
            var evt1 = Encoding.UTF8.GetBytes("{\"jsonrpc\":\"2.0\",\"method\":\"agent.event\",\"params\":{\"type\":\"chunk\"}}");
            var evt2 = Encoding.UTF8.GetBytes("{\"jsonrpc\":\"2.0\",\"id\":999,\"result\":{\"ok\":false}}");
            var reply = Encoding.UTF8.GetBytes("{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{\"ok\":true,\"launchId\":\"L1\"}}");
            await ws.SendAsync(evt1, WebSocketMessageType.Text, true, cts.Token);
            await ws.SendAsync(evt2, WebSocketMessageType.Text, true, cts.Token);
            await ws.SendAsync(reply, WebSocketMessageType.Text, true, cts.Token);
            // Wait until client closes after receiving the reply so we don't tear down HttpListener mid-read
            var drain = new byte[64];
            try { await ws.ReceiveAsync(drain, cts.Token); } catch { }
        }, cts.Token);

        var probe = new CoreReadinessProbe(expectedLaunchId: "L1");
        var attempt = await probe.AttemptOnceAsync(port, TimeSpan.FromSeconds(5), cts.Token);
        await server;

        Assert.True(attempt.Outcome == CoreReadinessProbe.AttemptOutcome.Ready,
            $"Expected Ready, got {attempt.Outcome} (failure={attempt.FailureCategory})");
    }

    [Fact]
    public async Task CoreReadinessProbe_RejectsOversizedResponse_Above64KiB()
    {
        var port = FreePort();
        using var cts = new CancellationTokenSource(TimeSpan.FromSeconds(10));
        var server = RunMockWsServerAsync(port, async ws =>
        {
            _ = await ReceiveTextAsync(ws, cts.Token);
            var huge = Encoding.UTF8.GetBytes(new string('X', 70000));
            await ws.SendAsync(huge, WebSocketMessageType.Text, true, cts.Token);
            var drain = new byte[64];
            try { await ws.ReceiveAsync(drain, cts.Token); } catch { }
        }, cts.Token);

        var probe = new CoreReadinessProbe();
        var attempt = await probe.AttemptOnceAsync(port, TimeSpan.FromSeconds(5), cts.Token);
        await server;

        Assert.Equal(CoreReadinessProbe.AttemptOutcome.NotReady, attempt.Outcome);
        Assert.Equal("Rpc.OversizedResponse", attempt.FailureCategory);
    }

    [Fact]
    public async Task CoreShutdownSender_SkipsNotifications_AndRejectsOversizedFrames()
    {
        // Case 1: skips agent.event notifications before matching ping (id=1) and shutdown (id=2)
        var port = FreePort();
        using var cts = new CancellationTokenSource(TimeSpan.FromSeconds(10));
        var server = RunMockWsServerAsync(port, async ws =>
        {
            _ = await ReceiveTextAsync(ws, cts.Token); // core.ping id=1
            await ws.SendAsync(Encoding.UTF8.GetBytes("{\"jsonrpc\":\"2.0\",\"method\":\"agent.event\",\"params\":{}}"),
                WebSocketMessageType.Text, true, cts.Token);
            await ws.SendAsync(Encoding.UTF8.GetBytes("{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{\"ok\":true,\"launchId\":\"S1\"}}"),
                WebSocketMessageType.Text, true, cts.Token);

            _ = await ReceiveTextAsync(ws, cts.Token); // core.shutdown id=2
            await ws.SendAsync(Encoding.UTF8.GetBytes("{\"jsonrpc\":\"2.0\",\"method\":\"agent.event\",\"params\":{\"kind\":\"tick\"}}"),
                WebSocketMessageType.Text, true, cts.Token);
            await ws.SendAsync(Encoding.UTF8.GetBytes("{\"jsonrpc\":\"2.0\",\"id\":2,\"result\":{\"ok\":true}}"),
                WebSocketMessageType.Text, true, cts.Token);
            try { await ws.CloseOutputAsync(WebSocketCloseStatus.NormalClosure, "done", cts.Token); } catch { }
        }, cts.Token);

        var sender = new WebSocketCoreShutdownSender(expectedLaunchId: "S1");
        var ok = await sender.RequestShutdownAsync(port, TimeSpan.FromSeconds(5), cts.Token);
        await server;
        Assert.True(ok);

        // Case 2: oversized frame (> 64 KiB) is rejected cleanly without unbounded buffering
        var port2 = FreePort();
        var bigServer = RunMockWsServerAsync(port2, async ws =>
        {
            _ = await ReceiveTextAsync(ws, cts.Token);
            var huge = Encoding.UTF8.GetBytes(new string('A', 70000));
            await ws.SendAsync(huge, WebSocketMessageType.Text, true, cts.Token);
        }, cts.Token);

        var sender2 = new WebSocketCoreShutdownSender();
        var ok2 = await sender2.RequestShutdownAsync(port2, TimeSpan.FromSeconds(5), cts.Token);
        await bigServer;
        Assert.False(ok2);
    }

    [Fact]
    public void CoreOutputDrain_EnqueueDoesNotBlock_WhileSlowSelfLogRunsOutsideLock()
    {
        var selfLogEntered = new ManualResetEventSlim(false);
        var releaseSelfLog = new ManualResetEventSlim(false);
        var drain = new CoreOutputDrain(
            sink: _ => { },
            selfLog: msg =>
            {
                if (msg.Contains(CoreHealthText.DrainDroppedReport))
                {
                    selfLogEntered.Set();
                    releaseSelfLog.Wait(TimeSpan.FromSeconds(5));
                }
            },
            capacity: 2,
            reportIntervalMs: 10);

        try
        {
            // Force queue overflow to trigger drop report
            for (var i = 0; i < 200; i++) drain.Enqueue($"line-{i}");
            Assert.True(selfLogEntered.Wait(TimeSpan.FromSeconds(5)), "Drop report selfLog should be triggered");

            // While selfLog is actively blocked, Enqueue must return immediately (not waiting on _gate)
            var sw = Stopwatch.StartNew();
            drain.Enqueue("must-not-block");
            sw.Stop();
            Assert.True(sw.ElapsedMilliseconds < 500, $"Enqueue blocked for {sw.ElapsedMilliseconds}ms while selfLog ran");
        }
        finally
        {
            releaseSelfLog.Set();
            drain.Dispose();
        }
    }

    [Fact]
    public async Task JobObject_SafeHandle_HandlesConcurrentMultiThreadDisposeSafely()
    {
        using var proc = Process.Start(new ProcessStartInfo
        {
            FileName = "cmd.exe",
            Arguments = "/c timeout /t 10 >nul",
            UseShellExecute = false,
            CreateNoWindow = true,
        })!;
        var job = JobObject.TryAttach(proc, _ => { });
        Assert.NotNull(job);
        try
        {
            var pids = job!.GetProcessIds();
            Assert.Contains(proc.Id, pids);
            Assert.True(job.Owns(proc));

            using var start = new ManualResetEventSlim(false);
            var tasks = new List<Task>();
            for (var r = 0; r < 4; r++)
            {
                tasks.Add(Task.Run(() =>
                {
                    start.Wait();
                    for (var i = 0; i < 100; i++)
                    {
                        _ = job.GetProcessIds();
                        _ = job.Owns(proc);
                    }
                }));
            }
            for (var d = 0; d < 4; d++)
            {
                tasks.Add(Task.Run(() =>
                {
                    start.Wait();
                    for (var i = 0; i < 20; i++) job.Dispose();
                }));
            }
            start.Set();
            await Task.WhenAll(tasks);

            Assert.Empty(job.GetProcessIds());
            Assert.False(job.Owns(proc));
        }
        finally
        {
            job?.Dispose();
            try { if (!proc.HasExited) proc.Kill(entireProcessTree: true); } catch { }
        }
    }

    [Fact]
    public async Task CoreLauncher_StopAsync_ClearsProcessReferenceAndDisposesExitedHandle()
    {
        var cmd = new CoreCommand
        {
            FileName = "cmd.exe",
            ArgumentList = ["/c", "timeout /t 10 >nul"],
            WorkingDirectory = Path.GetTempPath(),
            PreviewText = "cmd.exe /c timeout /t 10",
            Port = FreePort(),
        };
        var launcher = new CoreLauncher(
            cmd,
            _ => { },
            gracefulStop: (_, _, _) => Task.FromResult(false),
            gracefulStopTimeout: TimeSpan.FromMilliseconds(50),
            killTimeout: TimeSpan.FromSeconds(5));
        launcher.Start();
        var proc = launcher.Process;
        Assert.NotNull(proc);
        var safeHandle = proc!.SafeHandle;
        Assert.False(safeHandle.IsClosed);

        var report = await launcher.StopAsync(CancellationToken.None);

        Assert.True(report.Exited);
        Assert.Null(launcher.Process);
        Assert.True(safeHandle.IsClosed);
        Assert.Throws<InvalidOperationException>(() => _ = proc.Handle);
    }

    private sealed class CapturingSynchronizationContext : SynchronizationContext
    {
        public readonly List<Action> Posted = [];
        public override void Post(SendOrPostCallback d, object? state)
        {
            lock (Posted) Posted.Add(() => d(state));
        }
    }

    private sealed class NoopActivator : IWindowActivator
    {
        public bool AllowSetForegroundWindow(int pid) => true;
    }

    private static SingleInstance CreateIsolatedSingleInstance(ShellLogger logger, string tag)
    {
        var id = Guid.NewGuid().ToString("N");
        return new SingleInstance(
            logger.Write,
            new NoopActivator(),
            $@"Local\AliasAgent.C2.{tag}.Mutex.{id}",
            $@"Local\AliasAgent.C2.{tag}.Event.{id}",
            $@"Local\AliasAgent.C2.{tag}.State.{id}");
    }

    [Fact]
    public void ShellApplication_RefreshTrayMenu_DefersPreviousMenuDisposalAcrossClickUnwind()
    {
        Exception? threadError = null;
        var thread = new Thread(() =>
        {
            var prevCtx = SynchronizationContext.Current;
            var capturingCtx = new CapturingSynchronizationContext();
            SynchronizationContext.SetSynchronizationContext(capturingCtx);
            var tempLog = Path.Combine(Path.GetTempPath(), $"aliasagent-c2-tray-{Guid.NewGuid():N}.log");
            using var tray = new NotifyIcon();
            try
            {
                using var logger = new ShellLogger(tempLog);
                using var singleInstance = CreateIsolatedSingleInstance(logger, "Tray");
                using var app = new ShellApplication(
                    DesktopOptions.Parse(Array.Empty<string>()),
                    singleInstance,
                    logger,
                    startupOverride: () => Task.CompletedTask);
                app.UiMarshallerForTests.Capture();
                app.AttachTrayForTests(tray);
                app.RefreshTrayMenuForTests();
                var firstMenu = tray.ContextMenuStrip;
                Assert.NotNull(firstMenu);

                // Simulate a ToolStripMenuItem.Click handler synchronously invoking RefreshTrayMenu()
                var disposedDuringClick = false;
                var triggerItem = new ToolStripMenuItem("trigger");
                triggerItem.Click += (_, _) =>
                {
                    app.RefreshTrayMenuForTests();
                    disposedDuringClick = firstMenu!.IsDisposed;
                };
                firstMenu!.Items.Add(triggerItem);
                triggerItem.PerformClick();

                var secondMenu = tray.ContextMenuStrip;
                Assert.NotNull(secondMenu);
                Assert.NotSame(firstMenu, secondMenu);
                // Must NOT be disposed synchronously while Click is still unwinding
                Assert.False(disposedDuringClick);
                Assert.False(firstMenu.IsDisposed);
                Assert.NotEmpty(capturingCtx.Posted);

                // Flush deferred UI tick: previous menu is cleanly disposed, new menu remains live
                List<Action> callbacks;
                lock (capturingCtx.Posted) { callbacks = [.. capturingCtx.Posted]; capturingCtx.Posted.Clear(); }
                foreach (var cb in callbacks) cb();

                Assert.True(firstMenu.IsDisposed);
                Assert.False(secondMenu!.IsDisposed);
                tray.ContextMenuStrip = null;
                secondMenu.Dispose();
            }
            catch (Exception e)
            {
                threadError = e;
            }
            finally
            {
                SynchronizationContext.SetSynchronizationContext(prevCtx);
                try { File.Delete(tempLog); } catch { }
            }
        });
        thread.SetApartmentState(ApartmentState.STA);
        thread.Start();
        Assert.True(thread.Join(TimeSpan.FromSeconds(15)), "STA tray test timed out");
        if (threadError != null) throw threadError;
    }

    [Fact]
    public async Task ShellApplication_ConnectionOutageBalloon_MarshalsToUiThreadFromBackgroundThread()
    {
        var prevCtx = SynchronizationContext.Current;
        var capturingCtx = new CapturingSynchronizationContext();
        SynchronizationContext.SetSynchronizationContext(capturingCtx);
        var tempLog = Path.Combine(Path.GetTempPath(), $"aliasagent-c2-outage-{Guid.NewGuid():N}.log");
        try
        {
            using var logger = new ShellLogger(tempLog);
            using var singleInstance = CreateIsolatedSingleInstance(logger, "Outage");
            using var app = new ShellApplication(
                DesktopOptions.Parse(Array.Empty<string>()),
                singleInstance,
                logger,
                startupOverride: () => Task.CompletedTask);
            app.UiMarshallerForTests.Capture();

            // Invoke from a ThreadPool background thread (same threading model as CoreHealthWatchdogLoop)
            await Task.Run(() => app.ReportConnectionOutageBalloon("detail-for-outage")).ConfigureAwait(false);

            // Balloon must NOT have been shown synchronously on the background thread
            Assert.Null(app.LastBalloonForTests);
            Assert.Single(capturingCtx.Posted);

            // Executing the marshalled UI callback presents the warning balloon
            capturingCtx.Posted[0]();
            Assert.NotNull(app.LastBalloonForTests);
            Assert.Equal("本地核心连接异常", app.LastBalloonForTests!.Value.Title);
            Assert.Equal("detail-for-outage", app.LastBalloonForTests.Value.Text);
            Assert.Equal(ToolTipIcon.Warning, app.LastBalloonForTests.Value.Icon);
        }
        finally
        {
            SynchronizationContext.SetSynchronizationContext(prevCtx);
            try { File.Delete(tempLog); } catch { }
        }
    }

    [Fact]
    public async Task IncidentRecorder_CaptureAsync_CompletesAsyncNetstatCleanly()
    {
        var tempRoot = Path.Combine(Path.GetTempPath(), $"aliasagent-c2-inc-{Guid.NewGuid():N}");
        Directory.CreateDirectory(tempRoot);
        try
        {
            var paths = CoreHealthPaths.ForConfigDir(tempRoot);
            var recorder = new IncidentRecorder(paths, CoreHealthConfig.Defaults, _ => { },
                new MiniDumpWriter(_ => { }));
            var ctx = new IncidentContext
            {
                Category = "测试",
                CorePid = Environment.ProcessId,
                CorePort = 16706,
                ConsecutivePingFailures = 3,
                PingFailuresThreshold = 3,
                Heartbeat = HeartbeatReading.FromFile(paths.HeartbeatPath),
                HeartbeatStaleAfter = TimeSpan.FromSeconds(15),
                DetectedAt = DateTime.Now,
                JudgmentDetail = "test",
            };
            var evidence = await recorder.CaptureAsync(ctx, CancellationToken.None);
            Assert.True(evidence.Snapshot.Ok);
            Assert.True(File.Exists(evidence.SnapshotPath));
            var text = await File.ReadAllTextAsync(evidence.SnapshotPath);
            Assert.Contains("## netstat", text);
        }
        finally
        {
            try { Directory.Delete(tempRoot, recursive: true); } catch { }
        }
    }
}
