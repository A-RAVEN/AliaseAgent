import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:path/path.dart' as p;
import 'package:sqflite_common_ffi/sqflite_ffi.dart';

import 'package:alias_agent/services/agent.dart';
import 'package:alias_agent/services/database_service.dart';
import 'package:alias_agent/services/external/app_server_client.dart';
import 'package:alias_agent/services/external/codex_adapter.dart';
import 'package:alias_agent/services/external/external_history_writer.dart';
import 'package:alias_agent/services/external/group_react_bridge.dart';
import 'package:alias_agent/services/external/mcp_server.dart';
import 'package:alias_agent/services/external/reaction_loop.dart';
import 'package:alias_agent/services/group_prompts.dart';
import 'package:alias_agent/services/group_reaction.dart';
import 'package:alias_agent/services/message_repository.dart';
import 'package:alias_agent/services/session_repository.dart';

/// 反应轮纪律 + 交卷循环（change `add-external-harness-agent` 任务 6.3 / design D5）。
///
/// 假 App Server 像真实 Codex 一样通过我们的 Streamable HTTP MCP server 调
/// `group_react`：纯文本轮收提醒轮（输入恰为「请以 group_react 收尾。」）、
/// 非法调用得到 isError 后可改正、首个合法调用闩锁、交卷后再调被忽略。
void main() {
  sqfliteFfiInit();
  databaseFactory = databaseFactoryFfi;

  late Directory dir;
  late HttpServer mcpHttp;
  late ExternalMcpServer mcpServer;
  late GroupReactBridgeRegistry registry;
  late GroupReactBridge bridge;
  late String mcpToken;
  late String fixture;
  late File requestLog;
  late SessionRepository sessions;
  late MessageRepository messages;
  Process? process;
  AppServerClient? client;

  setUp(() async {
    dir = Directory.systemTemp.createTempSync('group_react_retry_');
    await DatabaseService.openAt(dir.path);
    sessions = SessionRepository();
    messages = MessageRepository();
    requestLog = File(p.join(dir.path, 'requests.jsonl'));
    fixture = p.join(Directory.current.path, 'test', 'integration', 'fixtures',
        'fake_codex_app_server.dart');

    registry = GroupReactBridgeRegistry();
    bridge = GroupReactBridge(groupId: 'g-1', memberId: 'm-1');
    registry.attach(bridge);
    final tokens = ExternalMcpTokenRegistry();
    mcpToken = tokens.issue(groupId: 'g-1', memberId: 'm-1');
    mcpServer = ExternalMcpServer(tokens: tokens, handler: registry.handle);
    mcpHttp = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
    mcpHttp.listen((request) async {
      if (!await mcpServer.handle(request)) {
        request.response.statusCode = 404;
        await request.response.close();
      }
    });
  });

  tearDown(() async {
    try {
      await client?.closeInput();
      await client?.exitCode.timeout(const Duration(seconds: 10));
    } catch (_) {}
    client?.dispose();
    final running = process;
    if (running != null) {
      try {
        await Process.run('taskkill', ['/PID', '${running.pid}', '/T', '/F']);
      } catch (_) {}
    }
    await mcpHttp.close(force: true);
    await DatabaseService.close();
    try {
      if (dir.existsSync()) dir.deleteSync(recursive: true);
    } catch (_) {}
  });

  void obs(String line) {
    // ignore: avoid_print
    print('  [OBS] $line');
  }

  List<Map<String, dynamic>> logEntries() => [
        for (final line in requestLog.readAsLinesSync())
          if (line.trim().isNotEmpty)
            jsonDecode(line) as Map<String, dynamic>,
      ];

  List<String> turnInputs() => [
        for (final entry in logEntries())
          if (entry['direction'] == 'in' &&
              (entry['payload'] as Map)['method'] == 'turn/start')
            (((entry['payload'] as Map)['params'] as Map)['input'] as List)
                .map((item) => (item as Map)['text'] as String)
                .join('\n'),
      ];

  List<Map<String, dynamic>> mcpCalls() => [
        for (final entry in logEntries())
          if (entry['direction'] == 'mcp') entry,
      ];

  Future<ExternalReactionLoopResult> runLoop({
    required String script,
    bool mustRespond = false,
    bool Function()? isCancelled,
    void Function(String id)? onTurnStarted,
  }) async {
    if (requestLog.existsSync()) requestLog.deleteSync();
    process = await Process.start(
      'cmd.exe',
      ['/c', 'dart', fixture, 'app-server'],
      environment: {
        'FAKE_CODEX_LOG': requestLog.path,
        'FAKE_CODEX_MCP_URL':
            'http://127.0.0.1:${mcpHttp.port}/mcp/$mcpToken',
        'FAKE_CODEX_REACT_SCRIPT': script,
      },
    );
    client = AppServerClient.attach(
      process!,
      label: 'react-loop',
      startupTimeout: const Duration(seconds: 20),
    );
    await client!.handshake();
    final adapter = CodexAdapter(client: client!, label: 'react-loop');
    final thread = await adapter.startThread(
      model: 'm',
      cwd: dir.path,
      developerInstructions: '人格',
    );
    final loop = ExternalReactionLoop(
      client: client!,
      adapter: adapter,
      writer: ExternalHistoryWriter(
        messageRepo: messages,
        sessionRepo: sessions,
        sessionId: 'g-1',
        memberId: 'm-1',
      ),
      callbacks: const AgentCallbacks(),
      metering: AgentMetering(),
      bridge: bridge,
      isCancelled: isCancelled,
      onTurnStarted: onTurnStarted,
    );
    return loop.run(
      threadId: thread,
      contextInput: '【增量】用户说：@甲 讲讲',
      mustRespond: mustRespond,
    );
  }

  test('纯文本轮收提醒（恰为 kGroupReactReminder），第 3 轮交卷', () async {
    final result = await runLoop(script: 'text;text;valid');
    obs('结果：ok=${result.ok} turns=${result.turns} '
        'decision=${result.decision?.kind}/${result.decision?.message} '
        'error=${result.error}');
    expect(result.ok, isTrue);
    expect(result.turns, 3);
    expect(result.decision!.isSpeak, isTrue);
    expect(result.decision!.message, '第 3 轮发言');
    final inputs = turnInputs();
    obs('三轮输入=${inputs.map((i) => i.replaceAll('\n', ' | ')).toList()}');
    expect(inputs, hasLength(3));
    expect(inputs[0], contains(kGroupReactionPrompt),
        reason: '自愿轮必须把「默认沉默」纪律放进 turn 输入');
    expect(inputs[0], contains('【增量】用户说：@甲 讲讲'));
    expect(inputs[1], kGroupReactReminder, reason: '提醒轮输入必须恰为这一句');
    expect(inputs[2], kGroupReactReminder);
    final calls = mcpCalls();
    obs('MCP 调用=${calls.map((c) => c['arguments']).toList()}');
    expect(calls, hasLength(1));
    expect(calls.single['arguments']['message'], '第 3 轮发言');
  });

  test('非法调用回 isError、同一轮内改正后合法交卷', () async {
    final result = await runLoop(script: 'invalid-valid');
    obs('结果：ok=${result.ok} turns=${result.turns} '
        'decision=${result.decision?.message}');
    expect(result.ok, isTrue);
    expect(result.turns, 1, reason: '同一 turn 内改正即交卷，不该再要提醒轮');
    expect(result.decision!.message, '第 1 轮修正后发言');
    final calls = mcpCalls();
    obs('MCP 调用=${calls.map((c) => c['response']).toList()}');
    expect(calls, hasLength(2));
    final firstResult =
        ((calls[0]['response'] as Map)['result'] as Map);
    expect(firstResult['isError'], isTrue);
    expect('${(firstResult['content'] as List).single['text']}',
        contains('修正后重新调用 group_react。'));
    final secondResult =
        ((calls[1]['response'] as Map)['result'] as Map);
    expect(secondResult['isError'], isFalse);
  });

  test('首个合法调用闩锁：交卷后再调回 isError「本轮已交卷，后续调用被忽略。」', () async {
    final result = await runLoop(script: 'valid-extra');
    obs('结果：ok=${result.ok} turns=${result.turns} '
        'decision=${result.decision?.message}');
    expect(result.ok, isTrue);
    expect(result.turns, 1);
    expect(result.decision!.message, '第 1 轮发言');
    final calls = mcpCalls();
    obs('两次调用的响应=${calls.map((c) => c['response']).toList()}');
    expect(calls, hasLength(2));
    final second = ((calls[1]['response'] as Map)['result'] as Map);
    expect(second['isError'], isTrue);
    expect((second['content'] as List).single['text'],
        '本轮已交卷，后续调用被忽略。');
  });

  test('重复请求与非法交卷所在 turn 的完成共享同一次纠正', () async {
    final result = await runLoop(script: 'duplicate-invalid;text;invalid;text;valid');
    expect(result.ok, isTrue);
    expect(result.turns, 5);
    expect(bridge.budget.used, 4);
    expect(mcpCalls(), hasLength(8));
  });

  test('同一原生 turn 五次非法调用后中断，迟到的有效调用无效', () async {
    final result = await runLoop(script: 'five-invalid');
    expect(result.cancelled, isFalse);
    expect(result.ok, isFalse);
    expect(result.turns, 1);
    expect(bridge.budget.used, 4);
    expect(bridge.pauseReason, isNotNull);
    expect(bridge.decision, isNull);
    expect(mcpCalls().last['response']['result']['isError'], isTrue);
    expect(logEntries().where((e) => e['direction'] == 'in' &&
        e['payload']['method'] == 'turn/interrupt'), hasLength(1));
  });

  test('纯文本五轮后暂停', () async {
    final result = await runLoop(script: 'text');
    expect(result.ok, isFalse);
    expect(result.turns, 5);
    expect(bridge.budget.used, 4);
    expect(bridge.pauseReason, contains('未调用'));
  });

  test('取消到达后 MCP 交卷无效', () async {
    var cancelled = false;
    final result = await runLoop(script: 'valid',
        isCancelled: () => cancelled, onTurnStarted: (_) => cancelled = true);
    expect(result.cancelled, isTrue);
    expect(mcpCalls().single['response']['result']['isError'], isTrue);
    expect(bridge.decision, isNull);
    expect(bridge.budget.used, 0);
  });

  test('pass=false + 空 message：闩锁为 speak("")（empty 分支）', () async {
    final result = await runLoop(script: 'empty');
    obs('结果：ok=${result.ok} turns=${result.turns} '
        'speak=${result.decision?.isSpeak} message="${result.decision?.message}"');
    expect(result.ok, isTrue);
    expect(result.turns, 1);
    expect(result.decision!.isSpeak, isTrue);
    expect(result.decision!.message, '');
  });

  test('强制轮用必应纪律（kGroupMustRespondPrompt），不是自愿轮提示', () async {
    bridge = GroupReactBridge(groupId: 'g-1', memberId: 'm-1');
    registry.attach(bridge);
    await runLoop(script: 'valid', mustRespond: true);
    final inputs = turnInputs();
    obs('强制轮输入首段=${inputs.first.split('\n').take(2).toList()}');
    expect(inputs.first, contains(kGroupMustRespondPrompt));
    expect(inputs.first, isNot(contains(kGroupReactionPrompt)));
  });
}
