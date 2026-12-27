using System.IO.Pipes;
using System.Text;
using Xunit;

namespace AliasAgent.Desktop.Tests;

public sealed class BindReviewTests
{
    [Fact]
    public async Task ServeReviewPipeAsync_ExitsPromptlyOnTimeoutWhenClientNeverDrains()
    {
        var pipeName = $"AliasAgent.TestReview.{Guid.NewGuid():N}";
        var serverTask = MainForm.ServeReviewPipeAsync(
            pipeName,
            new string('a', 64),
            () => true,
            TimeSpan.FromMilliseconds(250),
            CancellationToken.None);

        using var client = new NamedPipeClientStream(".", pipeName, PipeDirection.In, PipeOptions.Asynchronous);
        await client.ConnectAsync(2000);
        // Client intentionally does NOT read, leaving WaitForPipeDrain blocked until deadline fires.
        var completed = await Task.WhenAny(serverTask, Task.Delay(3000));
        Assert.Same(serverTask, completed);
        Assert.False(await serverTask); // Must not throw unobserved or unhandled exception.
    }

    [Fact]
    public async Task ServeReviewPipeAsync_ExitsPromptlyOnDisposeCancellation()
    {
        var pipeName = $"AliasAgent.TestReview.{Guid.NewGuid():N}";
        using var cts = new CancellationTokenSource();
        var serverTask = MainForm.ServeReviewPipeAsync(
            pipeName,
            new string('b', 64),
            () => true,
            TimeSpan.FromSeconds(30),
            cts.Token);

        using var client = new NamedPipeClientStream(".", pipeName, PipeDirection.In, PipeOptions.Asynchronous);
        await client.ConnectAsync(2000);
        cts.Cancel();
        var completed = await Task.WhenAny(serverTask, Task.Delay(3000));
        Assert.Same(serverTask, completed);
        Assert.False(await serverTask);
    }

    [Fact]
    public async Task ServeReviewPipeAsync_DeliversExactScopeOnHappyPath()
    {
        var pipeName = $"AliasAgent.TestReview.{Guid.NewGuid():N}";
        var expected = new string('c', 64);
        var serverTask = MainForm.ServeReviewPipeAsync(
            pipeName,
            expected,
            () => true,
            TimeSpan.FromSeconds(5),
            CancellationToken.None);

        using var client = new NamedPipeClientStream(".", pipeName, PipeDirection.In, PipeOptions.Asynchronous);
        await client.ConnectAsync(2000);
        var buf = new byte[64];
        var read = await client.ReadAsync(buf);
        Assert.Equal(64, read);
        Assert.Equal(expected, Encoding.ASCII.GetString(buf, 0, read));
        Assert.True(await serverTask);
    }
}
