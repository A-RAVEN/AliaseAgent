import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:path/path.dart' as p;

import 'package:alias_agent/models/provider_config.dart';
import 'package:alias_agent/services/external/codex_adapter.dart';
import 'package:alias_agent/services/external/process_manager.dart';
import 'package:alias_agent/services/external/turn_cancel.dart';

/// 外部 turn 的取消路径（change `add-external-harness-agent` 任务 4.5 / design D9）。
///
/// 优先 `turn/interrupt` 并等 `turn/completed` 的 interrupted 状态（上界
/// `shutdown_timeout_ms`）；无响应 / 报错 / 超时 ⇒ 兜底杀进程树；杀进程后下一轮能重启。
void main() {
  late Directory dir;
  late String fixture;
  late File log;

  setUp(() {
    dir = Directory.systemTemp.createTempSync('external_cancel_');
    fixture = p.join(Directory.current.path, 'test', 'integration', 'fixtures',
        'fake_codex_app_server.dart');
    log = File(p.join(dir.path, 'requests.jsonl'));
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

  String wrapper() {
    final file = File(p.join(dir.path, 'codex.cmd'));
    file.writeAsStringSync('@echo off\r\ndart "$fixture" %*\r\n');
    return file.path;
  }

  ProviderConfig provider({int shutdownTimeoutMs = 800}) => ProviderConfig(
        apiKey: '',
        baseUrl: '',
        kind: 'codex',
        command: wrapper(),
        startupTimeoutMs: 20000,
        shutdownTimeoutMs: shutdownTimeoutMs,
      );

  Future<bool> isAlive(int pid) async {
    final result = await Process.run('powershell.exe', [
      '-NoProfile',
      '-Command',
      '(Get-Process -Id $pid -ErrorAction SilentlyContinue) -ne \$null',
    ]);
    return '${result.stdout}'.trim().toLowerCase() == 'true';
  }

  test('interrupt 成功：收到 turn/completed interrupted，取消返回 interrupted', () async {
    final manager = AppServerProcessManager(
      label: 'cancel-ok',
      providerName: 'codex-local',
      provider: provider(),
    );
    final client = await manager.ensureStarted(
      workspace: dir.path,
      environment: {'FAKE_CODEX_LOG': log.path, 'FAKE_CODEX_TURN_HANG': '1'},
    );
    final pid = manager.pid!;
    final adapter = CodexAdapter(client: client, label: 'cancel-ok');
    final thread = await adapter.startThread(
      model: 'm',
      cwd: dir.path,
      developerInstructions: '人格',
    );
    final turn = await adapter.startTurn(threadId: thread, text: '长任务');
    final canceller = ExternalTurnCanceller(
      adapter: adapter,
      manager: manager,
      label: 'cancel-ok',
      shutdownTimeout: Duration(milliseconds: provider().shutdownTimeoutMs),
    );
    final opened = DateTime.now();
    final result = await canceller.cancel(threadId: thread, turnId: turn);
    final elapsed = DateTime.now().difference(opened);
    obs('取消结果=${result.kind} 耗时=${elapsed.inMilliseconds}ms pid=$pid');
    expect(result.kind, ExternalCancelKind.interrupted);
    expect(result.processKilled, isFalse);
    expect(await isAlive(pid), isTrue, reason: 'interrupt 成功不该杀进程');
    final methods = [
      for (final line in log.readAsLinesSync())
        if (line.trim().isNotEmpty)
          if (jsonDecode(line) case Map<String, dynamic> entry)
            if (entry['direction'] == 'in')
              (entry['payload'] as Map)['method'],
    ];
    obs('实际方法=$methods');
    expect(methods, contains('turn/interrupt'));
    await manager.dispose();
  });

  test('interrupt 无响应：等满 shutdown_timeout_ms 后兜底杀进程树，下一轮可重启', () async {
    final manager = AppServerProcessManager(
      label: 'cancel-timeout',
      providerName: 'codex-local',
      provider: provider(shutdownTimeoutMs: 600),
    );
    final client = await manager.ensureStarted(
      workspace: dir.path,
      environment: {
        'FAKE_CODEX_LOG': log.path,
        'FAKE_CODEX_TURN_HANG': '1',
        'FAKE_CODEX_INTERRUPT_IGNORE': '1',
      },
    );
    final oldPid = manager.pid!;
    final adapter = CodexAdapter(client: client, label: 'cancel-timeout');
    final thread = await adapter.startThread(
      model: 'm',
      cwd: dir.path,
      developerInstructions: '人格',
    );
    final turn = await adapter.startTurn(threadId: thread, text: '卡住的长任务');
    final canceller = ExternalTurnCanceller(
      adapter: adapter,
      manager: manager,
      label: 'cancel-timeout',
      shutdownTimeout: const Duration(milliseconds: 600),
    );
    final opened = DateTime.now();
    final result = await canceller.cancel(threadId: thread, turnId: turn);
    final elapsed = DateTime.now().difference(opened);
    obs('超时取消结果=${result.kind} 耗时=${elapsed.inMilliseconds}ms '
        '旧 pid 存活=${await isAlive(oldPid)}');
    expect(result.kind, ExternalCancelKind.killed);
    expect(result.processKilled, isTrue);
    expect(elapsed.inMilliseconds, greaterThanOrEqualTo(500),
        reason: '必须等满 shutdown_timeout_ms 才兜底');
    expect(await isAlive(oldPid), isFalse, reason: '兜底必须杀进程树');

    // 下一轮：同一个 manager 能重新拉起一个全新进程（用户动作触发的重启）。
    final restarted = await manager.ensureStarted(workspace: dir.path);
    final newPid = manager.pid!;
    obs('下一轮重启：旧 pid=$oldPid 新 pid=$newPid');
    expect(newPid, isNot(oldPid));
    expect(restarted.isClosed, isFalse);
    final adapter2 = CodexAdapter(client: restarted, label: 'cancel-timeout');
    final thread2 = await adapter2.startThread(
      model: 'm',
      cwd: dir.path,
      developerInstructions: '人格',
    );
    expect(thread2, isNotEmpty);
    await manager.dispose();
  });
}
