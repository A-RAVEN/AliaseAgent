// 群主与发言路由的**调度行为**集成验收（change `group-smart-routing` 任务 3.5 ①–⑪）。
//
// 形态：`GroupHarness`（真 SQLite + 假 sidecar + 真 GroupService/Agent + 临时隔离目录）。
// 路由调用走 sidecar 网关，所以在假 sidecar 里按**独立 handle**`<groupId>::_router`
// 排队事件——与成员轮分开，能精确数出「路由调用了几次、成员起了几个」。
//
// 异步契约：`group.send` 只返回 `started`；**所有断言前必须先 `waitForChain()` 等终态**
// （链没跑完就断言会查到半步现场，清理时还会销毁仍在跑的侧车）。
//
// 假 sidecar 的事件选取规则（既有）：某 handle 有排队事件就只消费它自己的；**排空了
// 会回落到全局队列**。所以每个用例都按预期「这条触发会被路由几次」精确排队。
import 'package:flutter_test/flutter_test.dart';

import 'package:alias_agent/models/group_member.dart';
import 'package:alias_agent/services/group_router.dart';
import 'package:alias_agent/services/group_service.dart';

import 'group_harness.dart';

void _obs(String label, Object? value) {
  // ignore: avoid_print
  print('[OBS] $label: $value');
}

List<String> _stepView(List<GroupSendStep> steps) => [
      for (final step in steps)
        '${step.source}/${step.status}/member=${step.memberId}/trigger=${step.triggerSeq}',
    ];

/// 一个成员收到的模型请求（按 handle 过滤）。
int _requestCountOf(GroupHarness harness, GroupMember member) => harness
    .support.sidecar.sendRequests
    .where((request) => request.handle == member.handle)
    .length;

/// 路由调用收到的模型请求（独立 handle；D2 的误伤面隔离证据）。
List<
    ({
      String handle,
      String systemPrompt,
      String messagesJson,
      String toolsJson,
    })> _routerRequests(GroupHarness harness) => [
      for (final request in harness.support.sidecar.sendRequests)
        if (request.handle == GroupRouter.handleFor(harness.group.id)) request,
    ];

/// 排一次路由回复（独立 handle）。[text] 就是模型输出的原文。
void _queueRouter(GroupHarness harness, String text,
    {int inputTokens = 5, int outputTokens = 3}) {
  final handle = GroupRouter.handleFor(harness.group.id);
  harness.support.sidecar.queueChunkFor(handle, text);
  harness.support.sidecar.queueDoneFor(handle,
      inputTokens: inputTokens, outputTokens: outputTokens);
}

/// 排一个成员的沉默（`group_react {pass: true}`）——不产生公开行，最省心。
void _queuePass(GroupHarness harness, GroupMember member,
    {int inputTokens = 4, int outputTokens = 2}) {
  harness.support.sidecar.queueGroupReactFor(member.handle, pass: true);
  harness.support.sidecar.queueDoneFor(member.handle,
      inputTokens: inputTokens, outputTokens: outputTokens);
}

/// 排一个成员的公开回复（产生公开行 ⇒ 推进触发）。
void _queueReply(GroupHarness harness, GroupMember member, String text) {
  harness.support.sidecar
      .queueGroupReactFor(member.handle, pass: false, message: text);
  harness.support.sidecar.queueDoneFor(member.handle,
      inputTokens: 6, outputTokens: 4);
}

/// 建一个「开启自发反应 + 串行」的 3 人组（甲乙丙），可选设群主。
Future<
    ({
      GroupHarness harness,
      GroupMember a,
      GroupMember b,
      GroupMember c,
    })> _threeMemberGroup({
  bool reactionsEnabled = true,
  bool parallelEnabled = false,
  String? ownerName,
  int? maxRounds,
}) async {
  final harness = await GroupHarness.create(
    reactionsEnabled: reactionsEnabled,
    parallelEnabled: parallelEnabled,
    maxRounds: maxRounds,
  );
  final a = await harness.addMember('甲');
  final b = await harness.addMember('乙');
  final c = await harness.addMember('丙');
  if (ownerName != null) {
    final owner = {'甲': a, '乙': b, '丙': c}[ownerName]!;
    await harness.groups.updateOwnerMember(harness.group.id, owner.id);
  }
  return (harness: harness, a: a, b: b, c: c);
}

void main() {
  test('3.5① 指定群主后路由收窄：只选中的成员起跑，其余零调用零预算', () async {
    final env = await _threeMemberGroup(ownerName: '甲');
    final harness = env.harness;
    _queueRouter(harness, '{"react": ["丙"]}', inputTokens: 11, outputTokens: 4);
    _queuePass(harness, env.c);

    final started = await harness.groups
        .send(groupId: harness.group.id, memberId: null, text: '只与丙负责的模块相关');
    expect(started.status, 'started');
    final chain = await harness.waitForChain();
    _obs('链终态', '${chain.status}/${chain.stopReason} rounds=${chain.rounds} '
        '${_stepView(chain.steps)}');
    _obs('路由决策', [for (final d in chain.routingDecisions) d.toJson()]);
    _obs('每成员模型请求数', {
      '甲': _requestCountOf(harness, env.a),
      '乙': _requestCountOf(harness, env.b),
      '丙': _requestCountOf(harness, env.c),
      'router': _routerRequests(harness).length,
    });

    expect(chain.status, 'completed');
    expect(chain.stopReason, 'all_passed');
    expect(chain.rounds, 1, reason: '只有丙起跑：串行一轮、预算 1');
    expect(_requestCountOf(harness, env.c), 1, reason: '丙必须起跑');
    expect(_requestCountOf(harness, env.a), 0,
        reason: '群主没被自己的路由选中 ⇒ 零调用（群主也是普通成员）');
    expect(_requestCountOf(harness, env.b), 0, reason: '未选中成员零调用零预算');
    expect(_routerRequests(harness).length, 1, reason: '一条触发一次路由调用');

    final decision = chain.routingDecisions.single;
    expect(decision.ownerMemberId, env.a.id);
    expect(decision.selectedMemberIds, [env.c.id]);
    expect(decision.fallback, isFalse);
    expect(decision.model, 'test-model');
    expect(decision.inputTokens, 11, reason: '路由 token 计量入决策');
    expect(decision.outputTokens, 4);
    expect(decision.triggerSeq, isNotNull);
    await harness.dispose();
  });

  test('3.5② mention 覆盖与作用域：首个反应轮必应排最前，第 2 轮起不再强制', () async {
    final env = await _threeMemberGroup(ownerName: '甲');
    final harness = env.harness;
    // 触发 T1（用户消息）：路由只选丙。
    _queueRouter(harness, '{"react": ["丙"]}');
    // 第一轮：乙（mention 强制，绕过路由）先回复 → T2；丙（路由选中）回复 → T3。
    _queueReply(harness, env.b, '乙的回复');
    _queueReply(harness, env.c, '丙的回复');
    // 第二轮触发 = T3（丙的回复，作者丙）：路由只选乙。
    _queueRouter(harness, '{"react": ["乙"]}');
    _queuePass(harness, env.b);

    await harness.groups.send(
        groupId: harness.group.id, memberId: null, text: '@乙 你说说这条');
    final chain = await harness.waitForChain();
    _obs('链终态', '${chain.status}/${chain.stopReason} rounds=${chain.rounds} '
        '${_stepView(chain.steps)}');
    _obs('路由决策数', chain.routingDecisions.length);

    final bSteps = [
      for (final step in chain.steps)
        if (step.memberId == env.b.id) step,
    ];
    _obs('乙的步骤', _stepView(bSteps));
    expect(bSteps.first.source, 'mention',
        reason: '首个反应轮：被 @ 的乙必须无条件并入且排最前');
    expect(bSteps.first.status, 'replied');
    expect(bSteps.last.source, 'reaction',
        reason: '后续反应轮不再因该次点名强制（作用域 = 首个反应轮，消费一次即清空）');
    expect(bSteps.length, 2, reason: '乙只在第一轮被强制一次、在 T3 被路由选中一次');
    expect(chain.routingDecisions.length, 2,
        reason: '两条触发（用户消息 + 丙的回复）各一次路由；同一触发不重复路由');
    expect(_requestCountOf(harness, env.a), 0, reason: '群主未被选中 ⇒ 零调用');
    expect(chain.rounds, 2);
    await harness.dispose();
  });

  test('3.5③ 定向轮零路由调用：speaker 定向轮与安静态 @mention 定向轮都不经过路由', () async {
    // (a) 安静态（自发反应关闭）+ @mention：只有强制轮，没有反应轮 ⇒ 零路由调用。
    final quiet = await _threeMemberGroup(
        reactionsEnabled: false, ownerName: '甲');
    _queueReply(quiet.harness, quiet.b, '乙的定向回复');
    await quiet.harness.groups.send(
        groupId: quiet.harness.group.id, memberId: null, text: '@乙 安静态定向');
    final quietChain = await quiet.harness.waitForChain();
    _obs('安静态链', '${quietChain.status}/${quietChain.stopReason} '
        '${_stepView(quietChain.steps)}');
    _obs('安静态路由请求数', _routerRequests(quiet.harness).length);
    expect(quietChain.steps.single.source, 'mention');
    expect(_routerRequests(quiet.harness), isEmpty,
        reason: '安静态 @mention 定向轮 MUST NOT 经过路由');
    expect(quietChain.routingDecisions, isEmpty);
    await quiet.harness.dispose();

    // (b) 开启态 + speaker 定向轮：定向轮本身先跑，路由只可能发生在它之后的反应轮。
    final open = await _threeMemberGroup(ownerName: '甲');
    open.harness.support.sidecar.gateNextSend();
    await open.harness.groups.send(
        groupId: open.harness.group.id, memberId: open.a.id, text: '甲先说一句');
    final deadline = DateTime.now().add(const Duration(seconds: 5));
    while (open.harness.support.sidecar.sendRequests.isEmpty) {
      if (DateTime.now().isAfter(deadline)) {
        throw StateError('等 speaker 定向轮的模型请求超时');
      }
      await Future<void>.delayed(const Duration(milliseconds: 2));
    }
    final first = open.harness.support.sidecar.sendRequests.first;
    _obs('第一个模型请求的 handle', first.handle);
    expect(first.handle, open.a.handle,
        reason: '开启态 speaker 定向轮先跑成员轮，不经过路由');
    await open.harness.groups.cancel(open.harness.group.id);
    open.harness.support.sidecar.releaseGate();
    await open.harness.waitForChain();
    expect(_routerRequests(open.harness), isEmpty,
        reason: '链在定向轮就被取消：全程不应有路由调用');
    await open.harness.dispose();
  });

  test('3.5④ 路由选空 ⇒ 无成员起跑，链 all_passed，决策记空数组', () async {
    final env = await _threeMemberGroup(ownerName: '甲');
    final harness = env.harness;
    _queueRouter(harness, '{"react": []}');

    await harness.groups
        .send(groupId: harness.group.id, memberId: null, text: '大家怎么看这个无关的闲聊');
    final chain = await harness.waitForChain();
    _obs('链终态', '${chain.status}/${chain.stopReason} rounds=${chain.rounds} '
        '${_stepView(chain.steps)}');
    _obs('路由决策', [for (final d in chain.routingDecisions) d.toJson()]);
    expect(chain.status, 'completed');
    expect(chain.stopReason, 'all_passed', reason: '路由选空是自然收敛，不是 no_members');
    expect(chain.steps, isEmpty);
    expect(chain.rounds, 0);
    expect(chain.routingDecisions.single.selectedMemberIds, isEmpty);
    expect(chain.routingDecisions.single.reason, isNotNull, reason: '选空要说明');
    expect(_requestCountOf(harness, env.a), 0);
    expect(_requestCountOf(harness, env.b), 0);
    expect(_requestCountOf(harness, env.c), 0);
    await harness.dispose();
  });

  test('3.5⑤ 非法输出纠正重试后仍非法 ⇒ 降级全员（fallback + reason）且链不失败', () async {
    final env = await _threeMemberGroup(ownerName: '甲');
    final harness = env.harness;
    // 首次 + 2 次纠正 = 3 次，全部非法 ⇒ 降级全员。
    for (var i = 0; i < 3; i++) {
      _queueRouter(harness, '我认为应该由乙回应');
    }
    _queuePass(harness, env.a);
    _queuePass(harness, env.b);
    _queuePass(harness, env.c);

    await harness.groups
        .send(groupId: harness.group.id, memberId: null, text: '这条消息谁能处理');
    final chain = await harness.waitForChain();
    _obs('链终态', '${chain.status}/${chain.stopReason} rounds=${chain.rounds} '
        '${_stepView(chain.steps)}');
    _obs('降级决策', chain.routingDecisions.single.toJson());
    expect(chain.status, 'completed', reason: '路由失败不得让链 failed（D4）');
    expect(chain.stopReason, 'all_passed');
    final decision = chain.routingDecisions.single;
    expect(decision.fallback, isTrue);
    expect(decision.reason, contains('非法'));
    expect(decision.selectedMemberIds.toSet(),
        {env.a.id, env.b.id, env.c.id},
        reason: '降级 = 全员可反应');
    expect(_routerRequests(harness).length, 3, reason: '首次 + kMaxGroupReactRetries(=2)');
    expect(_requestCountOf(harness, env.a), 1);
    expect(_requestCountOf(harness, env.b), 1);
    expect(_requestCountOf(harness, env.c), 1);
    expect(chain.rounds, 1, reason: '串行：三名成员在同一反应轮内跑完');
    await harness.dispose();
  });

  test('3.5⑥ 预算分模式：并行选中 2 人 rounds=2；串行同批 2 人 rounds=1', () async {
    // 并行：每起跑一名自愿成员计 1。
    final parallel = await _threeMemberGroup(
        parallelEnabled: true, ownerName: '甲', maxRounds: 2);
    _queueRouter(parallel.harness, '{"react": ["乙", "丙"]}');
    _queuePass(parallel.harness, parallel.b);
    _queuePass(parallel.harness, parallel.c);
    await parallel.harness.groups.send(
        groupId: parallel.harness.group.id, memberId: null, text: '乙和丙都相关');
    final parallelChain = await parallel.harness.waitForChain();
    _obs('并行链', '${parallelChain.status}/${parallelChain.stopReason} '
        'rounds=${parallelChain.rounds} ${_stepView(parallelChain.steps)}');
    expect(parallelChain.rounds, 2,
        reason: '并行模式：每起跑一名成员计 1（路由调用本身不计）');
    expect(parallelChain.stopReason, 'all_passed');
    expect(parallelChain.routingDecisions.single.fallback, isFalse);
    expect(_requestCountOf(parallel.harness, parallel.a), 0,
        reason: '群主未被选中');
    await parallel.harness.dispose();

    // 串行：同一反应轮跑完该批全部选中成员只计 1 轮（既有口径逐字不变）。
    // 路由输出「先丙后乙」⇒ 起跑顺序也必须是丙 → 乙（输出有序 = 优先级，D2）。
    final serial = await _threeMemberGroup(ownerName: '甲', maxRounds: 2);
    _queueRouter(serial.harness, '{"react": ["丙", "乙"]}');
    _queuePass(serial.harness, serial.b);
    _queuePass(serial.harness, serial.c);
    await serial.harness.groups.send(
        groupId: serial.harness.group.id, memberId: null, text: '乙和丙都相关');
    final serialChain = await serial.harness.waitForChain();
    _obs('串行链', '${serialChain.status}/${serialChain.stopReason} '
        'rounds=${serialChain.rounds} ${_stepView(serialChain.steps)}');
    expect(serialChain.rounds, 1,
        reason: '串行模式：一轮跑完乙丙两人只计 1 轮（既有口径）');
    expect(serialChain.steps.length, 2);
    expect(serialChain.steps.map((step) => step.memberId).toList(),
        [serial.c.id, serial.b.id],
        reason: '路由输出的顺序 = 起跑优先级（先丙后乙）');
    await serial.harness.dispose();
  });

  test('3.5⑦ 群主自己被路由选中照常反应、可 PASS；被 @ 时按 mention 强制口径', () async {
    // (a) 群主被选中：照常起跑、可 PASS，不因是群主而必答。
    final selected = await _threeMemberGroup(ownerName: '甲');
    _queueRouter(selected.harness, '{"react": ["甲"]}');
    _queuePass(selected.harness, selected.a);
    await selected.harness.groups.send(
        groupId: selected.harness.group.id, memberId: null, text: '甲自己负责的事');
    final selectedChain = await selected.harness.waitForChain();
    _obs('群主被选中链', '${selectedChain.status}/${selectedChain.stopReason} '
        '${_stepView(selectedChain.steps)}');
    final ownerStep = selectedChain.steps.single;
    expect(ownerStep.memberId, selected.a.id);
    expect(ownerStep.source, 'reaction');
    expect(ownerStep.status, 'passed', reason: '群主也是普通成员：可 PASS');
    expect(selectedChain.rounds, 1, reason: '群主起跑照常计预算');
    expect(selectedChain.routingDecisions.single.ownerMemberId, selected.a.id);
    await selected.harness.dispose();

    // (b) 群主被 @：mention 强制口径（forced_pass 记失败，不是「已回应」）。
    final forced = await _threeMemberGroup(ownerName: '甲');
    _queueRouter(forced.harness, '{"react": []}');
    _queuePass(forced.harness, forced.a);
    await forced.harness.groups.send(
        groupId: forced.harness.group.id, memberId: null, text: '@甲 你来解释一下');
    final forcedChain = await forced.harness.waitForChain();
    _obs('群主被 @ 链', '${forcedChain.status}/${forcedChain.stopReason} '
        '${_stepView(forcedChain.steps)}');
    final mentionStep = forcedChain.steps.single;
    expect(mentionStep.source, 'mention');
    expect(mentionStep.memberId, forced.a.id);
    expect(mentionStep.status, 'forced_pass',
        reason: 'mention 强制轮 pass=true ⇒ forced_pass（既有口径：记失败）');
    expect(forcedChain.status, 'completed', reason: 'forced_pass 不是整轮 failed');
    expect(forcedChain.rounds, 1);
    await forced.harness.dispose();
  });

  test('3.5⑧ 移除群主级联清空（正常路径 / 直接软删 / addMember 回滚不误清）', () async {
    final env = await _threeMemberGroup(ownerName: '甲');
    final harness = env.harness;

    // 正常路径：removeMember(群主) ⇒ 会话列清空。
    await harness.groups.removeMember(harness.group.id, env.a.id);
    final afterRemove = await harness.support.sessionRepo.get(harness.group.id);
    final groupRow = (await harness.support.sessionRepo.list())
        .firstWhere((row) => row.id == harness.group.id);
    _obs('移除群主后 ownerMemberId', '${afterRemove?.ownerMemberId} / ${groupRow.ownerMemberId}');
    expect(afterRemove?.ownerMemberId, isNull,
        reason: 'removeMember ⇒ owner_member_id 同事务清空');

    // 直接软删（覆盖到 softRemove 的全部调用点）⇒ 同样清空。
    await harness.groups.updateOwnerMember(harness.group.id, env.b.id);
    expect((await harness.support.sessionRepo.get(harness.group.id))!.ownerMemberId,
        env.b.id);
    await harness.members.softRemove(env.b.id);
    _obs('直接软删后 ownerMemberId',
        (await harness.support.sessionRepo.get(harness.group.id))!.ownerMemberId);
    expect((await harness.support.sessionRepo.get(harness.group.id))!.ownerMemberId,
        isNull, reason: '清空下沉在 softRemove：任何软删路径都不留悬空群主');

    // addMember 失败回滚路径：软删的是**新成员**，不得误清已存在的群主。
    await harness.groups.updateOwnerMember(harness.group.id, env.c.id);
    harness.support.sidecar.nextEnsureContextError = 'boom-instance';
    Object? addError;
    try {
      await harness.addMember('丁');
    } catch (error) {
      addError = error;
    }
    _obs('加成员失败', addError);
    expect(addError, isNotNull, reason: '建实例失败必须显式失败');
    final afterRollback = await harness.support.sessionRepo.get(harness.group.id);
    _obs('回滚后 ownerMemberId', afterRollback?.ownerMemberId);
    expect(afterRollback?.ownerMemberId, env.c.id,
        reason: '回滚软删的是新成员：不得清掉别人的群主身份');
    final members = await harness.members.listByGroup(harness.group.id);
    expect(members.where((m) => m.name == '丁').single.isRemoved, isTrue,
        reason: '回滚路径确实软删了新成员（否则本用例没走到那条路径）');
    await harness.dispose();
  });

  test('3.5⑨ 换群主模板走「先停链」级联，下一条链按新生效配置路由', () async {
    final env = await _threeMemberGroup(ownerName: '甲');
    final harness = env.harness;

    // 起一条链并挂住（路由调用本身被挂住），链中给群主换模板。
    _queueRouter(harness, '{"react": ["乙"]}');
    harness.support.sidecar.gateNextSend();
    await harness.groups
        .send(groupId: harness.group.id, memberId: null, text: '第一段触发');
    final deadline = DateTime.now().add(const Duration(seconds: 5));
    while (harness.support.sidecar.sendRequests.isEmpty) {
      if (DateTime.now().isAfter(deadline)) {
        throw StateError('等第一段的路由请求超时');
      }
      await Future<void>.delayed(const Duration(milliseconds: 2));
    }
    // 第一段的路由请求已经发出（因为链先从触发起步）。
    final firstRouter = _routerRequests(harness).first;
    _obs('换模板前路由 systemPrompt 片段', firstRouter.systemPrompt.split('\n').first);
    expect(firstRouter.systemPrompt, contains('你是测试模板。'));

    await harness.groups.updateMember(
      groupId: harness.group.id,
      memberId: env.a.id,
      templateName: 'narrow',
    );
    harness.support.sidecar.releaseGate();
    final stopped = await harness.waitForChain();
    _obs('结构操作后的链终态', '${stopped.status}/${stopped.stopReason}');
    expect(stopped.status, 'cancelled',
        reason: '链中编辑成员 ⇒ 既有「先停链再执行」级联（不是组设置 busy）');

    // 下一条链：路由按新模板的生效配置执行（新提示词）。
    _queueRouter(harness, '{"react": []}');
    await harness.groups
        .send(groupId: harness.group.id, memberId: null, text: '第二段触发');
    final second = await harness.waitForChain();
    _obs('第二段链', '${second.status}/${second.stopReason} '
        '${_stepView(second.steps)}');
    final routerRequests = _routerRequests(harness);
    _obs('换模板后的路由 systemPrompt 片段',
        routerRequests.last.systemPrompt.split('\n').first);
    expect(routerRequests.last.systemPrompt, contains('你是窄窗口模板。'),
        reason: '下一条链的路由必须用群主的新生效提示词（换模板 = 换编排大脑）');
    expect(second.routingDecisions.single.ownerMemberId, env.a.id);
    await harness.dispose();
  });

  test('3.5⑩ 无群主走现状：无路由调用、无 routingDecisions、全员起跑（回归）', () async {
    final env = await _threeMemberGroup();
    final harness = env.harness;
    _queuePass(harness, env.a);
    _queuePass(harness, env.b);
    _queuePass(harness, env.c);

    await harness.groups
        .send(groupId: harness.group.id, memberId: null, text: '无群主时的一条消息');
    final chain = await harness.waitForChain();
    _obs('无群主链', '${chain.status}/${chain.stopReason} rounds=${chain.rounds} '
        '${_stepView(chain.steps)}');
    _obs('每成员模型请求数', {
      '甲': _requestCountOf(harness, env.a),
      '乙': _requestCountOf(harness, env.b),
      '丙': _requestCountOf(harness, env.c),
      'router': _routerRequests(harness).length,
    });
    expect(_routerRequests(harness), isEmpty, reason: '无群主 = 无路由调用');
    expect(chain.routingDecisions, isEmpty, reason: '无群主 = 无 routingDecisions 记录');
    expect(chain.steps.length, 3, reason: '既有全员规则：三名成员都进本轮');
    expect(chain.rounds, 1);
    expect(_requestCountOf(harness, env.a), 1);
    expect(_requestCountOf(harness, env.b), 1);
    expect(_requestCountOf(harness, env.c), 1);
    await harness.dispose();
  });

  test('3.5⑪ 身份锚守卫：路由请求里没有模板名，只有显示名', () async {
    // 用一个名字独特的模板，才能证明"模板名真的没进请求"（general 可能偶然出现在正文里）。
    final env = await _threeMemberGroup(ownerName: '甲');
    final harness = env.harness;
    final unique = await harness.groups.addMember(
        groupId: harness.group.id, name: '丁', templateName: 'narrow');
    _queueRouter(harness, '{"react": ["丁"]}');
    _queuePass(harness, unique);

    await harness.groups
        .send(groupId: harness.group.id, memberId: null, text: '与丁相关的一条消息');
    await harness.waitForChain();
    final request = _routerRequests(harness).single;
    final payload =
        '${request.systemPrompt}\n${request.messagesJson}\n${request.toolsJson}';
    _obs('路由请求 handle', request.handle);
    _obs('路由请求 payload 是否含模板名 narrow',
        payload.contains('narrow'));
    _obs('路由请求 payload 是否含模板名 general',
        payload.contains('general'));
    expect(payload, isNot(contains('narrow')),
        reason: '模板名 MUST NOT 进模型请求（身份锚口径）');
    expect(payload, isNot(contains('general')));
    expect(payload, isNot(contains('agentTypeName')));
    // 显示名必须在名单里（只含显示名的口径）。
    expect(request.messagesJson, contains('甲'));
    expect(request.messagesJson, contains('丁'));
    expect(request.handle, GroupRouter.handleFor(harness.group.id),
        reason: '独立 handle：不复用群主成员 handle');
    expect(request.handle, isNot(env.a.handle));
    await harness.dispose();
  });
}
