import 'image_generation_target.dart';
import 'package:meta/meta.dart';

import '../services/logging.dart';
import 'agent_type_config.dart';
import 'mcp_config.dart';
import 'provider_config.dart';
import 'user_profile.dart';

// -----------------------------------------------------------------------------
// 核心健康监控配置（change `core-health-watchdog` 任务 1.1 / D1 / D3 / D6）
//
// 全部阈值的唯一载体：Dart 与 C#（`shell/AliasAgent.Desktop/CoreHealthConfig.cs`）
// **同键、同缺省、同范围**，两侧的常量由 `test/unit/core_health_config_test.dart`
// 逐条对照（改一处忘另一处即红）。
//
// 范围出处（不许发明）：
//   - `ping_failures` 1–10 / `heartbeat_interval_ms` 1000–60000 / `model_stall_ms`
//     5000–600000 / `incident_keep` 1–100 / `auto_restart_cooldown_ms` 60000–3600000
//     都来自 spec「健康监控配置键」。
//   - `ping_interval_ms` / `ping_timeout_ms` 在 spec 里只给了缺省值、没有范围 ⇒ 这里
//     只要求「正整数毫秒」（周期/超时为 0 或负数没有意义），不发明上界。
// -----------------------------------------------------------------------------

/// `core.health.ping_interval_ms` 缺省：5000（spec 表）。
const int kDefaultHealthPingIntervalMs = 5000;

/// `core.health.ping_timeout_ms` 缺省：3000（spec 表）。
const int kDefaultHealthPingTimeoutMs = 3000;

/// `core.health.ping_failures` 缺省：3；范围 1–10（spec 表）。
const int kDefaultHealthPingFailures = 3;
const int kMinHealthPingFailures = 1;
const int kMaxHealthPingFailures = 10;

/// `core.health.heartbeat_interval_ms` 缺省：5000；范围 1000–60000（spec 表）。
const int kDefaultHealthHeartbeatIntervalMs = 5000;
const int kMinHealthHeartbeatIntervalMs = 1000;
const int kMaxHealthHeartbeatIntervalMs = 60000;

/// `core.health.model_stall_ms` 缺省：60000；范围 5000–600000（spec 表）。
const int kDefaultHealthModelStallMs = 60000;
const int kMinHealthModelStallMs = 5000;
const int kMaxHealthModelStallMs = 600000;

/// `core.health.incident_keep` 缺省：20；范围 1–100（spec 表）。
const int kDefaultHealthIncidentKeep = 20;
const int kMinHealthIncidentKeep = 1;
const int kMaxHealthIncidentKeep = 100;

/// `core.health.auto_restart` 缺省：true（spec 表）。
const bool kDefaultHealthAutoRestart = true;

/// `core.health.auto_restart_cooldown_ms` 缺省：600000；范围 60000–3600000（spec 表）。
const int kDefaultHealthAutoRestartCooldownMs = 600000;
const int kMinHealthAutoRestartCooldownMs = 60000;
const int kMaxHealthAutoRestartCooldownMs = 3600000;

/// `core.health.vm_service` 缺省：true（spec 表）。
const bool kDefaultHealthVmService = true;

/// `core.debug_hooks` 缺省：false（spec「调试故障注入钩子」）。
const bool kDefaultDebugHooks = false;

/// 双信号判定里的心跳停更阈值：`3 × heartbeat_interval_ms`（D3 的派生值，
/// **不另设数**——它不是一个可配置项）。
const int kHeartbeatStaleFactor = 3;

/// 核心健康监控的生效配置（`core.health.*` + `core.debug_hooks`）。
///
/// 解析口径与其它可选块一致：缺失 / 非法一律回落缺省并**逐键打印一次**日志
/// （回落可见，不静默、也不拒绝启动）。
class CoreHealthSettings {
  const CoreHealthSettings({
    this.pingIntervalMs = kDefaultHealthPingIntervalMs,
    this.pingTimeoutMs = kDefaultHealthPingTimeoutMs,
    this.pingFailures = kDefaultHealthPingFailures,
    this.heartbeatIntervalMs = kDefaultHealthHeartbeatIntervalMs,
    this.modelStallMs = kDefaultHealthModelStallMs,
    this.incidentKeep = kDefaultHealthIncidentKeep,
    this.autoRestart = kDefaultHealthAutoRestart,
    this.autoRestartCooldownMs = kDefaultHealthAutoRestartCooldownMs,
    this.vmService = kDefaultHealthVmService,
  });

  /// 全缺省的一套（壳侧 `CoreHealthConfig.Defaults` 与它同值，由守卫测试对照）。
  static const CoreHealthSettings defaults = CoreHealthSettings();

  /// `core.ping` 的探测间隔（毫秒，> 0）。
  final int pingIntervalMs;

  /// `core.ping` 的单次超时（毫秒，> 0）。
  final int pingTimeoutMs;

  /// 连续多少次 ping 失败才算「ping 这一路信号断了」（1–10）。
  final int pingFailures;

  /// 心跳写入周期（毫秒，1000–60000）。
  final int heartbeatIntervalMs;

  /// 模型流停滞阈值（毫秒，5000–600000）。
  final int modelStallMs;

  /// 事件包保留份数（1–100）。
  final int incidentKeep;

  /// 假死后是否自动重启（false = 只抓证据 + 气泡，转显式重启）。
  final bool autoRestart;

  /// 自动重启冷却窗（毫秒，60000–3600000）。
  final int autoRestartCooldownMs;

  /// 核心是否以 VM service 启动并写 `core.vmuri`（false = 证据阶梯从 MiniDump 起）。
  final bool vmService;

  /// 心跳停更多久算「停更」（`3 × heartbeatIntervalMs`，派生值）。
  Duration get heartbeatStaleAfter =>
      Duration(milliseconds: heartbeatIntervalMs * kHeartbeatStaleFactor);

  Map<String, dynamic> toJson() => {
        'ping_interval_ms': pingIntervalMs,
        'ping_timeout_ms': pingTimeoutMs,
        'ping_failures': pingFailures,
        'heartbeat_interval_ms': heartbeatIntervalMs,
        'model_stall_ms': modelStallMs,
        'incident_keep': incidentKeep,
        'auto_restart': autoRestart,
        'auto_restart_cooldown_ms': autoRestartCooldownMs,
        'vm_service': vmService,
      };
}

class AppConfig {
  final ImageGenerationTarget? imageGenerationDefault;

  ({String providerName, ProviderConfig provider, String model}) resolveImageTarget(ImageGenerationTarget? override) {
    final target = override ?? imageGenerationDefault;
    if (target == null) throw StateError('请先在工具设置中选择默认生图模型，或在模板中指定模型');
    for (final entry in providers.entries) {
      final p = entry.value;
      if (p.isExternal || p.providerId != target.providerId) continue;
      if (target.source == 'catalog' && !p.imageModels.contains(target.model)) {
        throw StateError('${entry.key} 的生图目录缺少 ${target.model}，请重选或手填模型');
      }
      return (providerName: entry.key, provider: p, model: target.model);
    }
    throw StateError('生图 Provider 已不存在，请重新选择 ${target.model} 的 Provider');
  }

  final int version;
  final Map<String, ProviderConfig> providers;
  final Map<String, AgentTypeConfig> agentTypes;
  final Map<String, dynamic>? search;

  /// 本机用户资料块（change `chat-bubbles-avatars` D2）：头像路径 + 用户标识。
  ///
  /// `null` = 没有资料（界面按常量种子画身份图案）。整块缺席或不是对象时读作没有
  /// 资料；块里两项都没有值也归成 `null`，好让 `toJson` 不写出空块。
  final UserProfile? profile;

  /// 外部 MCP 服务器块（change `add-mcp-client` D2）：`null` = 没有 MCP，
  /// 工具清单与请求逐字不变。整块缺席 / 非对象 / 空 `servers` 都归成 `null`
  /// （好让 `toJson` 不写空块）。
  final McpConfig? mcp;

  /// `spill.preview_chars`：工具输出超长时，内联预览**头尾各留多少字符**。
  ///
  /// 缺省 1000 是用户 2026-10-25 的决定（原话「4000字听起来也好多，改成1000字吧」）。
  /// 判定"要不要省略"的阈值是它的 2 倍（头 + 尾），算术推论，不是第二个数。
  final int spillPreviewChars;

  static const int kDefaultSpillPreviewChars = 1000;
  static const int kMinSpillPreviewChars = 1;

  /// `tool.parallel_max`：单个只读并发段一次最多同时启动多少个成员。
  ///
  /// 0 = **不设上限**（默认，见 design D6：不发明硬编码上限）；正整数 = 该段按这个
  /// 值顺次切成多个子并发段，交付顺序不变。缺键、非整数、负数一律回落 0 并打印
  /// 一次提示（与 `compaction_threshold_percent` 的缺省回落形态一致）。
  final int toolParallelMax;

  /// `browser.screenshot.quality`：按需截图（`browser.screenshot`）的 JPEG 质量。
  ///
  /// 合法范围 1–100 = **JPEG/Playwright 平台硬限**；缺失/越界回落缺省。
  /// 缺省 60 来自任务 1.1 的无头 spike：真实结果页 q30/q60/q90 = 48.8KB/84.4KB/
  /// 206.7KB（1280x720），60 在「看得清」与「浮窗每秒轮询的体积」之间取中。
  final int browserScreenshotQuality;

  /// `browser.screenshot.max_width`：截图降采样宽上限（只缩不放）。
  ///
  /// 合法值 = 正整数（≥1）；大于视口宽时等于不降采样。缺省 1280 = Playwright 新建
  /// context 的默认视口宽（任务 1.1 实测 1280x720），所以缺省不产生任何重编码损失。
  final int browserScreenshotMaxWidth;

  /// `browser.screenshot.interval_ms`：应用内浮窗轮询截图的间隔（毫秒）。
  ///
  /// 合法值 ≥250（约 4 帧/秒的预览级刷新下限：再低就是无意义地锤 RPC）；缺省 1000。
  final int browserScreenshotIntervalMs;

  static const int kDefaultBrowserScreenshotQuality = 60;
  static const int kMinBrowserScreenshotQuality = 1;
  static const int kMaxBrowserScreenshotQuality = 100;  // JPEG 平台硬限
  static const int kDefaultBrowserScreenshotMaxWidth = 1280;  // 默认视口宽（spike 实测）
  static const int kMinBrowserScreenshotMaxWidth = 1;
  static const int kDefaultBrowserScreenshotIntervalMs = 1000;
  static const int kMinBrowserScreenshotIntervalMs = 250;  // 4 帧/秒预览下限

  /// 已经报过「browser.screenshot.* 非法」的键（每个键只喊一次，免得每次读配置都刷屏）。
  static final Set<String> _illegalBrowserScreenshotKeys = <String>{};

  /// 仅测试用：清掉"已经报过一次非法截图配置"的标记。
  @visibleForTesting
  static void resetBrowserScreenshotReportForTests() {
    _illegalBrowserScreenshotKeys.clear();
  }

  /// 解析一个截图配置整数：只有落在 [min]..[max]（max 为 null 表示无上界）的整数才
  /// 生效；缺失 / 非整数 / 越界一律回落 [fallback]，并对该键打印一次可归因提示。
  static int _parseBrowserScreenshotInt({
    required Object? raw,
    required int fallback,
    required int min,
    int? max,
    required String key,
  }) {
    if (raw is int && raw >= min && (max == null || raw <= max)) return raw;
    if (_illegalBrowserScreenshotKeys.add(key)) {
      debugPrint('[AliasAgent] browser.screenshot.$key=$raw is absent or outside '
          '$min..${max ?? '∞'} — using the default $fallback');
    }
    return fallback;
  }

  /// 无头核心固定端口（`core.port`，change `windows-desktop-shell` D2）。
  ///
  /// 缺省 = [kDefaultCorePort]；缺席 / 非整数 / 越界一律回落该常量并打一行日志。
  final int corePort;

  /// 核心健康监控配置（`core.health.*`，change `core-health-watchdog` 任务 1.1）。
  final CoreHealthSettings coreHealth;

  /// `core.debug_hooks`（默认 false）：为 true 时才注册 `debug.stall` 故障注入钩子。
  final bool debugHooks;

  /// 缺省 0 = 不设上限（design D6 的配置项默认值）。
  static const int kDefaultToolParallelMax = 0;

  /// `core.port`：无头核心监听的固定端口（change `windows-desktop-shell` D2）。
  ///
  /// 取值链：`--port` > `core.port` > 这个具名默认值；`0` 只保留给**核心**侧的
  /// 「交回 OS 分配」调试/测试形态（壳明确拒绝 0）。数字本身取 `0x4141`（产品名缩写
  /// AA 的 ASCII 十六进制），落在 IANA/RFC 6335 的用户端口区 1024–49151。
  ///
  /// **这是唯一一处 Dart 侧字面量**：`test/unit/desktop_shell_docs_test.dart` 会扫描
  /// `lib/**/*.dart`，别处再写一个同样的数字即红。
  static const int kDefaultCorePort = 16705;
  static const int kDevCorePort = 16706;

  /// 端口合法范围（TCP 端口域，平台硬限）。
  static const int kMinCorePort = 1;
  static const int kMaxCorePort = 65535;

  /// 只在第一次遇到缺席 / 非法的 `core.port` 时打印一行，免得每次读配置都喊一次。
  static bool _illegalCorePortReported = false;

  /// 已经报过「`core.health.*` / `core.debug_hooks` 非法」的键（每个键只喊一次）。
  static final Set<String> _illegalHealthKeys = <String>{};

  /// 仅测试用：清掉"已经报过一次非法健康配置"的标记（否则后续用例抓不到日志）。
  @visibleForTesting
  static void resetHealthReportForTests() {
    _illegalHealthKeys.clear();
  }

  /// 解析一个健康配置整数：只有落在 [min]..[max] 的整数才生效；缺失 / 非整数 /
  /// 越界一律回落 [fallback]，并对该键打印一次可归因提示。
  static int _parseHealthInt({
    required Object? raw,
    required int fallback,
    required int min,
    required int max,
    required String key,
  }) {
    if (raw is int && raw >= min && raw <= max) return raw;
    if (_illegalHealthKeys.add(key)) {
      debugPrint('[AliasAgent] core.health.$key=$raw is absent or outside '
          '$min..$max — using the default $fallback');
    }
    return fallback;
  }

  /// 解析一个「正整数毫秒」健康配置（`ping_interval_ms` / `ping_timeout_ms`）。
  ///
  /// spec 只给了这两个键的缺省值、**没有给范围**，所以这里不发明上界：合法值
  /// 只要求是正整数（周期 / 超时为 0 或负数没有意义）。
  static int _parseHealthPositiveInt({
    required Object? raw,
    required int fallback,
    required String key,
  }) {
    if (raw is int && raw > 0) return raw;
    if (_illegalHealthKeys.add(key)) {
      debugPrint('[AliasAgent] core.health.$key=$raw is absent or not a positive '
          'integer (milliseconds) — using the default $fallback');
    }
    return fallback;
  }

  /// 解析一个健康配置布尔：只有真布尔才生效；其它回落缺省并打印一次。
  static bool _parseHealthBool({
    required Object? raw,
    required bool fallback,
    required String key,
  }) {
    if (raw is bool) return raw;
    if (_illegalHealthKeys.add(key)) {
      debugPrint('[AliasAgent] $key=$raw is absent or not a boolean — '
          'using the default $fallback');
    }
    return fallback;
  }

  /// 解析 `core.health` 块 + `core.debug_hooks`（两者都在 `core` 块里）。
  ///
  /// 整块缺席 = 全缺省且**不刷日志**（「没配健康监控」是合法状态，与 `spill` 同口径）；
  /// 块存在但某键缺失 / 非法 = 该键回落并打一行日志（回落可见，不静默）。
  static CoreHealthSettings _parseCoreHealth(Object? rawCore) {
    final core = rawCore is Map ? rawCore : const <String, dynamic>{};
    final rawHealth = core['health'];
    if (rawHealth is! Map) return CoreHealthSettings.defaults;
    final health = Map<String, dynamic>.from(rawHealth);
    return CoreHealthSettings(
      pingIntervalMs: _parseHealthPositiveInt(
        raw: health['ping_interval_ms'],
        fallback: kDefaultHealthPingIntervalMs,
        key: 'ping_interval_ms',
      ),
      pingTimeoutMs: _parseHealthPositiveInt(
        raw: health['ping_timeout_ms'],
        fallback: kDefaultHealthPingTimeoutMs,
        key: 'ping_timeout_ms',
      ),
      pingFailures: _parseHealthInt(
        raw: health['ping_failures'],
        fallback: kDefaultHealthPingFailures,
        min: kMinHealthPingFailures,
        max: kMaxHealthPingFailures,
        key: 'ping_failures',
      ),
      heartbeatIntervalMs: _parseHealthInt(
        raw: health['heartbeat_interval_ms'],
        fallback: kDefaultHealthHeartbeatIntervalMs,
        min: kMinHealthHeartbeatIntervalMs,
        max: kMaxHealthHeartbeatIntervalMs,
        key: 'heartbeat_interval_ms',
      ),
      modelStallMs: _parseHealthInt(
        raw: health['model_stall_ms'],
        fallback: kDefaultHealthModelStallMs,
        min: kMinHealthModelStallMs,
        max: kMaxHealthModelStallMs,
        key: 'model_stall_ms',
      ),
      incidentKeep: _parseHealthInt(
        raw: health['incident_keep'],
        fallback: kDefaultHealthIncidentKeep,
        min: kMinHealthIncidentKeep,
        max: kMaxHealthIncidentKeep,
        key: 'incident_keep',
      ),
      autoRestart: _parseHealthBool(
        raw: health['auto_restart'],
        fallback: kDefaultHealthAutoRestart,
        key: 'core.health.auto_restart',
      ),
      autoRestartCooldownMs: _parseHealthInt(
        raw: health['auto_restart_cooldown_ms'],
        fallback: kDefaultHealthAutoRestartCooldownMs,
        min: kMinHealthAutoRestartCooldownMs,
        max: kMaxHealthAutoRestartCooldownMs,
        key: 'auto_restart_cooldown_ms',
      ),
      vmService: _parseHealthBool(
        raw: health['vm_service'],
        fallback: kDefaultHealthVmService,
        key: 'core.health.vm_service',
      ),
    );
  }

  /// 解析 `core.debug_hooks`（顶层在 `core` 块里，默认 false）。
  ///
  /// 键缺席 = 默认 false 且不刷日志（生产不该开钩子，这是合法状态）；键存在但不是
  /// 布尔 = 回落 false 并打一行日志。
  static bool _parseDebugHooks(Object? rawCore) {
    final core = rawCore is Map ? rawCore : const <String, dynamic>{};
    if (!core.containsKey('debug_hooks')) return kDefaultDebugHooks;
    return _parseHealthBool(
      raw: core['debug_hooks'],
      fallback: kDefaultDebugHooks,
      key: 'core.debug_hooks',
    );
  }

  /// 仅测试用：清掉"已经报过一次 core.port"的标记（否则第二条非法值用例抓不到日志）。
  @visibleForTesting
  static void resetCorePortReportForTests() {
    _illegalCorePortReported = false;
  }

  /// 解析 `core.port`：只有"1–65535 的整数"才生效，其它值一律回落默认（不阻塞启动）。
  static int _parseCorePort(Object? raw, int defaultPort) {
    if (raw is int && raw >= kMinCorePort && raw <= kMaxCorePort) return raw;
    if (!_illegalCorePortReported) {
      _illegalCorePortReported = true;
      debugPrint('[AliasAgent] core.port=$raw is absent or not an integer in '
          '$kMinCorePort..$kMaxCorePort — using the default $defaultPort');
    }
    return defaultPort;
  }

  /// 只在第一次遇到非法的 `tool.parallel_max` 时打印一行，免得每次读配置都喊一次。
  static bool _illegalToolParallelMaxReported = false;

  /// 只在第一次遇到"`profile` 不是对象"时打印一行。
  static bool _illegalProfileBlockReported = false;

  /// 仅测试用：清掉"已经报过一次 profile 块非法"的标记。
  @visibleForTesting
  static void resetProfileBlockReportForTests() {
    _illegalProfileBlockReported = false;
  }

  /// 解析 `tool.parallel_max`：只有"非负整数"才生效，其它值一律回落 0。
  static int _parseToolParallelMax(Object? raw) {
    if (raw is int && raw >= 0) return raw;
    if (!_illegalToolParallelMaxReported) {
      _illegalToolParallelMaxReported = true;
      debugPrint('[AliasAgent] tool.parallel_max=$raw is absent or not a '
          'non-negative integer — using the default '
          '$kDefaultToolParallelMax (no limit)');
    }
    return kDefaultToolParallelMax;
  }

  const AppConfig({
    required this.version,
    this.providers = const {},
    this.agentTypes = const {},
    this.imageGenerationDefault,
    this.search,
    this.profile,
    this.mcp,
    this.spillPreviewChars = kDefaultSpillPreviewChars,
    this.toolParallelMax = kDefaultToolParallelMax,
    this.corePort = kDefaultCorePort,
    this.coreHealth = CoreHealthSettings.defaults,
    this.debugHooks = kDefaultDebugHooks,
    this.browserScreenshotQuality = kDefaultBrowserScreenshotQuality,
    this.browserScreenshotMaxWidth = kDefaultBrowserScreenshotMaxWidth,
    this.browserScreenshotIntervalMs = kDefaultBrowserScreenshotIntervalMs,
  });

  factory AppConfig.fromJson(Map<String, dynamic> json,
      {int defaultCorePort = kDefaultCorePort}) {
    final providers = <String, ProviderConfig>{};
    if (json['providers'] is Map<String, dynamic>) {
      for (final entry in (json['providers'] as Map<String, dynamic>).entries) {
        providers[entry.key] = ProviderConfig.fromJson(
            entry.value as Map<String, dynamic>,
            name: entry.key);
      }
    }

    final agentTypes = <String, AgentTypeConfig>{};
    if (json['agent_types'] is Map<String, dynamic>) {
      for (final entry
          in (json['agent_types'] as Map<String, dynamic>).entries) {
        agentTypes[entry.key] = AgentTypeConfig.fromJson(
            entry.key, entry.value as Map<String, dynamic>);
      }
    }

    // `spill` 是个可选的顶层块；`preview_chars` 缺失 / 写成 0、负数、文字时
    // 一律回落到缺省值（与其它可选键的处理方式一致）。
    var previewChars = kDefaultSpillPreviewChars;
    final spill = json['spill'];
    if (spill is Map<String, dynamic>) {
      final raw = spill['preview_chars'];
      if (raw is int && raw >= kMinSpillPreviewChars) previewChars = raw;
    }

    // `tool` 是可选的顶层块；`parallel_max` 缺键 / 非整数 / 负数一律回落 0
    // （= 不设上限），并打印一次提示。
    final tool = json['tool'];
    final toolParallelMax = _parseToolParallelMax(
        tool is Map<String, dynamic> ? tool['parallel_max'] : null);

    // `core` 是可选的顶层块（change `windows-desktop-shell` D2）：`port` 缺席 /
    // 非整数 / 越界一律回落默认常量并打印一次提示（不静默、也不阻塞启动）。
    // 同一块里还有 `health` 子块与 `debug_hooks`（change `core-health-watchdog` 1.1）。
    final core = json['core'];
    final corePort =
        _parseCorePort(core is Map<String, dynamic> ? core['port'] : null, defaultCorePort);
    final coreHealth = _parseCoreHealth(core);
    final debugHooks = _parseDebugHooks(core);

    // `browser.screenshot` 是可选块（change browser-headless-panel）：三个键缺失 /
    // 非整数 / 越界一律回落缺省，逐键打印一次提示。键名与配置文档一致（snake_case）。
    final rawBrowser = json['browser'];
    final rawScreenshot = rawBrowser is Map ? rawBrowser['screenshot'] : null;
    final screenshotBlock = rawScreenshot is Map
        ? Map<String, dynamic>.from(rawScreenshot)
        : const <String, dynamic>{};
    final browserScreenshotQuality = _parseBrowserScreenshotInt(
      raw: screenshotBlock['quality'],
      fallback: kDefaultBrowserScreenshotQuality,
      min: kMinBrowserScreenshotQuality,
      max: kMaxBrowserScreenshotQuality,
      key: 'quality',
    );
    final browserScreenshotMaxWidth = _parseBrowserScreenshotInt(
      raw: screenshotBlock['max_width'],
      fallback: kDefaultBrowserScreenshotMaxWidth,
      min: kMinBrowserScreenshotMaxWidth,
      key: 'max_width',
    );
    final browserScreenshotIntervalMs = _parseBrowserScreenshotInt(
      raw: screenshotBlock['interval_ms'],
      fallback: kDefaultBrowserScreenshotIntervalMs,
      min: kMinBrowserScreenshotIntervalMs,
      key: 'interval_ms',
    );

    // `profile` 是可选的顶层块（change `chat-bubbles-avatars` D2）：缺席静默；不是
    // 对象 ⇒ 读作"没有资料"并打一行日志；块里两项都没有值 ⇒ 归成 null（不写空块）。
    final rawProfile = json['profile'];
    UserProfile? profile;
    if (rawProfile == null) {
      profile = null;
    } else if (rawProfile is Map) {
      final parsed = UserProfile.fromJson(Map<String, dynamic>.from(rawProfile));
      profile = parsed.isEmpty ? null : parsed;
    } else {
      if (!_illegalProfileBlockReported) {
        _illegalProfileBlockReported = true;
        debugPrint('[AliasAgent] profile=$rawProfile is not an object — '
            'treating it as "no user profile"');
      }
      profile = null;
    }

    return AppConfig(
      version: json['version'] as int? ?? 1,
      providers: providers,
      agentTypes: agentTypes,
      imageGenerationDefault: ImageGenerationTarget.parse(json['image_generation_default']),
      search: json['search'] as Map<String, dynamic>?,
      profile: profile,
      // `mcp` 是可选的顶层块（change `add-mcp-client` D2）：缺席 ⇒ null；非对象 /
      // 空 servers ⇒ 归成 null（不写空块）；非法项留在 McpConfig.invalid 里点名。
      mcp: _parseMcp(json['mcp']),
      spillPreviewChars: previewChars,
      toolParallelMax: toolParallelMax,
      corePort: corePort,
      coreHealth: coreHealth,
      debugHooks: debugHooks,
      browserScreenshotQuality: browserScreenshotQuality,
      browserScreenshotMaxWidth: browserScreenshotMaxWidth,
      browserScreenshotIntervalMs: browserScreenshotIntervalMs,
    );
  }

  static McpConfig? _parseMcp(Object? raw) {
    if (raw == null) return null;
    final parsed = McpConfig.fromJson(raw);
    return parsed.isEmpty ? null : parsed;
  }

  Map<String, dynamic> toJson() {
    final m = <String, dynamic>{
      'version': version,
      if (imageGenerationDefault != null) 'image_generation_default': imageGenerationDefault!.toJson(),
      'providers': providers.map((k, v) => MapEntry(k, v.toJson())),
      'agent_types': agentTypes.map((k, v) => MapEntry(k, v.toJson())),
      'spill': {'preview_chars': spillPreviewChars},
      // 总是写回：这个旋钮没有界面，只能靠 config.json 改（同 spill）。
      'tool': {'parallel_max': toolParallelMax},
      // 总是写回 `core` 块：`ConfigService.save` 整份覆盖写盘，不写回就会在用户
      // 「保存一次 provider」之后丢掉这个键（与 `profile` 块的降级边界同一类）。
      // `core.health.*` 与 `core.debug_hooks` 同理（change `core-health-watchdog` 1.1）。
      'core': {
        'port': corePort,
        'health': coreHealth.toJson(),
        'debug_hooks': debugHooks,
      },
      // 同上：截图配置键没有界面，只能靠 config.json 改；整份覆盖保存时必须写回。
      'browser': {
        'screenshot': {
          'quality': browserScreenshotQuality,
          'max_width': browserScreenshotMaxWidth,
          'interval_ms': browserScreenshotIntervalMs,
        },
      },
    };
    // Conditionally include search when non-null and non-empty
    if (search != null && search!.isNotEmpty) {
      m['search'] = search;
    }
    // 用户资料块只在至少一项有值时写回（没有资料不写空块）。
    if (profile != null && !profile!.isEmpty) {
      m['profile'] = profile!.toJson();
    }
    // MCP 块同理：没有配置就不写空块；有配置时整份写回（保存 provider 不丢 MCP）。
    if (mcp != null && !mcp!.isEmpty) {
      m['mcp'] = mcp!.toJson();
    }
    return m;
  }

  /// 复制一份只替换指定字段的配置。
  ///
  /// 模板保存与首启补问都必须走"在现有配置上换掉必要字段"，而不是拿一份新的缺省
  /// 配置整份覆盖 —— 后者会静默丢掉 providers / search / spill / 其它模板。
  AppConfig copyWith({
    ImageGenerationTarget? imageGenerationDefault,
    bool clearImageGenerationDefault = false,
    int? version,
    Map<String, ProviderConfig>? providers,
    Map<String, AgentTypeConfig>? agentTypes,
    Map<String, dynamic>? search,
    UserProfile? profile,
    bool clearProfile = false,
    McpConfig? mcp,
    bool clearMcp = false,
    int? spillPreviewChars,
    int? toolParallelMax,
    int? corePort,
    CoreHealthSettings? coreHealth,
    bool? debugHooks,
    int? browserScreenshotQuality,
    int? browserScreenshotMaxWidth,
    int? browserScreenshotIntervalMs,
  }) {
    return AppConfig(
      imageGenerationDefault: clearImageGenerationDefault ? null : imageGenerationDefault ?? this.imageGenerationDefault,
      version: version ?? this.version,
      providers: providers ?? this.providers,
      agentTypes: agentTypes ?? this.agentTypes,
      search: search ?? this.search,
      // 照 `GroupMember.copyWith(clearOverrides: true)` 的先例：`null` 不能表达
      // "清掉"，必须给一个显式的清除开关。
      profile: clearProfile ? null : (profile ?? this.profile),
      // 同 `clearProfile`：`null` 不能表达「清掉 MCP 块」，必须给显式开关。
      mcp: clearMcp ? null : (mcp ?? this.mcp),
      spillPreviewChars: spillPreviewChars ?? this.spillPreviewChars,
      toolParallelMax: toolParallelMax ?? this.toolParallelMax,
      corePort: corePort ?? this.corePort,
      coreHealth: coreHealth ?? this.coreHealth,
      debugHooks: debugHooks ?? this.debugHooks,
      browserScreenshotQuality:
          browserScreenshotQuality ?? this.browserScreenshotQuality,
      browserScreenshotMaxWidth:
          browserScreenshotMaxWidth ?? this.browserScreenshotMaxWidth,
      browserScreenshotIntervalMs:
          browserScreenshotIntervalMs ?? this.browserScreenshotIntervalMs,
    );
  }
}
