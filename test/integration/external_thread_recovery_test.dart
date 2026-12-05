import 'dart:convert';
import 'dart:io';

import 'package:flutter/foundation.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:path/path.dart' as p;
import 'package:sqflite_common_ffi/sqflite_ffi.dart';

import 'package:alias_agent/models/session.dart';
import 'package:alias_agent/services/database_service.dart';
import 'package:alias_agent/services/external/app_server_client.dart';
import 'package:alias_agent/services/external/codex_adapter.dart';
import 'package:alias_agent/services/external/thread_lifecycle.dart';
import 'package:alias_agent/services/external/turn_assembly.dart';
import 'package:alias_agent/services/group_member_repository.dart';
import 'package:alias_agent/services/message_repository.dart';
import 'package:alias_agent/services/session_repository.dart';

/// thread 丢失恢复（change `add-external-harness-agent` 任务 4.4 / design D9）。
///
/// `thread/resume` 失败 ⇒ 新 `thread/start`（带当前人格）+ bootstrap 情境；新 thread id
/// 与水位写回库；日志点名旧 id 与失败原因；恢复文本不声称旧历史还在。
void main() {
  sqfliteFfiInit();
  databaseFactory = databaseFactoryFfi;

  late Directory dir;
  late Process process;
  late AppServerClient client;
  late File requestLog;
  late SessionRepository sessions;
  late GroupMemberRepository members;
  late MessageRepository messages;

  setUp(() async {
    dir = Directory.systemTemp.createTempSync('thread_recovery_');
    await DatabaseService.openAt(dir.path);
    sessions = SessionRepository();
    members = GroupMemberRepository();
    messages = MessageRepository();
    requestLog = File(p.join(dir.path, 'requests.jsonl'));
    final fixture = p.join(Directory.current.path, 'test', 'integration',
        'fixtures', 'fake_codex_app_server.dart');
    process = await Process.start(
      'cmd.exe',
      ['/c', 'dart', fixture, 'app-server'],
      environment: {
        'FAKE_CODEX_LOG': requestLog.path,
        'FAKE_CODEX_RESUME_FAIL': '1',
      },
    );
    client = AppServerClient.attach(
      process,
      label: 'recovery-test',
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

  List<Map<String, dynamic>> requests() => [
        for (final line in requestLog.readAsLinesSync())
          if (line.trim().isNotEmpty)
            if (jsonDecode(line) case Map<String, dynamic> entry)
              if (entry['direction'] == 'in')
                entry['payload'] as Map<String, dynamic>,
      ];

  test('resume 失败 ⇒ 新 thread/start + bootstrap + 写回新 id，日志点名旧 id', () async {
    final logs = <String>[];
    final original = debugPrint;
    debugPrint = (String? message, {int? wrapWidth}) {
      if (message != null) logs.add(message);
    };
    addTearDown(() => debugPrint = original);

    final group = await sessions.create(
        title: '周会', kind: Session.kindGroup);
    final jia = await members.add(
        groupId: group.id, name: '甲', templateName: 'general');
    await members.add(groupId: group.id, name: '乙', templateName: 'general');
    final trigger = await messages.insert(
        sessionId: group.id, role: 'user', content: '@甲 开个会');
    // 旧 thread 状态（模拟重启前已持久化的值）。
    await members.updateExternalState(jia.id,
        threadId: 'thr-old', lastSeq: 0);

    final adapter = CodexAdapter(client: client, label: 'recovery-test');
    final keeper = ExternalThreadKeeper(adapter: adapter, label: 'recovery-test');
    final thread = await keeper.ensureThread(
      threadId: 'thr-old',
      model: 'gpt-6.2-sol',
      cwd: dir.path,
      developerInstructions: '当前人格（模板重建后）',
    );
    obs('ensureThread ⇒ threadId=${thread.threadId} recovered=${thread.recovered} '
        'previous=${thread.previousThreadId} reason=${thread.recoveryReason}');
    expect(thread.recovered, isTrue);
    expect(thread.previousThreadId, 'thr-old');
    expect(thread.threadId, isNot('thr-old'));
    expect(thread.threadId, isNotEmpty);
    expect(thread.recoveryReason, contains('thr-old'),
        reason: '恢复原因必须点名旧 thread id');
    expect(
        logs.any((l) => l.contains('thr-old') && l.contains('恢复')), isTrue,
        reason: '日志必须有一行点名旧 id 的恢复记录：$logs');

    final sent = requests();
    final methods = [for (final m in sent) m['method']];
    obs('实际发出的方法=$methods');
    expect(methods, containsAllInOrder(['thread/resume', 'thread/start']));
    final start = sent.lastWhere((m) => m['method'] == 'thread/start');
    final startParams = start['params'] as Map;
    expect(startParams['developerInstructions'], '当前人格（模板重建后）',
        reason: '新 thread 必须用当前人格（不是旧值/空值）');
    expect(startParams['approvalPolicy'], 'never');
    expect(startParams['sandbox'], 'danger-full-access');

    // 恢复后的这一轮必须是 bootstrap（不是增量），且不声称旧历史还在。
    final assembler = ExternalTurnAssembler(
      messageRepo: messages,
      sessionRepo: sessions,
      memberRepo: members,
    );
    final plan = await assembler.planForGroupMember(
      group: group,
      member: (await members.get(jia.id))!,
      roster: await members.listByGroup(group.id),
      workspace: dir.path,
      triggerMessage: '@甲 开个会',
      forceBootstrap: true,
    );
    obs('恢复轮的输入=${plan.text.replaceAll('\n', ' | ')}');
    expect(plan.isBootstrap, isTrue);
    expect(plan.text, contains('更早的 native 历史不在本 thread 里'));
    expect(plan.text, isNot(contains('已恢复全部历史')),
        reason: '恢复不得说谎：更早的 native 历史不可恢复');
    expect(plan.watermark, trigger.seq);

    // turn 成功后把新 thread id 与水位写回库。
    await assembler.commitGroupMember(
      memberId: jia.id,
      threadId: thread.threadId,
      watermark: plan.watermark,
    );
    final saved = await members.get(jia.id);
    obs('恢复后库里的 thread=${saved!.externalThreadId} '
        'seq=${saved.externalLastSeq}');
    expect(saved.externalThreadId, thread.threadId);
    expect(saved.externalThreadId, isNot('thr-old'));
    expect(saved.externalLastSeq, trigger.seq);
  });

  test('正常 resume 成功：不新开 thread，保留原 id', () async {
    // 用另一个 fake 进程（不带 resume 失败开关）。
    final healthyLog = File(p.join(dir.path, 'healthy.jsonl'));
    final fixture = p.join(Directory.current.path, 'test', 'integration',
        'fixtures', 'fake_codex_app_server.dart');
    final healthyProcess = await Process.start(
      'cmd.exe',
      ['/c', 'dart', fixture, 'app-server'],
      environment: {'FAKE_CODEX_LOG': healthyLog.path},
    );
    final healthyClient = AppServerClient.attach(
      healthyProcess,
      label: 'healthy',
      startupTimeout: const Duration(seconds: 20),
    );
    addTearDown(() async {
      try {
        await healthyClient.closeInput();
        await healthyClient.exitCode.timeout(const Duration(seconds: 10));
      } catch (_) {}
      healthyClient.dispose();
      try {
        await Process.run(
            'taskkill', ['/PID', '${healthyProcess.pid}', '/T', '/F']);
      } catch (_) {}
    });
    await healthyClient.handshake();
    final keeper = ExternalThreadKeeper(
      adapter: CodexAdapter(client: healthyClient, label: 'healthy'),
      label: 'healthy',
    );
    final thread = await keeper.ensureThread(
      threadId: 'thr-existing',
      model: 'm',
      cwd: dir.path,
      developerInstructions: '人格',
    );
    obs('健康 resume ⇒ ${thread.threadId} recovered=${thread.recovered}');
    expect(thread.recovered, isFalse);
    expect(thread.threadId, 'thr-existing');
    expect(thread.previousThreadId, isNull);
  });
}
