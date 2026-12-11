using System.Diagnostics;
using System.Security.Cryptography;
using System.Text;
using System.Text.Json;

namespace AliasAgent.Desktop;

internal static class StandaloneCore
{
    public static async Task<Process?> FindAsync(RuntimeProfile profile, LaunchLayout layout,
        int port, Action<string> log, CancellationToken token)
    {
        if (profile.Name != "dev" || layout.IsRelease) return null;
        var recordPath = Path.Combine(profile.DataRoot, "core.desktop.json");
        Process? process = null;
        try
        {
            if (!File.Exists(recordPath)) return null;
            using var record = JsonDocument.Parse(File.ReadAllBytes(recordPath));
            var data = record.RootElement;
            if (data.GetProperty("port").GetInt32() != port ||
                !SamePath(data, "config", profile.ConfigPath) ||
                !SamePath(data, "webRoot", layout.WebRoot)) return null;

            var pid = data.GetProperty("pid").GetInt32();
            process = Process.GetProcessById(pid);
            _ = process.Handle; // Keep observing the same OS process even if the PID is recycled.
            var key = data.GetProperty("key").GetBytesFromBase64();
            if (key.Length != 32) return null;
            var challenge = Convert.ToHexString(RandomNumberGenerator.GetBytes(32));
            var expected = HMACSHA256.HashData(key, Encoding.UTF8.GetBytes(challenge));
            bool Matches(JsonElement pong) =>
                !pong.TryGetProperty("launchId", out _) &&
                pong.GetProperty("service").GetString() == "alias-agent-headless-core" &&
                pong.GetProperty("protocolVersion").GetInt32() == 1 &&
                pong.GetProperty("profile").GetString() == profile.Name &&
                SamePath(pong, "dataRoot", profile.DataRoot) &&
                pong.GetProperty("pid").GetInt32() == pid &&
                CryptographicOperations.FixedTimeEquals(expected, pong.GetProperty("desktopProof").GetBytesFromBase64());

            if (!await new CoreReadinessProbe().VerifyAttachmentAsync(port, challenge, Matches, token)
                    .ConfigureAwait(false) || process.HasExited) return null;
            var verified = process;
            process = null;
            return verified;
        }
        catch (Exception e) when (e is not OperationCanceledException)
        {
            log($"[shell] 独立核心身份校验未通过（{e.GetType().Name}）");
            return null;
        }
        finally
        {
            process?.Dispose();
        }
    }

    private static bool SamePath(JsonElement data, string key, string expected) =>
        string.Equals(data.GetProperty(key).GetString(), RuntimeProfile.Canonicalize(expected),
            StringComparison.OrdinalIgnoreCase);
}
