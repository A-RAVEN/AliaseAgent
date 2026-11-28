@Timeout(Duration(minutes: 3))
library;

// 发现流程与工具集注册（change `add-mcp-client` 任务 8.1，先红后绿）。
//
// 用 6.x 的假 stdio 服务端（真子进程）+ 真 `McpManager`。覆盖哪几件事：
//   ① 服务器暴露 3 个工具 ⇒ 注册表得到 3 个 `mcp__fixture__*` 定义、按 (server, raw) 排序；
//   ② `tools: []` ⇒ 合法，工具数 0、服务器状态 connected；
//   ③ 刷新时工具集变化 ⇒ 整代替换（旧名字消失、新名字出现）；
//   ④ 刷新失败（重复游标）⇒ 保留上一代；
//   ⑤ 冲突（重复原始名）⇒ 整代拒绝并点名两项；
//   ⑥ 两个服务器各有同名工具 `search` ⇒ 分别注册为两个不同公开名、互不覆盖。
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:path/path.dart' as p;

import 'package:alias_agent/models/mcp_config.dart';
import 'package:alias_agent/services/mcp/mcp_manager.dart';

void _obs(String label, Object? value) {
  // ignore: avoid_print
  print('[mcp 发现] $label: $value');
}

final String _fixturePath =
    p.absolute(p.join('test', 'integration', 'fixtures', 'fake_mcp_server.dart'));

void main() {
  late Directory tempDir;

  setUp(() async {
    tempDir = Directory.systemTemp.createTempSync('mcp_discovery_');
    await McpManager.instance.resetForTests();
  });

  tearDown(() async {
    await McpManager.instance.resetForTests();
    try {
      tempDir.deleteSync(recursive: true);
    } catch (_) {
      // Windows 文件锁：删不掉不影响结果。
    }
  });

  McpServerConfig server(String name,
      {int tools = 2,
      String? toolName,
      String mode = 'echo',
      String? controlFile}) {
    return McpServerConfig(
      name: name,
      transport: McpTransportKind.stdio,
      command: 'dart',
      args: <String>[
        _fixturePath,
        '--era', 'modern',
        '--mode', mode,
        '--tools', '$tools',
        if (toolName != null) ...<String>['--tool-name', toolName],
        if (controlFile != null) ...<String>['--control-file', controlFile],
      ],
      cwd: Directory.current.path,
    );
  }

  McpConfig configOf(List<McpServerConfig> servers,
          {int connectTimeoutMs = 60000, int shutdownTimeoutMs = 3000}) =>
      McpConfig(
        servers: <String, McpServerConfig>{
          for (final item in servers) item.name: item,
        },
        connectTimeoutMs: connectTimeoutMs,
        toolCallTimeoutMs: 60000,
        shutdownTimeoutMs: shutdownTimeoutMs,
      );

  test('① 3 个工具 ⇒ 3 个 mcp__fixture__* 定义、按 (server, raw) 排序', () async {
    await McpManager.instance.applyConfig(configOf([
      server('fixture', tools: 3),
    ]));
    final definitions = McpManager.instance.toolDefinitions;
    final names = [for (final d in definitions) d['name']];
    _obs('注册的公开名', names);
    _obs('routes', McpManager.instance.routes.keys.toList());
    expect(names, hasLength(3));
    expect(names, [
      'mcp__fixture__echo',
      'mcp__fixture__echo2',
      'mcp__fixture__echo3',
    ]);
    for (final definition in definitions) {
      expect(definition['input_schema'], isA<Map>());
      expect(definition['description'], contains('external MCP server'));
    }
    final status = McpManager.instance.statuses.single;
    _obs('状态', status.toJson());
    expect(status.state, McpServerState.connected);
    expect(status.toolCount, 3);
    expect(status.era, isNotNull);
    expect(status.protocolVersion, '2026-07-28');
  });

  test('② tools: [] ⇒ 合法（0 个工具，仍 connected）', () async {
    await McpManager.instance.applyConfig(configOf([
      server('fixture', tools: 0),
    ]));
    _obs('工具定义', McpManager.instance.toolDefinitions);
    final status = McpManager.instance.statuses.single;
    _obs('状态', status.toJson());
    expect(McpManager.instance.toolDefinitions, isEmpty);
    expect(status.state, McpServerState.connected);
    expect(status.toolCount, 0);
  });

  test('③ 刷新时工具集变化 ⇒ 整代替换（旧名字消失）', () async {
    final controlFile = p.join(tempDir.path, 'control.json');
    File(controlFile).writeAsStringSync('{"names":["alpha","beta"]}');
    await McpManager.instance.applyConfig(configOf([
      server('fixture', tools: 2, controlFile: controlFile),
    ]));
    expect([for (final d in McpManager.instance.toolDefinitions) d['name']],
        ['mcp__fixture__alpha', 'mcp__fixture__beta']);

    // 运行中换掉服务端的工具集，再刷新。
    File(controlFile).writeAsStringSync('{"names":["gamma"]}');
    await McpManager.instance.refreshTools('fixture');
    final names = [
      for (final d in McpManager.instance.toolDefinitions) d['name'],
    ];
    _obs('刷新后的公开名', names);
    expect(names, ['mcp__fixture__gamma'],
        reason: '整代替换：旧名字必须消失，不能是新旧混合');
    expect(McpManager.instance.statuses.single.toolCount, 1);
  });

  test('④ 刷新失败（重复游标）⇒ 保留上一代', () async {
    final controlFile = p.join(tempDir.path, 'control.json');
    File(controlFile).writeAsStringSync('{"names":["alpha","beta"]}');
    await McpManager.instance.applyConfig(configOf([
      server('fixture', tools: 2, controlFile: controlFile),
    ]));
    final before = [
      for (final d in McpManager.instance.toolDefinitions) d['name'],
    ];
    expect(before, hasLength(2));

    File(controlFile).writeAsStringSync('{"names":["alpha"],"dupCursor":true}');
    Object? thrown;
    try {
      await McpManager.instance.refreshTools('fixture');
    } catch (e) {
      thrown = e;
    }
    _obs('刷新失败原因', thrown);
    expect(thrown, isNotNull);
    expect(thrown.toString(), contains('cursor-x'));
    final after = [
      for (final d in McpManager.instance.toolDefinitions) d['name'],
    ];
    _obs('刷新失败后仍在的公开名', after);
    expect(after, before, reason: '刷新失败必须保留上一代工具');
    final status = McpManager.instance.statuses.single;
    expect(status.state, McpServerState.connected);
    expect(status.lastError, isNotNull, reason: '失败原因要在状态里可见');
  });

  test('⑤ 冲突（重复原始名）⇒ 整代拒绝并点名两项，保留上一代', () async {
    final controlFile = p.join(tempDir.path, 'control.json');
    File(controlFile).writeAsStringSync('{"names":["alpha"]}');
    await McpManager.instance.applyConfig(configOf([
      server('fixture', tools: 1, controlFile: controlFile),
    ]));
    expect([for (final d in McpManager.instance.toolDefinitions) d['name']],
        ['mcp__fixture__alpha']);

    File(controlFile).writeAsStringSync('{"names":["alpha"],"dupName":true}');
    Object? thrown;
    try {
      await McpManager.instance.refreshTools('fixture');
    } catch (e) {
      thrown = e;
    }
    _obs('冲突原因', thrown);
    expect(thrown, isNotNull);
    expect(thrown.toString(), contains('alpha'));
    expect(thrown.toString(), contains('fixture'));
    final after = [
      for (final d in McpManager.instance.toolDefinitions) d['name'],
    ];
    _obs('冲突后仍在的公开名', after);
    expect(after, ['mcp__fixture__alpha'], reason: '冲突必须保留上一代，不能半新半旧');
  });

  test('⑥ 两个服务器各有同名工具 search ⇒ 两个不同公开名、互不覆盖', () async {
    await McpManager.instance.applyConfig(configOf([
      server('alphaSrv', tools: 1, toolName: 'search'),
      server('betaSrv', tools: 1, toolName: 'search'),
    ]));
    final names = [
      for (final d in McpManager.instance.toolDefinitions) d['name'],
    ];
    _obs('两个服务器的同名工具公开名', names);
    expect(names, ['mcp__alphaSrv__search', 'mcp__betaSrv__search']);
    final routes = McpManager.instance.routes;
    expect(routes['mcp__alphaSrv__search']!.server, 'alphaSrv');
    expect(routes['mcp__alphaSrv__search']!.raw, 'search');
    expect(routes['mcp__betaSrv__search']!.server, 'betaSrv');
    expect(McpManager.instance.statuses, hasLength(2));
  });
}
