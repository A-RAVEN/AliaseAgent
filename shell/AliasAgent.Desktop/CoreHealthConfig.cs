using System.Globalization;
using System.Text.Json;

namespace AliasAgent.Desktop;

/// <summary>
/// 核心健康监控配置（change `core-health-watchdog` 任务 1.2 / D1 / D3）。
///
/// 键名、缺省值、合法范围与 Dart 侧 `lib/models/app_config.dart` 的
/// `CoreHealthSettings` **逐字一致**：改一侧忘另一侧，
/// `test/unit/core_health_config_test.dart` 的「Dart ↔ C# 同键同缺省同范围」用例即红。
///
/// 解析口径与 `CorePortResolver` 同一张表：缺失 / 非整数 / 越界一律回落具名缺省并
/// **留一行日志**（回落可见，不静默、也不拒绝启动）。整块缺席是合法状态
/// （「没配健康监控」），此时用缺省且**不刷日志** —— 与 Dart 侧同一口径。
/// </summary>
public sealed class CoreHealthConfig
{
    // ---- 缺省值（spec「健康监控配置键」） ----
    public const int DefaultPingIntervalMs = 5000;
    public const int DefaultPingTimeoutMs = 3000;
    public const int DefaultPingFailures = 3;
    public const int MinPingFailures = 1;
    public const int MaxPingFailures = 10;
    public const int DefaultHeartbeatIntervalMs = 5000;
    public const int MinHeartbeatIntervalMs = 1000;
    public const int MaxHeartbeatIntervalMs = 60000;
    public const int DefaultModelStallMs = 60000;
    public const int MinModelStallMs = 5000;
    public const int MaxModelStallMs = 600000;
    public const int DefaultIncidentKeep = 20;
    public const int MinIncidentKeep = 1;
    public const int MaxIncidentKeep = 100;
    public const bool DefaultAutoRestart = true;
    public const int DefaultAutoRestartCooldownMs = 600000;
    public const int MinAutoRestartCooldownMs = 60000;
    public const int MaxAutoRestartCooldownMs = 3600000;
    public const bool DefaultVmService = true;
    public const bool DefaultDebugHooks = false;

    /// <summary>心跳停更阈值 = 3 × 心跳周期（派生值，不是第二个可配项）。</summary>
    public const int HeartbeatStaleFactor = 3;

    public static CoreHealthConfig Defaults { get; } = new();

    public int PingIntervalMs { get; private init; } = DefaultPingIntervalMs;
    public int PingTimeoutMs { get; private init; } = DefaultPingTimeoutMs;
    public int PingFailures { get; private init; } = DefaultPingFailures;
    public int HeartbeatIntervalMs { get; private init; } = DefaultHeartbeatIntervalMs;
    public int ModelStallMs { get; private init; } = DefaultModelStallMs;
    public int IncidentKeep { get; private init; } = DefaultIncidentKeep;
    public bool AutoRestart { get; private init; } = DefaultAutoRestart;
    public int AutoRestartCooldownMs { get; private init; } = DefaultAutoRestartCooldownMs;
    public bool VmService { get; private init; } = DefaultVmService;
    public bool DebugHooks { get; private init; } = DefaultDebugHooks;

    public TimeSpan PingInterval => TimeSpan.FromMilliseconds(PingIntervalMs);
    public TimeSpan PingTimeout => TimeSpan.FromMilliseconds(PingTimeoutMs);
    public TimeSpan HeartbeatInterval => TimeSpan.FromMilliseconds(HeartbeatIntervalMs);
    public TimeSpan HeartbeatStaleAfter =>
        TimeSpan.FromMilliseconds(HeartbeatIntervalMs * HeartbeatStaleFactor);
    public TimeSpan AutoRestartCooldown => TimeSpan.FromMilliseconds(AutoRestartCooldownMs);
    public TimeSpan ModelStall => TimeSpan.FromMilliseconds(ModelStallMs);

    /// <summary>
    /// 读配置里的 `core.health.*` 与 `core.debug_hooks`；文件不存在 / 无法解析 /
    /// 缺块一律全缺省（回落到缺省是可见的，日志里点名原因）。
    /// </summary>
    public static CoreHealthConfig Load(string configPath, Action<string> log)
    {
        ArgumentNullException.ThrowIfNull(log);
        if (string.IsNullOrWhiteSpace(configPath) || !File.Exists(configPath))
        {
            log($"[shell] 健康配置回落全缺省：配置文件不存在（{configPath}）");
            return Defaults;
        }

        JsonDocument document;
        try
        {
            document = JsonDocument.Parse(File.ReadAllText(configPath));
        }
        catch (Exception e)
        {
            log($"[shell] 健康配置回落全缺省：配置无法解析（{e.Message}）");
            return Defaults;
        }

        using (document)
        {
            var root = document.RootElement;
            if (root.ValueKind != JsonValueKind.Object ||
                !root.TryGetProperty("core", out var core) ||
                core.ValueKind != JsonValueKind.Object)
            {
                log($"[shell] 健康配置回落全缺省：缺 core 块（{configPath}）");
                return Defaults;
            }

            return Parse(core, log);
        }
    }

    /// <summary>从已解析的 `core` 块取值（独立入口，测试可直接喂 JSON）。</summary>
    public static CoreHealthConfig Parse(JsonElement core, Action<string> log)
    {
        ArgumentNullException.ThrowIfNull(log);
        var health = default(JsonElement);
        var hasHealth = core.ValueKind == JsonValueKind.Object &&
                        core.TryGetProperty("health", out health) &&
                        health.ValueKind == JsonValueKind.Object;
        if (!hasHealth)
        {
            // 整块缺席 = 没配健康监控（合法）：全缺省，不刷日志。
            var debugHooksAbsent = !(core.ValueKind == JsonValueKind.Object &&
                                     core.TryGetProperty("debug_hooks", out _));
            if (debugHooksAbsent) return Defaults;
            return new CoreHealthConfig
            {
                DebugHooks = ParseBool(core, "debug_hooks", DefaultDebugHooks, log,
                    fullKey: "core.debug_hooks"),
            };
        }

        return new CoreHealthConfig
        {
            PingIntervalMs = ParsePositiveInt(health, "ping_interval_ms", DefaultPingIntervalMs, log),
            PingTimeoutMs = ParsePositiveInt(health, "ping_timeout_ms", DefaultPingTimeoutMs, log),
            PingFailures = ParseBoundedInt(health, "ping_failures", DefaultPingFailures,
                MinPingFailures, MaxPingFailures, log),
            HeartbeatIntervalMs = ParseBoundedInt(health, "heartbeat_interval_ms",
                DefaultHeartbeatIntervalMs, MinHeartbeatIntervalMs, MaxHeartbeatIntervalMs, log),
            ModelStallMs = ParseBoundedInt(health, "model_stall_ms", DefaultModelStallMs,
                MinModelStallMs, MaxModelStallMs, log),
            IncidentKeep = ParseBoundedInt(health, "incident_keep", DefaultIncidentKeep,
                MinIncidentKeep, MaxIncidentKeep, log),
            AutoRestart = ParseBool(health, "auto_restart", DefaultAutoRestart, log),
            AutoRestartCooldownMs = ParseBoundedInt(health, "auto_restart_cooldown_ms",
                DefaultAutoRestartCooldownMs, MinAutoRestartCooldownMs,
                MaxAutoRestartCooldownMs, log),
            VmService = ParseBool(health, "vm_service", DefaultVmService, log),
            // `core.debug_hooks` 与 Dart 侧同口径：**键缺席不刷日志**（生产不该开钩子，
            // 这是合法状态）；键存在但不是布尔才点名回落。
            DebugHooks = core.TryGetProperty("debug_hooks", out _)
                ? ParseBool(core, "debug_hooks", DefaultDebugHooks, log, fullKey: "core.debug_hooks")
                : DefaultDebugHooks,
        };
    }

    private static int ParsePositiveInt(JsonElement block, string key, int fallback, Action<string> log)
    {
        if (block.TryGetProperty(key, out var value) &&
            value.ValueKind == JsonValueKind.Number &&
            value.TryGetInt32(out var parsed) && parsed > 0)
        {
            return parsed;
        }

        log($"[shell] core.health.{key} 回落默认 {fallback}：" +
            $"缺失或不是正整数毫秒（收到 {Describe(block, key)}）");
        return fallback;
    }

    private static int ParseBoundedInt(
        JsonElement block, string key, int fallback, int min, int max, Action<string> log)
    {
        if (block.TryGetProperty(key, out var value) &&
            value.ValueKind == JsonValueKind.Number &&
            value.TryGetInt32(out var parsed) && parsed >= min && parsed <= max)
        {
            return parsed;
        }

        log($"[shell] core.health.{key} 回落默认 {fallback}：" +
            $"缺失或不在 {min}..{max}（收到 {Describe(block, key)}）");
        return fallback;
    }

    private static bool ParseBool(
        JsonElement block, string key, bool fallback, Action<string> log, string? fullKey = null)
    {
        if (block.ValueKind == JsonValueKind.Object &&
            block.TryGetProperty(key, out var value) &&
            (value.ValueKind == JsonValueKind.True || value.ValueKind == JsonValueKind.False))
        {
            return value.GetBoolean();
        }

        var named = fullKey ?? $"core.health.{key}";
        log($"[shell] {named} 回落默认 {fallback.ToString().ToLower(CultureInfo.InvariantCulture)}：" +
            $"缺失或不是布尔（收到 {Describe(block, key)}）");
        return fallback;
    }

    private static string Describe(JsonElement block, string key) =>
        block.ValueKind == JsonValueKind.Object && block.TryGetProperty(key, out var value)
            ? value.GetRawText()
            : "缺键";
}
