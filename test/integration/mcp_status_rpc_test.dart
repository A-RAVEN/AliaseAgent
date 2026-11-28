@Timeout(Duration(minutes: 3))
library;

// `mcp.status` RPC（change `add-mcp-client` 任务 12.1，先红后绿）。
//
// 真无头核心 + 真 WebSocket + 临时库；假 stdio 服务端给"连上"那一项。覆盖：
//   ① 未配置 ⇒ `{servers: []}`（成功响应，不是错误码）；
//   ② 三种状态（connected / failed / disabled）⇒ 字段齐全、语义正确；
//   ③ 两次调用之间没有新进程 / 重连日志（只读）；
//   ④ `kCoreRpcMethodNames` 含 `mcp.status`，且注册后 `rpcMethods` 里也有它
//      （漏注册会抛 `StateError`）。
import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter/foundation.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:path/path.dart' as p;
import 'package:sqflite_common_ffi/sqflite_ffi.dart';

import 'package:alias_agent/core/headless_core.dart';
import 'package:alias_agent/models/agent_type_config.dart';
import 'package:alias_agent/models/app_config.dart';
import 'package:alias_agent/models/mcp_config.dart';
import 'package:alias_agent/models/provider_config.dart';
import 'package:alias_agent/services/database_service.dart';
import 'package:alias_agent/services/mcp/mcp_manager.dart';
import 'package:alias_agent/services/skills/skill_catalog_service.dart';

import '../widget/helpers/fakes.dart';
import 'helpers/fake_sidecar.dart';

void _obs(String label, Object? value) {
  // ignore: avoid_print
  print('[mcp.status] $label: $value');
}

final String _fixturePath =
    p.absolute(p.join('test', 'integration', 'fixtures', 'fake_mcp_server.dart'));

const AgentTypeConfig _template = AgentTypeConfig(
  name: 'general',
  provider: 'p',
  model: 'm',
  systemPrompt: '',
  tools: ['read_file'],
  maxContextTokens: 100000,
);

class _WsClient {
  _WsClient._(this._socket) {
    _subscription = _socket.listen(_onData);
  }

  final WebSocket _socket;
  late final StreamSubscription<dynamic> _subscription;
  final Map<int, Completer<Map<String, dynamic>>> _pending = {};
  int _nextId = 1;

  static Future<_WsClient> connect(Uri uri) async {
    final socket = await WebSocket.connect(uri.toString());
    return _WsClient._(socket);
  }

  void _onData(dynamic data) {
    final decoded = jsonDecode(data as String) as Map<String, dynamic>;
    final id = decoded['id'];
    if (id is int && !decoded.containsKey('method')) {
      _pending.remove(id)?.complete(decoded);
    }
  }

  Future<Map<String, dynamic>> request(String method,
      [Map<String, dynamic> params = const {}]) {
    final id = _nextId++;
    final completer = Completer<Map<String, dynamic>>();
    _pending[id] = completer;
    _socket.add(jsonEncode(<String, dynamic>{
      'jsonrpc': '2.0',
      'id': id,
      'method': method,
      'params': params,
    }));
    return completer.future.timeout(const Duration(seconds: 20));
  }

  Future<void> close() async {
    await _subscription.cancel();
    await _socket.close();
  }
}

void main() {
  late Directory tempDir;

  setUp(() async {
    tempDir = Directory.systemTemp.createTempSync('mcp_status_');
    sqfliteFfiInit();
    databaseFactory = databaseFactoryFfi;
    await McpManager.instance.resetForTests();
    SkillCatalogService.instance.resetForTests();
    final skillsRoot = Directory.systemTemp.createTempSync('mcp_status_skills_');
    SkillCatalogService.instance.setRootForTests(skillsRoot.path);
    addTearDown(() {
      SkillCatalogService.instance.resetForTests();
      SkillCatalogService.instance.setRootForTests(null);
      try {
        skillsRoot.deleteSync(recursive: true);
      } catch (_) {}
    });
  });

  tearDown(() async {
    await McpManager.instance.resetForTests();
    try {
      tempDir.deleteSync(recursive: true);
    } catch (_) {}
  });

  AppConfig configWith(McpConfig? mcp) => AppConfig(
        version: 1,
        providers: const <String, ProviderConfig>{
          'p': ProviderConfig(apiKey: 'k', baseUrl: 'http://127.0.0.1:1'),
        },
        agentTypes: const <String, AgentTypeConfig>{'general': _template},
        mcp: mcp,
      );

  McpServerConfig fixture(String name,
          {bool enabled = true, int tools = 2}) =>
      McpServerConfig(
        name: name,
        transport: McpTransportKind.stdio,
        command: 'dart',
        args: <String>[
          _fixturePath,
          '--era', 'modern',
          '--mode', 'echo',
          '--tools', '$tools',
        ],
        cwd: Directory.current.path,
        enabled: enabled,
      );

  Future<HeadlessCore> startCore(AppConfig config) async {
    final core = await buildHeadlessCore(
      config: config,
      sidecar: FakeSidecar(),
      openDatabase: () => DatabaseService.openAt(tempDir.path),
      sessionRepository: FakeSessionRepository([]),
      messageRepository: FakeMessageRepository(),
      configPath: p.join(tempDir.path, 'config.json'),
      attachmentsDir: p.join(tempDir.path, 'attachments'),
    );
    await core.start();
    return core;
  }

  Future<void> waitUntil(bool Function() predicate, String what,
      {Duration timeout = const Duration(seconds: 90)}) async {
    final deadline = DateTime.now().add(timeout);
    while (DateTime.now().isBefore(deadline)) {
      if (predicate()) return;
      await Future<void>.delayed(const Duration(milliseconds: 50));
    }
    fail('等待「$what」超时');
  }

  test('① 未配置 ⇒ {servers: []}，且没有启动任何进程', () async {
    final core = await startCore(configWith(null));
    final ws = await _WsClient.connect(core.websocketUrl);
    final response = await ws.request('mcp.status');
    _obs('响应', response);
    expect(response['error'], isNull);
    expect((response['result'] as Map)['servers'], isEmpty);
    expect(McpManager.instance.statuses, isEmpty);
    await ws.close();
    await core.stop();
  });

  test('② 三种状态字段齐全且语义正确', () async {
    final core = await startCore(configWith(McpConfig(
      servers: <String, McpServerConfig>{
        'alpha': fixture('alpha'),
        'broken': const McpServerConfig(
          name: 'broken',
          transport: McpTransportKind.stdio,
          command: 'definitely-not-a-real-command-xyz',
        ),
        'off': fixture('off', enabled: false),
      },
      connectTimeoutMs: 60000,
      toolCallTimeoutMs: 60000,
      shutdownTimeoutMs: 3000,
    )));
    await waitUntil(
      () =>
          McpManager.instance.statuses.length == 3 &&
          McpManager.instance.statuses
              .every((s) => s.state != McpServerState.connecting),
      '三种状态都定下来',
    );
    final ws = await _WsClient.connect(core.websocketUrl);
    final response = await ws.request('mcp.status');
    final servers = ((response['result'] as Map)['servers'] as List)
        .cast<Map<String, dynamic>>();
    _obs('servers', servers);
    expect(servers.map((s) => s['name']), ['alpha', 'broken', 'off']);

    final alpha = servers.firstWhere((s) => s['name'] == 'alpha');
    expect(alpha['transport'], 'stdio');
    expect(alpha['state'], 'connected');
    expect(alpha['toolCount'], 2);
    expect(alpha['era'], 'modern');
    expect(alpha['protocolVersion'], '2026-07-28');
    expect(alpha['lastError'], isNull);
    expect(alpha['lastConnectedAt'], isNotNull);

    final broken = servers.firstWhere((s) => s['name'] == 'broken');
    expect(broken['state'], 'failed');
    expect(broken['toolCount'], 0);
    expect(broken['lastError'], contains('definitely-not-a-real-command-xyz'));
    expect(broken['era'], isNull);

    final off = servers.firstWhere((s) => s['name'] == 'off');
    expect(off['state'], 'disabled');
    expect(off['toolCount'], 0);
    expect(off['lastError'], isNull);

    await ws.close();
    await core.stop();
  });

  test('③ 只读：两次调用内容一致，没有新的连接/重连日志', () async {
    final core = await startCore(configWith(McpConfig(
      servers: <String, McpServerConfig>{'alpha': fixture('alpha')},
      connectTimeoutMs: 60000,
      toolCallTimeoutMs: 60000,
      shutdownTimeoutMs: 3000,
    )));
    await waitUntil(
      () =>
          McpManager.instance.statuses.isNotEmpty &&
          McpManager.instance.statuses.single.state ==
              McpServerState.connected,
      'alpha 连上',
    );
    final ws = await _WsClient.connect(core.websocketUrl);
    final first = await ws.request('mcp.status');

    final logs = <String>[];
    final original = debugPrint;
    debugPrint = (String? message, {int? wrapWidth}) {
      if (message != null) logs.add(message);
    };
    final second = await ws.request('mcp.status');
    debugPrint = original;

    _obs('两次响应是否相同', jsonEncode(first['result']) ==
        jsonEncode(second['result']));
    _obs('第二次调用期间的日志', logs.where((l) => l.contains('[MCP]')).toList());
    expect(jsonEncode(second['result']), jsonEncode(first['result']));
    final mcpLogs = logs.where((line) => line.contains('[MCP]')).toList();
    expect(mcpLogs.where((line) => line.contains('connecting')), isEmpty);
    expect(mcpLogs.where((line) => line.contains('reconnected')), isEmpty);
    await ws.close();
    await core.stop();
  });

  test('④ 方法名在清单里且真的注册了', () async {
    _obs('kCoreRpcMethodNames 含 mcp.status', kCoreRpcMethodNames.contains('mcp.status'));
    expect(kCoreRpcMethodNames, contains('mcp.status'));
    final core = await startCore(configWith(null));
    _obs('已注册方法', core.rpcMethods.where((m) => m.startsWith('mcp')).toList());
    expect(core.rpcMethods, contains('mcp.status'));
    await core.stop();
  });
}
