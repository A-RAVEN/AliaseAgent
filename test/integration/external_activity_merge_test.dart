import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:path/path.dart' as p;
import 'package:sqflite_common_ffi/sqflite_ffi.dart';

import 'package:alias_agent/models/tool_call_activity.dart';
import 'package:alias_agent/services/agent.dart';
import 'package:alias_agent/services/database_service.dart';
import 'package:alias_agent/services/external/app_server_client.dart';
import 'package:alias_agent/services/external/codex_adapter.dart';
import 'package:alias_agent/services/external/codex_event_translator.dart';
import 'package:alias_agent/services/external/external_history_writer.dart';
import 'package:alias_agent/services/external/external_turn_events.dart';
import 'package:alias_agent/services/message_repository.dart';
import 'package:alias_agent/services/session_repository.dart';

/// 外部工具活动的参数合并（change `improve-chat-tool-experience` 任务 1.2）。
///
/// 同一条活动按 id 合并开始参数与结束结果：实时回调与 SQLite 回读是**同一条**活动；
/// 重复通知不多一张卡/不多一行；结束先到且连参数都没有时标成"参数不可用"，
/// 真正的无参调用仍然是确认空对象。
void main() {
  sqfliteFfiInit();
  databaseFactory = databaseFactoryFfi;

  late Directory dir;
  late Process process;
  late AppServerClient client;
  late SessionRepository sessions;
  late MessageRepository messages;

  Future<void> startServer(Map<String, String> env) async {
    dir = Directory.systemTemp.createTempSync('external_activity_merge_');
    await DatabaseService.openAt(dir.path);
    sessions = SessionRepository();
    messages = MessageRepository();
    final fixture = p.join(Directory.current.path, 'test', 'integration',
        'fixtures', 'fake_codex_app_server.dart');
    process = await Process.start(
      'cmd.exe',
      ['/c', 'dart', fixture, 'app-server'],
      environment: env,
    );
    client = AppServerClient.attach(
      process,
      label: 'activity-merge',
      startupTimeout: const Duration(seconds: 20),
    );
    await client.handshake();
  }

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
      await DatabaseService.close();
    } catch (_) {}
    try {
      if (dir.existsSync()) dir.deleteSync(recursive: true);
    } catch (_) {}
  });

  void obs(String line) {
    // ignore: avoid_print
    print('  [OBS] $line');
  }

  /// 跑一轮事件泵，返回实时回调收集到的开始/结束活动与 SQLite 里的工具行。
  Future<_RoundObservation> runTurn() async {
    final session = await sessions.create(title: '单聊');
    final writer = ExternalHistoryWriter(
      messageRepo: messages,
      sessionRepo: sessions,
      sessionId: session.id,
    );
    final metering = AgentMetering();
    final starts = <ToolCallActivity>[];
    final ends = <ToolCallActivity>[];
    final pump = ExternalTurnEventPump(
      notifications: client.notifications,
      translator: CodexEventTranslator(),
      writer: writer,
      callbacks: AgentCallbacks(
        onToolCall: starts.add,
        onToolResult: ends.add,
      ),
      metering: metering,
      // 只核对工具中间行；最终行的聚合形状已由 external_history_writer_test 覆盖。
      writeFinalMessage: false,
    );
    pump.start();
    final adapter = CodexAdapter(client: client, label: 'activity-merge');
    final thread = await adapter.startThread(
      model: 'm',
      cwd: dir.path,
      developerInstructions: '人格',
    );
    final turn = await adapter.startTurn(threadId: thread, text: '读两个文件');
    pump.bindTurn(turn);
    final result = await pump.finished.timeout(const Duration(seconds: 30));
    await pump.dispose();
    final rows = await messages.queryBySession(session.id);
    final toolRows = <Map<String, dynamic>>[];
    for (final row in rows) {
      final raw = row.toolCallsJson;
      if (raw == null || raw.isEmpty) continue;
      for (final call in jsonDecode(raw) as List<dynamic>) {
        toolRows.add(Map<String, dynamic>.from(call as Map));
      }
    }
    final observation = _RoundObservation(
      status: result.status,
      starts: starts,
      ends: ends,
      toolRows: toolRows,
      meteringToolCalls: metering.toolCalls,
    );
    obs('本轮 status=${result.status} 开始=${starts.map((a) => '${a.id}:${a.input}').toList()} '
        '结束=${ends.map((a) => '${a.id}:${a.input}').toList()}');
    obs('SQLite 工具行=${toolRows.map((r) => '${r['id']}:${r['input']}').toList()} '
        'metering.toolCalls=${metering.toolCalls}');
    return observation;
  }

  test('同名工具读不同文件：实时、SQLite 与重读都各自保留路径', () async {
    await startServer({
      'FAKE_CODEX_ITEM_SCRIPT':
          'read_file={"path":"note.txt"};;read_file={"path":"result.txt"}',
    });

    final round = await runTurn();
    expect(round.status, 'completed');
    expect(round.starts, hasLength(2));
    expect(round.ends, hasLength(2));
    expect(round.meteringToolCalls, 2);
    expect(round.toolRows, hasLength(2));

    final paths = [
      for (var i = 0; i < 2; i++)
        ((round.starts[i].input['arguments'] as Map)['path'] as String),
    ];
    obs('实时开始参数路径=$paths');
    expect(paths, ['note.txt', 'result.txt']);

    final persisted = [
      for (final row in round.toolRows)
        ((row['input'] as Map)['arguments'] as Map)['path'],
    ];
    obs('SQLite 回读路径=$persisted');
    expect(persisted, ['note.txt', 'result.txt'],
        reason: '九张卡参数丢失的根因就是开始参数没落库');

    // 历史回读：从库里那条 JSON 反序列化，路径仍然各自可查。
    final reloaded = [
      for (final row in round.toolRows) ToolCallActivity.fromJson(row),
    ];
    expect(reloaded.map((a) => (a.input['arguments'] as Map)['path']).toList(),
        ['note.txt', 'result.txt']);
    expect(reloaded.every((a) => a.inputAvailable), isTrue);
    expect(reloaded.map((a) => a.status).toList(),
        [ToolCallStatus.done, ToolCallStatus.done]);
    expect(reloaded.map((a) => a.result).toList(), ['ok-read_file', 'ok-read_file']);
  });

  test('重复的开始/结束通知：只一张活动、只一行、只计一次数', () async {
    await startServer({
      'FAKE_CODEX_ITEM_SCRIPT': 'read_file={"path":"note.txt"}',
      'FAKE_CODEX_TOOL_DUPLICATE': '1',
    });

    final round = await runTurn();
    expect(round.status, 'completed');
    expect(round.starts, hasLength(1), reason: '重复开始不许多出一张卡');
    expect(round.ends, hasLength(1), reason: '重复结束不许重复回调');
    expect(round.meteringToolCalls, 1);
    expect(round.toolRows, hasLength(1), reason: '重复结束不许重复写行');
    expect((round.toolRows.single['input'] as Map)['arguments'],
        {'path': 'note.txt'});
  });

  test('结束通知先到但自带参数：仍按 id 合并出可用参数', () async {
    await startServer({
      'FAKE_CODEX_ITEM_SCRIPT': 'read_file={"path":"note.txt"}',
      'FAKE_CODEX_TOOL_END_ONLY': '1',
    });

    final round = await runTurn();
    expect(round.status, 'completed');
    expect(round.starts, isEmpty, reason: '没有开始通知，实时只有结束');
    expect(round.ends, hasLength(1));
    expect(round.ends.single.inputAvailable, isTrue);
    expect((round.ends.single.input['arguments'] as Map)['path'], 'note.txt');
    expect((round.toolRows.single['input'] as Map)['arguments'],
        {'path': 'note.txt'});
  });

  test('历史活动缺参数：标成参数不可用，而不是"无输入"', () async {
    await startServer({
      'FAKE_CODEX_ITEM_SCRIPT': 'read_file',
      'FAKE_CODEX_TOOL_END_ONLY': '1',
      'FAKE_CODEX_ITEM_OMIT_ARGS': '1',
    });

    final round = await runTurn();
    expect(round.status, 'completed');
    expect(round.starts, isEmpty);
    expect(round.ends, hasLength(1));
    expect(round.ends.single.inputAvailable, isFalse,
        reason: '连结束通知都没有参数 ⇒ 信息不可用');
    expect(round.toolRows.single['inputAvailable'], isFalse);

    final reloaded = ToolCallActivity.fromJson(round.toolRows.single);
    expect(reloaded.inputAvailable, isFalse,
        reason: '从 SQLite 重读后仍要能区分"未知"');

    // 旧形状：JSON 里根本没有 input 键 ⇒ 同样视为不可用。
    final legacy = ToolCallActivity.fromJson(<String, dynamic>{
      'id': 'old-1',
      'toolName': 'mcp:aliasagent/read_file',
      'status': 'done',
      'result': 'ok',
    });
    expect(legacy.inputAvailable, isFalse);
    expect(legacy.input, isEmpty);
  });

  test('真正的无参调用：确认空对象，不误判为不可用', () async {
    await startServer({'FAKE_CODEX_NO_ASSISTANT': '1'});
    // 不需要真实 turn：直接走历史写入路径（同一份 writer 代码）。
    final session = await sessions.create(title: '无参工具');
    final writer = ExternalHistoryWriter(
      messageRepo: messages,
      sessionRepo: sessions,
      sessionId: session.id,
    );
    final started = writer.recordToolStart(const ToolStartAction(
      id: 'clock-1',
      toolName: 'get_current_time',
      input: <String, dynamic>{},
    ));
    final ended = await writer.recordToolEnd(const ToolEndAction(
      id: 'clock-1',
      toolName: 'get_current_time',
      result: '2026-12-05 10:00:00 +08:00',
      isError: false,
      input: <String, dynamic>{},
    ));
    final startedActivity = started!;
    final endedActivity = ended!;
    obs('无参活动 started=${startedActivity.inputAvailable} '
        'ended=${endedActivity.inputAvailable} input=${endedActivity.input}');
    expect(endedActivity.inputAvailable, isTrue);
    expect(endedActivity.input, isEmpty);

    final rows = await messages.queryBySession(session.id);
    final call = (jsonDecode(rows.single.toolCallsJson!) as List<dynamic>).single;
    final persisted =
        ToolCallActivity.fromJson(Map<String, dynamic>.from(call as Map));
    obs('无参回读 inputAvailable=${persisted.inputAvailable} input=${persisted.input}');
    expect(persisted.inputAvailable, isTrue);
    expect(persisted.input, isEmpty);
  });

  // 任务 1.1 的收尾顺序：完成事件与"流关闭"同批到达时，已排队的 turn/completed
  // 必须先被处理。用同步 add + close 的广播流可以确定性复现"done 先执行"的旧行为：
  // 旧代码在 onDone 里立刻判失败，最终正文/最终行都会被丢掉。
  test('流关闭排在已排队的 turn/completed 之后：完成状态与最终行都不丢', () async {
    await startServer(const <String, String>{});
    final session = await sessions.create(title: '终态顺序');
    final writer = ExternalHistoryWriter(
      messageRepo: messages,
      sessionRepo: sessions,
      sessionId: session.id,
    );
    final controller = StreamController<Map<String, dynamic>>.broadcast();
    final pump = ExternalTurnEventPump(
      notifications: controller.stream,
      translator: CodexEventTranslator(),
      writer: writer,
      callbacks: const AgentCallbacks(),
      metering: AgentMetering(),
    );
    pump.start();
    pump.bindTurn('turn-order');
    // 同一个同步块里依次入队：started → 最终正文 → completed → 关流。
    controller.add({
      'method': 'turn/started',
      'params': {
        'turn': {'id': 'turn-order', 'status': 'inProgress'},
      },
    });
    controller.add({
      'method': 'item/completed',
      'params': {
        'turnId': 'turn-order',
        'item': {'id': 'm-1', 'type': 'agentMessage', 'text': '完成正文'},
      },
    });
    controller.add({
      'method': 'turn/completed',
      'params': {
        'turn': {'id': 'turn-order', 'status': 'completed'},
      },
    });
    await controller.close();
    final result = await pump.finished.timeout(const Duration(seconds: 10));
    await pump.dispose();
    final rows = await messages.queryBySession(session.id);
    obs('终态=${result.status} finalText=${result.finalText} '
        '落库行=${rows.map((m) => '${m.role}:${m.content}').toList()}');

    expect(result.status, 'completed',
        reason: '已到的 completed 不能被随后的流关闭改判成失败');
    expect(result.finalText, '完成正文');
    expect(rows.map((m) => m.content).toList(), ['完成正文'],
        reason: '最终行必须在流关闭前落库');
  });
}

class _RoundObservation {
  const _RoundObservation({
    required this.status,
    required this.starts,
    required this.ends,
    required this.toolRows,
    required this.meteringToolCalls,
  });

  final String status;
  final List<ToolCallActivity> starts;
  final List<ToolCallActivity> ends;
  final List<Map<String, dynamic>> toolRows;
  final int meteringToolCalls;
}
