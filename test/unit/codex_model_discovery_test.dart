import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:path/path.dart' as p;

import 'package:alias_agent/models/app_config.dart';
import 'package:alias_agent/models/model_catalog_entry.dart';
import 'package:alias_agent/services/external/codex_model_discovery.dart';
import 'package:alias_agent/services/config_service.dart';

/// Codex 模型/档位发现（change `add-external-harness-agent` 任务 3.6 / design D13）。
///
/// 覆盖：`model/list` 分页映射、`models_cache.json` 回退映射、两路都失败保留旧目录、
/// `defaultReasoningEffort` 映射、写回 provider 的 models + discovered_at。
void main() {
  late Directory dir;
  late String configPath;
  late String cachePath;

  setUp(() {
    dir = Directory.systemTemp.createTempSync('codex_discovery_');
    configPath = p.join(dir.path, 'config.json');
    cachePath = p.join(dir.path, 'models_cache.json');
  });

  tearDown(() {
    try {
      if (dir.existsSync()) dir.deleteSync(recursive: true);
    } catch (_) {}
  });

  void obs(String line) {
    // ignore: avoid_print
    print('  [OBS] $line');
  }

  AppConfig baseConfig() {
    final config = AppConfig.fromJson({
      'version': 1,
      'providers': {
        'codex-local': {
          'kind': 'codex',
          'command': r'C:\tools\codex.exe',
          'models': [
            {'id': 'old-model', 'display_name': '旧模型'},
          ],
          'discovered_at': '2026-11-01T00:00:00.000Z',
        },
      },
      'agent_types': {
        'writer': {'provider': 'codex-local', 'model': 'old-model'},
      },
    });
    ConfigService.save(config, configPath: configPath);
    return config;
  }

  ModelCatalogEntry entry(String id, String? display, List<String> efforts,
          String? defaultEffort) =>
      ModelCatalogEntry(
        id: id,
        displayName: display,
        inputModalities: const ['text'],
        reasoningEfforts: efforts,
        defaultReasoningEffort: defaultEffort,
      );

  group('model/list 分页映射', () {
    test('两页模型合并、字段映射进目录并写回 provider', () async {
      final config = baseConfig();
      final cursors = <String?>[];
      final source = _FakeModelListSource(
        pages: [
          CodexModelListPage(
            data: [
              {
                'id': 'gpt-a',
                'displayName': '模型 A',
                'inputModalities': ['text'],
                'supportedReasoningEfforts': ['low', 'high', 'ultra'],
                'defaultReasoningEffort': 'ultra',
              },
            ],
            nextCursor: 'page-2',
          ),
          CodexModelListPage(
            data: [
              {
                'id': 'gpt-b',
                'displayName': '模型 B',
                'inputModalities': ['text'],
                'supportedReasoningEfforts': ['low'],
                'defaultReasoningEffort': 'low',
                'contextWindow': 12345,
              },
            ],
            nextCursor: null,
          ),
        ],
        onFetch: (cursor) => cursors.add(cursor),
      );
      final discovery = CodexModelDiscovery(
        sourceFactory: (provider, name) => source,
        modelsCachePath: cachePath,
        configPath: configPath,
        clock: () => DateTime.utc(2026, 12, 4, 12),
      );
      final report = await discovery.discover(config, 'codex-local');
      obs('success=${report.success} source=${report.source} '
          'entries=${report.entries.map((e) => e.id).toList()}'
          ' cursors=$cursors');
      obs('映射后的条目=${report.entries.map((e) => '${e.id}/${e.displayName}/'
          '${e.reasoningEfforts}/default=${e.defaultReasoningEffort}').toList()}');
      expect(report.success, isTrue);
      expect(report.source, 'model/list');
      expect(report.entries.map((e) => e.id).toList(), ['gpt-a', 'gpt-b']);
      expect(report.entries[0].displayName, '模型 A');
      expect(report.entries[0].inputModalities, ['text']);
      expect(report.entries[0].reasoningEfforts, ['low', 'high', 'ultra']);
      expect(report.entries[0].defaultReasoningEffort, 'ultra');
      expect(report.entries[0].contextWindow, isNull);
      expect(report.entries[1].defaultReasoningEffort, 'low');
      expect(report.entries[1].contextWindow, isNull,
          reason: 'Codex Model 没有 contextWindow 字段时记未知，不编造');
      expect(cursors, [null, 'page-2']);
      expect(source.closed, isTrue, reason: '查询后必须关闭短生命周期连接');

      final disk = ConfigService.load(configPath: configPath).config!;
      final provider = disk.providers['codex-local']!;
      obs('写回的 provider：models=${provider.models.map((m) => m.id).toList()} '
          'discoveredAt=${provider.discoveredAt}');
      expect(provider.models.map((m) => m.id).toList(), ['gpt-a', 'gpt-b']);
      expect(provider.models[0].defaultReasoningEffort, 'ultra');
      expect(provider.discoveredAt, '2026-12-04T12:00:00.000Z');
      expect(disk.agentTypes['writer']!.model, 'old-model',
          reason: '发现只改 provider 目录，不改模板');
    });

    test('nextCursor 原地打转：可归因失败（不无限循环）', () async {
      final config = baseConfig();
      final source = _FakeModelListSource(
        pages: [
          CodexModelListPage(
            data: [
              {'id': 'm1'},
            ],
            nextCursor: 'same',
          ),
          CodexModelListPage(
            data: [
              {'id': 'm2'},
            ],
            nextCursor: 'same',
          ),
        ],
      );
      final discovery = CodexModelDiscovery(
        sourceFactory: (provider, name) => source,
        modelsCachePath: cachePath,
        configPath: configPath,
      );
      final report = await discovery.discover(config, 'codex-local');
      obs('打转 cursor ⇒ success=${report.success} error=${report.error}');
      expect(report.success, isFalse);
      expect(report.error, contains('nextCursor'));
    });

    test('RPC 返回空目录：回退 models_cache（不静默给空下拉）', () async {
      final config = baseConfig();
      final source = _FakeModelListSource(
        pages: [CodexModelListPage(data: const [], nextCursor: null)],
      );
      File(cachePath).writeAsStringSync(jsonEncode({
        'fetched_at': '2026-12-01T00:00:00.000Z',
        'models': [
          {
            'slug': 'from-cache',
            'display_name': '缓存模型',
            'default_reasoning_level': 'max',
            'supported_reasoning_levels': [
              {'effort': 'low'},
              {'effort': 'max'},
            ],
          },
        ],
      }));
      final discovery = CodexModelDiscovery(
        sourceFactory: (provider, name) => source,
        modelsCachePath: cachePath,
        configPath: configPath,
      );
      final report = await discovery.discover(config, 'codex-local');
      obs('空 RPC ⇒ source=${report.source} entries='
          '${report.entries.map((e) => e.id).toList()}');
      expect(report.success, isTrue);
      expect(report.source, 'models_cache');
      expect(report.entries.single.id, 'from-cache');
    });
  });

  group('models_cache.json 回退映射', () {
    test('slug/display_name/default_reasoning_level/档位映射并写回', () async {
      final config = baseConfig();
      File(cachePath).writeAsStringSync(jsonEncode({
        'fetched_at': '2026-12-02T03:04:05.000Z',
        'etag': 'x',
        'client_version': '0.171.0',
        'identity': {},
        'models': [
          {
            'slug': 'gpt-6.2-sol',
            'display_name': 'GPT 6.2 Sol',
            'description': 'desc',
            'default_reasoning_level': 'high',
            'supported_reasoning_levels': [
              {'effort': 'low', 'description': '快'},
              {'effort': 'high', 'description': '默认'},
              {'effort': 'ultra', 'description': '最强'},
            ],
          },
          {
            'slug': 'gpt-mini',
            'display_name': 'Mini',
            'default_reasoning_level': 'low',
            'supported_reasoning_levels': [
              {'effort': 'low'},
            ],
          },
        ],
      }));
      final discovery = CodexModelDiscovery(
        sourceFactory: (provider, name) => _FailingSource('登录失效'),
        modelsCachePath: cachePath,
        configPath: configPath,
        clock: () => DateTime.utc(2026, 12, 4),
      );
      final report = await discovery.discover(config, 'codex-local');
      obs('缓存回退：source=${report.source} entries=${report.entries.map((e) => e.id).toList()}');
      obs('缓存映射：${report.entries.map((e) => '${e.id}/${e.displayName}/'
          '${e.reasoningEfforts}/default=${e.defaultReasoningEffort}').toList()}');
      expect(report.success, isTrue);
      expect(report.source, 'models_cache');
      expect(report.entries.map((e) => e.id).toList(),
          ['gpt-6.2-sol', 'gpt-mini']);
      expect(report.entries.first.defaultReasoningEffort, 'high');
      expect(report.entries.first.reasoningEfforts, ['low', 'high', 'ultra']);
      expect(report.entries.last.defaultReasoningEffort, 'low');
      expect(report.discoveredAt, '2026-12-02T03:04:05.000Z',
          reason: '缓存回退用缓存自己的 fetched_at（状态里也标明来源是缓存）');

      final disk = ConfigService.load(configPath: configPath).config!;
      expect(disk.providers['codex-local']!.models.map((m) => m.id).toList(),
          ['gpt-6.2-sol', 'gpt-mini']);
    });

    test('缓存文件不存在 / 形状非法：与 RPC 失败一起可归因，保留旧目录', () async {
      final config = baseConfig();
      final before = File(configPath).readAsStringSync();
      final discovery = CodexModelDiscovery(
        sourceFactory: (provider, name) => _FailingSource('连接失败：socket'),
        modelsCachePath: p.join(dir.path, 'missing-cache.json'),
        configPath: configPath,
      );
      final report = await discovery.discover(config, 'codex-local');
      obs('两路失败：success=${report.success} error=${report.error} '
          'entries=${report.entries.map((e) => e.id).toList()}');
      expect(report.success, isFalse);
      expect(report.entries.map((e) => e.id).toList(), ['old-model'],
          reason: '失败时保留旧目录');
      expect(report.source, isNull);
      expect(report.error, contains('codex-local'));
      expect(report.error, contains('socket'));
      expect(report.error, contains('missing-cache.json'));
      expect(File(configPath).readAsStringSync(), before,
          reason: '失败时不写盘');
    });

    test('缓存解析失败（models 不是数组）：可归因，不静默给空目录', () async {
      final config = baseConfig();
      File(cachePath).writeAsStringSync(jsonEncode({'models': 'not-a-list'}));
      final discovery = CodexModelDiscovery(
        sourceFactory: (provider, name) => _FailingSource('RPC down'),
        modelsCachePath: cachePath,
        configPath: configPath,
      );
      final report = await discovery.discover(config, 'codex-local');
      obs('缓存坏形状 ⇒ success=${report.success} error=${report.error}');
      expect(report.success, isFalse);
      expect(report.entries.single.id, 'old-model');
      expect(report.error, contains('models 不是数组'));
    });

    test('非 Codex provider 被拒绝（该发现路径只服务 kind=codex）', () async {
      final config = AppConfig.fromJson({
        'version': 1,
        'providers': {
          'http-one': {'api_key': 'k', 'base_url': 'https://x.example'},
        },
        'agent_types': <String, dynamic>{},
      });
      final discovery = CodexModelDiscovery(
        sourceFactory: (provider, name) => _FailingSource('不该被调用'),
        modelsCachePath: cachePath,
        configPath: configPath,
      );
      final report = await discovery.discover(config, 'http-one');
      obs('HTTP provider ⇒ success=${report.success} error=${report.error}');
      expect(report.success, isFalse);
      expect(report.error, contains('kind'));
    });
  });
}

class _FakeModelListSource implements CodexModelListSource {
  _FakeModelListSource({required this.pages, this.onFetch});

  final List<CodexModelListPage> pages;
  final void Function(String? cursor)? onFetch;
  bool closed = false;
  int _index = 0;

  @override
  Future<CodexModelListPage> fetchPage({
    String? cursor,
    bool includeHidden = true,
  }) async {
    onFetch?.call(cursor);
    final page = pages[_index < pages.length ? _index : pages.length - 1];
    _index++;
    return page;
  }

  @override
  Future<void> close() async {
    closed = true;
  }
}

class _FailingSource implements CodexModelListSource {
  _FailingSource(this.message);

  final String message;

  @override
  Future<CodexModelListPage> fetchPage({
    String? cursor,
    bool includeHidden = true,
  }) async {
    throw StateError(message);
  }

  @override
  Future<void> close() async {}
}
