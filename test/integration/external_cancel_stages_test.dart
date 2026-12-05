import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:path/path.dart' as p;
import 'package:sqflite_common_ffi/sqflite_ffi.dart';

import 'package:alias_agent/models/message.dart';
import 'package:alias_agent/models/provider_config.dart';
import 'package:alias_agent/models/session.dart';
import 'package:alias_agent/models/tool_call_activity.dart';
import 'package:alias_agent/services/agent.dart';
import 'package:alias_agent/services/database_service.dart';
import 'package:alias_agent/services/external/external_runner.dart';
import 'package:alias_agent/services/external/process_manager.dart';
import 'package:alias_agent/services/group_member_repository.dart';
import 'package:alias_agent/services/message_repository.dart';
import 'package:alias_agent/services/session_repository.dart';

/// 外部单聊的取消收尾（change `improve-chat-tool-experience` 任务 1.1）。
///
/// 用可控制的假 App Server 覆盖：进程启动（initialize 在途）、建 thread 在途、
/// `turn/start` 在途、工具执行中、turn 已开始后进程断开，以及旧轮迟到的
/// `turn/completed` 不能结束新一轮。每个用例都核对整轮 Future 真结束、
/// `isStreaming` 回落、同一实例能再发下一条。
///
/// 时间预算：取消完成仍用独立的 20s 上限（`first.timeout(...)`，不放宽）；
/// 整套用例给 120s 框架预算，避免 tearDown 在 30s 默认预算下被中途丢弃
/// （被丢弃的 tearDown 晚到的 `DatabaseService.close()` 会关掉下一用例的库，
/// 表现为 foreign key failed）。
const _testTimeout = Timeout(Duration(seconds: 120));

/// 等假 App Server 到达某个阶段的上限：≥ provider 的 `startup_timeout_ms`（20s）
/// + 余量。慢机器上单次 Dart 冷启动可能接近启动超时，比它更短的等待会误判。
const _stageBudget = Duration(seconds: 30);

void main() {
  sqfliteFfiInit();
  databaseFactory = databaseFactoryFfi;

  late _Harness harness;

  tearDown(() async {
    await harness.stop();
  });

  test('进程启动阶段取消：整轮 cancelled，同一实例下一条能发', () async {
    harness = await _Harness.start(env: {
      'FAKE_CODEX_DELAY_METHOD': 'initialize',
      // 3s 的在途窗口：慢机器上轮询/调度被拖延时仍能把取消落在目标阶段。
      'FAKE_CODEX_DELAY_MS': '3000',
    });
    harness.obs('第 1 条：initialize 在途时取消');

    final first = harness.runner.send('第一条');
    await harness.waitForRequest('initialize');
    final oldPid = harness.manager.pid;
    harness.runner.cancel();
    final opened = DateTime.now();
    final result = await first.timeout(const Duration(seconds: 20));
    final elapsed = DateTime.now().difference(opened);

    harness.obs('第 1 条终态=${result.status} 取消后耗时=${elapsed.inMilliseconds}ms '
        'isStreaming=${harness.runner.isStreaming} streaming=${harness.streaming} '
        '进程存活=${harness.manager.isRunning} 旧 pid=$oldPid');
    expect(result.status, AgentRunStatus.cancelled);
    expect(harness.runner.isStreaming, isFalse, reason: '整轮 Future 必须结束并退出流式态');
    expect(harness.streaming.first, isTrue);
    expect(harness.streaming.last, isFalse);
    expect(elapsed.inMilliseconds, lessThan(15000),
        reason: '取消后不能一直等启动超时');
    expect(harness.manager.isRunning, isFalse,
        reason: '取消后本轮启动的进程必须已回收（不许留给下一轮）');

    final second = await harness.send('第二条');
    harness.obs('第 2 条终态=${second.status} finalText=${second.finalText} '
        '新 pid=${harness.manager.pid}');
    expect(second.status, AgentRunStatus.completed);
    expect(second.finalText, 'fake assistant reply');
    expect(harness.manager.pid, isNotNull);
    expect(harness.manager.pid, isNot(oldPid),
        reason: '迟到 spawn 的旧进程不能被下一轮复用');
  }, timeout: _testTimeout);

  test('建 thread 在途取消：整轮 cancelled，同一实例下一条能发', () async {
    harness = await _Harness.start(env: {
      'FAKE_CODEX_DELAY_METHOD': 'thread/start',
      'FAKE_CODEX_DELAY_MS': '3000',
    });
    harness.obs('thread/start 在途时取消');

    final first = harness.runner.send('第一条');
    await harness.waitForRequest('thread/start');
    final oldPid = harness.manager.pid;
    harness.runner.cancel();
    final result = await first.timeout(const Duration(seconds: 20));
    harness.obs('第 1 条终态=${result.status} isStreaming=${harness.runner.isStreaming} '
        '进程存活=${harness.manager.isRunning} 旧 pid=$oldPid');

    expect(result.status, AgentRunStatus.cancelled);
    expect(harness.runner.isStreaming, isFalse);
    expect(await harness.assistantRows(), isEmpty, reason: '取消不写公开成功行');
    expect(harness.manager.isRunning, isFalse, reason: '建 thread 阶段取消也要回收进程');

    final second = await harness.send('第二条');
    harness.obs('第 2 条终态=${second.status} finalText=${second.finalText} '
        '新 pid=${harness.manager.pid}');
    expect(second.status, AgentRunStatus.completed);
    expect(second.finalText, 'fake assistant reply');
    expect(harness.manager.pid, isNot(oldPid), reason: '被回收的进程不许被下一轮复用');
  }, timeout: _testTimeout);

  test('turn/start 在途取消：整轮 cancelled 且进程被回收', () async {
    harness = await _Harness.start(env: {
      'FAKE_CODEX_DELAY_METHOD': 'turn/start',
      'FAKE_CODEX_DELAY_MS': '3000',
    });
    harness.obs('turn/start 在途时取消（此时还没有 turn id）');

    final first = harness.runner.send('第一条');
    await harness.waitForRequest('turn/start');
    final oldPid = harness.manager.pid;
    harness.runner.cancel();
    final result = await first.timeout(const Duration(seconds: 20));
    harness.obs('第 1 条终态=${result.status} 旧 pid=$oldPid '
        '进程存活=${harness.manager.isRunning} isStreaming=${harness.runner.isStreaming}');

    expect(result.status, AgentRunStatus.cancelled);
    expect(harness.runner.isStreaming, isFalse);
    expect(harness.manager.isRunning, isFalse, reason: '无 turn id 时按进程收尾策略回收');

    final second = await harness.send('第二条');
    harness.obs('第 2 条终态=${second.status} 新 pid=${harness.manager.pid}');
    expect(second.status, AgentRunStatus.completed);
    expect(harness.manager.pid, isNot(oldPid), reason: '下一轮懒启动新进程');
  }, timeout: _testTimeout);

  test('工具执行中取消：结束时不再写行，同会话可继续', () async {
    harness = await _Harness.start(env: {'FAKE_CODEX_TOOL_HANG_FIRST': '1'});
    harness.obs('工具 item/started 之后取消');

    final first = harness.runner.send('第一条');
    await harness.waitForToolStart();
    // 让 turn/start 的续作先落地（发布 turn id），确保这次取消走正常 interrupt。
    await Future<void>.delayed(Duration.zero);
    harness.runner.cancel();
    final result = await first.timeout(const Duration(seconds: 20));
    harness.obs('第 1 条终态=${result.status} 工具开始=${harness.toolStarts} '
        '工具结束=${harness.toolEnds} isStreaming=${harness.runner.isStreaming} '
        'interrupt 次数=${harness.requestCount('turn/interrupt')} pid=${harness.manager.pid}');

    expect(result.status, AgentRunStatus.cancelled);
    expect(harness.toolStarts, hasLength(1));
    expect(harness.toolStarts.single.toolName, 'mcp:aliasagent/read_file');
    expect(harness.toolStarts.single.input['arguments']['path'], 'slow.txt');
    expect(harness.toolEnds, isEmpty, reason: '取消后没有结束通知');
    expect(harness.runner.isStreaming, isFalse);
    expect(await harness.assistantRows(), isEmpty);
    expect(harness.requestCount('turn/interrupt'), 1,
        reason: '本轮只发一次中断（唯一回收责任）');
    expect(harness.manager.isRunning, isTrue,
        reason: 'interrupt 成功不该杀进程');
    final pidAfterFirst = harness.manager.pid;

    // 下一轮恢复成正常脚本（新进程没有"第一轮挂住"的环境，见 applyEnv 注释）。
    harness.applyEnv(const <String, String>{});
    final second = await harness.send('第二条');
    harness.obs('第 2 条终态=${second.status} finalText=${second.finalText} '
        'pid=${harness.manager.pid}');
    expect(second.status, AgentRunStatus.completed);
    expect(second.finalText, 'fake assistant reply');
    expect((await harness.assistantRows()).map((m) => m.content).toList(),
        ['fake assistant reply']);
    // 取消动作在轮次结束前已 await 完：不许再有迟到的 kill 打断复用中的进程。
    expect(harness.manager.pid, pidAfterFirst,
        reason: '已收尾的取消不许杀掉下一轮复用的进程');
    expect(harness.requestCount('turn/interrupt'), 1,
        reason: '上一轮的取消不许再向新 turn 发中断');
  }, timeout: _testTimeout);

  test('turn 开始后进程断开：通知流关闭也结束本轮，下一轮重启进程', () async {
    harness = await _Harness.start(env: {
      'FAKE_CODEX_EXIT_AFTER_TURN_START': '1',
    });
    harness.obs('turn/started 之后进程退出（没有 turn/completed）');
    final opened = DateTime.now();
    final first = await harness.send('第一条');
    final elapsed = DateTime.now().difference(opened);
    final oldPid = harness.pidFromFile();
    harness.obs('第 1 条终态=${first.status} error=${first.error} '
        '耗时=${elapsed.inMilliseconds}ms 旧 pid=$oldPid '
        'isStreaming=${harness.runner.isStreaming}');

    expect(first.status, AgentRunStatus.failed,
        reason: '非用户取消的断开是可归因失败，不是 cancelled');
    expect('${first.error}', contains('通知流'));
    expect(harness.runner.isStreaming, isFalse);
    expect(await harness.assistantRows(), isEmpty);
    expect(elapsed.inMilliseconds, lessThan(15000), reason: '不能吊死在通知流上');

    // 下一轮恢复成正常脚本：否则新进程的第 1 个 turn 又会"断开"。
    harness.applyEnv(const <String, String>{});
    final second = await harness.send('第二条');
    final newPid = harness.pidFromFile();
    harness.obs('第 2 条终态=${second.status} finalText=${second.finalText} '
        'pid=$oldPid→$newPid');
    expect(second.status, AgentRunStatus.completed);
    expect(second.finalText, 'fake assistant reply');
    expect(newPid, isNotNull);
    expect(newPid, isNot(oldPid), reason: '旧进程断开后下一轮要懒启动');
  }, timeout: _testTimeout);

  test('旧轮迟到的 turn/completed 不能结束新一轮', () async {
    harness = await _Harness.start(env: {
      'FAKE_CODEX_TURN_TEXT_PER_TURN': '1',
      'FAKE_CODEX_LATE_COMPLETED': '1',
    });
    harness.obs('第 2 轮开头重放第 1 轮的 turn/completed');

    final first = await harness.send('第一条');
    harness.obs('第 1 条=${first.status} finalText=${first.finalText}');
    expect(first.status, AgentRunStatus.completed);
    expect(first.finalText, 'reply-1');

    final second = await harness.send('第二条');
    final rows = await harness.assistantRows();
    harness.obs('第 2 条=${second.status} finalText=${second.finalText} '
        'assistant 行=${rows.map((m) => m.content).toList()}');
    expect(second.status, AgentRunStatus.completed);
    expect(second.finalText, 'reply-2',
        reason: '旧轮的 completed 不能把新一轮提前收尾成空正文');

    expect(rows.map((m) => m.content).toList(), ['reply-1', 'reply-2'],
        reason: '每轮只写一条公开行，旧事件不生成正文/多余行');
  }, timeout: _testTimeout);
}

class _Harness {
  _Harness._({
    required this.dir,
    required this.runner,
    required this.manager,
    required this.session,
    required this.messages,
    required this.requestLog,
    required this.pidFile,
    required this.fixture,
    required this.wrapper,
  });

  final Directory dir;
  final ExternalHarnessRunner runner;
  final AppServerProcessManager manager;
  final Session session;
  final MessageRepository messages;
  final File requestLog;
  final File pidFile;
  final String fixture;
  final File wrapper;

  final List<bool> streaming = <bool>[];
  final List<ToolCallActivity> toolStarts = <ToolCallActivity>[];
  final List<ToolCallActivity> toolEnds = <ToolCallActivity>[];

  /// 重写假 App Server 的启动环境（下一轮新进程才读取）。
  ///
  /// "只断一次 / 只在第一轮挂住"这类脚本不能靠进程内计数器：每次懒启动都是新进程，
  /// 计数会归零。用重写 wrapper 表达"这一轮之后恢复正常"，断言才不依赖残留状态。
  void applyEnv(Map<String, String> env) {
    wrapper.writeAsStringSync(
      '@echo off\r\n'
      'set FAKE_CODEX_LOG=${requestLog.path}\r\n'
      'set FAKE_CODEX_PID_FILE=${pidFile.path}\r\n'
      '${env.entries.map((e) => 'set ${e.key}=${e.value}').join('\r\n')}\r\n'
      'dart "$fixture" %*\r\n',
    );
  }

  static Future<_Harness> start({required Map<String, String> env}) async {
    final dir = Directory.systemTemp.createTempSync('external_cancel_stages_');
    final fixture = p.join(Directory.current.path, 'test', 'integration',
        'fixtures', 'fake_codex_app_server.dart');
    final requestLog = File(p.join(dir.path, 'requests.jsonl'));
    final pidFile = File(p.join(dir.path, 'codex.pid'));
    final wrapper = File(p.join(dir.path, 'fake-codex.cmd'));
    wrapper.writeAsStringSync(
      '@echo off\r\n'
      'set FAKE_CODEX_LOG=${requestLog.path}\r\n'
      'set FAKE_CODEX_PID_FILE=${pidFile.path}\r\n'
      '${env.entries.map((e) => 'set ${e.key}=${e.value}').join('\r\n')}\r\n'
      'dart "$fixture" %*\r\n',
    );
    final dbDir = Directory(p.join(dir.path, 'db'))..createSync();
    await DatabaseService.openAt(dbDir.path);
    final sessions = SessionRepository();
    final messages = MessageRepository();
    final session = await sessions.create(title: '外部单聊');
    final provider = ProviderConfig(
      apiKey: '',
      baseUrl: '',
      kind: 'codex',
      command: wrapper.path,
      startupTimeoutMs: 20000,
      shutdownTimeoutMs: 800,
    );
    final manager = AppServerProcessManager(
      label: 'cancel-stages',
      providerName: 'codex-local',
      provider: provider,
    );
    final harness = _Harness._(
      dir: dir,
      runner: ExternalHarnessRunner(
        sessionId: session.id,
        handle: 'cancel-stages',
        agentTypeName: 'external',
        config: const ExternalHarnessConfig(
          model: 'gpt-6.2-sol',
          systemPrompt: '你是外部 Codex 助手。',
        ),
        provider: provider,
        workspace: dir.path,
        sessionRepo: sessions,
        memberRepo: GroupMemberRepository(),
        messageRepo: messages,
        host: manager,
        label: 'cancel-stages',
      ),
      manager: manager,
      session: session,
      messages: messages,
      requestLog: requestLog,
      pidFile: pidFile,
      fixture: fixture,
      wrapper: wrapper,
    );
    harness.runner.callbacks = AgentCallbacks(
      onStreamingChanged: harness.streaming.add,
      onToolCall: harness.toolStarts.add,
      onToolResult: harness.toolEnds.add,
    );
    return harness;
  }

  /// 正常的一轮（含取消后的"下一条")：由用例级 90s 预算兜底，不另加超时。
  /// **取消完成**的 20s 独立上限写在每个用例的 `first.timeout(...)` 上，不在这里。
  Future<AgentRunResult> send(String text) => runner.send(text);

  Future<List<Message>> assistantRows() async {
    final rows = await messages.queryBySession(session.id);
    return rows
        .where((m) => m.role == 'assistant' && m.content.trim().isNotEmpty)
        .toList();
  }

  /// 假 App Server 启动时写下的 pid（每次新进程会覆盖）。
  String? pidFromFile() {
    if (!pidFile.existsSync()) return null;
    final value = pidFile.readAsStringSync().trim();
    return value.isEmpty ? null : value;
  }

  /// 假 App Server 已收到的某个请求次数（用来断言"只中断一次、不再补刀"）。
  int requestCount(String method) {
    if (!requestLog.existsSync()) return 0;
    var count = 0;
    for (final line in requestLog.readAsLinesSync()) {
      if (line.trim().isEmpty) continue;
      try {
        final decoded = jsonDecode(line);
        if (decoded is Map &&
            decoded['direction'] == 'in' &&
            decoded['payload'] is Map &&
            (decoded['payload'] as Map)['method'] == method) {
          count++;
        }
      } catch (_) {
        // 正在写入的半行：忽略
      }
    }
    return count;
  }

  /// 等到假 App Server 真的收到某个请求（不看固定 sleep，避免慢机器上误判）。
  ///
  /// 上限 [_stageBudget]：不小于 provider 的启动超时，避免"产品还在合法启动窗口内"
  /// 时把用例判死。
  Future<void> waitForRequest(String method) async {
    final deadline = DateTime.now().add(_stageBudget);
    while (DateTime.now().isBefore(deadline)) {
      if (requestLog.existsSync()) {
        final seen = requestLog.readAsLinesSync().any((line) {
          if (line.trim().isEmpty) return false;
          try {
            final decoded = jsonDecode(line);
            return decoded is Map &&
                decoded['direction'] == 'in' &&
                decoded['payload'] is Map &&
                (decoded['payload'] as Map)['method'] == method;
          } catch (_) {
            return false; // 正在写入的半行：下一轮再看
          }
        });
        if (seen) return;
      }
      await Future<void>.delayed(const Duration(milliseconds: 25));
    }
    throw StateError('${_stageBudget.inSeconds} 秒内没有等到 $method 请求');
  }

  Future<void> waitForToolStart() async {
    final deadline = DateTime.now().add(_stageBudget);
    while (DateTime.now().isBefore(deadline)) {
      if (toolStarts.isNotEmpty) return;
      await Future<void>.delayed(const Duration(milliseconds: 25));
    }
    throw StateError('${_stageBudget.inSeconds} 秒内没有等到工具开始通知');
  }

  void obs(String line) {
    // ignore: avoid_print
    print('  [OBS] $line');
  }

  Future<void> stop() async {
    // 先尽力结束本轮的取消/中断，再把进程树回收掉：`dispose()` 的前置快照
    // （PowerShell 枚举后代）在慢机器上会吃满 5s 超时，进程先被杀掉就整段跳过。
    runner.cancel();
    try {
      await manager.forceKill(reason: 'tearDown');
    } catch (_) {}
    var disposed = false;
    try {
      await runner.dispose().timeout(const Duration(seconds: 20));
      disposed = true;
    } catch (_) {}
    // 只有确认本轮已结束才关共享库：被中途放弃的 tearDown 晚到的 close() 会关掉
    // 下一个用例刚打开的库（foreign key failed 的来源）。
    if (disposed) {
      try {
        await DatabaseService.close();
      } catch (_) {}
    }
    try {
      if (dir.existsSync()) dir.deleteSync(recursive: true);
    } catch (_) {}
  }
}
