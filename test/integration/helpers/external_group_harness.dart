// 外部成员群聊测试的共享夹具（change `add-external-harness-agent` 任务 8.x）。
//
// 真无头核心 + 真 WS + 真 SQLite + 假 sidecar + 假 App Server 子进程；每个成员一个
// 独立进程/上下文。测试只通过公开 RPC / 仓储操作，不伪造内部状态。
import 'dart:convert';
import 'dart:io';

import 'package:path/path.dart' as p;
import 'package:sqflite_common_ffi/sqflite_ffi.dart';

import 'package:alias_agent/core/headless_core.dart';
import 'package:alias_agent/models/app_config.dart';
import 'package:alias_agent/models/message.dart';
import 'package:alias_agent/services/config_service.dart';
import 'package:alias_agent/services/database_service.dart';
import 'package:alias_agent/services/message_repository.dart';
import 'package:alias_agent/services/session_repository.dart';

import 'fake_sidecar.dart';
import 'group_core_harness.dart';

class ExternalGroupHarness {
  ExternalGroupHarness._({
    required this.root,
    required this.core,
    required this.ws,
    required this.sidecar,
    required this.appServerLog,
  });

  final Directory root;
  HeadlessCore core;
  WsRpcClient ws;
  final FakeSidecar sidecar;

  /// 假 App Server 的请求日志（每个外部进程都写这里）。
  final File appServerLog;

  static Future<ExternalGroupHarness> start({
    String reactScript = 'valid',
    List<String> extraEnv = const <String>[],
    String? pidFile,
    bool parallel = false,
    List<String> externalTools = const <String>[],
    bool browserTools = false,
    bool monitorHealth = false,
  }) async {
    final root = Directory.systemTemp.createTempSync('external_group_');
    final fixture = p.join(Directory.current.path, 'test', 'integration',
        'fixtures', 'fake_codex_app_server.dart');
    final log = File(p.join(root.path, 'codex-requests.jsonl'));
    final wrapper = File(p.join(root.path, 'codex.cmd'));
    wrapper.writeAsStringSync(
      '@echo off\r\n'
      'set FAKE_CODEX_LOG=${log.path}\r\n'
      'set FAKE_CODEX_REACT_SCRIPT=$reactScript\r\n'
      '${pidFile == null ? '' : 'set FAKE_CODEX_PID_FILE=$pidFile\r\n'}'
      '${extraEnv.join('\r\n')}\r\n'
      'dart "$fixture" %*\r\n',
    );
    final configPath = p.join(root.path, 'config.json');
    final config = AppConfig.fromJson({
      'version': 1,
      if (monitorHealth)
        'core': {'health': {'heartbeat_interval_ms': 1000, 'vm_service': false}},
      'providers': {
        'http-one': {'api_key': 'sk-x', 'base_url': 'http://127.0.0.1:1'},
        'codex-local': {
          'kind': 'codex',
          'command': wrapper.path,
          'startup_timeout_ms': 30000,
          'shutdown_timeout_ms': 1000,
        },
      },
      'agent_types': {
        'builtin': {
          'provider': 'http-one',
          'model': 'claude-x',
          'system_prompt': '你是内置成员。',
          'tools': <String>[],
          'max_context_tokens': 200000,
        },
        'external': {
          'provider': 'codex-local',
          'model': 'gpt-6.2-sol',
          'system_prompt': '你是外部成员。',
          'tools': externalTools,
        },
      },
    });
    ConfigService.save(config, configPath: configPath);
    Directory(p.join(root.path, 'db')).createSync(recursive: true);
    sqfliteFfiInit();
    databaseFactory = databaseFactoryFfi;
    final sidecar = FakeSidecar();
    if (browserTools) {
      sidecar.stubBrowserAvailable('{"ok":true,"available":true,"engine":"fake"}');
    }
    final core = await buildHeadlessCore(
      config: config,
      sidecar: sidecar,
      openDatabase: () => DatabaseService.openAt(p.join(root.path, 'db')),
      configPath: configPath,
      attachmentsDir: p.join(root.path, 'attachments'),
    );
    await core.start(webRoot: p.join(root.path, 'no-web'),
        healthRoot: monitorHealth ? root.path : null);
    final ws = await WsRpcClient.connect(core.websocketUrl);
    return ExternalGroupHarness._(
      root: root,
      core: core,
      ws: ws,
      sidecar: sidecar,
      appServerLog: log,
    );
  }

  Future<String> createGroup({
    String title = '组',
    bool reactionsEnabled = false,
    int? maxRounds,
    bool parallelEnabled = false,
  }) async {
    final response = await ws.request('group.create', {
      'title': title,
      'reactionsEnabled': reactionsEnabled,
      'maxRounds': ?maxRounds,
      'parallelEnabled': parallelEnabled,
    });
    final result = response['result'] as Map;
    return ((result['group'] as Map)['id']) as String;
  }

  Future<String> addMember(
    String groupId,
    String name, {
    String templateName = 'builtin',
  }) async {
    final response = await ws.request('group.member.add', {
      'groupId': groupId,
      'name': name,
      'templateName': templateName,
    });
    final result = response['result'] as Map;
    return ((result['member'] as Map)['id']) as String;
  }

  Future<Message> insertMessage({
    required String sessionId,
    required String content,
    String role = 'user',
    String? author,
    String visibility = Message.visibilityPublic,
  }) =>
      MessageRepository().insert(
        sessionId: sessionId,
        role: role,
        content: content,
        author: author,
        visibility: visibility,
      );

  Future<void> setExternalState(
    String memberId, {
    required String? threadId,
    required int? lastSeq,
  }) async {
    await core.groups.memberRepo.updateExternalState(
      memberId,
      threadId: threadId,
      lastSeq: lastSeq,
    );
  }

  Future<void> setSessionExternalState(
    String sessionId, {
    required String? threadId,
    required int? lastSeq,
  }) async {
    await SessionRepository().updateExternalState(
      sessionId,
      threadId: threadId,
      lastSeq: lastSeq,
    );
  }

  Future<Map<String, dynamic>> waitForChain(String groupId) async {
    await core.groups.waitForChain(groupId).timeout(kTestChainTimeout);
    final response = await ws.request('group.chain', {'groupId': groupId});
    final error = response['error'];
    if (error != null) throw StateError('group.chain 失败：$error');
    return Map<String, dynamic>.from(response['result'] as Map);
  }

  List<Map<String, dynamic>> appServerRequests() {
    if (!appServerLog.existsSync()) return const [];
    return [
      for (final line in appServerLog.readAsLinesSync())
        if (line.trim().isNotEmpty)
          jsonDecode(line) as Map<String, dynamic>,
    ];
  }

  /// 实际发给 App Server 的 turn 输入（按顺序）。
  List<String> turnInputs() => [
        for (final entry in appServerRequests())
          if (entry['direction'] == 'in' &&
              (entry['payload'] as Map)['method'] == 'turn/start')
            (((entry['payload'] as Map)['params'] as Map)['input'] as List)
                .map((item) => (item as Map)['text'] as String)
                .join('\n'),
      ];

  List<Map<String, dynamic>> mcpCalls() => [
        for (final entry in appServerRequests())
          if (entry['direction'] == 'mcp') entry,
      ];

  /// 假 App Server 记录的 `tools/list` 响应（任务 14.1/14.3）。
  List<Map<String, dynamic>> mcpToolLists() => [
        for (final entry in appServerRequests())
          if (entry['direction'] == 'mcp-list') entry,
      ];

  Future<bool> isProcessAlive(int pid) async {
    final result = await Process.run('powershell.exe', [
      '-NoProfile',
      '-NonInteractive',
      '-Command',
      '(Get-Process -Id $pid -ErrorAction SilentlyContinue) -ne \$null',
    ]);
    return '${result.stdout}'.trim().toLowerCase() == 'true';
  }

  /// 等假 App Server 写 pid 文件，返回它的 pid。
  Future<int> waitForPidFile(String path,
      {Duration timeout = const Duration(seconds: 20)}) async {
    final file = File(path);
    final deadline = DateTime.now().add(timeout);
    while (DateTime.now().isBefore(deadline)) {
      if (file.existsSync()) {
        final pid = int.tryParse(file.readAsStringSync().trim());
        if (pid != null && pid > 0) return pid;
      }
      await Future<void>.delayed(const Duration(milliseconds: 50));
    }
    throw StateError('等待假 App Server pid 文件超时：$path');
  }

  /// 等进程消失（回收断言；超时即失败）。
  Future<void> waitUntilProcessDead(int pid,
      {Duration timeout = const Duration(seconds: 15)}) async {
    final deadline = DateTime.now().add(timeout);
    while (DateTime.now().isBefore(deadline)) {
      if (!await isProcessAlive(pid)) return;
      await Future<void>.delayed(const Duration(milliseconds: 100));
    }
    throw StateError('进程 $pid 在 $timeout 内仍存活（疑似孤儿）');
  }

  Future<void> restartCore() async {
    await ws.close();
    await core.stop();
    final configPath = p.join(root.path, 'config.json');
    core = await buildHeadlessCore(
      config: AppConfig.fromJson(
        jsonDecode(File(configPath).readAsStringSync()) as Map<String, dynamic>,
      ),
      sidecar: sidecar,
      openDatabase: () => DatabaseService.openAt(p.join(root.path, 'db')),
      configPath: configPath,
      attachmentsDir: p.join(root.path, 'attachments'),
    );
    await core.start(webRoot: p.join(root.path, 'no-web'));
    ws = await WsRpcClient.connect(core.websocketUrl);
  }

  Future<void> stop() async {
    for (final groupId in List<String>.from(core.groups.runningGroupIds)) {
      try {
        await core.groups.waitForChain(groupId).timeout(kTestChainTimeout);
      } catch (_) {}
    }
    try {
      await ws.close();
    } catch (_) {}
    try {
      await core.stop();
    } catch (_) {}
    try {
      DatabaseService.reset();
    } catch (_) {}
    try {
      if (root.existsSync()) root.deleteSync(recursive: true);
    } catch (_) {}
  }
}
