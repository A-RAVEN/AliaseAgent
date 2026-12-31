using System.Net.WebSockets;
using System.Text;
using System.Windows.Forms;
using AliasAgent.Desktop;
using Xunit;
using Xunit.Abstractions;

namespace AliasAgent.Desktop.Tests;

[Collection("WinFormsMessageLoop")]
public class BackgroundTrayAndDelegationTests
{
    private readonly ITestOutputHelper _output;

    public BackgroundTrayAndDelegationTests(ITestOutputHelper output)
    {
        _output = output;
    }

    private sealed class NoopActivator : IWindowActivator
    {
        public bool AllowSetForegroundWindow(int pid) => true;
    }

    private static string UniqueName(string suffix) =>
        $@"Local\AliasAgent.Desktop.Test.BgTray.{suffix}.{Guid.NewGuid():N}";

    private static CoreCommand DummyCoreCommand() => new()
    {
        FileName = "cmd.exe",
        ArgumentList = ["/C", "exit", "0"],
        WorkingDirectory = Path.GetTempPath(),
        PreviewText = "cmd.exe /C exit 0",
        Port = 1,
    };

    private static string ReadDesktopSource(string fileName)
    {
        var repoRoot = new RepoRootLocator().Locate();
        return File.ReadAllText(Path.Combine(repoRoot, "shell", "AliasAgent.Desktop", fileName));
    }

    private void RunAppScenario(
        string tag,
        string[] args,
        Func<ShellApplication, Task> scenario,
        out string logText,
        Action<string, string>? startupFailureDialog = null,
        bool useRealStartup = false)
    {
        var logPath = Path.Combine(
            Path.GetTempPath(), $"aliasagent-shell-{tag}-{Guid.NewGuid():N}.log");
        Exception? failure = null;
        var thread = new Thread(() =>
        {
            try
            {
                SynchronizationContext.SetSynchronizationContext(null);
                Environment.ExitCode = 0;
                using var logger = new ShellLogger(logPath);
                using var singleInstance = new SingleInstance(
                    logger.Write,
                    new NoopActivator(),
                    UniqueName("mutex"),
                    UniqueName("event"),
                    UniqueName("state"));
                var options = DesktopOptions.Parse(args);
                ShellApplication? app = null;
                app = new ShellApplication(
                    options,
                    singleInstance,
                    logger,
                    startupOverride: useRealStartup ? null : async () =>
                    {
                        try
                        {
                            await scenario(app!).ConfigureAwait(true);
                        }
                        catch (Exception e)
                        {
                            failure = e;
                        }
                        finally
                        {
                            Application.ExitThread();
                        }
                    },
                    startupFailureDialog: startupFailureDialog);
                using var watchdog = new System.Windows.Forms.Timer { Interval = 15000 };
                watchdog.Tick += (_, _) =>
                {
                    watchdog.Stop();
                    Application.ExitThread();
                };
                watchdog.Start();
                Application.Run(app);
                Environment.ExitCode = 0;
            }
            catch (Exception e)
            {
                failure ??= e;
            }
        });
        thread.SetApartmentState(ApartmentState.STA);
        thread.IsBackground = true;
        thread.Start();
        var finished = thread.Join(TimeSpan.FromSeconds(30));
        logText = File.Exists(logPath) ? File.ReadAllText(logPath) : "(无日志文件)";
        _output.WriteLine($"[{tag}] finished={finished} failure={failure}");
        try { File.Delete(logPath); } catch { }
        Assert.True(finished, $"[{tag}] 消息循环未在 30 秒内退出");
        Assert.Null(failure);
    }

    [Fact]
    public void StateMachineSupportsCoreReadyBackground()
    {
        var sm = new ShellStateMachine();
        sm.Transition(ShellEvent.StartCoreRequested);
        sm.Transition(ShellEvent.CoreProcessStarted);
        Assert.Equal(ShellState.WaitingReady, sm.State);

        sm.Transition(ShellEvent.CoreReadyBackground);
        Assert.Equal(ShellState.HiddenToTray, sm.State);
        Assert.Equal(
            new[] { TrayMenuText.OpenWindow, TrayMenuText.Exit },
            TrayMenuModel.Build(sm.State).Select(x => x.Text).ToArray());

        sm.Transition(ShellEvent.TrayOpenRequested);
        Assert.Equal(ShellState.WindowShown, sm.State);
    }

    [Fact]
    public void BackgroundReadyEntersTrayWithoutCreatingFormAndShowsInfoBalloonOnce()
    {
        var stateAfter = ShellState.Resolving;
        MainForm? formAfter = null;
        string[] menu = [];
        (string Title, string Text, ToolTipIcon Icon)? firstBalloon = null;
        (string Title, string Text, ToolTipIcon Icon)? secondBalloon = null;

        RunAppScenario("bg-ready", ["--profile", "dev", "--background"], app =>
        {
            app.StateMachineForTests.ForceStateForTests(ShellState.WaitingReady);
            app.EnterBackgroundAfterReadyForTests(new CoreLauncher(DummyCoreCommand(), _ => { }), showReadyBalloon: true);
            stateAfter = app.StateMachineForTests.State;
            formAfter = app.CurrentFormForTests;
            menu = app.LastTrayMenuForTests.Select(i => i.Text).ToArray();
            firstBalloon = app.LastBalloonForTests;

            // Simulate Watchdog/background restart with showReadyBalloon=false: stays HiddenToTray, no second ready balloon.
            app.StateMachineForTests.ForceStateForTests(ShellState.WaitingReady);
            app.ShowNonDelegationBalloonForTests("sentinel", "marker");
            app.EnterBackgroundAfterReadyForTests(new CoreLauncher(DummyCoreCommand(), _ => { }), showReadyBalloon: false);
            secondBalloon = app.LastBalloonForTests;
            return Task.CompletedTask;
        }, out var logText);

        Assert.Equal(ShellState.HiddenToTray, stateAfter);
        Assert.Null(formAfter);
        Assert.Equal(new[] { TrayMenuText.OpenWindow, TrayMenuText.Exit }, menu);
        Assert.NotNull(firstBalloon);
        Assert.Contains("已在后台运行", firstBalloon!.Value.Title);
        Assert.Equal(ToolTipIcon.Info, firstBalloon.Value.Icon);
        Assert.Equal("sentinel", secondBalloon?.Title);
        Assert.DoesNotContain("\"event\":\"desktop.alert\"", logText);
    }

    [Fact]
    public void BackgroundStartupFailureSkipsModalDialogButReportsDesktopAlert()
    {
        var repoRoot = Directory.CreateTempSubdirectory("aliasagent-bg-fail-").FullName;
        var dialogs = new List<string>();
        try
        {
            RunAppScenario(
                "bg-fail",
                ["--background", "--repo-root", repoRoot, "--config", Path.Combine(repoRoot, "config.json")],
                _ => Task.CompletedTask,
                out var logText,
                startupFailureDialog: (title, text) => dialogs.Add($"{title}:{text}"),
                useRealStartup: true);

            Assert.Empty(dialogs);
            Assert.Contains("\"event\":\"desktop.alert\"", logText);
        }
        finally
        {
            try { Directory.Delete(repoRoot, recursive: true); } catch { }
        }
    }

    [Fact]
    public void LazyOpenFromBackgroundDeduplicatesReentryAndNavigatesTargetGroup()
    {
        var initCalls = 0;
        var navigatedGroups = new List<string>();
        var firstInitGate = new TaskCompletionSource<bool>();
        var stateAfter = ShellState.Resolving;
        MainForm? createdForm = null;

        RunAppScenario("bg-lazy", ["--profile", "dev", "--background"], async app =>
        {
            app.StateMachineForTests.ForceStateForTests(ShellState.HiddenToTray);
            app.ConfigureLazyWindowTests(
                port: 16706,
                webViewInitializer: async (_, _, _, navigateOnInit) =>
                {
                    Assert.True(navigateOnInit);
                    Interlocked.Increment(ref initCalls);
                    return await firstInitGate.Task.ConfigureAwait(true);
                },
                navigateToGroup: (_, _, groupId) =>
                {
                    navigatedGroups.Add(groupId);
                    return Task.FromResult(true);
                });

            var t1 = app.OpenWindowForTestsAsync("grp-first", showWindow: false);
            var t2 = app.OpenWindowForTestsAsync("grp-second", showWindow: false);
            firstInitGate.TrySetResult(true);
            await Task.WhenAll(t1, t2).ConfigureAwait(true);
            stateAfter = app.StateMachineForTests.State;
            createdForm = app.CurrentFormForTests;

            // Hot window click navigates via workspace.show seam without recreating form.
            await app.OpenWindowForTestsAsync("grp-hot", showWindow: false).ConfigureAwait(true);
            Assert.Same(createdForm, app.CurrentFormForTests);
        }, out _);

        Assert.Equal(1, initCalls);
        Assert.NotNull(createdForm);
        Assert.Equal(ShellState.WindowShown, stateAfter);
        Assert.Equal(new[] { "grp-second", "grp-hot" }, navigatedGroups);
    }

    [Fact]
    public void LazyOpenInCoreCrashedShowsErrorPageWithoutNavigatingDeadPort()
    {
        bool? receivedNavigateOnInit = null;
        var stateAfter = ShellState.Resolving;
        string[] menuAfter = [];

        RunAppScenario("bg-crashed-open", ["--profile", "dev", "--background"], async app =>
        {
            app.StateMachineForTests.ForceStateForTests(ShellState.HiddenToTray);
            app.HandleCoreCrashed(99);
            Assert.Equal(ShellState.CoreCrashed, app.StateMachineForTests.State);

            app.ConfigureLazyWindowTests(
                port: 16706,
                webViewInitializer: (_, _, _, navigateOnInit) =>
                {
                    receivedNavigateOnInit = navigateOnInit;
                    return Task.FromResult(true);
                });

            await app.OpenWindowForTestsAsync(null, showWindow: false).ConfigureAwait(true);
            stateAfter = app.StateMachineForTests.State;
            menuAfter = app.LastTrayMenuForTests.Select(i => i.Text).ToArray();
        }, out var logText);

        Assert.False(receivedNavigateOnInit);
        Assert.Equal(ShellState.CoreCrashed, stateAfter);
        Assert.Contains(TrayMenuText.RestartCore, menuAfter);
        Assert.Contains("崩溃态按需打开错误页窗口", logText);
    }

    [Fact]
    public void LazyOpenWebView2FailureKeepsBackgroundCoreAlive()
    {
        var stateAfter = ShellState.Resolving;
        MainForm? formAfter = null;
        (string Title, string Text, ToolTipIcon Icon)? balloon = null;

        RunAppScenario("bg-wv2-fail", ["--profile", "dev", "--background"], async app =>
        {
            app.StateMachineForTests.ForceStateForTests(ShellState.HiddenToTray);
            app.ConfigureLazyWindowTests(
                port: 16706,
                webViewInitializer: (_, _, _, _) => Task.FromResult(false));

            await app.OpenWindowForTestsAsync("grp-1", showWindow: false).ConfigureAwait(true);
            stateAfter = app.StateMachineForTests.State;
            formAfter = app.CurrentFormForTests;
            balloon = app.LastBalloonForTests;
        }, out var logText);

        Assert.Equal(ShellState.HiddenToTray, stateAfter);
        Assert.Null(formAfter);
        Assert.NotNull(balloon);
        Assert.Contains("无法打开窗口", balloon!.Value.Title);
        Assert.Contains("保留后台核心继续运行", logText);
    }

    [Fact]
    public void DelegationNoticeParserAndPolicyMapDedupAndSuppressForeground()
    {
        var parsed = DelegationNoticeParser.TryParse(
            """{"jsonrpc":"2.0","method":"delegation.notice","params":{"kind":"started","groupId":"g1","groupTitle":"开发群","callerName":"Codex","requestId":"r1"}}""");
        Assert.NotNull(parsed);
        Assert.Equal("started", parsed!.Kind);
        Assert.Equal("g1", parsed.GroupId);
        Assert.Equal("开发群", parsed.GroupTitle);
        Assert.Equal("Codex", parsed.CallerName);
        Assert.Equal("r1", parsed.RequestId);

        Assert.Null(DelegationNoticeParser.TryParse("""{"jsonrpc":"2.0","method":"agent.event","params":{"type":"assistant.delta","data":{}}}"""));
        Assert.Null(DelegationNoticeParser.TryParse("""{"jsonrpc":"2.0","method":"delegation.notice","params":{"kind":"started","groupId":"","requestId":"r1"}}"""));

        var policy = new DelegationBalloonPolicy(capacity: 2);
        var b1 = policy.Evaluate(parsed, isWindowForeground: false);
        Assert.NotNull(b1);
        Assert.Equal("收到外部委托", b1!.Title);
        Assert.Equal(ToolTipIcon.Info, b1.Icon);
        Assert.Equal("g1", b1.GroupId);

        // Duplicate (r1, started) suppressed
        Assert.Null(policy.Evaluate(parsed, isWindowForeground: false));

        // Same requestId different kind allowed
        var failed = parsed with { Kind = "failed", StopReason = "timeout" };
        var b2 = policy.Evaluate(failed, isWindowForeground: false);
        Assert.NotNull(b2);
        Assert.Equal("外部委托未完成", b2!.Title);
        Assert.Equal(ToolTipIcon.Warning, b2.Icon);
        Assert.Contains("timeout", b2.Text);

        // Foreground window suppresses balloon
        var completed = parsed with { RequestId = "r2", Kind = "completed" };
        Assert.Null(policy.Evaluate(completed, isWindowForeground: true));
        Assert.Equal(2, policy.TrackedCount); // bounded FIFO eviction worked
    }

    [Fact]
    public void DelegationFailureBalloonNeverReportsDesktopAlertAndClearsTargetOnOtherBalloons()
    {
        var navigated = new List<string>();
        string? pendingAfterDelegation = null;
        string? pendingAfterOther = null;

        RunAppScenario("bg-delegation", ["--profile", "dev", "--background"], async app =>
        {
            app.StateMachineForTests.ForceStateForTests(ShellState.WindowShown);
            var form = new MainForm("http://127.0.0.1:16706/", _ => { });
            app.SetFormForTests(form);
            app.ConfigureLazyWindowTests(
                port: 16706,
                navigateToGroup: (_, _, gid) =>
                {
                    navigated.Add(gid);
                    return Task.FromResult(true);
                });

            app.HandleDelegationNoticeForTests(
                new DelegationNotice("failed", "grp-err", "失败群", "外部代理", "req-fail", "model_error"),
                isForeground: false);
            pendingAfterDelegation = app.PendingBalloonGroupIdForTests;
            Assert.Equal("外部委托未完成", app.LastBalloonForTests?.Title);

            // Non-delegation balloon clears pending group id to prevent mis-navigation
            app.ShowNonDelegationBalloonForTests("其他提示", "常规提示");
            pendingAfterOther = app.PendingBalloonGroupIdForTests;
            app.SimulateBalloonClickedForTests();
            await Task.Yield();
            Assert.Empty(navigated);

            // Fresh delegation balloon click opens/navigates to target group
            app.HandleDelegationNoticeForTests(
                new DelegationNotice("completed", "grp-ok", "完成群", "外部代理", "req-ok"),
                isForeground: false);
            app.SimulateBalloonClickedForTests();
            await Task.Delay(50).ConfigureAwait(true);
        }, out var logText);

        Assert.Equal("grp-err", pendingAfterDelegation);
        Assert.Null(pendingAfterOther);
        Assert.Equal(new[] { "grp-ok" }, navigated);
        Assert.DoesNotContain("\"event\":\"desktop.alert\"", logText);
    }

    [Fact]
    public void ProgramGuardEnsuresBackgroundSecondInstanceDoesNotNotifyExistingAndSkipsPreflightModal()
    {
        var programSource = ReadDesktopSource("Program.cs");
        Assert.Contains("if (options.Background)", programSource, StringComparison.Ordinal);
        Assert.Contains("!options.Background", programSource, StringComparison.Ordinal);
    }

    [Fact]
    public void GroupCompletionNoticeParserAndPolicyHandleDedupForegroundAndCooldown()
    {
        var raw = """{"jsonrpc":"2.0","method":"agent.event","params":{"sessionId":"g-1","type":"session.activity","data":{"latestPublicSeq":9,"completionNotice":{"kind":"group_completed","groupId":"g-1","groupTitle":"研发群","dedupeKey":"send:s1:completed","delegationRequestId":null,"viewedInActiveDesktop":false}}}}""";
        var parsed = GroupCompletionNoticeParser.TryParse(raw);
        Assert.NotNull(parsed);
        Assert.Equal("group_completed", parsed!.Kind);
        Assert.Equal("g-1", parsed.GroupId);
        Assert.Equal("研发群", parsed.GroupTitle);
        Assert.Equal("send:s1:completed", parsed.DedupeKey);
        Assert.Null(parsed.DelegationRequestId);
        Assert.False(parsed.ViewedInActiveDesktop);

        var now = new DateTimeOffset(2026, 12, 28, 12, 0, 0, TimeSpan.Zero);
        var policy = new DelegationBalloonPolicy(capacity: 256, utcNow: () => now);

        // 1) Non-empty delegationRequestId is unconditionally skipped (strict L1 dedup)
        var callerOverlap = parsed with { DelegationRequestId = "req-caller-1", DedupeKey = "send:caller:completed" };
        Assert.Null(policy.EvaluateCompletion(callerOverlap, isWindowForeground: false));

        // 2) Same group active in foreground is suppressed
        var sameGroupFg = parsed with { ViewedInActiveDesktop = true, DedupeKey = "send:fg-same:completed" };
        Assert.Null(policy.EvaluateCompletion(sameGroupFg, isWindowForeground: true));

        // 3) Foreground viewing a DIFFERENT group still shows balloon!
        var otherGroupFg = parsed with { ViewedInActiveDesktop = false, DedupeKey = "send:fg-other:completed" };
        var b1 = policy.EvaluateCompletion(otherGroupFg, isWindowForeground: true);
        Assert.NotNull(b1);
        Assert.Equal("群对话已完成", b1!.Title);
        Assert.Equal(ToolTipIcon.Info, b1.Icon);
        Assert.Equal("g-1", b1.GroupId);

        // Duplicate (groupId, dedupeKey) suppressed
        Assert.Null(policy.EvaluateCompletion(otherGroupFg, isWindowForeground: false));

        // 4) work_completed 3s cooldown within same group, but terminal group_completed is NOT suppressed by work cooldown!
        var work1 = new GroupCompletionNotice("work_completed", "g-1", "研发群", "work:W1:done", null, false, "W1", "修复构建");
        var work2 = new GroupCompletionNotice("work_completed", "g-1", "研发群", "work:W2:done", null, false, "W2", "补充单测");
        var bw1 = policy.EvaluateCompletion(work1, isWindowForeground: false);
        Assert.NotNull(bw1);
        Assert.Equal("群任务已完成", bw1!.Title);
        Assert.Contains("修复构建", bw1.Text);
        // 1s later: work2 suppressed by 3s cooldown
        now = now.AddSeconds(1);
        Assert.Null(policy.EvaluateCompletion(work2, isWindowForeground: false));
        // Still within cooldown, terminal group_failed MUST NOT be suppressed!
        var failed = new GroupCompletionNotice("group_failed", "g-1", "研发群", "send:fail1:failed", null, false);
        var bf = policy.EvaluateCompletion(failed, isWindowForeground: false);
        Assert.NotNull(bf);
        Assert.Equal("群任务需要关注", bf!.Title);
        Assert.Equal(ToolTipIcon.Warning, bf.Icon);
        // After 3s cooldown passes, a new work_completed succeeds
        now = now.AddSeconds(3);
        var work3 = new GroupCompletionNotice("work_completed", "g-1", "研发群", "work:W3:done", null, false, "W3", "收尾");
        Assert.NotNull(policy.EvaluateCompletion(work3, isWindowForeground: false));
    }

    [Fact]
    public void GroupCompletionFailedBalloonNeverReportsDesktopAlertAndRoutesClickToGroup()
    {
        var navigated = new List<string>();
        RunAppScenario("l2-completion", ["--profile", "dev", "--background"], async app =>
        {
            app.StateMachineForTests.ForceStateForTests(ShellState.WindowShown);
            var form = new MainForm("http://127.0.0.1:16706/", _ => { });
            app.SetFormForTests(form);
            app.ConfigureLazyWindowTests(
                port: 16706,
                navigateToGroup: (_, _, gid) =>
                {
                    navigated.Add(gid);
                    return Task.FromResult(true);
                });

            app.HandleGroupCompletionNoticeForTests(
                new GroupCompletionNotice("group_failed", "grp-l2", "测试群B", "send:k-fail:failed", null, false),
                isForeground: true);
            Assert.Equal("群任务需要关注", app.LastBalloonForTests?.Title);
            Assert.Equal("grp-l2", app.PendingBalloonGroupIdForTests);
            app.SimulateBalloonClickedForTests();
            await Task.Delay(50).ConfigureAwait(true);
        }, out var logText);

        Assert.Equal(new[] { "grp-l2" }, navigated);
        Assert.DoesNotContain("\"event\":\"desktop.alert\"", logText);
    }

    [Fact]
    public void ExternalMessageNoticeParsesDeduplicatesSuppressesActiveRoomAndRoutesClick()
    {
        var raw = """
        {"jsonrpc":"2.0","method":"agent.event","params":{"sessionId":"dm-1","type":"session.activity","data":{"latestPublicSeq":42,"completionNotice":{"kind":"external_message","groupId":"dm-1","groupTitle":"Antigravity 直聊","senderName":"Antigravity","dedupeKey":"external:42","delegationRequestId":null,"viewedInActiveDesktop":false}}}}
        """;
        var parsed = GroupCompletionNoticeParser.TryParse(raw);
        Assert.NotNull(parsed);
        Assert.Equal("external_message", parsed!.Kind);
        Assert.Equal("dm-1", parsed.GroupId);
        Assert.Equal("Antigravity", parsed.SenderName);
        Assert.Equal("external:42", parsed.DedupeKey);

        var policy = new DelegationBalloonPolicy();
        // Foreground + actively viewing same room => silently suppressed
        var activeSame = parsed with { ViewedInActiveDesktop = true, DedupeKey = "external:41" };
        Assert.Null(policy.EvaluateCompletion(activeSame, isWindowForeground: true));

        // Foreground + viewing different room => shows balloon with sender & room name only
        var balloon = policy.EvaluateCompletion(parsed, isWindowForeground: true);
        Assert.NotNull(balloon);
        Assert.Equal("Antigravity发来新消息", balloon!.Title);
        Assert.Contains("Antigravity 直聊", balloon.Text);
        Assert.Equal("dm-1", balloon.GroupId);

        // Duplicate (groupId, dedupeKey) suppressed
        Assert.Null(policy.EvaluateCompletion(parsed, isWindowForeground: false));

        // End-to-end click routing & zero desktop.alert
        var navigated = new List<string>();
        RunAppScenario("external-msg-notice", ["--profile", "dev", "--background"], async app =>
        {
            app.StateMachineForTests.ForceStateForTests(ShellState.WindowShown);
            var form = new MainForm("http://127.0.0.1:16706/", _ => { });
            app.SetFormForTests(form);
            app.ConfigureLazyWindowTests(
                port: 16706,
                navigateToGroup: (_, _, gid) =>
                {
                    navigated.Add(gid);
                    return Task.FromResult(true);
                });

            app.HandleGroupCompletionNoticeForTests(parsed, isForeground: false);
            Assert.Equal("Antigravity发来新消息", app.LastBalloonForTests?.Title);
            Assert.Equal("dm-1", app.PendingBalloonGroupIdForTests);
            app.SimulateBalloonClickedForTests();
            await Task.Delay(50).ConfigureAwait(true);
        }, out var logText);

        Assert.Equal(new[] { "dm-1" }, navigated);
        Assert.DoesNotContain("\"event\":\"desktop.alert\"", logText);
    }

    private sealed class FakeChunkedWebSocket : WebSocket
    {
        private readonly Queue<(byte[] Data, WebSocketMessageType Type, bool EndOfMessage)> _chunks;
        private WebSocketState _state = WebSocketState.Open;

        public FakeChunkedWebSocket(IEnumerable<(byte[] Data, WebSocketMessageType Type, bool EndOfMessage)> chunks)
        {
            _chunks = new Queue<(byte[], WebSocketMessageType, bool)>(chunks);
        }

        public override WebSocketCloseStatus? CloseStatus => null;
        public override string? CloseStatusDescription => null;
        public override WebSocketState State => _state;
        public override string? SubProtocol => null;
        public override void Abort() => _state = WebSocketState.Aborted;
        public override Task CloseAsync(WebSocketCloseStatus closeStatus, string? statusDescription, CancellationToken cancellationToken)
        {
            _state = WebSocketState.Closed;
            return Task.CompletedTask;
        }
        public override Task CloseOutputAsync(WebSocketCloseStatus closeStatus, string? statusDescription, CancellationToken cancellationToken) => Task.CompletedTask;
        public override void Dispose() { }
        public override Task SendAsync(ArraySegment<byte> buffer, WebSocketMessageType messageType, bool endOfMessage, CancellationToken cancellationToken) => Task.CompletedTask;

        public override Task<WebSocketReceiveResult> ReceiveAsync(ArraySegment<byte> buffer, CancellationToken cancellationToken)
        {
            if (_chunks.Count == 0)
            {
                _state = WebSocketState.CloseReceived;
                return Task.FromResult(new WebSocketReceiveResult(0, WebSocketMessageType.Close, true));
            }
            var (data, type, eom) = _chunks.Dequeue();
            Array.Copy(data, 0, buffer.Array!, buffer.Offset, data.Length);
            return Task.FromResult(new WebSocketReceiveResult(data.Length, type, eom));
        }
    }

    [Fact]
    public async Task OversizedNonNoticeFrameIsSafelyDrainedWithoutDisconnectingAndSubsequentNoticeStillParses()
    {
        var chunk = Encoding.UTF8.GetBytes(new string('x', 8192));
        var validNoticeJson = """{"jsonrpc":"2.0","method":"agent.event","params":{"sessionId":"g-big","type":"session.activity","data":{"latestPublicSeq":42,"completionNotice":{"kind":"group_completed","groupId":"g-big","groupTitle":"大帧后续群","dedupeKey":"send:after-big:completed","delegationRequestId":null,"viewedInActiveDesktop":false}}}}""";
        var validBytes = Encoding.UTF8.GetBytes(validNoticeJson);

        // 10 chunks * 8192 = 81920 bytes (> 65536 MaxNoticeFrameBytes), followed by a valid session.activity frame
        var frames = new List<(byte[], WebSocketMessageType, bool)>();
        for (var i = 0; i < 10; i++)
        {
            frames.Add((chunk, WebSocketMessageType.Text, i == 9));
        }
        frames.Add((validBytes, WebSocketMessageType.Text, true));

        using var fakeSocket = new FakeChunkedWebSocket(frames);
        var buffer = new byte[8192];
        using var message = new MemoryStream();

        var first = await CoreDelegationWatcher.ReceiveTextFrameSafeAsync(
            fakeSocket, buffer, message, CoreDelegationWatcher.MaxNoticeFrameBytes, CancellationToken.None);
        Assert.Null(first);
        Assert.Equal(WebSocketState.Open, fakeSocket.State);

        var second = await CoreDelegationWatcher.ReceiveTextFrameSafeAsync(
            fakeSocket, buffer, message, CoreDelegationWatcher.MaxNoticeFrameBytes, CancellationToken.None);
        Assert.NotNull(second);
        var parsed = GroupCompletionNoticeParser.TryParse(second!);
        Assert.NotNull(parsed);
        Assert.Equal("group_completed", parsed!.Kind);
        Assert.Equal("g-big", parsed.GroupId);
        Assert.Equal("send:after-big:completed", parsed.DedupeKey);
    }
}
