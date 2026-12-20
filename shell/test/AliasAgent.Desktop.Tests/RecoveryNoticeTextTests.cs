using AliasAgent.Desktop;
using Xunit;

namespace AliasAgent.Desktop.Tests;

public class RecoveryNoticeTextTests
{
    [Theory]
    [InlineData(CoreHealthText.StalledRestartedTitle, CoreHealthText.StalledRestartedBody,
        "已恢复|恢复可用", "可以继续|已(自动)?(重启|重新启动)", false)]
    [InlineData(CoreHealthText.AutoRestartDisabledTitle, CoreHealthText.AutoRestartDisabledBody,
        "无响应|没有响应", "自动重启(已)?(关闭|停用)|关闭了自动重启", true)]
    [InlineData(CoreHealthText.CooldownDegradedTitle, CoreHealthText.CooldownDegradedBody,
        "再次|重复|反复", "不(再|会)?自动重启", true)]
    [InlineData(CoreHealthText.RestartFailedTitle, CoreHealthText.RestartFailedBody,
        "重启(失败|未成功|没有成功)", "(尚未|未|没有)恢复", true)]
    public void RecoveryTextExplainsStatusAndAction(string title, string body,
        string cause, string result, bool manual)
    {
        Assert.False(string.IsNullOrWhiteSpace(title));
        Assert.False(string.IsNullOrWhiteSpace(body));
        var text = title + " " + body;
        Assert.Matches(cause, text);
        Assert.Matches(result, text);
        Assert.Matches("对话|聊天", text);
        Assert.Contains("回复", text);
        if (manual)
        {
            Assert.Contains("右键", text);
            Assert.Contains("托盘", text);
            Assert.Contains(TrayMenuText.RestartCore, text);
        }
        else Assert.DoesNotContain(TrayMenuText.RestartCore, text);
        Assert.DoesNotMatch(@"(?i)core\.|auto_restart|已取证|已采集|[a-z]:[\\/]|[/\\]|假死|转储|dump|日志|事件包|抓现场|冷却窗|堆栈", text);
        Assert.DoesNotMatch("(任务|回复|工作)(均|都|已经|已|会|将)+(自动)?(恢复|完成|继续)", text);
    }
}
