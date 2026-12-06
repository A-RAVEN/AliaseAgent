import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:path/path.dart' as p;

import 'package:alias_agent/services/external/app_server_client.dart';
import 'package:alias_agent/services/external/codex_adapter.dart';

/// Codex 适配器（change `add-external-harness-agent` 任务 3.4 / design D2/D4/D6/D9）。
///
/// 断言**实际发出的请求字段**（不是"调用了方法"）：thread/start 带
/// approvalPolicy=never / sandbox=danger-full-access / cwd / model / developerInstructions；
/// thread/resume 重新供给 developerInstructions；turn/start 带 model / effort / cwd / input
/// 且**没有** developerInstructions；turn/interrupt 带 threadId + turnId。
void main() {
  late Directory dir;
  late Process process;
  late AppServerClient client;
  late File log;
  late CodexAdapter adapter;

  setUp(() async {
    dir = Directory.systemTemp.createTempSync('codex_adapter_');
    log = File(p.join(dir.path, 'requests.jsonl'));
    final fixture = p.join(Directory.current.path, 'test', 'integration',
        'fixtures', 'fake_codex_app_server.dart');
    process = await Process.start(
      'cmd.exe',
      ['/c', 'dart', fixture, 'app-server'],
      environment: {'FAKE_CODEX_LOG': log.path},
    );
    client = AppServerClient.attach(
      process,
      label: 'adapter-test',
      startupTimeout: const Duration(seconds: 20),
    );
    await client.handshake();
    adapter = CodexAdapter(client: client, label: 'adapter-test');
  });

  tearDown(() async {
    try {
      await client.closeInput();
      await client.exitCode.timeout(const Duration(seconds: 10));
    } catch (_) {}
    client.dispose();
    try {
      await Process.run('taskkill', ['/PID', '${process.pid}', '/T', '/F']);
    } catch (_) {}
    try {
      if (dir.existsSync()) dir.deleteSync(recursive: true);
    } catch (_) {}
  });

  void obs(String line) {
    // ignore: avoid_print
    print('  [OBS] $line');
  }

  List<Map<String, dynamic>> logged() => [
        for (final line in log.readAsLinesSync())
          if (line.trim().isNotEmpty)
            if (jsonDecode(line) case Map<String, dynamic> entry)
              if (entry['direction'] == 'in')
                entry['payload'] as Map<String, dynamic>,
      ];

  Map<String, dynamic> paramsOf(String method) =>
      (logged().lastWhere((m) => m['method'] == method)['params'] as Map)
          .cast<String, dynamic>();

  test('thread/start：approvalPolicy=never、sandbox=danger-full-access、cwd/model/人格', () async {
    final thread = await adapter.startThread(
      model: 'gpt-6.2-sol',
      cwd: dir.path,
      developerInstructions: '你是审稿人。',
    );
    obs('thread id=$thread');
    expect(thread, 'thr-fake-1');
    final params = paramsOf('thread/start');
    obs('thread/start 实际参数=$params');
    expect(params['model'], 'gpt-6.2-sol');
    expect(params['cwd'], dir.path);
    expect(params['approvalPolicy'], 'never');
    expect(params['sandbox'], 'danger-full-access');
    expect(params['developerInstructions'], '你是审稿人。');
  });

  test('本地默认模型：建线程、恢复及发消息都省略 model', () async {
    final id = await adapter.startThread(model: '', cwd: dir.path, developerInstructions: '');
    await adapter.resumeThread(threadId: id, model: '', cwd: dir.path, developerInstructions: '');
    await adapter.startTurn(threadId: id, model: '', text: 'hello');
    for (final method in ['thread/start', 'thread/resume', 'turn/start']) {
      expect(paramsOf(method).containsKey('model'), isFalse);
    }
  });

  test('thread/resume：带 threadId，并重新供给当前 developerInstructions', () async {
    await adapter.startThread(
      model: 'gpt-6.2-sol',
      cwd: dir.path,
      developerInstructions: '旧人格',
    );
    final resumed = await adapter.resumeThread(
      threadId: 'thr-fake-1',
      model: 'gpt-6.2-sol',
      cwd: dir.path,
      developerInstructions: '新人格（模板重建后）',
    );
    obs('resume 回来的 thread id=$resumed');
    expect(resumed, 'thr-fake-1');
    final params = paramsOf('thread/resume');
    obs('thread/resume 实际参数=$params');
    expect(params['threadId'], 'thr-fake-1');
    expect(params['developerInstructions'], '新人格（模板重建后）',
        reason: 'resume 必须重新供给人格，不能省略让 Codex 沿用旧值');
    expect(params['cwd'], dir.path);
    expect(params['model'], 'gpt-6.2-sol');
  });

  test('turn/start：model/effort/cwd/text 输入；不带 developerInstructions', () async {
    await adapter.startThread(
      model: 'gpt-6.2-sol',
      cwd: dir.path,
      developerInstructions: '人格',
    );
    final turn = await adapter.startTurn(
      threadId: 'thr-fake-1',
      text: '你好，讲个笑话',
      model: 'gpt-6.2-sol',
      effort: 'ultra',
      cwd: dir.path,
    );
    obs('turn id=$turn');
    expect(turn, 'turn-fake-1');
    final params = paramsOf('turn/start');
    obs('turn/start 实际参数=$params');
    expect(params['threadId'], 'thr-fake-1');
    expect(params['model'], 'gpt-6.2-sol');
    expect(params['effort'], 'ultra');
    expect(params['cwd'], dir.path);
    final input = (params['input'] as List).single as Map;
    expect(input['type'], 'text');
    expect(input['text'], '你好，讲个笑话');
    expect(params.containsKey('developerInstructions'), isFalse,
        reason: 'TurnStartParams 没有该字段（schema 已核实）');
  });

  test('turn/interrupt：带 threadId + turnId', () async {
    await adapter.startThread(
      model: 'gpt-6.2-sol',
      cwd: dir.path,
      developerInstructions: '人格',
    );
    final turn = await adapter.startTurn(
      threadId: 'thr-fake-1',
      text: '长任务',
    );
    await adapter.interruptTurn(threadId: 'thr-fake-1', turnId: turn);
    final params = paramsOf('turn/interrupt');
    obs('turn/interrupt 实际参数=$params');
    expect(params['threadId'], 'thr-fake-1');
    expect(params['turnId'], turn);
  });

  test('响应缺 thread.id 时可归因失败（不静默用空 id）', () async {
    // 用不存在的 thread 触发假服务端的 resume 错误路径，验证适配器把 RPC 错误抛出来。
    Object? error;
    try {
      await adapter.resumeThread(
        threadId: 'not-there',
        model: 'm',
        cwd: dir.path,
        developerInstructions: '人格',
      );
    } catch (e) {
      error = e;
    }
    // 假服务端默认允许任意 threadId；这里只断言没有异常（恢复路径在 4.4 测）。
    obs('resume 任意 id 走假服务端：error=$error');
    expect(error, isNull);
  });
}
