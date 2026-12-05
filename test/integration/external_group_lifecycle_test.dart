import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:path/path.dart' as p;

import 'helpers/external_group_harness.dart';

/// 外部成员的生命周期与失败归因（change `add-external-harness-agent` 任务 8.6）。
///
/// 移除成员 / 删组 / 删会话 / 停机都回收进程（不留孤儿）；失败步骤带可归因 error，
/// `group.chain` 不出现第二套状态。
void main() {
  late ExternalGroupHarness harness;
  late String pidFile;

  Future<void> startHarness({List<String> extraEnv = const []}) async {
    final pidDir = Directory.systemTemp.createTempSync('external_pid_');
    pidFile = p.join(pidDir.path, 'fake.pid');
    harness = await ExternalGroupHarness.start(
      reactScript: 'valid',
      pidFile: pidFile,
      extraEnv: extraEnv,
    );
  }

  tearDown(() async {
    await harness.stop();
  });

  void obs(String line) {
    // ignore: avoid_print
    print('  [OBS] $line');
  }

  Future<String> startExternalGroupAndRound() async {
    final groupId = await harness.createGroup(
      title: '生命周期组',
      reactionsEnabled: true,
      maxRounds: 1,
    );
    await harness.addMember(groupId, '外部', templateName: 'external');
    await harness.ws.request('group.send', {
      'groupId': groupId,
      'text': '@外部 跑一轮',
    });
    await harness.waitForChain(groupId);
    return groupId;
  }

  test('移除外部成员：停链、销毁实例并回收其 App Server 进程', () async {
    await startHarness();
    final groupId = await startExternalGroupAndRound();
    final listing = await harness.ws.request('group.list');
    final groups = ((listing['result'] as Map)['groups'] as List).cast<Map>();
    final group = groups.firstWhere((g) => g['id'] == groupId);
    final members = (group['members'] as List).cast<Map>();
    final memberId = members.single['id'] as String;
    final pid = await harness.waitForPidFile(pidFile);
    obs('外部进程 pid=$pid；移除成员');
    final removed = await harness.ws.request('group.member.remove', {
      'groupId': groupId,
      'memberId': memberId,
    });
    obs('remove 结果=${removed['result']}');
    await harness.waitUntilProcessDead(pid);
    obs('pid=$pid 已回收');
  });

  test('删组：回收该组全部外部成员进程', () async {
    await startHarness();
    final groupId = await startExternalGroupAndRound();
    final pid = await harness.waitForPidFile(pidFile);
    obs('外部进程 pid=$pid；删组');
    await harness.ws.request('group.delete', {'groupId': groupId});
    await harness.waitUntilProcessDead(pid);
    obs('pid=$pid 已回收');
  });

  test('删单聊会话：回收外部进程', () async {
    await startHarness();
    final created = await harness.ws.request('session.create', {
      'agentType': 'external',
    });
    final sessionId = ((created['result'] as Map)['session'] as Map)['id'];
    await harness.ws.request('agent.send', {
      'sessionId': sessionId,
      'text': '你好',
    });
    final pid = await harness.waitForPidFile(pidFile);
    obs('单聊外部进程 pid=$pid；删会话');
    await harness.ws.request('session.delete', {'sessionId': sessionId});
    await harness.waitUntilProcessDead(pid);
    obs('pid=$pid 已回收');
  });

  test('应用停机：回收全部外部进程', () async {
    await startHarness();
    final created = await harness.ws.request('session.create', {
      'agentType': 'external',
    });
    final sessionId = ((created['result'] as Map)['session'] as Map)['id'];
    await harness.ws.request('agent.send', {
      'sessionId': sessionId,
      'text': '你好',
    });
    final pid = await harness.waitForPidFile(pidFile);
    obs('停机前 pid=$pid');
    await harness.core.stop();
    await harness.waitUntilProcessDead(pid);
    obs('停机后 pid=$pid 已回收');
  });

  test('失败归因：步骤 status=failed 且 error 点名 turn 与原因，不出现第二套状态', () async {
    await startHarness(extraEnv: ['set FAKE_CODEX_FAIL_TURN=1']);
    final groupId = await harness.createGroup(
      title: '失败组',
      reactionsEnabled: true,
      maxRounds: 1,
    );
    await harness.addMember(groupId, '外部', templateName: 'external');
    await harness.ws.request('group.send', {
      'groupId': groupId,
      'text': '@外部 会失败',
    });
    final chain = await harness.waitForChain(groupId);
    final steps = (chain['steps'] as List).cast<Map>();
    obs('链=${chain['status']} steps=${steps.map((s) => '${s['status']}/${s['error']}').toList()}');
    expect(steps, hasLength(1));
    expect(steps.single['status'], 'failed');
    expect('${steps.single['error']}', isNotEmpty);
    expect('${steps.single['error']}', contains('turn'));
    // 封闭状态取值：不出现第二套（如 error / crashed / timeout）。
    const closed = {
      'replied',
      'passed',
      'empty',
      'forced_pass',
      'forced_empty',
      'failed',
      'cancelled',
    };
    for (final step in steps) {
      expect(closed, contains(step['status']));
    }
  });
}
