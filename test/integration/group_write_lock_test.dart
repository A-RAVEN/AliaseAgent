// 共享工作区写排队的集成测试（change `group-parallel-reactions` 任务 3.2 / design D6）。
//
// 口径：
//   ① 文件写工具（write_file / edit_file）在同工作区跨成员经**工作区路径**锁串行；
//      `run_command` / 读类工具**不取锁**（已知限制 / 读并行）；
//   ② 锁键 = 规范化工作区路径（不是 handle、不是组 id）；
//   ③ 子 Agent 继承父工作区 ⇒ 同键覆盖、不逃逸。
//
// 隔离：`GroupHarness`（临时库 / 配置 / 工作区 / 锁路径 + 假 sidecar）。
import 'dart:convert';

import 'package:flutter_test/flutter_test.dart';

import 'package:alias_agent/services/agent.dart';
import 'package:alias_agent/services/agent_factory.dart';
import 'package:alias_agent/services/workspace_write_lock.dart';

import 'group_harness.dart';

void _obs(String label, Object? value) {
  // ignore: avoid_print
  print('[OBS] $label: $value');
}

/// 给某个成员句柄排一次"一次工具轮 + 最终回复"（按句柄，避免并行组里串味）。
void _queueOneToolTurn(
  GroupHarness harness,
  String handle, {
  required String toolName,
  required Map<String, dynamic> input,
  String id = 'call-1',
}) {
  harness.support.sidecar.queueToolCallFor(
    handle,
    jsonEncode({
      'type': 'tool_use',
      'id': id,
      'name': toolName,
      'input': input,
    }),
  );
  harness.support.sidecar.queueDoneFor(handle, inputTokens: 5, outputTokens: 2);
  harness.support.sidecar.queueChunkFor(handle, '工具做完了');
  harness.support.sidecar.queueDoneFor(handle, inputTokens: 2, outputTokens: 1);
}

/// 两个时间窗是否重叠（毫秒级；测试构造值，不是产品限制）。
bool _overlaps(DateTime aStart, DateTime aEnd, DateTime bStart, DateTime bEnd) =>
    aStart.isBefore(bEnd) && bStart.isBefore(aEnd);

void main() {
  setUp(WorkspaceWriteLock.resetForTest);
  tearDown(WorkspaceWriteLock.resetForTest);

  test('3.2 锁键 = 规范化工作区路径：成员与子 Agent 同键、不是 handle / 组 id', () async {
    final harness = await GroupHarness.create(
        reactionsEnabled: true, parallelEnabled: true);
    final a = await harness.addMember('甲');
    final agentA = (await harness.groups.ensureMemberAgent(a)) as Agent;
    final workspace =
        harness.support.sidecar.getWorkspace(a.handle).workspace!;
    final expected = normalizeWorkspaceLockKey(workspace);
    _obs('成员工作区 / 锁键', '$workspace / ${agentA.workspaceWriteLockKey}');
    expect(agentA.workspaceWriteLockKey, expected,
        reason: '锁键必须是规范化工作区路径');
    expect(agentA.workspaceWriteLockKey, isNot(a.handle),
        reason: '锁键不是成员 handle（否则同一工作区的不同成员各取各的锁）');
    expect(agentA.workspaceWriteLockKey, isNot(harness.group.id),
        reason: '锁键不是组 id（子 Agent 判不出组 id 会逃逸）');

    // 子 Agent：与 `SubagentRunner.prepare` 同一条创建路径（ChildRunOptions.workspace
    // 继承父工作区）。
    final childSession = await harness.support.sessionRepo.create(
      title: '子 Agent 运行',
      parentSessionId: harness.group.id,
    );
    final child = (await harness.factory.create(
      childSession,
      child: ChildRunOptions(
        workspace: workspace,
        systemPromptSuffix: '你是一次性子 Agent。',
      ),
    )) as Agent;
    _obs('子 Agent 锁键', child.workspaceWriteLockKey);
    expect(child.workspaceWriteLockKey, agentA.workspaceWriteLockKey,
        reason: 'D6：子 Agent 继承父工作区 ⇒ 同一把写锁（不逃逸）');
    await harness.dispose();
  }, timeout: Timeout(kTestChainTimeout));

  test('3.2 write_file / edit_file 走写锁；run_command / read_file 不取锁', () async {
    final harness = await GroupHarness.create(
        reactionsEnabled: true, parallelEnabled: true);
    final a = await harness.addMember('甲');
    final agentA = (await harness.groups.ensureMemberAgent(a)) as Agent;

    Future<void> runOne(String toolName, Map<String, dynamic> input) async {
      _queueOneToolTurn(harness, agentA.handle,
          toolName: toolName, input: input, id: 'call-$toolName');
      final result = await agentA.send('执行 $toolName');
      expect(result.status, AgentRunStatus.completed,
          reason: '$toolName 工具轮应完成');
    }

    _obs('初始取锁次数', WorkspaceWriteLock.acquisitions);
    expect(WorkspaceWriteLock.acquisitions, 0);
    await runOne('write_file', {'path': 'a.txt', 'content': 'hello'});
    _obs('write_file 后取锁次数', WorkspaceWriteLock.acquisitions);
    expect(WorkspaceWriteLock.acquisitions, 1,
        reason: 'write_file 必须在工作区写锁内执行');
    await runOne('edit_file', {
      'path': 'a.txt',
      'edits': [
        {'old': 'hello', 'new': 'world'},
      ],
    });
    _obs('edit_file 后取锁次数', WorkspaceWriteLock.acquisitions);
    expect(WorkspaceWriteLock.acquisitions, 2,
        reason: 'edit_file 必须在工作区写锁内执行');
    await runOne('run_command', {'command': 'echo hi'});
    _obs('run_command 后取锁次数', WorkspaceWriteLock.acquisitions);
    expect(WorkspaceWriteLock.acquisitions, 2,
        reason: 'run_command 不排队（design D6 的已知限制）');
    await runOne('read_file', {'path': 'a.txt'});
    _obs('read_file 后取锁次数', WorkspaceWriteLock.acquisitions);
    expect(WorkspaceWriteLock.acquisitions, 2,
        reason: '读类工具不取锁（跨成员并行）');
    await harness.dispose();
  }, timeout: Timeout(kTestChainTimeout));

  test('3.2 两名成员同工作区并发写：都走同一把锁、写操作不交错', () async {
    final harness = await GroupHarness.create(
        reactionsEnabled: true, parallelEnabled: true);
    final a = await harness.addMember('甲');
    final b = await harness.addMember('乙');
    final agentA = (await harness.groups.ensureMemberAgent(a)) as Agent;
    final agentB = (await harness.groups.ensureMemberAgent(b)) as Agent;
    // 写工具是同步 FFI；用测试构造的延迟放大时间窗（不是产品限制）。
    harness.support.sidecar.stubToolDelay('write_file', const Duration(milliseconds: 60));
    _queueOneToolTurn(harness, agentA.handle,
        toolName: 'write_file',
        input: {'path': 'shared.txt', 'content': '甲写的'},
        id: 'a-write');
    _queueOneToolTurn(harness, agentB.handle,
        toolName: 'write_file',
        input: {'path': 'shared2.txt', 'content': '乙写的'},
        id: 'b-write');
    await Future.wait([
      agentA.send('甲写文件'),
      agentB.send('乙写文件'),
    ]);
    final calls = harness.support.sidecar.callsOf('write_file');
    _obs('write_file 调用数 / 取锁次数',
        '${calls.length} / ${WorkspaceWriteLock.acquisitions}');
    expect(calls.length, 2);
    expect(WorkspaceWriteLock.acquisitions, 2,
        reason: '两个成员的写都必须经工作区写锁');
    expect(agentA.workspaceWriteLockKey, agentB.workspaceWriteLockKey,
        reason: '同组工作区 ⇒ 同一把锁键');
    final first = calls[0];
    final second = calls[1];
    expect(
        _overlaps(first.startedAt, first.endedAt!, second.startedAt,
            second.endedAt!),
        isFalse,
        reason: '同一工作区的两个写操作不得交错执行');
    await harness.dispose();
  }, timeout: Timeout(kTestChainTimeout));

  test('3.2 run_command 并发不排队：两个成员的命令执行时间窗重叠', () async {
    final harness = await GroupHarness.create(
        reactionsEnabled: true, parallelEnabled: true);
    final a = await harness.addMember('甲');
    final b = await harness.addMember('乙');
    final agentA = (await harness.groups.ensureMemberAgent(a)) as Agent;
    final agentB = (await harness.groups.ensureMemberAgent(b)) as Agent;
    harness.support.sidecar
        .stubToolDelay('run_command', const Duration(milliseconds: 150));
    _queueOneToolTurn(harness, agentA.handle,
        toolName: 'run_command', input: {'command': 'echo a'}, id: 'a-cmd');
    _queueOneToolTurn(harness, agentB.handle,
        toolName: 'run_command', input: {'command': 'echo b'}, id: 'b-cmd');
    await Future.wait([
      agentA.send('甲跑命令'),
      agentB.send('乙跑命令'),
    ]);
    final calls = harness.support.sidecar.callsOf('run_command');
    _obs('run_command 调用数 / 取锁次数',
        '${calls.length} / ${WorkspaceWriteLock.acquisitions}');
    expect(calls.length, 2);
    expect(WorkspaceWriteLock.acquisitions, 0,
        reason: 'run_command 不许进写锁');
    final first = calls[0];
    final second = calls[1];
    _obs('命令时间窗',
        '${first.startedAt.millisecondsSinceEpoch}-${first.endedAt!.millisecondsSinceEpoch} / '
            '${second.startedAt.millisecondsSinceEpoch}-${second.endedAt!.millisecondsSinceEpoch}');
    expect(
        _overlaps(first.startedAt, first.endedAt!, second.startedAt,
            second.endedAt!),
        isTrue,
        reason: 'run_command 不排队：两个成员的命令必须能并发执行（已知限制如实保留）');
    await harness.dispose();
  }, timeout: Timeout(kTestChainTimeout));
}
