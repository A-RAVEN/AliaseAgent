import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:path/path.dart' as p;

import 'package:alias_agent/models/app_config.dart';
import 'package:alias_agent/models/provider_config.dart';
import 'package:alias_agent/services/config_service.dart';
import 'package:alias_agent/services/external/codex_model_discovery.dart';

/// Codex 模型发现的真实进程路径（change `add-external-harness-agent` 任务 3.6）：
/// 用假 App Server 走 `model/list` 分页，**查询后短生命周期进程被关闭**，目录写回
/// provider，`GET /v1/models` 一次都不发。
void main() {
  late Directory dir;
  late String fixture;
  late String configPath;

  setUp(() {
    dir = Directory.systemTemp.createTempSync('codex_discovery_proc_');
    fixture = p.join(Directory.current.path, 'test', 'integration', 'fixtures',
        'fake_codex_app_server.dart');
    expect(File(fixture).existsSync(), isTrue);
    configPath = p.join(dir.path, 'config.json');
  });

  tearDown(() async {
    try {
      if (dir.existsSync()) dir.deleteSync(recursive: true);
    } catch (_) {}
  });

  void obs(String line) {
    // ignore: avoid_print
    print('  [OBS] $line');
  }

  test('model/list 分页 + 短生命周期进程关闭 + 目录写回', () async {
    final wrapper = File(p.join(dir.path, 'codex.cmd'));
    wrapper.writeAsStringSync('@echo off\r\ndart "$fixture" %*\r\n');
    final log = File(p.join(dir.path, 'requests.jsonl'));
    final provider = ProviderConfig(
      apiKey: '',
      baseUrl: '',
      kind: 'codex',
      command: wrapper.path,
      startupTimeoutMs: 20000,
      shutdownTimeoutMs: 2000,
    );
    final source = AppServerCodexModelListSource(
      providerName: 'codex-local',
      provider: provider,
      workspace: dir.path,
      environment: {'FAKE_CODEX_LOG': log.path, 'FAKE_CODEX_MODEL_PAGING': '1'},
    );
    final config = AppConfig.fromJson({
      'version': 1,
      'providers': {
        'codex-local': {
          'kind': 'codex',
          'command': wrapper.path,
          'models': [
            {'id': 'old'},
          ],
        },
      },
      'agent_types': <String, dynamic>{},
    });
    final discovery = CodexModelDiscovery(
      sourceFactory: (p, n) => source,
      modelsCachePath: p.join(dir.path, 'no-cache.json'),
      configPath: configPath,
    );

    final report = await discovery.discover(config, 'codex-local');
    obs('success=${report.success} source=${report.source} '
        'entries=${report.entries.map((e) => e.id).toList()} '
        'defaults=${report.entries.map((e) => e.defaultReasoningEffort).toList()}');
    expect(report.success, isTrue);
    expect(report.source, 'model/list');
    expect(report.entries.map((e) => e.id).toList(),
        ['gpt-page-1', 'gpt-page-2']);
    expect(report.entries.first.displayName, '第一页模型');
    expect(report.entries.last.defaultReasoningEffort, 'ultra');

    // 短生命周期：查询后进程必须已关闭（不能为发现留一个常驻 App Server）。
    expect(source.manager.isRunning, isFalse,
        reason: 'model/list 查询结束后必须关闭短生命周期进程');
    expect(source.manager.client, isNull);

    final requests = [
      for (final line in log.readAsLinesSync())
        if (line.trim().isNotEmpty)
          if (jsonDecode(line) case Map<String, dynamic> entry)
            if (entry['direction'] == 'in') entry['payload'] as Map,
    ];
    final methods = [for (final r in requests) r['method']];
    final cursors = [
      for (final r in requests)
        if (r['method'] == 'model/list') (r['params'] as Map?)?['cursor'],
    ];
    obs('请求方法=$methods；model/list cursors=$cursors');
    expect(methods.where((m) => m == 'model/list').length, 2);
    expect(cursors, [null, 'page2']);
    expect(methods.first, 'initialize');

    final disk = ConfigService.load(configPath: configPath).config!;
    final saved = disk.providers['codex-local']!;
    obs('写回：models=${saved.models.map((m) => m.id).toList()} '
        'discoveredAt=${saved.discoveredAt}');
    expect(saved.models.map((m) => m.id).toList(),
        ['gpt-page-1', 'gpt-page-2']);
    expect(saved.discoveredAt, isNotNull);
  });
}
