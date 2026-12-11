import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter/foundation.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:path/path.dart' as p;

import 'package:alias_agent/services/external/app_server_client.dart';

/// stdio App Server 客户端（change `add-external-harness-agent` 任务 3.1 / design D2）。
///
/// 用真实的假 App Server 子进程（`test/integration/fixtures/fake_codex_app_server.dart`）
/// 演练：握手顺序（initialize → initialized）、id 配对、通知分发、stdout 非 JSON 行、
/// 进程中途退出、握手超时、业务请求早于握手被拒。
void main() {
  late Directory dir;
  late String script;
  late List<Process> processes;

  setUp(() {
    dir = Directory.systemTemp.createTempSync('app_server_client_');
    script = p.join(Directory.current.path, 'test', 'integration', 'fixtures',
        'fake_codex_app_server.dart');
    expect(File(script).existsSync(), isTrue);
    processes = <Process>[];
  });

  tearDown(() async {
    for (final process in processes) {
      try {
        process.kill(ProcessSignal.sigkill);
      } catch (_) {}
    }
    try {
      if (dir.existsSync()) dir.deleteSync(recursive: true);
    } catch (_) {}
  });

  void obs(String line) {
    // ignore: avoid_print
    print('  [OBS] $line');
  }

  Future<Process> startFake({Map<String, String> env = const {}}) async {
    final process = await Process.start(
      'cmd.exe',
      ['/c', 'dart', script, 'app-server'],
      environment: env,
    );
    processes.add(process);
    return process;
  }

  Future<void> killTree(Process process) async {
    if (Platform.isWindows) {
      await Process.run('taskkill', ['/PID', '${process.pid}', '/T', '/F']);
    } else {
      process.kill(ProcessSignal.sigkill);
    }
  }

  List<Map<String, dynamic>> received(File log) {
    if (!log.existsSync()) return const [];
    return [
      for (final line in log.readAsLinesSync())
        if (line.trim().isNotEmpty)
          if (jsonDecode(line) case Map<String, dynamic> decoded)
            if (decoded['direction'] == 'in')
              decoded['payload'] as Map<String, dynamic>,
    ];
  }

  test('握手顺序 initialize → initialized；线上不带 jsonrpc；业务请求随后成功', () async {
    final log = File(p.join(dir.path, 'requests.jsonl'));
    final process = await startFake(env: {'FAKE_CODEX_LOG': log.path});
    final client = AppServerClient.attach(
      process,
      label: 'test',
      startupTimeout: const Duration(seconds: 20),
    );
    await client.handshake();
    final result = await client.request('thread/start', params: {
      'model': 'gpt-6.2-sol',
      'cwd': dir.path,
    });
    obs('thread/start ⇒ $result');

    final requests = received(log);
    final methods = [for (final m in requests) m['method']];
    obs('假服务端收到的方法=$methods');
    expect(methods, ['initialize', 'initialized', 'thread/start'],
        reason: '握手必须先于业务请求，且 initialized 是通知（无 id、不回包）');
    for (final request in requests) {
      expect(request.containsKey('jsonrpc'), isFalse,
          reason: 'App Server 线上协议省略 "jsonrpc":"2.0" 头（design D2）');
    }
    final initialize = requests.first;
    expect(initialize['params'], isA<Map>());
    expect((initialize['params'] as Map)['clientInfo'], isA<Map>());
    expect(result['thread'], isA<Map>());
    expect((result['thread'] as Map)['id'], 'thr-fake-1');

    await client.closeInput();
    final exit = await client.exitCode.timeout(const Duration(seconds: 20));
    obs('关闭 stdin 后退出码=$exit');
    expect(exit, 0);
    client.dispose();
  });

  test('业务请求早于握手：服务端拒绝 + 客户端抛出可归因 RPC 错误', () async {
    final process = await startFake();
    final client = AppServerClient.attach(
      process,
      label: 'test-no-handshake',
      startupTimeout: const Duration(seconds: 20),
    );
    Object? error;
    try {
      await client.request('thread/start', params: {'model': 'm'});
    } catch (e) {
      error = e;
    }
    obs('未握手就发业务请求 ⇒ $error');
    expect(error, isA<AppServerRpcException>());
    expect('$error', contains('Not initialized'));
    await killTree(process);
    client.dispose();
  });

  test('并发请求按 id 配对：各自的响应不会串到对方', () async {
    final process = await startFake();
    final client = AppServerClient.attach(
      process,
      label: 'test-ids',
      startupTimeout: const Duration(seconds: 20),
    );
    await client.handshake();
    final results = await Future.wait([
      client.request('thread/start', params: {'model': 'gpt-a'}),
      client.request('model/list'),
    ]);
    obs('thread/start 结果=${results[0]}');
    obs('model/list 结果=${results[1]}');
    expect((results[0]['thread'] as Map)['id'], 'thr-fake-1');
    expect((results[1]['data'] as List), hasLength(2));
    expect(results[1].containsKey('thread'), isFalse);
    await client.closeInput();
    await client.exitCode.timeout(const Duration(seconds: 20));
    client.dispose();
  });

  test('通知分发：turn/started / item/completed / turn/completed 都能收到', () async {
    final process = await startFake();
    final client = AppServerClient.attach(
      process,
      label: 'test-notifications',
      startupTimeout: const Duration(seconds: 20),
    );
    final notifications = <Map<String, dynamic>>[];
    final subscription = client.notifications.listen(notifications.add);
    await client.handshake();
    await client.request('thread/start', params: {'model': 'm'});
    await client.request('turn/start', params: {
      'threadId': 'thr-fake-1',
      'input': [
        {'type': 'text', 'text': '你好'}
      ],
    });
    final deadline = DateTime.now().add(const Duration(seconds: 10));
    while (DateTime.now().isBefore(deadline) &&
        !notifications.any((n) => n['method'] == 'turn/completed')) {
      await Future<void>.delayed(const Duration(milliseconds: 20));
    }
    final methods = [for (final n in notifications) '${n['method']}'];
    obs('收到的通知=$methods');
    expect(methods, containsAllInOrder(
        ['turn/started', 'item/completed', 'turn/completed']));
    expect(methods, contains('thread/tokenUsage/updated'),
        reason: 'usage 走独立的 thread/tokenUsage/updated 通知（schema 实测）');
    final completed = notifications
        .firstWhere((n) => n['method'] == 'turn/completed')['params'] as Map;
    expect((completed['turn'] as Map)['status'], 'completed');
    final usage = notifications
        .firstWhere((n) => n['method'] == 'thread/tokenUsage/updated')['params']
        as Map;
    expect((usage['tokenUsage'] as Map)['last'], isA<Map>());
    await subscription.cancel();
    await client.closeInput();
    await client.exitCode.timeout(const Duration(seconds: 20));
    client.dispose();
  });

  test('stdout 非 JSON 行：记日志后继续读，握手不受影响', () async {
    final logs = <String>[];
    final original = debugPrint;
    debugPrint = (String? message, {int? wrapWidth}) {
      if (message != null) logs.add(message);
    };
    addTearDown(() => debugPrint = original);

    final process = await startFake(env: {'FAKE_CODEX_BAD_STDOUT': '1'});
    final client = AppServerClient.attach(
      process,
      label: 'test-bad-line',
      startupTimeout: const Duration(seconds: 20),
    );
    await client.handshake();
    final result = await client.request('thread/start', params: {'model': 'm'});
    obs('坏行之后握手仍成功 ⇒ thread=${(result['thread'] as Map)['id']}');
    obs('日志=${logs.where((l) => l.contains('非 JSON')).toList()}');
    expect(result['thread'], isA<Map>());
    expect(logs.any((l) => l.contains('非 JSON') && l.contains('this line is not json')),
        isTrue, reason: '非 JSON 行必须记一行日志后继续');
    await client.closeInput();
    await client.exitCode.timeout(const Duration(seconds: 20));
    client.dispose();
  });

  test('进程中途退出：在途请求以可归因错误结束，不悬挂', () async {
    final process = await startFake(env: {'FAKE_CODEX_HANG_METHOD': 'model/list'});
    final client = AppServerClient.attach(
      process,
      label: 'test-exit',
      startupTimeout: const Duration(seconds: 20),
    );
    await client.handshake();
    final pending = client.request('model/list');
    await Future<void>.delayed(const Duration(milliseconds: 300));
    await killTree(process);
    Object? error;
    try {
      await pending.timeout(const Duration(seconds: 15));
    } catch (e) {
      error = e;
    }
    obs('进程被杀后的在途请求 ⇒ $error');
    expect(error, isA<AppServerExitedException>());
    expect('$error', contains('退出'), reason: '错误必须点名进程已退出与退出码');
    client.dispose();
  });

  test('MCP initialization evidence retains stage but masks every endpoint token', () async {
    const token = 'fictional-member-token';
    const endpoint = 'http://127.0.0.1:16706/mcp/$token';
    final event = jsonEncode({'fields': {
      'server_name': 'aliasagent',
      'message': 'MCP server startup failed',
      'endpoint_path': '/mcp/$token',
      'error': 'handshaking with MCP server failed: error sending request for url ($endpoint)',
    }});
    final logs = <String>[];
    final previous = debugPrint;
    debugPrint = (String? msg, {int? wrapWidth}) {
      if (msg != null) logs.add(msg);
    };
    addTearDown(() => debugPrint = previous);
    final child = File(p.join(dir.path, 'diagnostic.dart'));
    child.writeAsStringSync("""
import 'dart:io';
void main() async {
  stderr.writeln(Platform.environment['TEST_EVENT']);
  await stderr.flush();
  await stdin.first;
}
""");
    final process = await Process.start('dart', [child.path],
        environment: {'TEST_EVENT': event});
    processes.add(process);
    final client = AppServerClient.attach(process,
        label: 'member', startupTimeout: const Duration(seconds: 5));
    addTearDown(client.dispose);
    final clock = Stopwatch()..start();
    while (client.stderrTail == null && clock.elapsed < const Duration(seconds: 10)) {
      await Future<void>.delayed(const Duration(milliseconds: 25));
    }
    expect(client.memberMcpInitFailureCount(endpoint), 1);
    expect(client.memberMcpInitFailureCount('$endpoint-other'), 0);
    expect(client.stderrTail, contains('127.0.0.1:16706/mcp/[redacted]'));
    expect(client.stderrTail, isNot(contains(token)));
    expect(logs.join('\n'), isNot(contains(token)));
    await expectLater(
      client.request('test'),
      throwsA(isA<AppServerExitedException>().having(
        (e) => e.message,
        'propagated error',
        allOf(contains('startup failed'), isNot(contains(token))),
      )),
    );
  });

  test('握手超时：可归因（点名方法、超时值与 provider 启动超时键同源）', () async {
    final process = await startFake(env: {'FAKE_CODEX_IGNORE_INITIALIZE': '1'});
    final client = AppServerClient.attach(
      process,
      label: 'test-timeout',
      startupTimeout: const Duration(milliseconds: 600),
    );
    Object? error;
    final started = DateTime.now();
    try {
      await client.handshake();
    } catch (e) {
      error = e;
    }
    final elapsed = DateTime.now().difference(started);
    obs('握手超时 ⇒ $error（耗时 ${elapsed.inMilliseconds}ms）');
    expect(error, isA<AppServerTimeoutException>());
    expect('$error', contains('initialize'));
    expect('$error', contains('600'));
    expect(elapsed.inMilliseconds, lessThan(5000));
    await killTree(process);
    client.dispose();
  });
}
