// `debug.stall` 故障注入钩子的门控（change `core-health-watchdog` 任务 5.1 / D7）。
//
// 覆盖哪几件事（每件坏了都会红）：
//   1. 方法名进 `kCoreRpcMethodNames`，且 `_registerMethods` 里有一一对应的实现
//      （注册一致性守卫不为它开特例）；
//   2. `core.debug_hooks` 未开（默认）时调用返回**可归因错误**，并点名要开的键；
//   3. 开了钩子时 `seconds` 必须正整数，非法参数可归因；
//   4. 开了钩子时主 isolate **真的同步阻塞**（响应被推迟到 sleep 结束之后才回来）——
//      这是 FI-B1 能复现假死现场的前提。
//
// 进程内起核心（假 sidecar + 临时库），不联网、不开窗。
import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:sqflite_common_ffi/sqflite_ffi.dart';

import 'package:alias_agent/core/headless_core.dart';
import 'package:alias_agent/models/agent_type_config.dart';
import 'package:alias_agent/models/app_config.dart';
import 'package:alias_agent/models/provider_config.dart';
import 'package:alias_agent/services/database_service.dart';

import '../integration/group_test_support.dart';

void _obs(String label, Object? value) {
  // ignore: avoid_print
  print('[debug.stall] $label: $value');
}

/// 通过 WS 调一次 RPC，返回完整响应（超时可注入）。
Future<Map<String, dynamic>> _call(
  WebSocket socket,
  StreamQueueOfMessages queue,
  int id,
  String method, [
  Map<String, dynamic>? params,
  Duration timeout = const Duration(seconds: 20),
]) async {
  socket.add(jsonEncode({
    'jsonrpc': '2.0',
    'id': id,
    'method': method,
    'params': ?params,
  }));
  return queue.next(id).timeout(timeout);
}

/// 极简的「按 id 取响应」队列（避免依赖 async 包的 StreamQueue）。
class StreamQueueOfMessages {
  StreamQueueOfMessages(Stream<dynamic> stream) {
    _sub = stream.listen((data) {
      if (data is! String) return;
      final decoded = jsonDecode(data) as Map<String, dynamic>;
      final id = decoded['id'];
      if (id is int) {
        _pending.remove(id)?.complete(decoded);
      }
    });
  }

  late final StreamSubscription<dynamic> _sub;
  final Map<int, Completer<Map<String, dynamic>>> _pending = {};

  Future<Map<String, dynamic>> next(int id) {
    final existing = _pending[id];
    if (existing != null) return existing.future;
    final completer = Completer<Map<String, dynamic>>();
    _pending[id] = completer;
    return completer.future;
  }

  Future<void> cancel() => _sub.cancel();
}

void main() {
  late GroupTestSupport support;
  HeadlessCore? core;

  AppConfig configWith({required bool debugHooks}) => AppConfig(
        version: 1,
        providers: const {
          'test-provider': ProviderConfig(apiKey: 'k', baseUrl: 'http://127.0.0.1:9'),
        },
        agentTypes: const {
          'general': AgentTypeConfig(
            name: 'general',
            provider: 'test-provider',
            model: 'test-model',
            systemPrompt: '你是测试模板。',
            tools: <String>['read_file'],
            maxContextTokens: 200000,
          ),
        },
        debugHooks: debugHooks,
        // 健康阈值不影响本用例；周期取小值只为让扫描器不拖时间。
        coreHealth: const CoreHealthSettings(heartbeatIntervalMs: 1000),
      );

  Future<HeadlessCore> startCore({required bool debugHooks}) async {
    final built = await buildHeadlessCore(
      config: configWith(debugHooks: debugHooks),
      sidecar: support.sidecar,
      configPath: support.configPath,
      attachmentsDir: support.attachmentsDir,
      openDatabase: () async {
        sqfliteFfiInit();
        databaseFactory = databaseFactoryFfi;
        await DatabaseService.openAt(support.databaseDir);
      },
      // 健康输出根目录**不传**：本用例不写任何心跳 / URI 文件（测试隔离）。
    );
    await built.start(port: 0);
    return built;
  }

  setUp(() async {
    support = await GroupTestSupport.create(prefix: 'debug_stall_gate_');
  });

  tearDown(() async {
    await core?.stop();
    core = null;
    await support.dispose();
  });

  test('方法名进 kCoreRpcMethodNames，且 _registerMethods 有实现（清单一对一）', () {
    _obs('清单里有没有 debug.stall', kCoreRpcMethodNames.contains('debug.stall'));
    expect(kCoreRpcMethodNames, contains('debug.stall'),
        reason: '缺了它 → 注册一致性守卫与用户文档 RPC 表都会漏一行');

    final source = File('lib/core/headless_core.dart').readAsStringSync();
    _obs('注册表里有映射', source.contains("'debug.stall': _handleDebugStall"));
    expect(source, contains("'debug.stall': _handleDebugStall"),
        reason: '门控在实现里；注册表里必须有一一对应的 handler');
    expect(source, contains('config.debugHooks'),
        reason: '门控读的是配置键 core.debug_hooks');
  });

  test('默认关闭：调用返回可归因错误并点名 core.debug_hooks', () async {
    core = await startCore(debugHooks: false);
    final socket = await WebSocket.connect(core!.websocketUrl.toString());
    final queue = StreamQueueOfMessages(socket);
    try {
      final response = await _call(socket, queue, 1, 'debug.stall', {'seconds': 1});
      _obs('默认关闭时的响应', response);
      final error = response['error'] as Map<String, dynamic>?;
      expect(error, isNotNull, reason: '未开钩子时必须返回 JSON-RPC 错误，不许静默睡眠');
      expect(error!['code'], isNotNull);
      final message = '${error['message']}';
      expect(message, contains('core.debug_hooks'), reason: '错误要点名要开的配置键');
      expect(message, contains('debug.stall'));
      // 核心行为不受影响：立刻还能正常 ping。
      final ping = await _call(socket, queue, 2, 'core.ping');
      _obs('拒绝后的 core.ping', ping);
      expect((ping['result'] as Map)['ok'], isTrue);
    } finally {
      await queue.cancel();
      await socket.close();
    }
  });

  test('钩子开启：seconds 非法可归因（0 / 负数 / 字符串 / 缺参）', () async {
    core = await startCore(debugHooks: true);
    final socket = await WebSocket.connect(core!.websocketUrl.toString());
    final queue = StreamQueueOfMessages(socket);
    try {
      var id = 10;
      for (final bad in <Object?>[0, -1, '3', null]) {
        final response = await _call(socket, queue, id++, 'debug.stall',
            bad == null ? <String, dynamic>{} : {'seconds': bad});
        _obs('非法参数 $bad 的响应', response);
        expect(response['error'], isNotNull, reason: '非法 seconds=$bad 必须被拒绝');
        expect('${(response['error'] as Map)['message']}', contains('seconds'));
      }
    } finally {
      await queue.cancel();
      await socket.close();
    }
  });

  test('钩子开启：主 isolate 真的同步阻塞（响应被推迟到 sleep 结束）', () async {
    core = await startCore(debugHooks: true);
    final socket = await WebSocket.connect(core!.websocketUrl.toString());
    final queue = StreamQueueOfMessages(socket);
    try {
      final stopwatch = Stopwatch()..start();
      final response = await _call(socket, queue, 20, 'debug.stall', {'seconds': 1},
          const Duration(seconds: 20));
      stopwatch.stop();
      _obs('响应耗时', '${stopwatch.elapsedMilliseconds}ms');
      _obs('响应', response);
      expect(response['error'], isNull, reason: '开了钩子后调用应当成功（阻塞结束后回包）');
      expect((response['result'] as Map)['ok'], isTrue);
      expect((response['result'] as Map)['stalledSeconds'], 1);
      expect(stopwatch.elapsedMilliseconds, greaterThanOrEqualTo(900),
          reason: 'sleep(1s) 期间响应回不来 —— 这就是「主 isolate 被同步阻塞」的可观察证据');
    } finally {
      await queue.cancel();
      await socket.close();
    }
  });
}
