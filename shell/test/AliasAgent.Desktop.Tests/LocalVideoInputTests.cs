using Xunit;
namespace AliasAgent.Desktop.Tests;
public class LocalVideoInputTests
{
    [Fact]
    public async Task LocalOnly()
    {
        const string home="http://127.0.0.1:16400/";
        Assert.True(LocalVideoInput.Trusted(home,home));
        foreach (var origin in new[]{"https://example.org/",home+"other","http://127.0.0.1:16401/"})
            Assert.False(LocalVideoInput.Trusted(home,origin));
        foreach (var input in new[]{@"\\server\movie.mp4",@"\\?\C:\movie.mp4","https://example.org/a.mp4","file:///a.mp4","C:bad.mp4","test.txt"})
            await Assert.ThrowsAsync<IOException>(()=>LocalVideoInput.Read(input,null,null));
        Assert.Equal(Environment.GetEnvironmentVariable("USERPROFILE"),LocalVideoInput.DefaultWorkspace("daily",@"C:\ignored"));
        Assert.Equal(@"C:\data\workspace",LocalVideoInput.DefaultWorkspace("test",@"C:\data"));
        var root=Directory.CreateTempSubdirectory();
        var file=Path.Combine(root.FullName,"片段 示例.mp4");
        try {
            await File.WriteAllBytesAsync(file,[1,2,3]);
            Assert.Equal(new byte[]{1,2,3},await LocalVideoInput.Read(file,null,null));
            Assert.Equal(new byte[]{1,2,3},await LocalVideoInput.Read(@"..\片段 示例.mp4",null,LocalVideoInput.DefaultWorkspace("dev",root.FullName)));
        } finally { File.Delete(file);root.Delete(); }
    }
}
