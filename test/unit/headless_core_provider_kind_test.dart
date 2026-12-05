import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:path/path.dart' as p;
import 'package:sqflite_common_ffi/sqflite_ffi.dart';

import 'package:alias_agent/core/headless_core.dart';
import 'package:alias_agent/models/app_config.dart';
import 'package:alias_agent/services/config_service.dart';
import 'package:alias_agent/services/database_service.dart';

import '../integration/helpers/fake_sidecar.dart';

/// `config.get` / `config.save` / `template.list` / `template.save` 的 Codex provider 分支
/// （change `add-external-harness-agent` 任务 1.4 / design D1、D11）。
///
/// 用**真实无头核心**（临时 config / 临时库 / 假 sidecar）+ 真实 WebSocket 驱动 RPC，
/// 不碰用户真实 `~/.aliasagent`。断言前打印实际响应。
void main() {
  late Directory dir;
  late String configPath;
  late HeadlessCore core;
  late _WsClient ws;

  AppConfig baseConfig() => AppConfig.fromJson({
        'version': 1,
        'providers': {
          'http-one': {
            'api_key': 'sk-http-secret',
            'base_url': 'https://api.example.test',
          },
          'codex-local': {
            'kind': 'codex',
            'command': r'C:\tools\codex.exe',
            'startup_timeout_ms': 12000,
            'shutdown_timeout_ms': 800,
          },
        },
        'agent_types': <String, dynamic>{},
      });

  setUp(() async {
    dir = Directory.systemTemp.createTempSync('headless_provider_kind_');
    configPath = p.join(dir.path, 'config.json');
    final attachmentsDir = p.join(dir.path, 'attachments');
    final dbDir = Directory(p.join(dir.path, 'db'))..createSync();
    ConfigService.save(baseConfig(), configPath: configPath);

    sqfliteFfiInit();
    databaseFactory = databaseFactoryFfi;
    core = await buildHeadlessCore(
      config: baseConfig(),
      sidecar: FakeSidecar(),
      openDatabase: () => DatabaseService.openAt(dbDir.path),
      configPath: configPath,
      attachmentsDir: attachmentsDir,
    );
    await core.start(webRoot: p.join(dir.path, 'no-such-web-root'));
    ws = await _WsClient.connect(core.websocketUrl);
  });

  tearDown(() async {
    await ws.close();
    await core.stop();
    try {
      DatabaseService.reset();
    } catch (_) {}
    try {
      dir.deleteSync(recursive: true);
    } catch (_) {
      // Windows 文件锁：临时目录删不掉不影响结果。
    }
  });

  void obs(String label, Object? value) {
    // ignore: avoid_print
    print('  [OBS] $label: $value');
  }

  test('config.get：provider 视图带 kind / command / 两个超时（脱敏不变）', () async {
    final response = await ws.request('config.get');
    final providers =
        (response['result'] as Map)['providers'] as Map<String, dynamic>;
    final codex = providers['codex-local'] as Map;
    final http = providers['http-one'] as Map;
    obs('codex 视图', codex);
    obs('http 视图', http);

    expect(codex['kind'], 'codex');
    expect(codex['command'], r'C:\tools\codex.exe');
    expect(codex['startupTimeoutMs'], 12000);
    expect(codex['shutdownTimeoutMs'], 800);
    expect(codex['hasApiKey'], isFalse);
    expect(codex['baseUrl'], '');

    expect(http.containsKey('kind'), isFalse, reason: 'HTTP provider 不新增 kind 键');
    expect(http['baseUrl'], 'https://api.example.test');
    expect(http['hasApiKey'], isTrue);
    expect(http.containsKey('command'), isFalse);
    expect('${response['result']}', isNot(contains('sk-http-secret')),
        reason: 'config.get 不许回显明文密钥');
  });

  test('config.save：Codex provider 无 api_key/base_url 可保存，写盘不含密钥键', () async {
    final saved = await ws.request('config.save', {
      'providers': {
        'codex-new': {
          'kind': 'codex',
          'command': r'D:\codex\codex.exe',
          'startup_timeout_ms': 3000,
        },
      },
    });
    final result = saved['result'] as Map<String, dynamic>;
    final view = (result['config'] as Map)['providers'] as Map;
    final codex = view['codex-new'] as Map;
    obs('config.save 响应的 codex 视图', codex);
    expect(codex['kind'], 'codex');
    expect(codex['command'], r'D:\codex\codex.exe');
    expect(codex['startupTimeoutMs'], 3000);
    expect(codex['shutdownTimeoutMs'], 5000, reason: '缺省复用 MCP 关闭超时');

    final disk = jsonDecode(File(configPath).readAsStringSync())
        as Map<String, dynamic>;
    final raw = (disk['providers'] as Map)['codex-new'] as Map;
    obs('写盘后的 codex 配置', raw);
    expect(raw['kind'], 'codex');
    expect(raw['command'], r'D:\codex\codex.exe');
    expect(raw['startup_timeout_ms'], 3000);
    expect(raw['shutdown_timeout_ms'], 5000);
    expect(raw.containsKey('api_key'), isFalse);
    expect(raw.containsKey('base_url'), isFalse);
  });

  test('config.save：未知 kind 被可归因拒绝（点名该值与支持类型，不落盘）', () async {
    final before = File(configPath).readAsStringSync();
    final response = await ws.request('config.save', {
      'providers': {
        'bad': {'kind': 'gemini'},
      },
    });
    final error = response['error'] as Map;
    obs('未知 kind 的 RPC 错误', error);
    expect(error['code'], -32602);
    expect('${error['message']}', contains('gemini'));
    expect('${error['message']}', contains('codex'));
    expect(File(configPath).readAsStringSync(), before,
        reason: '拒绝时不许写盘');
  });

  test('template.save / template.list：不接受也没有模板级 kind', () async {
    // 1) 正常保存一个引用 Codex provider 的模板：成功，响应里没有 kind。
    final saved = await ws.request('template.save', {
      'name': 'codex-writer',
      'provider': 'codex-local',
      'model': 'gpt-6.2-sol',
      'thinkingEffort': 'ultra',
      'systemPrompt': '你是 Codex 写作者',
      'tools': <String>[],
      'maxContextTokens': '',
    });
    final template = (saved['result'] as Map)['template'] as Map;
    obs('template.save 的 template', template);
    expect(template['provider'], 'codex-local');
    expect(template['thinking_effort'], 'ultra');
    expect(template.containsKey('kind'), isFalse,
        reason: '模板侧零新字段：保存结果不许出现 kind');

    final list = await ws.request('template.list');
    final templates = (list['result'] as Map)['templates'] as List;
    obs('template.list 的模板', templates);
    expect(templates, hasLength(1));
    expect((templates.single as Map).containsKey('kind'), isFalse);

    // 2) 显式传 kind：不是模板字段 ⇒ -32602（不静默忽略成成功）。
    final rejected = await ws.request('template.save', {
      'name': 'with-kind',
      'provider': 'codex-local',
      'model': 'gpt-6.2-sol',
      'kind': 'external',
    });
    final error = rejected['error'] as Map;
    obs('template.save 带 kind 的 RPC 错误', error);
    expect(error['code'], -32602);
    expect('${error['message']}', contains('kind'));
  });
  test('provider.probe：Codex 分支走 model/list 并写回目录（HTTP 分支不变）', () async {
    // 把 codex-local 的 command 指到假 App Server 的 .cmd 包装上，再探测。
    final fixture = p.join(Directory.current.path, 'test', 'integration',
        'fixtures', 'fake_codex_app_server.dart');
    final wrapper = File(p.join(dir.path, 'codex.cmd'));
    wrapper.writeAsStringSync('@echo off\r\ndart "$fixture" %*\r\n');
    final saved = await ws.request('config.save', {
      'providers': {
        'codex-local': {
          'kind': 'codex',
          'command': wrapper.path,
        },
      },
    });
    expect((saved['result'] as Map)['config'], isNotNull);

    final probe = await ws.request('provider.probe', {
      'providerName': 'codex-local',
    });
    final result = probe['result'] as Map;
    obs('provider.probe（Codex）', {
      'ok': result['ok'],
      'source': result['source'],
      'ids': (result['entries'] as List).map((e) => (e as Map)['id']).toList(),
      'error': result['error'],
    });
    expect(result['ok'], isTrue);
    expect(result['source'], 'model/list');
    expect((result['entries'] as List), hasLength(2));

    final got = await ws.request('config.get');
    final codex = ((got['result'] as Map)['providers'] as Map)['codex-local'] as Map;
    obs('config.get 的目录', {
      'count': (codex['models'] as List).length,
      'discoveredAt': codex['discoveredAt'],
    });
    expect((codex['models'] as List), hasLength(2));
    expect(codex['discoveredAt'], isNotNull);
  });
  test('核心把 /mcp/<token> 挂在既有 loopback 监听器上（不新开端口）', () async {
    final server = core.externalMcpServer;
    expect(server, isNotNull);
    final token = server!.tokens.issue(groupId: 'g-1', memberId: 'm-1');
    final client = HttpClient();
    try {
      final request = await client.postUrl(
          core.url.replace(path: '/mcp/$token'));
      request.headers.contentType =
          ContentType('application', 'json', charset: 'utf-8');
      request.headers.set('accept', 'application/json, text/event-stream');
      request.add(utf8.encode(jsonEncode({
        'jsonrpc': '2.0',
        'id': 1,
        'method': 'initialize',
        'params': {'protocolVersion': '2025-06-18'},
      })));
      final response = await request.close();
      final body = await utf8.decoder.bind(response).join();
      obs('core /mcp 响应', {'status': response.statusCode, 'body': body});
      expect(response.statusCode, 200);
      final json = jsonDecode(body) as Map<String, dynamic>;
      expect((json['result'] as Map)['protocolVersion'], '2025-06-18');
      // 能 POST 到 core.url 的 /mcp 路径，本身就证明复用同一个监听端口（没有新开端口）。
      expect(core.url.port, core.port);
    } finally {
      client.close(force: true);
    }
  });
}

/// 最小 WS JSON-RPC 客户端（与 `test/integration/web_management_rpc_test.dart` 同形，
/// 本文件只用到 request / close）。
class _WsClient {
  _WsClient._(this._socket) {
    _subscription = _socket.listen(_onData, onError: (Object error) {
      for (final completer in _pending.values) {
        completer.completeError(error);
      }
      _pending.clear();
    });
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
      final completer = _pending.remove(id);
      if (completer != null) completer.complete(decoded);
    }
  }

  Future<Map<String, dynamic>> request(
    String method, [
    Map<String, dynamic> params = const {},
  ]) {
    final id = _nextId++;
    final completer = Completer<Map<String, dynamic>>();
    _pending[id] = completer;
    _socket.add(jsonEncode({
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
