import 'dart:async';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:sqflite_common_ffi/sqflite_ffi.dart';

import 'package:alias_agent/models/app_config.dart';
import 'package:alias_agent/services/agent.dart';
import 'package:alias_agent/services/agent_factory.dart';
import 'package:alias_agent/services/agent_registry.dart';
import 'package:alias_agent/services/agent_session_controller.dart';
import 'package:alias_agent/services/agent_type_registry.dart';
import 'package:alias_agent/services/database_service.dart';
import 'package:alias_agent/services/external/app_server_client.dart';
import 'package:alias_agent/services/external/external_runner.dart';
import 'package:alias_agent/services/external/process_manager.dart';
import 'package:alias_agent/services/group_member_repository.dart';
import 'package:alias_agent/services/message_repository.dart';
import 'package:alias_agent/services/provider_resolver.dart';
import 'package:alias_agent/services/session_repository.dart';
import 'package:alias_agent/services/summary_node_repository.dart';

import '../integration/helpers/fake_sidecar.dart';

/// 单聊切模板（change `add-external-harness-agent` 任务 7.5 / design D8）。
///
/// 切到/切离 Codex provider 的模板 ⇒ 重建实例 + 清空 external_thread_id/last_seq，
/// 下一次从 bootstrap 开始；切到同一模板不重建、不清状态。
void main() {
  sqfliteFfiInit();
  databaseFactory = databaseFactoryFfi;

  late Directory dir;
  late SessionRepository sessions;
  late MessageRepository messages;
  late AgentFactory factory;
  late AgentSessionController controller;
  late _FakeConnection connection;
  late _FakeHost host;

  setUp(() async {
    dir = Directory.systemTemp.createTempSync('template_switch_');
    await DatabaseService.openAt(dir.path);
    sessions = SessionRepository();
    messages = MessageRepository();
    final config = AppConfig.fromJson({
      'version': 1,
      'providers': {
        'codex-local': {
          'kind': 'codex',
          'command': r'C:\tools\codex.exe',
        },
        'http-one': {
          'api_key': 'sk-x',
          'base_url': 'https://api.example.test',
        },
      },
      'agent_types': {
        'external': {
          'provider': 'codex-local',
          'model': 'gpt-6.2-sol',
          'system_prompt': '你是 Codex。',
        },
        'http-template': {
          'provider': 'http-one',
          'model': 'claude-x',
          'system_prompt': '你是 HTTP。',
          'tools': <String>[],
          'max_context_tokens': 200000,
        },
      },
    });
    final templates = AgentTypeRegistry();
    for (final template in config.agentTypes.values) {
      templates.register(template);
    }
    connection = _FakeConnection((method, params) async {
      switch (method) {
        case 'thread/start':
          return {
            'thread': {'id': 'thr-new'}
          };
        case 'turn/start':
          final turnId = 'turn-${DateTime.now().microsecondsSinceEpoch}';
          scheduleMicrotask(() {
            connection.emit({
              'method': 'turn/completed',
              'params': {
                'threadId': 'thr-new',
                'turn': {'id': turnId, 'status': 'completed', 'items': []},
              },
            });
          });
          return {
            'turn': {'id': turnId, 'status': 'inProgress'}
          };
      }
      return <String, dynamic>{};
    });
    host = _FakeHost(connection);
    factory = AgentFactory(
      templates: templates,
      providerResolver: () => ProviderResolver(config),
      config: config,
      sidecar: FakeSidecar(),
      sessionRepo: sessions,
      messageRepo: messages,
      summaryNodeRepo: SummaryNodeRepository(),
      registry: AgentRegistry(),
      memberRepo: GroupMemberRepository(),
      externalHostFactory: (label, provider) => host,
      backgroundFoldEnabled: false,
      summaryStoreOpen: () => false,
    );
    controller = AgentSessionController(factory: factory, sessionRepo: sessions);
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

  test('切离 Codex：清空 external 状态；切回再切离时从新 thread/bootstrap 开始', () async {
    final session = await sessions.create(
      title: '单聊',
      agentType: 'external',
      workspace: dir.path,
    );
    final external = await factory.ensure(session);
    obs('初始实例=${external.runtimeType}');
    expect(external, isA<ExternalHarnessRunner>());
    await sessions.updateExternalState(session.id,
        threadId: 'thr-old', lastSeq: 9);

    final switched = await controller.switchTemplate(
      (await sessions.get(session.id))!,
      'http-template',
      callbacks: const AgentCallbacks(),
    );
    obs('切离后实例=${switched.runtimeType}');
    expect(switched, isA<Agent>());
    var row = await sessions.get(session.id);
    obs('切离后 external thread=${row!.externalThreadId} seq=${row.externalLastSeq}');
    expect(row.externalThreadId, isNull,
        reason: '切离 Codex provider 必须清空旧 thread（不再被引用）');
    expect(row.externalLastSeq, isNull);

    // 切回外部模板：实例重建、状态仍为空 ⇒ 下一次 send 走 thread/start + bootstrap。
    final back = await controller.switchTemplate(
      (await sessions.get(session.id))!,
      'external',
      callbacks: const AgentCallbacks(),
    );
    obs('切回后实例=${back.runtimeType}');
    expect(back, isA<ExternalHarnessRunner>());
    row = await sessions.get(session.id);
    expect(row!.externalThreadId, isNull);
    final result = await back.send('你好');
    obs('切回后 send=${result.status} 新 thread=${(await sessions.get(session.id))!.externalThreadId}');
    expect(result.isCompleted, isTrue);
    expect((await sessions.get(session.id))!.externalThreadId, 'thr-new',
        reason: '下一次从新 thread（bootstrap）开始，不复用 thr-old');
  });

  test('切到同一模板：不重建、不清 external 状态', () async {
    final session = await sessions.create(
      title: '单聊',
      agentType: 'external',
      workspace: dir.path,
    );
    final external = await factory.ensure(session);
    await sessions.updateExternalState(session.id,
        threadId: 'thr-keep', lastSeq: 42);
    final again = await controller.switchTemplate(
      (await sessions.get(session.id))!,
      'external',
      callbacks: const AgentCallbacks(),
    );
    obs('同名切换 same=${identical(again, external)}');
    expect(identical(again, external), isTrue, reason: '同一模板不重建实例');
    final row = await sessions.get(session.id);
    expect(row!.externalThreadId, 'thr-keep');
    expect(row.externalLastSeq, 42);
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
  bool disposed = false;

  @override
  int? get pid => 4242;

  @override
  bool get isRunning => !disposed && !connection.isClosed;

  @override
  Future<AppServerConnection> ensureStarted({
    required String workspace,
    List<String> extraArguments = const <String>[],
    Map<String, String>? environment,
  }) async =>
      connection;

  @override
  Future<void> forceKill({String reason = '取消超时'}) async {}

  @override
  Future<void> dispose() async {
    disposed = true;
    await connection.closeInput();
  }
}
