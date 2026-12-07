import 'package:uuid/uuid.dart';
import '../services/logging.dart';
import 'mcp_config.dart';
import 'model_catalog_entry.dart';

/// 当前支持的外部 harness provider 类型（change `add-external-harness-agent` 任务 1.1）。
///
/// `kind` 缺席 / 空串 = HTTP provider（既有行为逐字不变）；本集合里的值 = 外部
/// harness provider；其它非空值由 provider 保存 / 配置校验 / 候选预检**可归因拒绝**
/// 并列出本集合。首接只有 Codex；Gemini CLI 只留适配器接口（不在本集合）。
const Set<String> kExternalProviderKinds = <String>{kProviderKindCodex};

/// Codex 型 provider 的 `kind` 取值。
const String kProviderKindCodex = 'codex';

/// 一个供应商的配置（change `add-provider-model-discovery` 任务 2.2）。
///
/// `models` / `discovered_at` 是模型探测写回的目录快照：旧配置没有这两个键时读成
/// "空目录 + 从未探测"，不写迁移代码。`toJson` 只在真的探测过（有目录或有时刻）时
/// 写回这两个键 —— 从未探测的供应商保持原有形状，探测写回不会顺带改动其它供应商。
///
/// change `add-external-harness-agent` D1/D12：`kind` 是可选判别字段。
///   - 缺席 / 空串 / null ⇒ HTTP provider：`api_key` 必填（沿既有解析，缺了照样是
///     配置错误）、`base_url` 照旧；`command` / 两个超时**不参与** HTTP 行为，出现时
///     只打一行日志点名忽略。
///   - `codex` ⇒ 外部 Codex harness provider：`api_key` / `base_url` 允许缺席（读成
///     空串），`command` / `startup_timeout_ms` / `shutdown_timeout_ms` 生效。
///   - 其它非空值 ⇒ **解析阶段不抛错**（一条手误的 kind 不该让应用启动失败），但
///     [kindValidationError] 给出可归因错误，由保存 / 校验 / 预检拒绝。
///
/// 两个超时的缺省与范围**直接复用** [kMcpDefaultConnectTimeoutMs] /
/// [kMcpMinConnectTimeoutMs] / [kMcpMaxConnectTimeoutMs] /
/// [kMcpDefaultShutdownTimeoutMs] / [kMcpMinShutdownTimeoutMs] /
/// [kMcpMaxShutdownTimeoutMs]（同一产品里既有的启动等待 / 关闭常量），不另编数字。
class ProviderConfig {
  final String? providerId;
  final List<String> imageModels;
  final String imageDiscoveryStatus;
  final String? imageDiscoveredAt;
  final bool imageFilterVerified;
  final int credentialRevision;

  Map<String, dynamic> get imageCatalogJson => {
    if (providerId != null) 'provider_id': providerId,
    'image_models': imageModels,
    'image_discovery_status': imageDiscoveryStatus,
    if (imageDiscoveredAt != null) 'image_discovered_at': imageDiscoveredAt,
  };
  final String apiKey;
  final String baseUrl;
  final List<ModelCatalogEntry> models;
  final String? discoveredAt;

  /// 可选判别字段：`null` = HTTP provider；`'codex'` = 外部 Codex harness。
  ///
  /// **保留原值**（非空即原样保存），未知值不在这里拒绝 —— 见 [kindValidationError]。
  final String? kind;

  /// Codex provider 的可执行文件（显式配置优先；`null` = 走自动发现链）。
  final String? command;

  /// Codex provider 的启动 / 握手超时（毫秒）；非法值回落缺省并留一行日志。
  final int startupTimeoutMs;

  /// Codex provider 的关闭 / 取消中断等待上界（毫秒）；非法值回落缺省。
  final int shutdownTimeoutMs;

  const ProviderConfig({
    this.providerId,
    this.imageModels = const [],
    this.imageDiscoveryStatus = 'unknown',
    this.imageDiscoveredAt,
    this.imageFilterVerified = false,
    this.credentialRevision = 0,
    required this.apiKey,
    required this.baseUrl,
    this.models = const [],
    this.discoveredAt,
    this.kind,
    this.command,
    this.startupTimeoutMs = kMcpDefaultConnectTimeoutMs,
    this.shutdownTimeoutMs = kMcpDefaultShutdownTimeoutMs,
  });

  /// 是不是外部 harness provider（非空 `kind`）。
  bool get isExternal => kind != null && kind!.isNotEmpty;

  /// 是不是 Codex 型 provider。
  bool get isCodex => kind == kProviderKindCodex;

  /// `kind` 的合法性：`null`（HTTP）或 [kExternalProviderKinds] 里的值 ⇒ `null`；
  /// 其它非空值 ⇒ 可归因错误（点名该值与支持的类型）。
  String? get kindValidationError {
    final value = kind;
    if (value == null || value.isEmpty) return null;
    if (kExternalProviderKinds.contains(value)) return null;
    return 'provider 的 kind "$value" 不受支持：当前支持 HTTP（省略 kind）与 '
        '${kExternalProviderKinds.join(" / ")}';
  }

  factory ProviderConfig.fromJson(Map<String, dynamic> json, {String? name}) {
    final rawKind = json['kind'];
    String? kind;
    if (rawKind == null) {
      kind = null;
    } else if (rawKind is String) {
      // 空串 = HTTP（与缺席同义）；其余原样保留，未知值交给上层拒绝。
      kind = rawKind.isEmpty ? null : rawKind;
    } else {
      // 类型错（数字 / 对象…）：不抛错，但也不能静默当 HTTP —— 把原始值转成字符串
      // 交给上层校验拒绝并点名。
      kind = '$rawKind';
      _log('kind-not-string',
          '[AliasAgent] provider "${name ?? "<名>"}" 的 kind 不是字符串'
          '（原始值：$rawKind），将按不受支持的类型交给上层校验');
    }
    final external = kind != null && kind.isNotEmpty;
    final label = name ?? '<名>';

    if (!external) {
      // HTTP provider：`api_key` 的既有必填口径逐字保留（缺了照样是配置错误）；
      // 三个 Codex 专属键只忽略不生效，但**不静默**吞掉。
      for (final key in const [
        'command',
        'startup_timeout_ms',
        'shutdown_timeout_ms'
      ]) {
        if (json.containsKey(key)) {
          _log('http-ignores-$label-$key',
              '[AliasAgent] provider "$label" 是 HTTP provider（无 kind）：'
              '键 "$key" 对 HTTP provider 不适用，已忽略');
        }
      }
      return ProviderConfig(
        providerId: json['provider_id'] as String?,
        imageModels: (json['image_models'] as List?)?.cast<String>() ?? const [],
        imageDiscoveryStatus: json['image_discovery_status'] as String? ?? 'unknown',
        imageDiscoveredAt: json['image_discovered_at'] as String?,
        imageFilterVerified: json['image_filter_verified'] == true,
        credentialRevision: json['credential_revision'] as int? ?? 0,
        apiKey: json['api_key'] as String,
        baseUrl: json['base_url'] as String? ?? '',
        models: _parseModels(json['models']),
        discoveredAt: _parseDiscoveredAt(json['discovered_at']),
        kind: null,
      );
    }

    // 外部 harness provider：不要 api_key / base_url（允许缺席，读成空串）。
    final rawCommand = json['command'];
    String? command;
    if (rawCommand == null) {
      command = null;
    } else if (rawCommand is String) {
      command = rawCommand.trim().isEmpty ? null : rawCommand.trim();
    } else {
      command = null;
      _log('command-not-string-$label',
          '[AliasAgent] provider "$label" 的 command 不是字符串'
          '（原始值：$rawCommand），回落自动发现链');
    }

    return ProviderConfig(
      apiKey: json['api_key'] as String? ?? '',
      baseUrl: json['base_url'] as String? ?? '',
      models: _parseModels(json['models']),
      discoveredAt: _parseDiscoveredAt(json['discovered_at']),
      kind: kind,
      command: command,
      startupTimeoutMs: _parseTimeout(
        json['startup_timeout_ms'],
        'startup_timeout_ms',
        kMcpDefaultConnectTimeoutMs,
        kMcpMinConnectTimeoutMs,
        kMcpMaxConnectTimeoutMs,
        label,
      ),
      shutdownTimeoutMs: _parseTimeout(
        json['shutdown_timeout_ms'],
        'shutdown_timeout_ms',
        kMcpDefaultShutdownTimeoutMs,
        kMcpMinShutdownTimeoutMs,
        kMcpMaxShutdownTimeoutMs,
        label,
      ),
    );
  }

  /// `startup_timeout_ms` / `shutdown_timeout_ms`：缺失 = 缺省；非法（非整数 / 越界）
  /// = 回落缺省并打一行日志（点名 provider、键与原始值）。
  static int _parseTimeout(
    Object? raw,
    String key,
    int fallback,
    int min,
    int max,
    String providerName,
  ) {
    if (raw == null) return fallback;
    if (raw is int && raw >= min && raw <= max) return raw;
    _log('timeout-$providerName-$key',
        '[AliasAgent] provider "$providerName" 的 $key=$raw 不是 $min..$max 的整数'
        '—— 回落缺省 $fallback');
    return fallback;
  }

  /// `models` 的解析：缺失 = 空目录；不是数组 = 整体按空目录处理并打一行日志点名原始值
  /// （非数组没有条目可逐条回落）；是数组时缺字符串 `id` 的条目逐条丢弃（日志由
  /// [ModelCatalogEntry.fromJson] 打，逐条点名原始 JSON）。
  static List<ModelCatalogEntry> _parseModels(Object? raw) {
    if (raw == null) return const [];
    if (raw is! List) {
      debugPrint('[AliasAgent] providers.<名>.models 不是数组（原始值：$raw），'
          '按空目录处理');
      return const [];
    }
    final parsed = <ModelCatalogEntry>[];
    for (final item in raw) {
      final entry = ModelCatalogEntry.fromJson(item);
      if (entry != null) parsed.add(entry);
    }
    return List<ModelCatalogEntry>.unmodifiable(parsed);
  }

  /// `discovered_at` 解析：缺失 = 从未探测；不是非空字符串 = 按从未探测处理并打一行日志。
  static String? _parseDiscoveredAt(Object? raw) {
    if (raw == null) return null;
    if (raw is String && raw.isNotEmpty) return raw;
    debugPrint('[AliasAgent] providers.<名>.discovered_at 不是字符串'
        '（原始值：$raw），按从未探测处理');
    return null;
  }

  Map<String, dynamic> toJson() {
    final map = <String, dynamic>{};
    if (isExternal) {
      // Codex（以及未知 kind —— 原样写回，避免保存其它 provider 时把用户的 kind
      // 静默丢掉）：不写 api_key / base_url。
      map['kind'] = kind;
      if (command != null) map['command'] = command;
      map['startup_timeout_ms'] = startupTimeoutMs;
      map['shutdown_timeout_ms'] = shutdownTimeoutMs;
    } else {
      // HTTP provider：与引入 kind 之前逐字一致。
      if (providerId != null || imageDiscoveryStatus != 'unknown') map.addAll(imageCatalogJson);
      if (credentialRevision != 0) map['credential_revision'] = credentialRevision;
      if (imageFilterVerified) map['image_filter_verified'] = true;
      map['api_key'] = apiKey;
      map['base_url'] = baseUrl;
    }
    if (models.isNotEmpty || discoveredAt != null) {
      map.addAll({
        'models': [for (final model in models) model.toJson()],
      });
    }
    if (discoveredAt != null) {
      map.addAll({'discovered_at': discoveredAt});
    }
    return map;
  }

  /// Both management surfaces save the image evidence against the same HTTP identity.
  factory ProviderConfig.savedHttp({
    required ProviderConfig? previous,
    required String apiKey,
    required String baseUrl,
    required List<ModelCatalogEntry> models,
    required String? discoveredAt,
  }) {
    final before = previous?.isExternal == false ? previous : null;
    final endpoint = normalizeBaseUrl(baseUrl);
    final same = before != null && before.apiKey == apiKey &&
        normalizeBaseUrl(before.baseUrl) == endpoint;
    return ProviderConfig(
      apiKey: apiKey,
      baseUrl: endpoint,
      models: models,
      discoveredAt: discoveredAt,
      providerId: before?.providerId ?? const Uuid().v4(),
      imageModels: same ? before.imageModels : const [],
      imageDiscoveredAt: same ? before.imageDiscoveredAt : null,
      imageDiscoveryStatus: same ? before.imageDiscoveryStatus : 'unknown',
      imageFilterVerified: same && before.imageFilterVerified,
      credentialRevision: same ? before.credentialRevision : (before?.credentialRevision ?? 0) + 1,
    );
  }

  ProviderConfig copyWith({
    String? providerId,
    List<String>? imageModels,
    String? imageDiscoveryStatus,
    String? imageDiscoveredAt,
    bool? imageFilterVerified,
    String? apiKey,
    String? baseUrl,
    List<ModelCatalogEntry>? models,
    String? discoveredAt,
    String? kind,
    String? command,
    bool clearCommand = false,
    int? startupTimeoutMs,
    int? shutdownTimeoutMs,
  }) {
    return ProviderConfig(
      providerId: providerId ?? this.providerId,
      imageModels: imageModels ?? this.imageModels,
      imageDiscoveryStatus: imageDiscoveryStatus ?? this.imageDiscoveryStatus,
      imageDiscoveredAt: imageDiscoveredAt ?? this.imageDiscoveredAt,
      imageFilterVerified: imageFilterVerified ?? this.imageFilterVerified,
      credentialRevision: credentialRevision,
      apiKey: apiKey ?? this.apiKey,
      baseUrl: baseUrl ?? this.baseUrl,
      models: models ?? this.models,
      discoveredAt: discoveredAt ?? this.discoveredAt,
      kind: kind ?? this.kind,
      command: clearCommand ? null : (command ?? this.command),
      startupTimeoutMs: startupTimeoutMs ?? this.startupTimeoutMs,
      shutdownTimeoutMs: shutdownTimeoutMs ?? this.shutdownTimeoutMs,
    );
  }

  /// 同一个键只打一次（重复读配置不刷屏；与 `mcp_config` 的 `_logOnce` 同口径）。
  static final Set<String> _reported = <String>{};

  static void _log(String key, String line) {
    if (!_reported.add(key)) return;
    debugPrint(line);
  }

  /// 仅测试用：清掉「已经报过一次」的标记。
  static void resetLogReportsForTests() => _reported.clear();
}

/// 网关地址归一化（change `add-provider-model-discovery` 任务 2.2，设计 D2）。
///
/// 规则只有一条：剥掉尾随的 `/`，再剥掉尾部路径段 `/v1`，循环至稳定；其余路径逐字保留。
/// 存储值与两条拼接（对话 `{base_url}/v1/messages`、探测 `{base_url}/v1/models`）同源，
/// 用户粘 `http://127.0.0.1:3425/v1` 也不会拼出 `/v1/v1/`。
String normalizeBaseUrl(String raw) {
  var url = raw;
  while (true) {
    if (url.endsWith('/')) {
      url = url.substring(0, url.length - 1);
    } else if (url.endsWith('/v1')) {
      url = url.substring(0, url.length - 3);
    } else {
      return url;
    }
  }
}
