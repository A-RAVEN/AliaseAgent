using Microsoft.Web.WebView2.Core;
using Microsoft.Web.WebView2.WinForms;

internal static class Program
{
    [STAThread]
    static void Main(string[] args)
    {
        var logPath = args[1];
        void Record(string entry) => File.AppendAllText(logPath, entry + Environment.NewLine);

        ApplicationConfiguration.Initialize();
        using var form = new Form { Text = "AliasAgent HTML isolation probe", Width = 900, Height = 700 };
        var view = new WebView2 { Dock = DockStyle.Fill };
        form.Controls.Add(view);
        form.Shown += async (_, _) =>
        {
            try
            {
                var options = new CoreWebView2EnvironmentOptions("--remote-debugging-port=43418");
                var profile = Path.Combine(Path.GetTempPath(), "alias-html-webview-probe", "profile");
                var environment = await CoreWebView2Environment.CreateAsync(null, profile, options);
                await view.EnsureCoreWebView2Async(environment);
                var core = view.CoreWebView2;

                core.WebMessageReceived += (_, _) => Record("host message");
                core.FrameCreated += (_, e) => e.Frame.WebMessageReceived += (_, _) => Record("frame host message");
                core.NewWindowRequested += (_, e) =>
                {
                    Record("popup");
                    e.Handled = true;
                };
                core.DownloadStarting += (_, e) =>
                {
                    Record("download");
                    e.Cancel = true;
                };
                core.Navigate(args[0]);
            }
            catch (Exception error)
            {
                Record(error.ToString());
                form.Close();
            }
        };
        Application.Run(form);
    }
}
