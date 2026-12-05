import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:path/path.dart' as p;
import 'package:sqflite_common_ffi/sqflite_ffi.dart';

import 'package:alias_agent/services/agent.dart';
import 'package:alias_agent/services/database_service.dart';
import 'package:alias_agent/services/external/app_server_client.dart';
import 'package:alias_agent/services/external/codex_adapter.dart';
import 'package:alias_agent/services/external/codex_event_translator.dart';
import 'package:alias_agent/services/external/external_history_writer.dart';
import 'package:alias_agent/services/external/external_turn_events.dart';
import 'package:alias_agent/services/message_repository.dart';
import 'package:alias_agent/services/session_repository.dart';

/// 失败路径（change `add-external-harness-agent` 任务 5.4 / design D7）。
///
/// `turn/completed` 的 failed / `error` 通知 ⇒ `AgentRunResult.failed`，错误文本含
/// turn id 与原因；**不写公开成功行**；计量仍然保留。
void main() {
  sqfliteFfiInit();
  databaseFactory = databaseFactoryFfi;

  late Directory dir;
  late Process process;
  late AppServerClient client;
  late SessionRepository sessions;
  late MessageRepository messages;

  setUp(() async {
    dir = Directory.systemTemp.createTempSync('external_failure_');
    await DatabaseService.openAt(dir.path);
    sessions = SessionRepository();
    messages = MessageRepository();
    final fixture = p.join(Directory.current.path, 'test', 'integration',
        'fixtures', 'fake_codex_app_server.dart');
    process = await Process.start(
      'cmd.exe',
      ['/c', 'dart', fixture, 'app-server'],
      environment: {'FAKE_CODEX_FAIL_TURN': '1'},
    );
    client = AppServerClient.attach(
      process,
      label: 'failure-test',
      startupTimeout: const Duration(seconds: 20),
    );
    await client.handshake();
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
    await DatabaseService.close();
    try {
      if (dir.existsSync()) dir.deleteSync(recursive: true);
    } catch (_) {}
  });

  void obs(String line) {
    // ignore: avoid_print
    print('  [OBS] $line');
  }

  test('turn failed：AgentRunResult.failed 带 turn id 与原因，不写公开行', () async {
    final session = await sessions.create(title: '单聊');
    final writer = ExternalHistoryWriter(
      messageRepo: messages,
      sessionRepo: sessions,
      sessionId: session.id,
    );
    final metering = AgentMetering();
    final streaming = <bool>[];
    final assistantMessages = <String>[];
    final pump = ExternalTurnEventPump(
      notifications: client.notifications,
      translator: CodexEventTranslator(),
      writer: writer,
      callbacks: AgentCallbacks(
        onAssistantMessage: (message, isFinal) =>
            assistantMessages.add(message.content),
        onStreamingChanged: (value) => streaming.add(value),
      ),
      metering: metering,
    );
    pump.start();
    final adapter = CodexAdapter(client: client, label: 'failure-test');
    final thread = await adapter.startThread(
      model: 'm',
      cwd: dir.path,
      developerInstructions: '人格',
    );
    await adapter.startTurn(threadId: thread, text: '请回答');
    final result = await pump.finished.timeout(const Duration(seconds: 30));
    await pump.dispose();
    final runResult = externalPumpResultToRunResult(result, metering);
    obs('pump 结果：status=${result.status} error=${result.error} '
        'finalText=${result.finalText}');
    obs('AgentRunResult：status=${runResult.status} error=${runResult.error} '
        'isFailed=${runResult.isFailed}');
    obs('streaming=$streaming assistantMessages=$assistantMessages');

    expect(result.status, 'failed');
    expect(result.error, contains('turn-fake-1'),
        reason: '错误文本必须含 turn id');
    expect(result.error, contains('fake turn failure'));
    expect(runResult.isFailed, isTrue);
    expect(runResult.error, contains('turn-fake-1'));
    expect(assistantMessages, isEmpty, reason: '失败不写公开成功行');
    expect(streaming.first, isTrue);
    expect(streaming.last, isFalse);
    // 计量仍保留（usage 在失败前已到达）。
    expect(runResult.metering.inputTokens, 12);
    expect(runResult.metering.outputTokens, 7);
    // 落库：没有公开行（也没写任何成功回复）。
    final rows = await messages.queryBySession(session.id);
    obs('落库行数=${rows.length}（内容=${rows.map((m) => m.content).toList()}）');
    expect(rows.where((m) => m.role == 'assistant' && m.content.isNotEmpty),
        isEmpty);
  });
}
