// 群聊**并行反应**执行器的端到端集成测试（change `group-parallel-reactions` 任务 2.4）。
//
// 隔离：`GroupHarness`（临时 configPath / attachmentsDir / 数据库 / lock / 工作区 +
// 假 sidecar + 假摘要 provider），绝不写用户真实 `~/.aliasagent`。
//
// 假 sidecar 的**按句柄**事件队列（2.4 新增的夹具能力）让"这一组事件给哪个成员"可指定；
// 按句柄 gate 让"甲慢乙快"可复现。所有断言前先打印现场（TESTING.md §3.1）。
//
// 七条场景（与 tasks.md 2.4 一一对应）：
//   ① 慢成员在途时快成员立即起跑（runningMemberIds 复数）
//   ② catch-up：在途视图不被插入同伴回复、下次起跑装配可见
//   ③ quiescent 收敛 all_passed
//   ④ 预算耗尽只停新、在途跑完 round_cap
//   ⑤ 失败隔离（甲失败乙丙照常；Error 行不成新刺激）
//   ⑥ 取消停在途
//   ⑦ 开关关闭走串行路径（同一时刻至多一个成员在跑）
import 'dart:async';

import 'package:flutter_test/flutter_test.dart';

import 'package:alias_agent/models/group_member.dart';
import 'package:alias_agent/models/message.dart';
import 'package:alias_agent/services/group_service.dart';

import 'group_harness.dart';

const Duration kParallelTimeout = kTestChainTimeout;

void _obs(String label, Object? value) {
  // ignore: avoid_print
  print('[OBS] $label: $value');
}

List<String> _stepView(List<GroupSendStep> steps) => [
      for (final step in steps)
        '${step.memberId}/${step.source}/${step.status}/'
            'trigger=${step.triggerSeq}/public=${step.publicSeq}',
    ];

/// 轮询等条件成立（条件读的都是**可失败**的真实行为；超时即红）。
Future<void> _waitFor(
  bool Function() condition,
  String label, {
  Duration limit = const Duration(seconds: 8),
}) async {
  final deadline = DateTime.now().add(limit);
  while (!condition()) {
    if (DateTime.now().isAfter(deadline)) {
      throw TimeoutException('等待「$label」超时（$limit）');
    }
    await Future<void>.delayed(const Duration(milliseconds: 2));
  }
}

List<Map<String, dynamic>> _requestsOf(GroupHarness harness, GroupMember member) => [
      for (final request in harness.support.sidecar.sendRequests)
        if (request.handle == member.handle)
          {
            'messagesJson': request.messagesJson,
            'toolsJson': request.toolsJson,
          },
    ];

Future<List<Message>> _rowsOf(GroupHarness harness) =>
    harness.support.messageRepo.queryBySession(harness.group.id);

List<Message> _publicRows(List<Message> rows) =>
    rows.where((row) => row.visibility == Message.visibilityPublic).toList();

void main() {
  test('2.4① 慢成员在途时快成员立即起跑：runningMemberIds 复数、无轮末屏障',
      () async {
    final harness = await GroupHarness.create(
        reactionsEnabled: true, parallelEnabled: true);
    final a = await harness.addMember('甲');
    final b = await harness.addMember('乙');
    // 两名成员各排两轮：第一轮发言，第二轮 PASS（后发者的公开回复成为新触发，
    // 另一人下一轮只需沉默即可收敛）。
    for (final member in [a, b]) {
      harness.support.sidecar
          .queueGroupReactFor(member.handle, pass: false, message: '${member.name}的公开回复');
      harness.support.sidecar.queueDoneFor(member.handle, inputTokens: 3, outputTokens: 2);
      harness.support.sidecar.queueGroupReactFor(member.handle, pass: true);
      harness.support.sidecar.queueDoneFor(member.handle, inputTokens: 1, outputTokens: 1);
    }
    // 两名成员都被挂住：先证明"两个回合可以同时在途"，再放行。
    harness.support.sidecar.gateNextSendFor(a.handle);
    harness.support.sidecar.gateNextSendFor(b.handle);
    await harness.groups.send(groupId: harness.group.id, memberId: null, text: '开始');
    await _waitFor(
      () =>
          harness.support.sidecar.awaitingGateCountFor(a.handle) == 1 &&
          harness.support.sidecar.awaitingGateCountFor(b.handle) == 1,
      '甲乙两个成员轮同时被挂住（无轮末屏障）',
    );
    final running = harness.groups.runningMemberIdsOf(harness.group.id);
    final chainRunning = harness.chainOf().runningMemberIds;
    _obs('两名成员在途 runningMemberIds', running);
    _obs('group.chain.runningMemberIds', chainRunning);
    expect(running.toSet(), {a.id, b.id},
        reason: '并行组必须同时暴露两名在途成员（不只首元素）');
    expect(chainRunning.toSet(), {a.id, b.id});
    expect(harness.chainOf().status, 'running');

    // 先放乙（先完成），再放甲：steps 必须按**完成顺序**落、带 memberId（D2 / D7）。
    harness.support.sidecar.releaseGateFor(b.handle);
    await _waitFor(
      () => harness.chainOf().steps.any((step) => step.memberId == b.id),
      '乙先完成并落 step（甲仍在途）',
    );
    final midSteps = harness.chainOf().steps;
    _obs('乙先完成时的 steps', _stepView(midSteps));
    expect(midSteps.first.memberId, b.id,
        reason: '并行链的 steps 必须按完成顺序记录（先完成的是乙）');
    expect(harness.groups.runningMemberIdsOf(harness.group.id), contains(a.id),
        reason: '乙完成后甲仍在途');
    harness.support.sidecar.releaseGateFor(a.handle);
    final chain = await harness.waitForChain(harness.group.id);
    _obs('链终态', '${chain.status}/${chain.stopReason} ${_stepView(chain.steps)}');
    expect(chain.status, 'completed');
    expect(chain.steps, isNotEmpty);
    expect(harness.chainOf().runningMemberIds, isEmpty);
    await harness.dispose();
  }, timeout: Timeout(kParallelTimeout));

  test('2.4② catch-up：在途视图不插入同伴回复，下次起跑装配可见', () async {
    final harness = await GroupHarness.create(
        reactionsEnabled: true, parallelEnabled: true);
    final a = await harness.addMember('甲');
    final b = await harness.addMember('乙');
    // 甲：第一轮慢回复（被 gate 挂住），第三轮 PASS。
    harness.support.sidecar
        .queueGroupReactFor(a.handle, pass: false, message: '甲的公开回复');
    harness.support.sidecar.queueDoneFor(a.handle, inputTokens: 3, outputTokens: 2);
    harness.support.sidecar.queueGroupReactFor(a.handle, pass: true);
    harness.support.sidecar.queueDoneFor(a.handle, inputTokens: 1, outputTokens: 1);
    // 乙：第一轮回复（甲在途时落库），第二轮回复（回应甲）。
    harness.support.sidecar
        .queueGroupReactFor(b.handle, pass: false, message: '乙的第一条公开回复');
    harness.support.sidecar.queueDoneFor(b.handle, inputTokens: 3, outputTokens: 2);
    harness.support.sidecar
        .queueGroupReactFor(b.handle, pass: false, message: '乙的第二条公开回复');
    harness.support.sidecar.queueDoneFor(b.handle, inputTokens: 3, outputTokens: 2);

    harness.support.sidecar.gateNextSendFor(a.handle);
    await harness.groups.send(groupId: harness.group.id, memberId: null, text: '触发');
    // 甲在途时乙先跑完并落公开行。
    await _waitFor(
      () =>
          harness.support.sidecar.awaitingGateCountFor(a.handle) == 1 &&
          harness.chainOf().steps.any((step) => step.memberId == b.id),
      '甲在途、乙已完成一轮',
    );
    final aFirstRequest = _requestsOf(harness, a).first['messagesJson'] as String;
    _obs('甲在途视图是否含乙的第一条公开回复',
        aFirstRequest.contains('乙的第一条公开回复'));
    expect(aFirstRequest, isNot(contains('乙的第一条公开回复')),
        reason: 'D3：起跑后同伴回复不得插入在途成员的视图（不做轮中重投影）');

    harness.support.sidecar.releaseGateFor(a.handle);
    // 等甲把自己的公开回复落库，再把链放完（乙第二轮 + 甲第三轮）。
    await harness.waitForChain(harness.group.id);
    final chain = harness.chainOf();
    _obs('链终态', '${chain.status}/${chain.stopReason} ${_stepView(chain.steps)}');
    final aRequests = _requestsOf(harness, a);
    final aLaterRequests = aRequests.skip(1).map((r) => r['messagesJson']).join('\n');
    _obs('甲后续请求是否含乙的公开回复',
        aLaterRequests.contains('乙的第一条公开回复'));
    expect(aLaterRequests, contains('乙的第一条公开回复'),
        reason: 'D3：成员下一次起跑装配时必须能看到在途期间同伴产生的公开回复（catch-up）');
    expect(chain.status, 'completed');
    await harness.dispose();
  }, timeout: Timeout(kParallelTimeout));

  test('2.4③ quiescent 自然收敛：全员 PASS 后不再发新请求、all_passed', () async {
    final harness = await GroupHarness.create(
        reactionsEnabled: true, parallelEnabled: true);
    final a = await harness.addMember('甲');
    final b = await harness.addMember('乙');
    for (final member in [a, b]) {
      harness.support.sidecar.queueGroupReactFor(member.handle, pass: true);
      harness.support.sidecar.queueDoneFor(member.handle, inputTokens: 1, outputTokens: 1);
    }
    await harness.groups.send(groupId: harness.group.id, memberId: null, text: '大家看下');
    final chain = await harness.waitForChain(harness.group.id);
    _obs('链终态', '${chain.status}/${chain.stopReason} rounds=${chain.rounds} '
        '${_stepView(chain.steps)}');
    expect(chain.status, 'completed');
    expect(chain.stopReason, 'all_passed');
    expect(chain.steps.length, 2, reason: '两名成员各一步 PASS');
    expect(chain.steps.every((step) => step.status == 'passed'), isTrue);
    expect(chain.rounds, 2, reason: '并行预算按成员起跑计：两名成员各消耗 1 份');
    final requestsAfter = harness.support.sidecar.sendRequests.length;
    await Future<void>.delayed(const Duration(milliseconds: 80));
    _obs('收敛后新增模型请求数',
        harness.support.sidecar.sendRequests.length - requestsAfter);
    expect(harness.support.sidecar.sendRequests.length, requestsAfter,
        reason: 'quiescent 后不得再发出新的模型请求');
    await harness.dispose();
  }, timeout: Timeout(kParallelTimeout));

  test('2.4④ 预算耗尽只停新、在途跑完：round_cap 且不再启动新成员', () async {
    final harness = await GroupHarness.create(
        reactionsEnabled: true, parallelEnabled: true, maxRounds: 1);
    final a = await harness.addMember('甲');
    final b = await harness.addMember('乙');
    harness.support.sidecar
        .queueGroupReactFor(a.handle, pass: false, message: '甲的长任务结论');
    harness.support.sidecar.queueDoneFor(a.handle, inputTokens: 3, outputTokens: 2);
    // 乙若被错误启动会拿到这条 PASS —— 出现乙的请求即证明"预算没闸住新启动"。
    harness.support.sidecar.queueGroupReactFor(b.handle, pass: true);
    harness.support.sidecar.queueDoneFor(b.handle, inputTokens: 1, outputTokens: 1);

    harness.support.sidecar.gateNextSendFor(a.handle);
    await harness.groups.send(groupId: harness.group.id, memberId: null, text: '开始');
    await _waitFor(
      () => harness.support.sidecar.awaitingGateCountFor(a.handle) == 1,
      '甲的长任务在途',
    );
    _obs('预算=1 时乙的模型请求数', _requestsOf(harness, b).length);
    expect(_requestsOf(harness, b), isEmpty,
        reason: '预算 1 已被甲消耗：乙不得起跑');
    harness.support.sidecar.releaseGateFor(a.handle);
    final chain = await harness.waitForChain(harness.group.id);
    _obs('链终态', '${chain.status}/${chain.stopReason} rounds=${chain.rounds} '
        '${_stepView(chain.steps)}');
    expect(chain.status, 'completed');
    expect(chain.stopReason, 'round_cap');
    expect(chain.steps.single.memberId, a.id);
    expect(chain.steps.single.status, 'replied',
        reason: '在途的甲必须跑到完成（自动预算绝不取消在途）');
    expect(_requestsOf(harness, b), isEmpty, reason: 'drain 后也不得再启动新成员');
    await harness.dispose();
  }, timeout: Timeout(kParallelTimeout));

  test('2.4⑤ 失败隔离：甲失败乙丙照常；Error 行不成新刺激；部分失败可辨', () async {
    final harness = await GroupHarness.create(
        reactionsEnabled: true, parallelEnabled: true);
    final a = await harness.addMember('甲');
    final b = await harness.addMember('乙');
    final c = await harness.addMember('丙');
    // 甲：第一轮 provider 硬失败（会写公开 Error 行），第二轮 PASS。
    harness.support.sidecar.queueDoneFor(a.handle,
        code: 1, error: 'provider boom');
    harness.support.sidecar.queueGroupReactFor(a.handle, pass: true);
    harness.support.sidecar.queueDoneFor(a.handle, inputTokens: 1, outputTokens: 1);
    // 乙：第一轮回复，第二轮 PASS。
    harness.support.sidecar
        .queueGroupReactFor(b.handle, pass: false, message: '乙照常回复');
    harness.support.sidecar.queueDoneFor(b.handle, inputTokens: 3, outputTokens: 2);
    harness.support.sidecar.queueGroupReactFor(b.handle, pass: true);
    harness.support.sidecar.queueDoneFor(b.handle, inputTokens: 1, outputTokens: 1);
    // 丙：两轮 PASS。
    for (var i = 0; i < 2; i++) {
      harness.support.sidecar.queueGroupReactFor(c.handle, pass: true);
      harness.support.sidecar.queueDoneFor(c.handle, inputTokens: 1, outputTokens: 1);
    }

    await harness.groups.send(groupId: harness.group.id, memberId: null, text: '开始');
    final chain = await harness.waitForChain(harness.group.id);
    _obs('链终态', '${chain.status}/${chain.stopReason} ${_stepView(chain.steps)}');
    _obs('turn.failed 事件',
        harness.turnFailedEvents.map((event) => '${event.step.memberId}/${event.step.error}').toList());

    expect(chain.status, isNot('failed'),
        reason: 'D5：单个成员失败不得中止整链');
    expect(chain.steps.any((step) => step.memberId == a.id && step.status == 'failed'),
        isTrue,
        reason: '甲的失败必须记在该成员的 step 上（memberId + 原因）');
    final failedStep = chain.steps
        .firstWhere((step) => step.memberId == a.id && step.status == 'failed');
    expect('${failedStep.error}', contains('provider boom'));
    expect(
        harness.turnFailedEvents
            .any((event) => event.step.memberId == a.id),
        isTrue,
        reason: 'turn.failed 必须带 memberId（可归因）');
    expect(chain.steps.any((step) => step.memberId == b.id && step.status == 'replied'),
        isTrue, reason: '乙丙照常运行');
    expect(chain.steps.any((step) => step.memberId == c.id), isTrue);

    // Error 行不成新刺激：没有任何 step 的 triggerSeq 指向那条公开 Error 行。
    final rows = _publicRows(await _rowsOf(harness));
    final errorRows = [
      for (final row in rows)
        if (row.content.startsWith('Error:')) row,
    ];
    _obs('公开 Error 行', errorRows.map((row) => 'seq=${row.seq} ${row.content}').toList());
    expect(errorRows, isNotEmpty, reason: 'provider 失败会写公开 Error 行（fixture 口径）');
    final errorSeq = errorRows.first.seq;
    expect(chain.steps.any((step) => step.triggerSeq == errorSeq), isFalse,
        reason: 'D5：Error 公开行不得成为新刺激');
    // 部分失败可辨：终态仍是 completed，但 steps 里带成员级失败记录。
    expect(chain.status, 'completed');
    expect(chain.steps.where((step) => step.isFailure).length, 1);
    await harness.dispose();
  }, timeout: Timeout(kParallelTimeout));

  test('2.4⑥ 取消停在途：全部在途成员取消、不再启动新成员、链 cancelled', () async {
    final harness = await GroupHarness.create(
        reactionsEnabled: true, parallelEnabled: true);
    final a = await harness.addMember('甲');
    final b = await harness.addMember('乙');
    for (final member in [a, b]) {
      harness.support.sidecar
          .queueGroupReactFor(member.handle, pass: false, message: '${member.name}的回复');
      harness.support.sidecar.queueDoneFor(member.handle, inputTokens: 1, outputTokens: 1);
    }
    harness.support.sidecar.gateNextSendFor(a.handle);
    harness.support.sidecar.gateNextSendFor(b.handle);
    await harness.groups.send(groupId: harness.group.id, memberId: null, text: '开始');
    await _waitFor(
      () =>
          harness.support.sidecar.awaitingGateCountFor(a.handle) == 1 &&
          harness.support.sidecar.awaitingGateCountFor(b.handle) == 1,
      '甲乙都在途',
    );
    final outcome = await harness.groups.cancel(harness.group.id);
    _obs('取消回包', outcome.toJson());
    expect(outcome.cancelled, isTrue);
    expect(outcome.reactionChainStopped, isTrue);
    // 放行被挂住的 send，让在途回合按"已取消"收尾。
    harness.support.sidecar.releaseGateFor(a.handle);
    harness.support.sidecar.releaseGateFor(b.handle);
    final chain = await harness.waitForChain(harness.group.id);
    _obs('链终态', '${chain.status}/${chain.stopReason} ${_stepView(chain.steps)}');
    expect(chain.status, 'cancelled');
    expect(
        harness.support.sidecar.cancelHandles.toSet(),
        containsAll([a.handle, b.handle]),
        reason: '组级取消必须取消全部在途成员（两个成员句柄都收到 cancel）');
    expect(chain.steps.length, 2);
    expect(chain.steps.every((step) => step.status == 'cancelled'), isTrue);
    await harness.dispose();
  }, timeout: Timeout(kParallelTimeout));

  test('2.4⑦ 开关关闭走串行路径：同一时刻至多一个成员在跑', () async {
    final harness = await GroupHarness.create(
        reactionsEnabled: true, parallelEnabled: false);
    final a = await harness.addMember('甲');
    final b = await harness.addMember('乙');
    harness.support.sidecar
        .queueGroupReactFor(a.handle, pass: false, message: '甲的回复');
    harness.support.sidecar.queueDoneFor(a.handle, inputTokens: 2, outputTokens: 1);
    // 串行：第一轮甲回复、乙 PASS；第二轮乙回应甲的公开回复、再 PASS 收敛。
    for (var i = 0; i < 2; i++) {
      harness.support.sidecar.queueGroupReactFor(b.handle, pass: true);
      harness.support.sidecar.queueDoneFor(b.handle, inputTokens: 1, outputTokens: 1);
    }

    harness.support.sidecar.gateNextSendFor(a.handle);
    await harness.groups.send(groupId: harness.group.id, memberId: null, text: '开始');
    await _waitFor(
      () => harness.support.sidecar.awaitingGateCountFor(a.handle) == 1,
      '甲在途',
    );
    _obs('串行组甲的 runningMemberIds', harness.groups.runningMemberIdsOf(harness.group.id));
    expect(harness.groups.runningMemberIdsOf(harness.group.id), [a.id],
        reason: '串行组同一时刻至多一个成员在跑（单数语义）');
    expect(_requestsOf(harness, b), isEmpty,
        reason: '串行组乙必须等甲这一轮结束才被规划');
    harness.support.sidecar.releaseGateFor(a.handle);
    final chain = await harness.waitForChain(harness.group.id);
    _obs('串行链终态', '${chain.status}/${chain.stopReason} ${_stepView(chain.steps)}');
    expect(chain.status, 'completed');
    expect(chain.steps.first.memberId, a.id);
    await harness.dispose();
  }, timeout: Timeout(kParallelTimeout));

  test('2.1 并行开启 + 自发反应关闭：安静态仍走 speaker 定向轮、不产生反应轮', () async {
    final harness = await GroupHarness.create(
        reactionsEnabled: false, parallelEnabled: true);
    final a = await harness.addMember('甲');
    final b = await harness.addMember('乙');
    harness.support.sidecar.queueChunkFor(a.handle, '甲的回答');
    harness.support.sidecar.queueDoneFor(a.handle, inputTokens: 2, outputTokens: 1);
    await harness.groups
        .send(groupId: harness.group.id, memberId: a.id, text: '甲说一下');
    final chain = await harness.waitForChain(harness.group.id);
    _obs('安静态链', '${chain.status}/${chain.stopReason} ${_stepView(chain.steps)}');
    expect(chain.status, 'completed');
    expect(chain.steps.length, 1, reason: '关闭态没有反应轮，只有被点名的 speaker 一轮');
    expect(chain.steps.single.memberId, a.id);
    expect(chain.steps.single.source, 'speaker');
    expect(chain.steps.single.status, 'replied');
    expect(chain.rounds, 0, reason: '定向轮不计数');
    expect(_requestsOf(harness, b), isEmpty, reason: '没有被点名的成员不得被启动');
    await harness.dispose();
  }, timeout: Timeout(kParallelTimeout));

  test('2.3 全员失败才 failed：两名成员都硬失败 ⇒ failed 收尾（可归因）', () async {
    final harness = await GroupHarness.create(
        reactionsEnabled: true, parallelEnabled: true);
    final a = await harness.addMember('甲');
    final b = await harness.addMember('乙');
    for (final member in [a, b]) {
      harness.support.sidecar.queueDoneFor(member.handle,
          code: 1, error: 'provider boom ${member.name}');
    }
    await harness.groups.send(groupId: harness.group.id, memberId: null, text: '开始');
    final chain = await harness.waitForChain(harness.group.id);
    _obs('链终态', '${chain.status}/${chain.stopReason}/${chain.error} '
        '${_stepView(chain.steps)}');
    expect(chain.status, 'failed');
    expect(chain.stopReason, 'failed');
    expect(chain.error, isNotNull);
    expect(chain.steps.where((step) => step.isFailure).length, 2);
    expect(harness.turnFailedEvents.length, 2);
    await harness.dispose();
  }, timeout: Timeout(kParallelTimeout));

  test('2.3 带 memberId 取消并行在途成员：取消该成员同时停整链', () async {
    final harness = await GroupHarness.create(
        reactionsEnabled: true, parallelEnabled: true);
    final a = await harness.addMember('甲');
    final b = await harness.addMember('乙');
    for (final member in [a, b]) {
      harness.support.sidecar
          .queueGroupReactFor(member.handle, pass: false, message: '${member.name}的回复');
      harness.support.sidecar.queueDoneFor(member.handle, inputTokens: 1, outputTokens: 1);
    }
    harness.support.sidecar.gateNextSendFor(a.handle);
    harness.support.sidecar.gateNextSendFor(b.handle);
    await harness.groups.send(groupId: harness.group.id, memberId: null, text: '开始');
    await _waitFor(
      () =>
          harness.support.sidecar.awaitingGateCountFor(a.handle) == 1 &&
          harness.support.sidecar.awaitingGateCountFor(b.handle) == 1,
      '甲乙都在途',
    );
    final outcome = await harness.groups.cancel(harness.group.id, memberId: a.id);
    _obs('带 memberId 的取消回包', outcome.toJson());
    expect(outcome.cancelled, isTrue);
    expect(outcome.memberId, a.id);
    expect(outcome.reactionChainStopped, isTrue,
        reason: 'D2：取消在途成员同时停整链（其余在途一并取消、不再启动新成员）');
    harness.support.sidecar.releaseGateFor(a.handle);
    harness.support.sidecar.releaseGateFor(b.handle);
    final chain = await harness.waitForChain(harness.group.id);
    _obs('链终态', '${chain.status}/${chain.stopReason} ${_stepView(chain.steps)}');
    expect(chain.status, 'cancelled');
    await harness.dispose();
  }, timeout: Timeout(kParallelTimeout));
}
