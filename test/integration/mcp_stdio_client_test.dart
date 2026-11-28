@Timeout(Duration(minutes: 3))
library;

// stdio 传输 + 会话核心的集成用例：**真子进程**、临时目录、不联网（change
// `add-mcp-client` 任务 6.2，先红后绿）。
//
// 覆盖哪几件事（断言前先打印实际收到的消息与进程 pid/退出码）：
//   ① 连接后判 modern、`tools/list` 得 2 个工具、`tools/call` 回显；
//   ② legacy 模式的连接走 `initialize` 后可用；
//   ③ `paged` 模式拼出全部工具（第 2 页请求必须带第 1 页的 cursor）；
//   ④ `dup-cursor` ⇒ 发现失败点名重复游标；
//   ⑤ `tool-error` ⇒ 结果是失败且文本含服务端文本；
//   ⑥ `input-required` ⇒ 失败文本说明不支持 MRTR；
//   ⑦ `never` ⇒ 探针超时后回退 legacy、`initialize` 也超时 ⇒ 连接失败，两段原因都在；
//   ⑧ stderr 那一行进日志（用日志捕获，不靠人看）；
//   ⑨ 关闭后 pid 与孙 pid 都不再存活（按平台 skip）；
//   ⑩ 关闭耗时不超过 `shutdown_timeout_ms` 加余量（用不响应 EOF 的 sleep 模式）。
import 'dart:io';

import 'package:flutter/foundation.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:path/path.dart' as p;

import 'package:alias_agent/models/mcp_config.dart';
import 'package:alias_agent/services/mcp/mcp_connection.dart';
import 'package:alias_agent/services/mcp/mcp_result.dart';
import 'package:alias_agent/services/mcp/mcp_tools.dart';
import 'package:alias_agent/services/mcp/stdio_transport.dart';

void _obs(String label, Object? value) {
  // ignore: avoid_print
  print('[mcp stdio] $label: $value');
}

final String _fixturePath =
    p.absolute(p.join('test', 'integration', 'fixtures', 'fake_mcp_server.dart'));

Future<bool> _isAlive(int pid) async {
  if (Platform.isWindows) {
    final result = await Process.run('powershell', <String>[
      '-NoProfile',
      '-Command',
      "if (Get-Process -Id $pid -ErrorAction SilentlyContinue) { 'yes' }",
    ]);
    return (result.stdout as String).contains('yes');
  }
  final result = await Process.run('kill', <String>['-0', '$pid']);
  return result.exitCode == 0;
}

Future<void> _waitDead(int pid, String label) async {
  final deadline = DateTime.now().add(const Duration(seconds: 8));
  while (DateTime.now().isBefore(deadline)) {
    if (!await _isAlive(pid)) return;
    await Future<void>.delayed(const Duration(milliseconds: 50));
  }
  fail('$label（pid=$pid）在关闭后仍然存活 —— 留下孤儿进程');
}

void main() {
  late Directory tempDir;
  final connections = <McpConnection>[];

  setUp(() {
    tempDir = Directory.systemTemp.createTempSync('mcp_stdio_');
  });

  tearDown(() async {
    for (final connection in connections) {
      try {
        await connection.close();
      } catch (_) {
        // 已关闭：忽略。
      }
    }
    connections.clear();
    try {
      tempDir.deleteSync(recursive: true);
    } catch (_) {
      // Windows 文件锁：临时目录删不掉不影响结果。
    }
  });

  Future<McpConnection> connect({
    String era = 'modern',
    String mode = 'echo',
    int tools = 2,
    String? toolName,
    int connectTimeoutMs = 60000,
    int toolCallTimeoutMs = 60000,
    int shutdownTimeoutMs = 3000,
    String? controlFile,
    String? pidFile,
    String? childPidFile,
  }) async {
    final args = <String>[
      _fixturePath,
      '--era', era,
      '--mode', mode,
      '--tools', '$tools',
      if (toolName != null) ...<String>['--tool-name', toolName],
      if (controlFile != null) ...<String>['--control-file', controlFile],
      if (pidFile != null) ...<String>['--pid-file', pidFile],
      if (childPidFile != null) ...<String>['--child-pid-file', childPidFile],
    ];
    final transport = StdioMcpTransport(
      serverName: 'fixture',
      command: 'dart',
      args: args,
      env: const <String, String>{},
      cwd: Directory.current.path,
      shutdownTimeoutMs: shutdownTimeoutMs,
    );
    final connection = McpConnection(
      server: 'fixture',
      transport: transport,
      connectTimeoutMs: connectTimeoutMs,
      toolCallTimeoutMs: toolCallTimeoutMs,
    );
    connections.add(connection);
    await connection.open();
    return connection;
  }

  Future<McpToolSet> discover(McpConnection connection) async {
    final set = await discoverMcpTools(
      connection: connection,
      server: 'fixture',
      transport: McpTransportKind.stdio,
    );
    _obs('发现的工具', [for (final tool in set.tools) tool.rawName]);
    return set;
  }

  test('① modern：tools/list 两个工具，tools/call 回显（含原始名）', () async {
    final connection = await connect();
    _obs('时代', '${connection.era} / ${connection.protocolVersion}');
    expect(connection.era, McpEra.modern);
    final set = await discover(connection);
    expect(set.tools, hasLength(2));

    final result = await connection.request(
      'tools/call',
      params: <String, dynamic>{
        'name': 'echo',
        'arguments': <String, dynamic>{'text': 'hi'},
      },
    );
    _obs('tools/call 结果', result);
    final mapped =
        mapMcpCallResult(server: 'fixture', raw: 'echo', result: result);
    _obs('映射后的工具结果', mapped);
    expect(mapped['ok'], isTrue);
    expect(mapped['content'], 'echo tool=echo text=hi');
  });

  test('② legacy：initialize 之后可用', () async {
    final connection = await connect(era: 'legacy', tools: 2);
    _obs('时代', '${connection.era} / ${connection.protocolVersion}');
    expect(connection.era, McpEra.legacy);
    expect(connection.protocolVersion, '2025-06-18');
    final set = await discover(connection);
    expect(set.tools, hasLength(2));
  });

  test('③ paged：分页拼出全部工具', () async {
    final connection = await connect(mode: 'paged', tools: 3);
    final set = await discover(connection);
    _obs('拼出的工具数', set.tools.length);
    expect(set.tools, hasLength(3),
        reason: '第二页必须带上第一页的 cursor，否则会重复第一页并被判重复游标');
    expect([for (final t in set.tools) t.rawName], ['echo', 'echo2', 'echo3']);
  });

  test('④ dup-cursor：发现失败并点名重复游标', () async {
    final connection = await connect(mode: 'dup-cursor', tools: 2);
    Object? thrown;
    try {
      await discover(connection);
    } catch (e) {
      thrown = e;
    }
    _obs('重复游标的失败', thrown);
    expect(thrown, isNotNull);
    expect(thrown.toString(), contains('fixture'));
    expect(thrown.toString(), contains('cursor-x'));
  });

  test('⑤ tool-error：结果是失败且文本含服务端文本', () async {
    final connection = await connect(mode: 'tool-error');
    final result = await connection.request(
      'tools/call',
      params: <String, dynamic>{'name': 'echo', 'arguments': <String, dynamic>{}},
    );
    final mapped =
        mapMcpCallResult(server: 'fixture', raw: 'echo', result: result);
    _obs('tool-error 映射结果', mapped);
    expect(mapped['ok'], isFalse);
    expect(mapped['error'], contains('invalid date'));
  });

  test('⑥ input-required：失败文本说明不支持 MRTR', () async {
    final connection = await connect(mode: 'input-required');
    final result = await connection.request(
      'tools/call',
      params: <String, dynamic>{'name': 'echo', 'arguments': <String, dynamic>{}},
    );
    final mapped = mapMcpCallResult(
        server: 'fixture', raw: 'echo', result: result);
    _obs('input-required 映射结果', mapped);
    expect(mapped['ok'], isFalse);
    expect((mapped['error'] as String).toLowerCase(), contains('unsupported'));
    expect(mapped['error'], contains('MRTR'));
  });

  test('⑦ never：探针超时回退 legacy、initialize 也超时 ⇒ 两段原因都在', () async {
    Object? thrown;
    try {
      await connect(mode: 'never', connectTimeoutMs: 150);
    } catch (e) {
      thrown = e;
    }
    _obs('双超时的连接失败', thrown);
    expect(thrown, isNotNull);
    final text = thrown.toString();
    expect(text, contains('150'));
    expect(text, contains('探针'));
    expect(text, contains('initialize'));
  });

  test('⑧ stderr 那一行进日志', () async {
    // 捕获窗口必须覆盖 await（stderr 行是异步到达的），所以不用同步的
    // `_captureLogs`，而是自己接管 / 恢复 debugPrint。
    final captured = <String>[];
    final original = debugPrint;
    debugPrint = (String? message, {int? wrapWidth}) {
      if (message != null) captured.add(message);
    };
    late McpConnection connection;
    try {
      connection = await connect();
      await Future<void>.delayed(const Duration(milliseconds: 300));
    } finally {
      debugPrint = original;
    }
    final joined = captured.join('\n');
    _obs('捕获到的日志', joined);
    expect(joined, contains('fake_mcp_server ready'),
        reason: 'stdio 的 stderr 必须逐行进日志');
    expect(joined, contains('fixture'), reason: '日志要点名服务器');
    await connection.close();
    connections.remove(connection);
  });

  test('⑨ 关闭后 pid 与孙 pid 都不再存活', () async {
    final pidFile = p.join(tempDir.path, 'server.pid');
    final childPidFile = p.join(tempDir.path, 'child.pid');
    final connection = await connect(
      mode: 'spawn-child',
      pidFile: pidFile,
      childPidFile: childPidFile,
    );
    await discover(connection);
    final serverPid = int.parse(File(pidFile).readAsStringSync().trim());
    final childPid = int.parse(File(childPidFile).readAsStringSync().trim());
    _obs('父/孙 pid', '$serverPid / $childPid');
    expect(await _isAlive(serverPid), isTrue, reason: '关闭前父进程应当活着');
    expect(await _isAlive(childPid), isTrue, reason: '关闭前孙进程应当活着');

    await connection.close();
    connections.remove(connection);
    _obs('关闭后父进程存活', await _isAlive(serverPid));
    _obs('关闭后孙进程存活', await _isAlive(childPid));
    await _waitDead(serverPid, '父进程');
    await _waitDead(childPid, '孙进程');
  });

  test('⑩ 关闭耗时不超过 shutdown_timeout_ms 加余量（不响应 EOF 的进程）', () async {
    final pidFile = p.join(tempDir.path, 'sleep.pid');
    final transport = StdioMcpTransport(
      serverName: 'fixture',
      command: 'dart',
      args: <String>[
        _fixturePath,
        '--mode', 'sleep',
        '--pid-file', pidFile,
      ],
      env: const <String, String>{},
      cwd: Directory.current.path,
      shutdownTimeoutMs: 500,
    );
    await transport.start();
    // 等 pid 文件出现（脚本一启动就写）。
    final deadline = DateTime.now().add(const Duration(seconds: 10));
    while (!File(pidFile).existsSync() && DateTime.now().isBefore(deadline)) {
      await Future<void>.delayed(const Duration(milliseconds: 20));
    }
    expect(File(pidFile).existsSync(), isTrue, reason: '假服务端要写出自己的 pid');
    final serverPid = int.parse(File(pidFile).readAsStringSync().trim());
    _obs('sleep 服务端 pid', serverPid);

    final stopwatch = Stopwatch()..start();
    await transport.close();
    stopwatch.stop();
    _obs('关闭耗时(ms)', stopwatch.elapsedMilliseconds);
    expect(stopwatch.elapsedMilliseconds, greaterThanOrEqualTo(500),
        reason: '先等 shutdown_timeout_ms 再强杀');
    // 上限 = shutdown_timeout_ms + 4000ms 余量。余量取 4s 是因为 Windows 上关闭前
    // 还要做一次进程树快照（避免"父进程自行退出后孙进程变孤儿"）；这条断言的意义是
    // **不会永远挂着**，不是精确时延基准。
    expect(stopwatch.elapsedMilliseconds, lessThan(4500),
        reason: '关闭耗时不超过 shutdown_timeout_ms 加合理余量');
    await _waitDead(serverPid, 'sleep 服务端');
  });
}
