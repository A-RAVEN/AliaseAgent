import 'dart:async';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:sqflite_common_ffi/sqflite_ffi.dart';

import 'package:alias_agent/models/compaction_status.dart';
import 'package:alias_agent/models/provider_config.dart';
import 'package:alias_agent/services/agent.dart';
import 'package:alias_agent/services/database_service.dart';
import 'package:alias_agent/services/external/app_server_client.dart';
import 'package:alias_agent/services/external/external_runner.dart';
import 'package:alias_agent/services/external/process_manager.dart';
import 'package:alias_agent/services/group_member_repository.dart';
import 'package:alias_agent/services/message_repository.dart';
import 'package:alias_agent/services/session_repository.dart';
import 'package:alias_agent/services/workspace.dart';

/// 外部 runner 的接口契约（change `add-external-harness-agent` 任务 7.2 / design D10）。
///
/// 用进程内假连接/假进程宿主断言：四态（busy / completed / failed / cancelled）、
/// 不建 sidecar 上下文、无 ContextSnapshot、compactionStatus idle、acceptsImages=false、
/// groupRoute 必须与 reaction 同用（参数校验与内置一致，不再因「外部成员」拒绝）、
/// dispose 顺序（等轮 → 停进程）。
void main() {
  sqfliteFfiInit();
  databaseFactory = databaseFactoryFfi;

  late Directory dir;
  late SessionRepository sessions;
  late MessageRepository messages;
  late GroupMemberRepository members;

  setUp(() async {
    dir = Directory.systemTemp.createTempSync('external_runner_');
    await DatabaseService.openAt(dir.path);
    sessions = SessionRepository();
    messages = MessageRepository();
    members = GroupMemberRepository();
  });

  tearDown(() async {
    await DatabaseService.close();
    try {
      if (dir.existsSync()) dir.deleteSync(recursive: true);
    } catch (_) {}
  });

  void obs(String line) {
    // ignore: avoid_print
    print('  [OBS] $line');
  }

  Future<ExternalHarnessRunner> makeRunner({
    required _FakeConnection connection,
    required _FakeHost host,
    AgentCallbacks callbacks = const AgentCallbacks(),
    ProviderConfig? provider,
  }) async {
    final session = await sessions.create(title: '单聊');
    final runner = ExternalHarnessRunner(
      sessionId: session.id,
      handle: session.id,
      agentTypeName: 'general',
      config: const ExternalHarnessConfig(
        model: 'gpt-6.2-sol',
        systemPrompt: '你是助手。',
        thinkingEffort: 'high',
      ),
      provider: provider ??
          const ProviderConfig(
            apiKey: '',
            baseUrl: '',
            kind: 'codex',
            shutdownTimeoutMs: 500,
          ),
      workspace: dir.path,
      sessionRepo: sessions,
      memberRepo: members,
      messageRepo: messages,
      host: host,
      callbacks: callbacks,
    );
    await runner.ensureContext();
    return runner;
  }

  test('completed：普通轮四态之一，写最终行、推进水位与 thread id', () async {
    var turns = 0;
    late _FakeConnection connection;
    Future<Map<String, dynamic>> handler(
        String method, Map<String, dynamic>? params) async {
      switch (method) {
        case 'thread/start':
          return {
            'thread': {'id': 'thr-1'}
          };
        case 'thread/resume':
          return {
            'thread': {'id': params?['threadId']}
          };
        case 'turn/start':
          turns++;
          final turnId = 'turn-$turns';
          scheduleMicrotask(() {
            connection.emit({
              'method': 'turn/started',
              'params': {
                'threadId': 'thr-1',
                'turn': {'id': turnId, 'status': 'inProgress', 'items': []},
              },
            });
            connection.emit({
              'method': 'item/completed',
              'params': {
                'threadId': 'thr-1',
                'turnId': turnId,
                'completedAtMs': 1,
                'item': {
                  'id': 'item-1',
                  'type': 'agentMessage',
                  'text': '完成回复',
                },
              },
            });
            connection.emit({
              'method': 'thread/tokenUsage/updated',
              'params': {
                'threadId': 'thr-1',
                'turnId': turnId,
                'tokenUsage': {
                  'last': {
                    'inputTokens': 10,
                    'outputTokens': 4,
                    'cachedInputTokens': 0,
                    'reasoningOutputTokens': 0,
                    'totalTokens': 14,
                  },
                  'total': {
                    'inputTokens': 10,
                    'outputTokens': 4,
                    'cachedInputTokens': 0,
                    'reasoningOutputTokens': 0,
                    'totalTokens': 14,
                  },
                },
              },
            });
            connection.emit({
              'method': 'turn/completed',
              'params': {
                'threadId': 'thr-1',
                'turn': {'id': turnId, 'status': 'completed', 'items': []},
              },
            });
          });
          return {
            'turn': {'id': turnId, 'status': 'inProgress'}
          };
      }
      return <String, dynamic>{};
    }

    connection = _FakeConnection(handler);
    final host = _FakeHost(connection);
    final finals = <String>[];
    final runner = await makeRunner(
      connection: connection,
      host: host,
      callbacks: AgentCallbacks(
        onAssistantMessage: (message, isFinal) {
          if (isFinal) finals.add(message.content);
        },
      ),
    );
    final result = await runner.send('你好');
    obs('结果=${result.status} finalText=${result.finalText} '
        'metering=${result.metering.toJson()} finals=$finals');
    expect(result.isCompleted, isTrue);
    expect(result.finalText, '完成回复');
    expect(finals, ['完成回复']);
    expect(result.metering.inputTokens, 10);
    expect(result.metering.outputTokens, 4);
    final saved = await sessions.get(runner.sessionId);
    obs('落库 thread=${saved!.externalThreadId} seq=${saved.externalLastSeq}');
    expect(saved.externalThreadId, 'thr-1');
    expect(saved.externalLastSeq, isNotNull);

    await runner.dispose();
    obs('dispose 后 host.disposed=${host.disposed} starts=${host.starts}');
    expect(host.disposed, isTrue);
  });

  test('failed：不写公开行、不推进水位、错误可归因', () async {
    late _FakeConnection connection;
    Future<Map<String, dynamic>> handler(
        String method, Map<String, dynamic>? params) async {
      if (method == 'thread/start') {
        return {
          'thread': {'id': 'thr-f'}
        };
      }
      if (method == 'turn/start') {
        scheduleMicrotask(() {
          connection.emit({
            'method': 'turn/completed',
            'params': {
              'threadId': 'thr-f',
              'turn': {
                'id': 'turn-f',
                'status': 'failed',
                'items': <Object>[],
                'error': {'message': '模型拒绝'},
              },
            },
          });
        });
        return {
          'turn': {'id': 'turn-f', 'status': 'inProgress'}
        };
      }
      return <String, dynamic>{};
    }

    connection = _FakeConnection(handler);
    final host = _FakeHost(connection);
    final runner = await makeRunner(connection: connection, host: host);
    final result = await runner.send('会失败');
    obs('结果=${result.status} error=${result.error}');
    expect(result.isFailed, isTrue);
    expect(result.error, contains('turn-f'));
    expect(result.error, contains('模型拒绝'));
    final rows = await messages.queryBySession(runner.sessionId);
    expect(rows.where((m) => m.role == 'assistant' && m.content.isNotEmpty),
        isEmpty, reason: '失败不许写公开成功行');
    final saved = await sessions.get(runner.sessionId);
    expect(saved!.externalLastSeq, isNull, reason: '失败不推进水位');
    await runner.dispose();
  });

  test('busy + cancelled：在途时第二次 send 返回 busy；cancel 走 interrupt 返回 cancelled', () async {
    late _FakeConnection connection;
    final startedTurns = <String>[];
    Future<Map<String, dynamic>> handler(
        String method, Map<String, dynamic>? params) async {
      switch (method) {
        case 'thread/start':
          return {
            'thread': {'id': 'thr-c'}
          };
        case 'turn/start':
          final turnId = 'turn-${startedTurns.length + 1}';
          startedTurns.add(turnId);
          // 故意不完成：等 turn/interrupt。
          return {
            'turn': {'id': turnId, 'status': 'inProgress'}
          };
        case 'turn/interrupt':
          final turnId = params?['turnId'] as String? ?? 'turn-?';
          scheduleMicrotask(() {
            connection.emit({
              'method': 'turn/completed',
              'params': {
                'threadId': 'thr-c',
                'turn': {'id': turnId, 'status': 'interrupted', 'items': []},
              },
            });
          });
          return <String, dynamic>{};
      }
      return <String, dynamic>{};
    }

    connection = _FakeConnection(handler);
    final host = _FakeHost(connection);
    final runner = await makeRunner(connection: connection, host: host);
    final first = runner.send('长任务');
    // 等 turn 真正开始（turn id 已设置）再发第二次。
    final deadline = DateTime.now().add(const Duration(seconds: 5));
    while (startedTurns.isEmpty && DateTime.now().isBefore(deadline)) {
      await Future<void>.delayed(const Duration(milliseconds: 10));
    }
    expect(startedTurns, hasLength(1));
    final busy = await runner.send('插队');
    obs('busy=${busy.status}');
    expect(busy.isBusy, isTrue);

    runner.cancel();
    final cancelled = await first.timeout(const Duration(seconds: 10));
    obs('取消结果=${cancelled.status}');
    expect(cancelled.isCancelled, isTrue);
    expect(host.killed, isFalse, reason: 'interrupt 成功不该强杀进程');
    await runner.dispose();
  });

  test('接口契约：无 ContextSnapshot、compactionStatus idle、acceptsImages=false、groupRoute 参数校验', () async {
    final connection = _FakeConnection((method, params) async =>
        method == 'thread/start'
            ? {
                'thread': {'id': 'thr-x'}
              }
            : <String, dynamic>{});
    final host = _FakeHost(connection);
    final runner = await makeRunner(connection: connection, host: host);
    obs('contextSnapshot=${runner.contextSnapshot} '
        'compactionStatus=${runner.compactionStatus} '
        'acceptsImages=${runner.acceptsImages} modelName=${runner.modelName}');
    expect(runner.contextSnapshot, isNull);
    expect(runner.compactionStatus, CompactionStatus.idle);
    expect(runner.acceptsImages, isFalse);
    expect(runner.modelName, 'gpt-6.2-sol');
    expect(runner.member, isNull);

    // 2026-12-05 裁定：外部成员可以当群主；groupRoute 不再因「外部成员」拒绝。
    // 只保留与内置一致的参数校验（必须与 reaction 同用）。
    expect(
      () => runner.send('x', groupRoute: true),
      throwsA(isA<ArgumentError>()),
    );
    await runner.dispose();
    expect(host.starts, 0, reason: 'ArgumentError 发生在启动进程之前');
  });

  test('ensureContext / setWorkspace 只记录并校验工作区（不建 sidecar 上下文）', () async {
    final connection = _FakeConnection((method, params) async => {});
    final host = _FakeHost(connection);
    final runner = await makeRunner(connection: connection, host: host);
    Object? error;
    try {
      await runner.ensureContext(defaultWorkspace: '$dir-does-not-exist');
    } catch (e) {
      error = e;
    }
    obs('非法工作区 ⇒ $error');
    expect(error, isA<WorkspaceUnavailableException>());

    await runner.setWorkspace(dir.path);
    expect(runner.isStreaming, isFalse);
    // 未发送任何请求 ⇒ 没有建进程/上下文。
    expect(host.starts, 0);
    await runner.dispose();
  });
}

class _FakeConnection implements AppServerConnection {
  _FakeConnection(this.onRequest);

  final Future<Map<String, dynamic>> Function(
      String method, Map<String, dynamic>? params) onRequest;
  final StreamController<Map<String, dynamic>> _controller =
      StreamController<Map<String, dynamic>>.broadcast();
  final Completer<int> _exit = Completer<int>();
  bool _closed = false;
  int? _exitCode;

  void emit(Map<String, dynamic> notification) {
    if (!_controller.isClosed) _controller.add(notification);
  }

  @override
  Stream<Map<String, dynamic>> get notifications => _controller.stream;

  @override
  Future<Map<String, dynamic>> request(
    String method, {
    Map<String, dynamic>? params,
    Duration? timeout,
  }) =>
      onRequest(method, params);

  @override
  void notify(String method, [Map<String, dynamic>? params]) {}

  @override
  Future<void> closeInput() async {
    if (_closed) return;
    _closed = true;
    _exitCode = 0;
    if (!_exit.isCompleted) _exit.complete(0);
    if (!_controller.isClosed) await _controller.close();
  }

  @override
  Future<int> get exitCode => _exit.future;

  @override
  bool get isClosed => _closed;

  @override
  int? get observedExitCode => _exitCode;

  @override
  void dispose() {}
}

class _FakeHost implements ExternalProcessHost {
  _FakeHost(this.connection);

  final _FakeConnection connection;
  int starts = 0;
  bool disposed = false;
  bool killed = false;

  @override
  int? get pid => 4242;

  @override
  bool get isRunning => !disposed && !connection.isClosed;

  @override
  Future<AppServerConnection> ensureStarted({
    required String workspace,
    List<String> extraArguments = const <String>[],
    Map<String, String>? environment,
  }) async {
    starts++;
    return connection;
  }

  @override
  Future<void> forceKill({String reason = '取消超时'}) async {
    killed = true;
  }

  @override
  Future<void> dispose() async {
    disposed = true;
    await connection.closeInput();
  }
}
