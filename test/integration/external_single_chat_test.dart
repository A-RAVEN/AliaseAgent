import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:path/path.dart' as p;
import 'package:sqflite_common_ffi/sqflite_ffi.dart';

import 'package:alias_agent/core/headless_core.dart';
import 'package:alias_agent/models/app_config.dart';
import 'package:alias_agent/services/config_service.dart';
import 'package:alias_agent/services/database_service.dart';

import 'helpers/fake_sidecar.dart';

/// 单聊外部会话打通（change `add-external-harness-agent` 任务 7.4 / design D10）。
///
/// 真实无头核心 + 真实 WS RPC + 假 App Server 子进程：成功 / 失败（turn.failed 事件）/
/// 取消 / busy 四态都走 `agent.send` / `agent.cancel`。
void main() {
  late _Harness harness;

  tearDown(() async {
    await harness.stop();
  });

  for (final (split, commentaryOnly) in [(false, false), (true, false), (false, true)]) {
    test(
      'Codex display order (split=$split, commentaryOnly=$commentaryOnly)',
      () async {
        harness = await _Harness.start(
          envLines: [
            'set FAKE_CODEX_ORDERED_TURN=1',
            if (split) 'set FAKE_CODEX_SPLIT_ITEM=1',
          if (commentaryOnly) 'set FAKE_CODEX_COMMENTARY_ONLY=1',
          ],
        );
        final session = await harness.createExternalSession();
        final sent = await harness.ws.request('agent.send', {
          'sessionId': session['id'],
          'text': 'Run two commands',
        });
        final finalText = commentaryOnly ? '' : (split ? 'AB' : 'B');
        expect((sent['result'] as Map)['finalText'], finalText);

        List<Object?> ordered(Iterable<Map> parts) {
          final byOrder = <int, Map>{};
          for (final part in parts) {
            byOrder[part['order'] as int] = part;
          }
          return [
            for (final order in byOrder.keys.toList()..sort())
              byOrder[order]!['text'] ?? byOrder[order]!['toolId'],
          ];
        }

        final live = [
          for (final event in harness.ws.events)
            if ((event['data'] as Map?)?['displayPart'] case final Map part)
              part,
        ];
        final queried =
            (await harness.ws.request('message.query', {
                  'sessionId': session['id'],
                  'pageSize': 50,
                }))['result']
                as Map;
        final messages = (queried['messages'] as List).cast<Map>();
        final saved = [
          for (final message in messages)
            if (message['displayParts'] case final List parts)
              ...parts.cast<Map>(),
        ];
        harness.obs('live parts=$live saved parts=$saved');
        expect(live.take(4).map((part) => part['text'] ?? part['toolId']), [
          'A',
          't1',
          't2',
          'B',
        ]);
        expect(ordered(live), ['A', 't1', 't2', 'B']);
        expect(ordered(saved), ['A', 't1', 't2', 'B']);
        expect(
          harness.ws.eventTypes.where((type) => type == 'tool.result'),
          hasLength(2),
        );
        final published = harness.ws.events.where((event) =>
            event['type'] == 'assistant.message' &&
            (event['data'] as Map)['isFinal'] == true);
        expect(published, hasLength(commentaryOnly ? 0 : 1));
        if (commentaryOnly) {
          expect(messages.where((row) =>
              row['role'] == 'assistant' && row['content'] != ''), isEmpty);
        } else {
          expect(messages.where((row) => row['content'] == finalText), hasLength(1));
        }
      },
    );
  }

  test('成功：agent.send 走外部 runner，写用户 + 助手行并返回 completed', () async {
    harness = await _Harness.start(envLines: [
      'set FAKE_CODEX_TURN_TEXT=external reply',
    ]);
    final session = await harness.createExternalSession();
    final response = await harness.ws.request('agent.send', {
      'sessionId': session['id'],
      'text': '你好，外部 Codex',
    });
    final result = response['result'] as Map;
    harness.obs('agent.send result=$result');
    expect(result['status'], 'completed');
    expect(result['finalText'], 'external reply');

    final messages =
        (await harness.ws.request('message.query', {
      'sessionId': session['id'],
      'pageSize': 50,
    }))['result'] as Map;
    final list = messages['messages'] as List;
    harness.obs('历史行=${list.map((m) => '${(m as Map)['role']}:${m['content']}').toList()}');
    expect(list, hasLength(2));
    expect((list[0] as Map)['role'], 'user');
    expect((list[1] as Map)['role'], 'assistant');
    expect((list[1] as Map)['content'], 'external reply');

    // 13.5：用户消息落库后必须发 `user.message` 事件（内置 agent.dart 同款）——
    // 不发的话单聊界面看不到自己刚发的消息，要刷新才出现（真实 GUI 验收抓到）。
    final userEvents = harness.ws.events
        .where((e) => e['type'] == 'user.message')
        .toList();
    harness.obs('user.message 事件=${userEvents.map((e) => e['data']).toList()}');
    expect(userEvents, hasLength(1),
        reason: '外部单聊落库用户消息后必须发 user.message 事件（13.5）');
    expect((userEvents.single['data'] as Map)['content'], '你好，外部 Codex');
  });

  test('失败：agent.send 返回 failed，并发 turn.failed 事件，无公开成功行', () async {
    harness = await _Harness.start(envLines: ['set FAKE_CODEX_FAIL_TURN=1']);
    final session = await harness.createExternalSession();
    final response = await harness.ws.request('agent.send', {
      'sessionId': session['id'],
      'text': '会失败',
    });
    final result = response['result'] as Map;
    harness.obs('agent.send result=$result events=${harness.ws.eventTypes}');
    expect(result['status'], 'failed');
    expect('${result['error']}', contains('turn'));
    expect(harness.ws.eventTypes, contains('turn.failed'));
    final messages =
        (await harness.ws.request('message.query', {
      'sessionId': session['id'],
      'pageSize': 50,
    }))['result'] as Map;
    final assistant = (messages['messages'] as List)
        .cast<Map>()
        .where((m) => m['role'] == 'assistant' && (m['content'] as String).isNotEmpty)
        .toList();
    expect(assistant, isEmpty, reason: '失败不写公开成功行');
  });

  test('busy + 取消：在途时第二次 send 返回 busy；cancel 走 interrupt 返回 cancelled', () async {
    harness = await _Harness.start(envLines: [
      'set FAKE_CODEX_TURN_HANG=1',
      'set FAKE_CODEX_LATE_AFTER_INTERRUPT=1',
    ]);
    final session = await harness.createExternalSession();
    final sessionId = session['id'] as String;
    final first = harness.ws.request('agent.send', {
      'sessionId': sessionId,
      'text': '长任务',
    });
    // 等 turn 真正起来（runner 拿到 turn id）再发第二次与取消。
    await Future<void>.delayed(const Duration(milliseconds: 1200));
    final second = await harness.ws.request('agent.send', {
      'sessionId': sessionId,
      'text': '插队',
    });
    final busy = second['result'] as Map;
    harness.obs('第二次 send status=${busy['status']}');
    expect(busy['status'], 'busy');

    Map<String, dynamic>? cancelled;
    final deadline = DateTime.now().add(const Duration(seconds: 15));
    while (DateTime.now().isBefore(deadline)) {
      final cancel = await harness.ws.request('agent.cancel', {
        'sessionId': sessionId,
      });
      harness.obs('agent.cancel=${cancel['result']}');
      if ((cancel['result'] as Map)['cancelled'] == true) {
        cancelled = Map<String, dynamic>.from(cancel['result'] as Map);
        break;
      }
      await Future<void>.delayed(const Duration(milliseconds: 200));
    }
    expect(cancelled, isNotNull, reason: '取消必须找到在途实例');
    final firstResult = (await first)['result'] as Map;
    harness.obs('第一次 send 最终=${firstResult['status']}');
    expect(firstResult['status'], 'cancelled');

    final afterCancel = (await harness.ws.request('message.query', {
      'sessionId': sessionId,
      'pageSize': 50,
    }))['result'] as Map;
    final rows = (afterCancel['messages'] as List).cast<Map>();
    expect(rows.map((row) => row['role']), ['user']);
    expect(harness.ws.eventTypes, isNot(contains('tool.result')));
    expect(harness.ws.eventTypes, isNot(contains('assistant.chunk')));
  });

  group('harness 自检', () {
    test('配置里的 provider command 指向假 App Server（不是真实 codex）', () async {
      harness = await _Harness.start(envLines: []);
      final saved = ConfigService.load(configPath: harness.configPath).config!;
      harness.obs('codex command=${saved.providers['codex-local']!.command}');
      expect(saved.providers['codex-local']!.command, contains('fake-codex'));
    });
  });

  test('单聊注入桥：只暴露应用工具（无交卷工具），经桥调勾选工具成功（任务 14.3）',
      () async {
    harness = await _Harness.start(
      envLines: const [
        'set FAKE_CODEX_LIST_TOOLS=1',
        'set FAKE_CODEX_APP_TOOL_SCRIPT=read_file={"path":"note.txt"}',
      ],
      externalTools: const ['read_file'],
    );
    harness.sidecar.stubReadFile(jsonEncode({
      'ok': true,
      'content': '单聊文件内容',
      'path': 'note.txt',
    }));
    final session = await harness.createExternalSession();
    final response = await harness.ws.request('agent.send', {
      'sessionId': session['id'],
      'text': '读一下 note.txt',
    });
    harness.obs('agent.send=${response['result']}');
    expect((response['result'] as Map)['status'], 'completed');

    // ① 单聊进程真的注入了桥（否则假 App Server 根本发不出 MCP 请求）。
    final lists = harness.mcpToolLists();
    harness.obs('tools/list 次数=${lists.length}');
    expect(lists, isNotEmpty, reason: '单聊进程必须注入 MCP 桥（任务 14.3）');
    final tools = ((lists.first['response'] as Map)['result'] as Map)['tools']
        as List;
    final names = [for (final tool in tools) (tool as Map)['name']];
    harness.obs('单聊 tools/list=$names');
    expect(names, contains('read_file'));
    expect(names, isNot(contains('group_react')),
        reason: '单聊没有交卷语义，不得暴露 group_react');
    expect(names, isNot(contains('group_route')));

    // ② tools/call 经桥转发 sidecar（同一执行入口），结果文本透传。
    final reads = harness.sidecar.callsOf('read_file');
    harness.obs('sidecar read_file=${reads.map((c) => c.requestJson).toList()}');
    expect(reads, hasLength(1));
    expect(reads.single.requestJson, contains('note.txt'));
    final call = harness.mcpCalls().firstWhere((c) => c['tool'] == 'read_file');
    final result = (call['response'] as Map)['result'] as Map;
    harness.obs('read_file 结果=${jsonEncode(result)}');
    expect(result['isError'], isFalse);
    expect((result['content'] as List).single['text'], '单聊文件内容');
  });
}

class _Harness {
  _Harness._({
    required this.core,
    required this.ws,
    required this.dir,
    required this.configPath,
    required this.sidecar,
    required this.requestLog,
  });

  final HeadlessCore core;
  final _WsClient ws;
  final Directory dir;
  final String configPath;
  final FakeSidecar sidecar;
  final File requestLog;

  static Future<_Harness> start({
    required List<String> envLines,
    List<String> externalTools = const <String>[],
  }) async {
    final dir = Directory.systemTemp.createTempSync('external_single_');
    final fixture = p.join(Directory.current.path, 'test', 'integration',
        'fixtures', 'fake_codex_app_server.dart');
    final requestLog = File(p.join(dir.path, 'codex-requests.jsonl'));
    final wrapper = File(p.join(dir.path, 'fake-codex.cmd'));
    wrapper.writeAsStringSync(
      '@echo off\r\n'
      'set FAKE_CODEX_LOG=${requestLog.path}\r\n'
      '${envLines.join('\r\n')}\r\n'
      'dart "$fixture" %*\r\n',
    );
    final configPath = p.join(dir.path, 'config.json');
    final config = AppConfig.fromJson({
      'version': 1,
      'providers': {
        'codex-local': {
          'kind': 'codex',
          'command': wrapper.path,
          'startup_timeout_ms': 20000,
          'shutdown_timeout_ms': 600,
        },
      },
      'agent_types': {
        'external': {
          'provider': 'codex-local',
          'model': 'gpt-6.2-sol',
          'system_prompt': '你是外部 Codex 助手。',
          'tools': externalTools,
        },
      },
    });
    ConfigService.save(config, configPath: configPath);
    final dbDir = Directory(p.join(dir.path, 'db'))..createSync();
    final attachments = p.join(dir.path, 'attachments');
    sqfliteFfiInit();
    databaseFactory = databaseFactoryFfi;
    final sidecar = FakeSidecar();
    final core = await buildHeadlessCore(
      config: config,
      sidecar: sidecar,
      openDatabase: () => DatabaseService.openAt(dbDir.path),
      configPath: configPath,
      attachmentsDir: attachments,
    );
    await core.start(webRoot: p.join(dir.path, 'no-such-web-root'));
    final ws = await _WsClient.connect(core.websocketUrl);
    return _Harness._(
      core: core,
      ws: ws,
      dir: dir,
      configPath: configPath,
      sidecar: sidecar,
      requestLog: requestLog,
    );
  }

  List<Map<String, dynamic>> _logEntries() {
    if (!requestLog.existsSync()) return const [];
    return [
      for (final line in requestLog.readAsLinesSync())
        if (line.trim().isNotEmpty)
          jsonDecode(line) as Map<String, dynamic>,
    ];
  }

  List<Map<String, dynamic>> mcpCalls() => [
        for (final entry in _logEntries())
          if (entry['direction'] == 'mcp') entry,
      ];

  List<Map<String, dynamic>> mcpToolLists() => [
        for (final entry in _logEntries())
          if (entry['direction'] == 'mcp-list') entry,
      ];

  Future<Map<String, dynamic>> createExternalSession() async {
    final response =
        await ws.request('session.create', {'agentType': 'external'});
    final result = response['result'] as Map;
    return Map<String, dynamic>.from(result['session'] as Map);
  }

  void obs(String line) {
    // ignore: avoid_print
    print('  [OBS] $line');
  }

  Future<void> stop() async {
    await ws.close();
    await core.stop();
    try {
      DatabaseService.reset();
    } catch (_) {}
    try {
      if (dir.existsSync()) dir.deleteSync(recursive: true);
    } catch (_) {}
  }
}

class _WsClient {
  _WsClient._(this._socket) {
    _subscription = _socket.listen(_onData, onError: (Object error) {
      for (final completer in _pending.values) {
        completer.completeError(error);
      }
      _pending.clear();
    });
  }

  final WebSocket _socket;
  late final StreamSubscription<dynamic> _subscription;
  final Map<int, Completer<Map<String, dynamic>>> _pending = {};
  final List<Map<String, dynamic>> events = [];
  int _nextId = 1;

  List<String> get eventTypes => [for (final e in events) '${e['type']}'];

  static Future<_WsClient> connect(Uri uri) async {
    final socket = await WebSocket.connect(uri.toString());
    return _WsClient._(socket);
  }

  void _onData(dynamic data) {
    final decoded = jsonDecode(data as String) as Map<String, dynamic>;
    final id = decoded['id'];
    if (id is int && !decoded.containsKey('method')) {
      final completer = _pending.remove(id);
      if (completer != null) completer.complete(decoded);
      return;
    }
    if (decoded['method'] == 'agent.event') {
      events.add(Map<String, dynamic>.from(decoded['params'] as Map));
    }
  }

  Future<Map<String, dynamic>> request(
    String method, [
    Map<String, dynamic> params = const {},
  ]) {
    final id = _nextId++;
    final completer = Completer<Map<String, dynamic>>();
    _pending[id] = completer;
    _socket.add(jsonEncode({
      'jsonrpc': '2.0',
      'id': id,
      'method': method,
      'params': params,
    }));
    return completer.future.timeout(const Duration(seconds: 30));
  }

  Future<void> close() async {
    await _subscription.cancel();
    await _socket.close();
  }
}
