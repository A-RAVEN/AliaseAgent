import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:path/path.dart' as p;
import 'package:sqflite_common_ffi/sqflite_ffi.dart';

import 'package:alias_agent/core/headless_core.dart';
import 'package:alias_agent/models/app_config.dart';
import 'package:alias_agent/services/config_service.dart';
import 'package:alias_agent/services/database_service.dart';

import 'helpers/fake_sidecar.dart';
import 'helpers/group_core_harness.dart';

/// 混合组（内置 HTTP 成员 + 外部 Codex 成员）走同一套调度（change
/// `add-external-harness-agent` 任务 8.1 / design D10）。
void main() {
  late Directory root;
  late HeadlessCore core;
  late WsRpcClient ws;
  late FakeSidecar sidecar;

  setUp(() async {
    root = Directory.systemTemp.createTempSync('external_group_mixed_');
    sidecar = FakeSidecar();
    final fixture = p.join(Directory.current.path, 'test', 'integration',
        'fixtures', 'fake_codex_app_server.dart');
    final wrapper = File(p.join(root.path, 'codex.cmd'));
    wrapper.writeAsStringSync(
      '@echo off\r\n'
      'set FAKE_CODEX_LOG=${p.join(root.path, 'codex-requests.jsonl')}\r\n'
      'set FAKE_CODEX_REACT_SCRIPT=valid\r\n'
      'dart "$fixture" %*\r\n',
    );
    final configPath = p.join(root.path, 'config.json');
    final config = AppConfig.fromJson({
      'version': 1,
      'providers': {
        'http-one': {
          'api_key': 'sk-x',
          'base_url': 'http://127.0.0.1:1',
        },
        'codex-local': {
          'kind': 'codex',
          'command': wrapper.path,
          'startup_timeout_ms': 20000,
          'shutdown_timeout_ms': 600,
        },
      },
      'agent_types': {
        'builtin': {
          'provider': 'http-one',
          'model': 'claude-x',
          'system_prompt': '你是内置成员。',
          'tools': <String>[],
          'max_context_tokens': 200000,
        },
        'external': {
          'provider': 'codex-local',
          'model': 'gpt-6.2-sol',
          'system_prompt': '你是外部成员。',
        },
      },
    });
    ConfigService.save(config, configPath: configPath);
    Directory(p.join(root.path, 'db')).createSync(recursive: true);
    sqfliteFfiInit();
    databaseFactory = databaseFactoryFfi;
    core = await buildHeadlessCore(
      config: config,
      sidecar: sidecar,
      openDatabase: () => DatabaseService.openAt(p.join(root.path, 'db')),
      configPath: configPath,
      attachmentsDir: p.join(root.path, 'attachments'),
    );
    await core.start(webRoot: p.join(root.path, 'no-web'));
    ws = await WsRpcClient.connect(core.websocketUrl);
  });

  tearDown(() async {
    for (final groupId in core.groups.runningGroupIds) {
      await core.groups.waitForChain(groupId).timeout(kTestChainTimeout);
    }
    await ws.close();
    await core.stop();
    try {
      DatabaseService.reset();
    } catch (_) {}
    try {
      if (root.existsSync()) root.deleteSync(recursive: true);
    } catch (_) {}
  });

  void obs(String line) {
    // ignore: avoid_print
    print('  [OBS] $line');
  }

  test('内置 + 外部成员同链：两步都 replied，链完成', () async {
    final created = await ws.request('group.create', {
      'title': '混合组',
      'reactionsEnabled': true,
      'maxRounds': 1,
      'parallelEnabled': false,
    });
    final groupId =
        ((created['result'] as Map)['group'] as Map)['id'] as String;
    final builtin = await ws.request('group.member.add', {
      'groupId': groupId,
      'name': '内置',
      'templateName': 'builtin',
    });
    final builtinId =
        ((builtin['result'] as Map)['member'] as Map)['id'] as String;
    final external = await ws.request('group.member.add', {
      'groupId': groupId,
      'name': '外部',
      'templateName': 'external',
    });
    final externalId =
        ((external['result'] as Map)['member'] as Map)['id'] as String;

    // 内置成员这一轮走假 sidecar：先排队它的流式回复。
    sidecar
      ..queueGroupReact(pass: false, message: '内置回复')
      ..queueDone();
    final sent = await ws.request('group.send', {
      'groupId': groupId,
      'text': '@外部 你好',
    });
    obs('group.send 返回=${sent['result']}');
    await core.groups.waitForChain(groupId);
    final chainJson = (await ws.request('group.chain', {'groupId': groupId}))
        ['result'] as Map;
    final steps = (chainJson['steps'] as List).cast<Map>();
    obs('链状态=${chainJson['status']} steps='
        '${steps.map((s) => '${s['memberId']}/${s['status']}/${s['source']}').toList()}');
    expect(chainJson['status'], 'completed');
    expect(steps, hasLength(2));
    final byMember = {for (final s in steps) s['memberId']: s};
    expect(byMember[externalId]!['status'], 'replied');
    expect(byMember[builtinId]!['status'], 'replied');
    expect(byMember[externalId]!['source'], 'mention',
        reason: '@外部 必须是强制轮，排最前');
  });
}
