import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:path/path.dart' as p;

import 'package:alias_agent/services/external/codex_locator.dart';

/// 任务 1.6 的第二半：发现链定位到的结果**真能启动假 App Server**。
///
/// 用真实子进程：临时目录里放一个 `codex.cmd` 包装（Windows 上 npm 全局的真实形态），
/// 它把参数转给 [fake_codex_app_server.dart]；locator 用生产环境（显式 command）验证
/// `--version`，随后测试用同一个路径起 `app-server` 并完成 initialize / thread/start
/// 往返。证明"发现 → 启动"这条缝是通的，而不只是单测里的假执行器。
void main() {
  late Directory dir;
  late File wrapper;
  late File requestLog;

  setUp(() {
    dir = Directory.systemTemp.createTempSync('codex_locator_launch_');
    requestLog = File(p.join(dir.path, 'requests.jsonl'));
    final script = File(p.join(
        Directory.current.path,
        'test',
        'integration',
        'fixtures',
        'fake_codex_app_server.dart'));
    expect(script.existsSync(), isTrue, reason: '测试夹具必须存在：${script.path}');
    wrapper = File(p.join(dir.path, 'codex.cmd'));
    wrapper.writeAsStringSync(
      '@echo off\r\n'
      'dart "${script.path}" %*\r\n',
    );
  });

  tearDown(() {
    try {
      dir.deleteSync(recursive: true);
    } catch (_) {}
  });

  void obs(String line) {
    // ignore: avoid_print
    print('  [OBS] $line');
  }

  test('locator 找到的 .cmd 能启动假 App Server 并完成握手', () async {
    final located = await CodexLocator(
      providerName: 'codex-fake',
      command: wrapper.path,
    ).locate();
    obs('locator ⇒ ${located.path}（source=${located.source} version=${located.version}）');
    expect(p.equals(located.path, wrapper.path), isTrue);
    expect(located.source, 'explicit');
    expect(located.version, contains('codex-cli'));

    // .cmd 必须经 cmd.exe /c 启动（参数仍按列表传）。
    final process = await Process.start(
      'cmd.exe',
      ['/c', located.path, 'app-server'],
      environment: {'FAKE_CODEX_LOG': requestLog.path},
    );
    final lines = process.stdout
        .transform(utf8.decoder)
        .transform(const LineSplitter())
        .asBroadcastStream();
    final pending = <int, Completer<Map<String, dynamic>>>{};
    final queued = <Map<String, dynamic>>[];
    lines.listen((line) {
      Map<String, dynamic>? decoded;
      try {
        final value = jsonDecode(line);
        if (value is Map) decoded = Map<String, dynamic>.from(value);
      } catch (_) {}
      if (decoded == null) return;
      final id = decoded['id'];
      if (id is int) {
        final completer = pending.remove(id);
        if (completer != null) completer.complete(decoded);
      } else {
        queued.add(decoded);
      }
    });

    Future<Map<String, dynamic>> request(int id, String method,
        [Map<String, dynamic> params = const {}]) {
      final completer = Completer<Map<String, dynamic>>();
      pending[id] = completer;
      process.stdin.writeln(jsonEncode({
        'id': id,
        'method': method,
        'params': params,
      }));
      return completer.future.timeout(const Duration(seconds: 20));
    }

    final init = await request(1, 'initialize', {
      'clientInfo': {'name': 'alias-agent-test', 'version': '0.0.0'},
    });
    obs('initialize 响应=$init');
    expect(init['error'], isNull);

    process.stdin.writeln(jsonEncode({'method': 'initialized'}));
    final started = await request(2, 'thread/start', {
      'model': 'gpt-6.2-sol',
      'cwd': dir.path,
      'approvalPolicy': 'never',
      'sandbox': 'danger-full-access',
      'developerInstructions': '你是测试写作者',
    });
    obs('thread/start 响应=$started');
    expect(started['error'], isNull);
    expect((started['result'] as Map)['thread']['id'], 'thr-fake-1');

    await process.stdin.close();
    final exitCode = await process.exitCode.timeout(const Duration(seconds: 20));
    obs('进程退出码=$exitCode；queued notifications=${queued.length}');
    expect(exitCode, 0);

    final logged = requestLog
        .readAsLinesSync()
        .map((line) => jsonDecode(line) as Map<String, dynamic>)
        .where((entry) => entry['direction'] == 'in')
        .map((entry) => entry['payload'] as Map<String, dynamic>)
        .toList();
    obs('收到的请求方法=${logged.map((m) => m['method']).toList()}');
    expect(logged.map((m) => m['method']).toList(),
        containsAllInOrder(['initialize', 'initialized', 'thread/start']));
    final threadStart = logged
        .firstWhere((m) => m['method'] == 'thread/start')['params'] as Map;
    expect(threadStart['approvalPolicy'], 'never');
    expect(threadStart['sandbox'], 'danger-full-access');
    expect(threadStart['developerInstructions'], '你是测试写作者');
  });
}
