import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:path/path.dart' as p;
import 'package:sqflite_common_ffi/sqflite_ffi.dart';

import 'package:alias_agent/models/message.dart';
import 'package:alias_agent/services/agent.dart';
import 'package:alias_agent/services/database_service.dart';
import 'package:alias_agent/services/external/app_server_client.dart';
import 'package:alias_agent/services/external/codex_adapter.dart';
import 'package:alias_agent/services/external/codex_event_translator.dart';
import 'package:alias_agent/services/external/external_history_writer.dart';
import 'package:alias_agent/services/external/external_turn_events.dart';
import 'package:alias_agent/services/message_repository.dart';
import 'package:alias_agent/services/session_repository.dart';

/// 外部 turn 的回调与计量（change `add-external-harness-agent` 任务 5.3 / design D7）。
///
/// 断言流式回调顺序（streaming → thinking → tool → chunk → final），最终消息只落一次，
/// metering 与假 usage 一致（input/output/requests/toolCalls）。
void main() {
  sqfliteFfiInit();
  databaseFactory = databaseFactoryFfi;

  late Directory dir;
  late Process process;
  late AppServerClient client;
  late SessionRepository sessions;
  late MessageRepository messages;

  setUp(() async {
    dir = Directory.systemTemp.createTempSync('external_callbacks_');
    await DatabaseService.openAt(dir.path);
    sessions = SessionRepository();
    messages = MessageRepository();
    final fixture = p.join(Directory.current.path, 'test', 'integration',
        'fixtures', 'fake_codex_app_server.dart');
    process = await Process.start(
      'cmd.exe',
      ['/c', 'dart', fixture, 'app-server'],
      environment: {
        'FAKE_CODEX_REASONING': '1',
        'FAKE_CODEX_TOOL': '1',
        'FAKE_CODEX_DELTAS': '1',
        'FAKE_CODEX_TURN_TEXT': '结论如下',
      },
    );
    client = AppServerClient.attach(
      process,
      label: 'callbacks-test',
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

  test('流式回调顺序、最终消息只落一次、metering 与 usage 一致', () async {
    final session = await sessions.create(title: '单聊');
    final writer = ExternalHistoryWriter(
      messageRepo: messages,
      sessionRepo: sessions,
      sessionId: session.id,
    );
    final metering = AgentMetering();
    final events = <String>[];
    final chunks = <String>[];
    final finalMessages = <Message>[];
    final activities = <String>[];
    var streamingChanges = 0;
    var meteringChanges = 0;
    final callbacks = AgentCallbacks(
      onChunk: (text) {
        chunks.add(text);
        events.add('chunk:$text');
      },
      onThinkingBlock: (index, thinking, signature) {
        events.add('thinking:$index:$thinking');
      },
      onToolCall: (activity) {
        activities.add('start:${activity.id}:${activity.toolName}');
        events.add('toolStart:${activity.id}');
      },
      onToolResult: (activity) {
        activities.add('end:${activity.id}:${activity.status.name}');
        events.add('toolEnd:${activity.id}');
      },
      onAssistantMessage: (message, isFinal) {
        if (isFinal) finalMessages.add(message);
        events.add('assistant:${message.content}:$isFinal');
      },
      onStreamingChanged: (streaming) {
        streamingChanges++;
        events.add('streaming:$streaming');
      },
      onMeteringChanged: () => meteringChanges++,
    );

    final pump = ExternalTurnEventPump(
      notifications: client.notifications,
      translator: CodexEventTranslator(),
      writer: writer,
      callbacks: callbacks,
      metering: metering,
    );
    pump.start();
    final adapter = CodexAdapter(client: client, label: 'callbacks-test');
    final thread = await adapter.startThread(
      model: 'm',
      cwd: dir.path,
      developerInstructions: '人格',
    );
    final turn = await adapter.startTurn(threadId: thread, text: '你好');
    final result = await pump.finished.timeout(const Duration(seconds: 30));
    await pump.dispose();

    obs('事件顺序=$events');
    obs('metering=${metering.toJson()} finalMessages=${finalMessages.length} '
        'activities=$activities');

    expect(result.status, 'completed');
    expect(chunks.join(), '结论如下');
    expect(events.first, 'streaming:true');
    expect(events.last, 'streaming:false');
    expect(events, contains('thinking:0:先想一下'));
    expect(events, contains('toolStart:cmd-1'));
    expect(events, contains('toolEnd:cmd-1'));
    expect(activities, ['start:cmd-1:command', 'end:cmd-1:done']);
    expect(finalMessages, hasLength(1), reason: '最终消息只落一次');
    expect(finalMessages.single.content, '结论如下');
    expect(metering.inputTokens, 12);
    expect(metering.outputTokens, 7);
    expect(metering.requests, 1);
    expect(metering.toolCalls, 1);
    expect(streamingChanges, 2);
    expect(meteringChanges, greaterThanOrEqualTo(1));

    // 落库：中间工具行 + 最终行；最终行只出现一次。
    final rows = await messages.queryBySession(session.id);
    obs('落库行=${rows.map((m) => '${m.role}/"${m.content}"/tc=${m.toolCallsJson != null}').toList()}');
    expect(rows.where((m) => m.content == '结论如下'), hasLength(1));
    expect(rows.last.content, '结论如下');
    expect(rows.last.toolCallsJson, isNotNull);
    expect(turn, isNotEmpty);
  });
}
