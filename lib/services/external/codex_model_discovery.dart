// Codex 型 Provider 的模型与档位发现（change `add-external-harness-agent`
// 任务 3.6 / design D13）。
//
// 数据源优先级：
//   ① 短生命周期 App Server 的 `model/list` RPC（`cursor` / `includeHidden`，按
//      `nextCursor` 取完）→ 把 `Model` 映射成 `ModelCatalogEntry`；
//   ② RPC 不可用（离线 / 未登录 / 版本不支持 / 空目录）⇒ 解析
//      `~/.codex/models_cache.json`；
//   ③ 两者都失败 ⇒ **保留旧目录**并返回可归因错误（点名 provider、RPC 原因、缓存路径）。
//
// 查询结束**必须**关闭短生命周期进程（不得为发现常驻一个 App Server）。写回走
// `AppConfig.copyWith` + `ConfigService.save`，其它 provider / 模板 / 搜索全部原样保留。
import 'dart:convert';
import 'dart:io';

import 'package:path/path.dart' as p;

import '../../models/app_config.dart';
import '../../models/model_catalog_entry.dart';
import '../../models/provider_config.dart';
import '../config_service.dart';
import '../runtime_paths.dart';
import '../provider_resolver.dart';
import '../logging.dart';
import '../model_discovery_service.dart';
import 'process_manager.dart';
import 'app_server_client.dart';

/// 一页 `model/list` 响应（`data` / `nextCursor`）。
class CodexModelListPage {
  const CodexModelListPage({required this.data, this.nextCursor});

  final List<Map<String, dynamic>> data;
  final String? nextCursor;
}

/// `model/list` 的数据源（可注入：单元测试用假实现，生产走 App Server 进程）。
abstract class CodexModelListSource {
  Future<CodexModelListPage> fetchPage({
    String? cursor,
    bool includeHidden = true,
  });

  /// 关闭数据源（生产 = 关闭短生命周期 App Server 进程）。
  Future<void> close();
}

/// 数据源工厂：拿到 provider 条目与它的名字。
typedef CodexModelListSourceFactory = CodexModelListSource Function(
    ProviderConfig provider, String providerName);

/// 生产实现：按该 Codex provider 起**短生命周期** app-server，握手后查 `model/list`。
class AppServerCodexModelListSource implements CodexModelListSource {
  AppServerCodexModelListSource({
    required this.providerName,
    required this.provider,
    this.workspace,
    this.environment,
    AppServerLauncher? launcher,
  }) {
    manager = AppServerProcessManager(
      label: 'discovery:$providerName',
      providerName: providerName,
      provider: provider,
      launcher: launcher,
    );
  }

  final String providerName;
  final ProviderConfig provider;

  /// 短生命周期进程的 cwd（省略 = 产品主目录；发现不依赖会话工作区）。
  final String? workspace;

  /// 只注入该子进程的环境（测试用；产品不传）。
  final Map<String, String>? environment;

  late final AppServerProcessManager manager;

  @override
  Future<CodexModelListPage> fetchPage({
    String? cursor,
    bool includeHidden = true,
  }) async {
    final runtime = RuntimePaths.current;
    if (runtime.profile == RuntimeProfile.test) {
      await Directory(runtime.codexHome).create(recursive: true);
    }
    final client = await manager.ensureStarted(
      workspace: workspace ?? ConfigService.workspaceDir,
      environment: environment,
    );
    return fetchConnectedPage(client, cursor: cursor, includeHidden: includeHidden);
  }

  static Future<CodexModelListPage> fetchConnectedPage(AppServerConnection client,
      {String? cursor, bool includeHidden = true}) async {
    final result = await client.request(
      'model/list',
      params: {
        'includeHidden': includeHidden,
        if (cursor != null && cursor.isNotEmpty) 'cursor': cursor,
      },
    );
    final data = <Map<String, dynamic>>[];
    final rawData = result['data'];
    if (rawData is List) {
      for (final item in rawData) {
        if (item is Map) data.add(Map<String, dynamic>.from(item));
      }
    }
    final rawNext = result['nextCursor'];
    return CodexModelListPage(
      data: data,
      nextCursor: rawNext is String && rawNext.isNotEmpty ? rawNext : null,
    );
  }

  @override
  Future<void> close() => manager.dispose();
}

/// Codex provider 的模型发现（实现既有的 `ProviderCatalogDiscovery` 接口）。
class CodexModelDiscovery implements ProviderCatalogDiscovery {
  CodexModelDiscovery({
    CodexModelListSourceFactory? sourceFactory,
    this.modelsCachePath,
    this.configPath,
    DateTime Function()? clock,
  })  : _sourceFactory = sourceFactory ??
            ((provider, providerName) => AppServerCodexModelListSource(
                  providerName: providerName,
                  provider: provider,
                )),
        clock = clock ?? DateTime.now;

  final CodexModelListSourceFactory _sourceFactory;

  /// `~/.codex/models_cache.json` 的路径；null = 产品主目录下的默认位置。
  final String? modelsCachePath;

  /// 写回哪份配置；null = 产品默认的 `~/.aliasagent/config.json`。
  final String? configPath;

  final DateTime Function() clock;

  String get _resolvedCachePath =>
      modelsCachePath ??
      p.join(RuntimePaths.current.codexAccountHome, 'models_cache.json');

  @override
  Future<ModelDiscoveryReport> discover(
      AppConfig config, String providerName) async {
    final provider = ProviderResolver(config).resolve(providerName);
    if (provider == null) {
      return ModelDiscoveryReport(
        success: false,
        providerName: providerName,
        entries: const [],
        added: 0,
        updated: 0,
        removed: 0,
        dropped: 0,
        error: 'provider "$providerName" 不存在',
        config: config,
      );
    }
    if (!provider.isCodex) {
      return ModelDiscoveryReport(
        success: false,
        providerName: providerName,
        entries: provider.models,
        added: 0,
        updated: 0,
        removed: 0,
        dropped: 0,
        error: 'provider "$providerName" 不是 Codex 型（kind），'
            'Codex 模型发现只服务 kind=codex 的 provider',
        discoveredAt: provider.discoveredAt,
        config: config,
      );
    }

    var entries = <ModelCatalogEntry>[];
    var dropped = 0;
    String? source;
    String? discoveredAt;
    String? rpcError;
    String? cacheError;

    // ① model/list RPC（短生命周期进程；无论成败都在 finally 关闭）。
    CodexModelListSource? listSource;
    try {
      listSource = _sourceFactory(provider, providerName);
      final seenCursors = <String>{};
      String? cursor;
      while (true) {
        final page = await listSource.fetchPage(cursor: cursor);
        for (final item in page.data) {
          final entry = _mapRpcModel(item);
          if (entry == null) {
            dropped++;
          } else {
            entries.add(entry);
          }
        }
        final next = page.nextCursor;
        if (next == null) break;
        if (!seenCursors.add(next)) {
          throw StateError('model/list 的 nextCursor 原地打转（$next）：拒绝无限循环');
        }
        cursor = next;
      }
      if (entries.isEmpty) {
        throw StateError('model/list 返回空目录');
      }
      source = 'model/list';
      discoveredAt = clock().toUtc().toIso8601String();
    } catch (e) {
      rpcError = '$e';
      entries = <ModelCatalogEntry>[];
      dropped = 0;
    } finally {
      try {
        await listSource?.close();
      } catch (e) {
        debugPrint('[AliasAgent] Codex 模型发现关闭短生命周期进程失败：$e');
      }
    }

    // ② models_cache.json 回退。
    if (source == null) {
      try {
        final cache = _readModelsCache(providerName);
        entries = cache.entries;
        dropped = cache.dropped;
        discoveredAt = cache.fetchedAt ?? clock().toUtc().toIso8601String();
        source = 'models_cache';
      } catch (e) {
        cacheError = '$e';
      }
    }

    // ③ 两路都失败：保留旧目录，不写盘。
    if (source == null) {
      return ModelDiscoveryReport(
        success: false,
        providerName: providerName,
        entries: provider.models,
        added: 0,
        updated: 0,
        removed: 0,
        dropped: 0,
        error: 'Codex 模型发现失败（provider "$providerName"）：'
            'model/list：${rpcError ?? "未知原因"}；'
            'models_cache（$_resolvedCachePath）：${cacheError ?? "未知原因"}',
        discoveredAt: provider.discoveredAt,
        config: config,
      );
    }

    final oldById = {for (final m in provider.models) m.id: m};
    final newById = {for (final m in entries) m.id: m};
    final added = newById.keys.where((id) => !oldById.containsKey(id)).length;
    final updated = newById.keys
        .where((id) => oldById.containsKey(id) && oldById[id] != newById[id])
        .length;
    final removed = oldById.keys.where((id) => !newById.containsKey(id)).length;

    final stableEntries = List<ModelCatalogEntry>.unmodifiable(entries);
    var next = config;
    if (!identical(provider, localCodexRuntime)) {
      next = config.copyWith(providers: {
        ...config.providers,
        providerName: provider.copyWith(models: stableEntries, discoveredAt: discoveredAt),
      });
      ConfigService.save(next, configPath: configPath);
    }
    debugPrint('[AliasAgent] Codex provider "$providerName" 模型发现成功'
        '（source=$source，models=${stableEntries.length}，dropped=$dropped）');

    return ModelDiscoveryReport(
      success: true,
      providerName: providerName,
      entries: stableEntries,
      added: added,
      updated: updated,
      removed: removed,
      dropped: dropped,
      discoveredAt: discoveredAt,
      source: source,
      config: next,
    );
  }

  // ---------------------------------------------------------------------------
  // 映射
  // ---------------------------------------------------------------------------

  /// `Model` → `ModelCatalogEntry`：`id` / `displayName` / `inputModalities` /
  /// `supportedReasoningEfforts` / `defaultReasoningEffort`（schema 已核实）。
  static ModelCatalogEntry? _mapRpcModel(Map<String, dynamic> raw) {
    final rawId = raw['id'] ?? raw['model'];
    if (rawId is! String || rawId.trim().isEmpty) {
      debugPrint('[AliasAgent] Codex model/list 条目缺字符串 id，已丢弃：$raw');
      return null;
    }
    final rawEfforts = raw['supportedReasoningEfforts'];
    final efforts = rawEfforts is List
        ? List<String>.unmodifiable(<String>[
            for (final effort in rawEfforts)
              if (effort is String && effort.trim().isNotEmpty) effort,
          ])
        : null;
    final rawDisplayName = raw['displayName'];
    final rawModalities = raw['inputModalities'];
    final rawDefault = raw['defaultReasoningEffort'];
    return ModelCatalogEntry(
      id: rawId,
      displayName:
          rawDisplayName is String && rawDisplayName.trim().isNotEmpty
              ? rawDisplayName
              : null,
      inputModalities: rawModalities is List
          ? List<String>.unmodifiable(<String>[
              for (final modality in rawModalities)
                if (modality is String) modality,
            ])
          : const <String>[],
      reasoningEfforts: efforts,
      defaultReasoningEffort:
          rawDefault is String && rawDefault.trim().isNotEmpty
              ? rawDefault.trim()
              : null,
    );
  }

  _ModelsCache _readModelsCache(String providerName) {
    final path = _resolvedCachePath;
    final file = File(path);
    if (!file.existsSync()) {
      throw StateError('缓存文件不存在：$path');
    }
    Object? decoded;
    try {
      decoded = jsonDecode(file.readAsStringSync());
    } on FormatException catch (e) {
      throw StateError('缓存文件不是合法 JSON（$path）：${e.message}');
    }
    if (decoded is! Map) {
      throw StateError('缓存顶层不是对象（$path）');
    }
    final rawModels = decoded['models'];
    if (rawModels is! List) {
      throw StateError('models_cache.json 的 models 不是数组'
          '（$path，实际 ${rawModels.runtimeType}）');
    }
    final entries = <ModelCatalogEntry>[];
    var dropped = 0;
    for (final item in rawModels) {
      final entry = _mapCacheModel(item);
      if (entry == null) {
        dropped++;
        debugPrint('[AliasAgent] Codex models_cache 条目缺 slug，已丢弃：$item');
      } else {
        entries.add(entry);
      }
    }
    if (entries.isEmpty) {
      throw StateError('缓存里没有可用模型（$path）');
    }
    final fetchedAt = decoded['fetched_at'];
    return _ModelsCache(
      entries: List<ModelCatalogEntry>.unmodifiable(entries),
      dropped: dropped,
      fetchedAt: fetchedAt is String && fetchedAt.trim().isNotEmpty
          ? fetchedAt.trim()
          : null,
    );
  }

  /// `models_cache.json` 的一项：`slug` → id、`display_name`、
  /// `default_reasoning_level`、`supported_reasoning_levels[].effort`。
  static ModelCatalogEntry? _mapCacheModel(Object? raw) {
    if (raw is! Map) return null;
    final rawId = raw['slug'];
    if (rawId is! String || rawId.trim().isEmpty) return null;
    final rawLevels = raw['supported_reasoning_levels'];
    final efforts = rawLevels is List
        ? List<String>.unmodifiable(<String>[
            for (final level in rawLevels)
              if (level is Map &&
                  level['effort'] is String &&
                  (level['effort'] as String).trim().isNotEmpty)
                level['effort'] as String,
          ])
        : null;
    final rawDisplayName = raw['display_name'];
    final rawDefault = raw['default_reasoning_level'];
    return ModelCatalogEntry(
      id: rawId,
      displayName:
          rawDisplayName is String && rawDisplayName.trim().isNotEmpty
              ? rawDisplayName
              : null,
      reasoningEfforts: efforts,
      defaultReasoningEffort:
          rawDefault is String && rawDefault.trim().isNotEmpty
              ? rawDefault.trim()
              : null,
    );
  }
}

class _ModelsCache {
  const _ModelsCache({
    required this.entries,
    required this.dropped,
    this.fetchedAt,
  });

  final List<ModelCatalogEntry> entries;
  final int dropped;
  final String? fetchedAt;
}
