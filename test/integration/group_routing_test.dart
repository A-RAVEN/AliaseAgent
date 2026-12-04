// 群主与发言路由的**调度行为**集成验收（change `persistent-group-owner` 任务 3.2 / 3.3）。
//
// 形态：`GroupHarness`（真 SQLite + 假 sidecar + 真 GroupService/Agent + 临时隔离目录）。
// **换轨（本 change 的核心变化）**：路由轮跑在**群主成员实例**上（句柄
// `<groupId>::<memberId>`，与发言同一实例），不再有独立的路由专用句柄 ——
// 所以路由事件排在群主的成员句柄上，请求靠 `toolsJson` 区分轮型：
//   - 路由轮：toolsJson 只含 `group_route`；
//   - 反应 / 定向轮：toolsJson 含 `group_react`。
//
// 异步契约：`group.send` 只返回 `started`；**所有断言前必须先 `waitForChain()` 等终态**
// （链没跑完就断言会查到半步现场，清理时还会销毁仍在跑的侧车）。
//
// 假 sidecar 的事件选取规则（既有）：某 handle 有排队事件就只消费它自己的；**排空了
// 会回落到全局队列**。同一句柄上既排路由轮又排反应轮时，事件按入队顺序消费
// （路由轮先跑，所以路由事件先排）。

import 'dart:convert';

import 'package:flutter/foundation.dart' show debugPrint;
import 'package:flutter_test/flutter_test.dart';

import 'package:alias_agent/models/agent_type_config.dart';
import 'package:alias_agent/models/group_member.dart';
import 'package:alias_agent/models/message.dart';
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

/// 某个成员句柄上收到的**全部**模型请求数（路由轮 + 反应轮都算）。
int _requestCountOf(GroupHarness harness, GroupMember member) => harness
    .support.sidecar.sendRequests
    .where((request) => request.handle == member.handle)
    .length;

typedef _RecordedRequest = ({
  String handle,
  String systemPrompt,
  String messagesJson,
  String toolsJson,
});

/// 某个成员句柄上的**路由轮**请求（toolsJson 含 `group_route`；D3 的工具面收窄是
/// 判据充分必要性的保证）。
List<_RecordedRequest> _routeRequestsOf(
        GroupHarness harness, GroupMember member) =>
    [
      for (final request in harness.support.sidecar.sendRequests)
        if (request.handle == member.handle &&
            request.toolsJson.contains('"group_route"') &&
            !request.toolsJson.contains('"group_react"'))
          request,
    ];

/// 某个成员句柄上的**反应 / 定向轮**请求（toolsJson 含 `group_react`）。
List<_RecordedRequest> _reactionRequestsOf(
        GroupHarness harness, GroupMember member) =>
    [
      for (final request in harness.support.sidecar.sendRequests)
        if (request.handle == member.handle &&
            request.toolsJson.contains('"group_react"'))
          request,
    ];

int _routeCount(GroupHarness harness, GroupMember owner) =>
    _routeRequestsOf(harness, owner).length;

int _reactionCount(GroupHarness harness, GroupMember member) =>
    _reactionRequestsOf(harness, member).length;

/// 排一次**合并轮**回复：群主成员句柄上的 `group_route` 工具调用 + 结束事件。
///
/// [pass] / [message] 是群主**自己**这一轮的反应（与 `group_react` 同语义）；
/// [members] 是它安排的下一波（有序；`[]` = 无人需要接话）。
void _queueRoute(GroupHarness harness, GroupMember owner, List<String> members,
    {bool pass = true,
    String message = '',
    int inputTokens = 5,
    int outputTokens = 3}) {
  harness.support.sidecar.queueGroupRouteFor(owner.handle,
      members: members, pass: pass, message: message);
  harness.support.sidecar.queueDoneFor(owner.handle,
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

/// 轮询等待一个条件（只用 2ms 的让步，不用固定 sleep 猜时序）。
Future<void> _waitUntil(bool Function() test,
    {required String label,
    Duration limit = const Duration(seconds: 8)}) async {
  final deadline = DateTime.now().add(limit);
  while (!test()) {
    if (DateTime.now().isAfter(deadline)) {
      throw StateError('等待条件超时（$limit）：$label');
    }
    await Future<void>.delayed(const Duration(milliseconds: 2));
  }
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

/// 断言一份请求 `messagesJson` 里没有 dangling `tool_use`：每个 `tool_use` 之后
/// 必须紧跟同 id 的 `tool_result`（真实 API 的 400 判据：缺陷 A）。
void _assertNoDanglingToolUse(String messagesJson, {required String label}) {
  final messages =
      (jsonDecode(messagesJson) as List).cast<Map<String, dynamic>>();
  var checked = 0;
  for (var i = 0; i < messages.length; i++) {
    if (messages[i]['role'] != 'assistant') continue;
    final content = messages[i]['content'];
    if (content is! List) continue;
    for (final block in content) {
      if (block is! Map || block['type'] != 'tool_use') continue;
      checked++;
      final id = block['id'];
      final next = i + 1 < messages.length ? messages[i + 1] : null;
      final nextContent = next == null ? null : next['content'];
      final hasResult = nextContent is List &&
          nextContent.any((result) =>
              result is Map &&
              result['type'] == 'tool_result' &&
              result['tool_use_id'] == id);
      expect(hasResult, isTrue,
          reason: '$label：tool_use $id 后必须紧跟同 id 的 tool_result（否则 API 400）');
    }
  }
  _obs('$label 检查过的 tool_use 数', checked);
}

/// 注册一个**思考开启**的模板（`thinkingEffort` 合法档 ⇒ adaptive）。
///
/// 尾行守卫只在思考模式开启时生效；默认夹具模板是 disabled（既有用例口径）。
void _registerThinkingTemplate(GroupHarness harness) {
  harness.templates.register(const AgentTypeConfig(
    name: 'thinking',
    provider: 'test-provider',
    model: 'test-model',
    systemPrompt: '你是测试模板。',
    tools: ['read_file'],
    maxContextTokens: 200000,
    thinkingEffort: 'medium',
  ));
}

/// 尾行守卫用例（缺陷 C / T2 / T6）：造出"毒尾行"并断言请求形状。
///
/// 11.5/11.6 之后没有「群主失败 ⇒ 降级全员」的下一轮，所以改用 10.14 的通用台架：
/// gate 群主轮 → 插入毒行 → 群主轮成功点名乙 → 乙的反应轮请求带着毒尾行。
Future<void> _runPoisonTailCase({required bool private}) async {
  final content =
      private ? '路由：旧决策行（无 thinking 的毒行）' : 'Error: route boom（历史毒行）';
  final setup = await _startAccident(
    triggerText: '3.4 毒尾行守卫',
    poisonRows: [
      (
        role: 'assistant',
        content: content,
        visibility: private
            ? Message.visibilityPrivateToAuthor
            : Message.visibilityPublic,
        thinkingJson: null,
      ),
    ],
  );
  try {
    final chain = await _releaseAccident(setup);
    _obs('链终态',
        '${chain.status}/${chain.stopReason} ${_stepView(chain.steps)}');
    _obs('路由决策', [for (final d in chain.routingDecisions) d.toJson()]);
    expect(chain.status, 'completed',
        reason: '守卫之后轮次必须成功（不因毒尾行 400）');
    final decision = chain.routingDecisions.single;
    expect(decision.fallback, isFalse);
    expect(decision.selectedMemberIds, [setup.reactor.id]);

    final reactorRequests =
        _reactionRequestsOf(setup.harness, setup.reactor);
    _obs('乙反应轮请求数', reactorRequests.length);
    expect(reactorRequests, isNotEmpty, reason: '被点名的乙必须真的跑反应轮');
    final request = reactorRequests.first;
    final messages = (jsonDecode(request.messagesJson) as List)
        .cast<Map<String, dynamic>>();
    final last = messages.last;
    final lastContent = last['content'];
    _obs('乙反应轮请求最后一条', {
      'role': last['role'],
      'content': '${lastContent is List && lastContent.isNotEmpty ? lastContent.first : lastContent}',
    });
    expect(last['role'], isNot('assistant'),
        reason: '守卫必须把"无 thinking 的纯文本 assistant 尾行"改写为 user 注记');
    expect('${last['content']}', contains(content),
        reason: '改写必须保留原文（不丢内容）');

    final guardLogs =
        setup.logs.where((line) => line.contains('危险区守卫')).toList();
    _obs('尾行守卫日志', guardLogs);
    expect(guardLogs, isNotEmpty, reason: '守卫必须留一行核心日志');
    expect(
        guardLogs.any((line) => line.contains('seq=${setup.poison.single.seq}')),
        isTrue,
        reason: '日志必须点名被改写行的 seq=${setup.poison.single.seq}');
  } finally {
    setup.restoreDebugPrint();
    setup.harness.support.sidecar.releaseGateFor(setup.owner.handle);
    await setup.harness.dispose();
  }
}

// ---------------------------------------------------------------------------
// 10.14 事故形状复刻台架（2026-12-03 二次事故：seq 952/954/955）
// ---------------------------------------------------------------------------

/// 一次事故复刻的现场：思考模板群主 + gate 住的群主轮 + 预置毒行。
class _AccidentSetup {
  _AccidentSetup({
    required this.harness,
    required this.owner,
    required this.reactor,
    required this.poison,
    required this.logs,
    required this.restoreDebugPrint,
  });

  final GroupHarness harness;
  final GroupMember owner;
  final GroupMember reactor;
  final List<Message> poison;
  final List<String> logs;
  final void Function() restoreDebugPrint;
}

/// 起一场「群主合并轮成功点名乙 ⇒ 乙跑反应轮」的事故现场，并在群主轮在途时插入毒行。
///
/// 这是两次真实事故的共同形状：下一轮的视图尾段里有一条无 thinking 的 assistant
/// （旧决策行 / 自己的纯文本公开回复），守卫必须让这次请求合法化。
///
/// 11.5/11.6 之后不再有「群主轮失败 ⇒ 降级全员」的路径，所以不再用失败造下一轮：
/// 改用 gate 吊住**群主合并轮**，在触发之后、乙的反应轮装配之前写库插入毒行；
/// 群主轮成功点名乙，乙的反应轮请求就带着这段危险区（与真实事故同一形状）。
Future<_AccidentSetup> _startAccident({
  required String triggerText,
  required List<
          ({
            String role,
            String content,
            String visibility,
            String? thinkingJson
          })>
      poisonRows,
}) async {
  final harness = await GroupHarness.create(reactionsEnabled: true);
  _registerThinkingTemplate(harness);
  final owner = await harness.addMember('甲', template: 'thinking');
  final reactor = await harness.addMember('乙', template: 'thinking');
  await harness.groups.updateOwnerMember(harness.group.id, owner.id);
  // gate 群主轮：触发已落库、群主请求请求已组装（不含毒行），但尚未返回。
  harness.support.sidecar.gateNextSendFor(owner.handle);
  await harness.groups
      .send(groupId: harness.group.id, memberId: null, text: triggerText);
  await _waitUntil(
      () => harness.support.sidecar.awaitingGateCountFor(owner.handle) >= 1,
      label: '等群主轮挂住以插入事故毒行');
  final poison = <Message>[];
  for (final row in poisonRows) {
    poison.add(await harness.support.messageRepo.insert(
      sessionId: harness.group.id,
      role: row.role,
      content: row.content,
      author: reactor.id,
      visibility: row.visibility,
      thinkingJson: row.thinkingJson,
    ));
  }
  // 群主轮：合法三字段，点名乙（毒行在乙的视图里，成为危险区）。
  harness.support.sidecar
      .queueGroupRouteFor(owner.handle, members: ['乙']);
  harness.support.sidecar.queueDoneFor(owner.handle,
      inputTokens: 5, outputTokens: 3);
  _queuePass(harness, reactor);
  final logs = <String>[];
  final original = debugPrint;
  debugPrint = (String? message, {int? wrapWidth}) {
    if (message != null) logs.add(message);
  };
  return _AccidentSetup(
    harness: harness,
    owner: owner,
    reactor: reactor,
    poison: poison,
    logs: logs,
    restoreDebugPrint: () => debugPrint = original,
  );
}

/// 放行事故现场：放行群主轮 gate + 等链终态（乙的反应轮消费已排好的沉默）。
Future<GroupChainSnapshot> _releaseAccident(_AccidentSetup setup) async {
  setup.harness.support.sidecar.releaseGateFor(setup.owner.handle);
  return setup.harness.waitForChain();
}

/// 断言请求里「触发 user 之后的整段 assistant」逐条都带 thinking（危险区规则）。
void _assertDangerZoneCompliant(String messagesJson,
    {required String triggerText, required String label}) {
  final messages =
      (jsonDecode(messagesJson) as List).cast<Map<String, dynamic>>();
  var triggerIndex = -1;
  for (var i = 0; i < messages.length; i++) {
    if (messages[i]['role'] == 'user' &&
        '${messages[i]['content']}'.contains(triggerText)) {
      triggerIndex = i;
    }
  }
  expect(triggerIndex, greaterThanOrEqualTo(0),
      reason: '$label：请求里必须能定位到触发 user 行');
  var checked = 0;
  for (var i = triggerIndex + 1; i < messages.length; i++) {
    if (messages[i]['role'] != 'assistant') continue;
    checked++;
    final content = messages[i]['content'];
    final blocks = content is List ? content : const <dynamic>[];
    final hasThinking =
        blocks.any((block) => block is Map && block['type'] == 'thinking');
    expect(hasThinking, isTrue,
        reason: '$label：尾段第 ${i - triggerIndex} 条 assistant 必须带 thinking'
            '（否则真实 API 400）——实测 $content');
  }
  _obs('$label 危险区里检查过的 assistant 行数', checked);
}

void main() {
  test('3.2① 指定群主后路由收窄：只选中的成员起跑，其余零调用零预算', () async {
    final env = await _threeMemberGroup(ownerName: '甲');
    final harness = env.harness;
    _queueRoute(harness, env.a, ['丙'], inputTokens: 11, outputTokens: 4);
    _queuePass(harness, env.c);

    final started = await harness.groups
        .send(groupId: harness.group.id, memberId: null, text: '只与丙负责的模块相关');
    expect(started.status, 'started');
    final chain = await harness.waitForChain();
    _obs('链终态', '${chain.status}/${chain.stopReason} rounds=${chain.rounds} '
        '${_stepView(chain.steps)}');
    _obs('路由决策', [for (final d in chain.routingDecisions) d.toJson()]);
    _obs('每成员模型请求数（含路由轮）', {
      '甲': _requestCountOf(harness, env.a),
      '乙': _requestCountOf(harness, env.b),
      '丙': _requestCountOf(harness, env.c),
    });
    _obs('每成员轮型', {
      '甲 路由': _routeCount(harness, env.a),
      '甲 反应': _reactionCount(harness, env.a),
      '乙 反应': _reactionCount(harness, env.b),
      '丙 反应': _reactionCount(harness, env.c),
    });

    expect(chain.status, 'completed');
    expect(chain.stopReason, 'all_passed');
    expect(chain.rounds, 1, reason: '只有丙起跑：串行一轮、预算 1');
    expect(_reactionCount(harness, env.c), 1, reason: '丙必须起跑');
    expect(_reactionCount(harness, env.a), 0,
        reason: '群主没被自己的路由选中 ⇒ 零反应轮（群主也是普通成员）');
    expect(_reactionCount(harness, env.b), 0, reason: '未选中成员零调用零预算');
    expect(_routeCount(harness, env.a), 1,
        reason: '一条触发一次路由轮，且路由轮发在群主成员句柄上');
    expect(_routeRequestsOf(harness, env.b), isEmpty);
    expect(_routeRequestsOf(harness, env.c), isEmpty);

    final decision = chain.routingDecisions.single;
    expect(decision.ownerMemberId, env.a.id);
    expect(decision.selectedMemberIds, [env.c.id]);
    expect(decision.fallback, isFalse);
    expect(decision.model, 'test-model', reason: 'model = 群主实例的生效 model');
    expect(decision.inputTokens, 11, reason: '路由轮 token 增量进决策');
    expect(decision.outputTokens, 4);
    expect(decision.triggerSeq, isNotNull);
    await harness.dispose();
  });

  test('3.2② mention 覆盖与作用域：首个反应轮必应排最前，第 2 轮起不再强制（路由轮照跑）',
      () async {
    final env = await _threeMemberGroup(ownerName: '甲');
    final harness = env.harness;
    // 触发 T1（用户消息）：路由只选丙。
    _queueRoute(harness, env.a, ['丙']);
    // 第一轮：乙（mention 强制，绕过路由）先回复 → T2；丙（路由选中）回复 → T3。
    _queueReply(harness, env.b, '乙的回复');
    _queueReply(harness, env.c, '丙的回复');
    // 第二轮触发 = T3（丙的回复，作者丙）：路由只选乙。
    _queueRoute(harness, env.a, ['乙']);
    _queuePass(harness, env.b);

    await harness.groups.send(
        groupId: harness.group.id, memberId: null, text: '@乙 你说说这条');
    final chain = await harness.waitForChain();
    _obs('链终态', '${chain.status}/${chain.stopReason} rounds=${chain.rounds} '
        '${_stepView(chain.steps)}');
    _obs('路由决策数 / 路由轮请求数',
        '${chain.routingDecisions.length} / ${_routeCount(harness, env.a)}');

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
    expect(_routeCount(harness, env.a), 2, reason: '两次路由轮都跑在群主成员句柄上');
    expect(_reactionCount(harness, env.a), 0, reason: '群主未被选中 ⇒ 零反应轮');
    expect(chain.rounds, 2);
    await harness.dispose();
  });

  test('3.2③ 定向轮零路由轮：speaker 定向轮与安静态 @mention 定向轮都不经过路由', () async {
    // (a) 安静态（自发反应关闭）+ @mention：只有强制轮，没有反应轮 ⇒ 零路由轮。
    final quiet = await _threeMemberGroup(
        reactionsEnabled: false, ownerName: '甲');
    _queueReply(quiet.harness, quiet.b, '乙的定向回复');
    await quiet.harness.groups.send(
        groupId: quiet.harness.group.id, memberId: null, text: '@乙 安静态定向');
    final quietChain = await quiet.harness.waitForChain();
    _obs('安静态链', '${quietChain.status}/${quietChain.stopReason} '
        '${_stepView(quietChain.steps)}');
    _obs('安静态群主句柄请求数 / 路由轮请求数',
        '${_requestCountOf(quiet.harness, quiet.a)} / '
            '${_routeCount(quiet.harness, quiet.a)}');
    expect(quietChain.steps.single.source, 'mention');
    expect(_routeRequestsOf(quiet.harness, quiet.a), isEmpty,
        reason: '安静态 @mention 定向轮 MUST NOT 经过路由');
    expect(quietChain.routingDecisions, isEmpty);
    await quiet.harness.dispose();

    // (b) 开启态 + speaker 定向轮：定向轮本身先跑（反应轮工具面），不经过路由。
    final open = await _threeMemberGroup(ownerName: '甲');
    open.harness.support.sidecar.gateNextSend();
    await open.harness.groups.send(
        groupId: open.harness.group.id, memberId: open.a.id, text: '甲先说一句');
    await _waitUntil(
        () => open.harness.support.sidecar.sendRequests.isNotEmpty,
        label: '等 speaker 定向轮的模型请求');
    final first = open.harness.support.sidecar.sendRequests.first;
    _obs('第一个模型请求的 handle / toolsJson 含 group_route?',
        '${first.handle} / ${first.toolsJson.contains('"group_route"')}');
    expect(first.handle, open.a.handle,
        reason: '开启态 speaker 定向轮先跑成员轮，不经过路由');
    expect(first.toolsJson, contains('"group_react"'),
        reason: '定向轮是反应轮工具面（全工具面 + group_react）');
    expect(first.toolsJson, isNot(contains('"group_route"')));
    await open.harness.groups.cancel(open.harness.group.id);
    open.harness.support.sidecar.releaseGate();
    await open.harness.waitForChain();
    expect(_routeRequestsOf(open.harness, open.a), isEmpty,
        reason: '链在定向轮就被取消：全程不应有路由轮');
    await open.harness.dispose();
  });

  test('3.2④ 路由选空 ⇒ 无成员起跑，链 all_passed，决策记空数组', () async {
    final env = await _threeMemberGroup(ownerName: '甲');
    final harness = env.harness;
    _queueRoute(harness, env.a, []);

    await harness.groups.send(
        groupId: harness.group.id, memberId: null, text: '大家怎么看这个无关的闲聊');
    final chain = await harness.waitForChain();
    _obs('链终态', '${chain.status}/${chain.stopReason} rounds=${chain.rounds} '
        '${_stepView(chain.steps)}');
    _obs('路由决策', [for (final d in chain.routingDecisions) d.toJson()]);
    expect(chain.status, 'completed');
    expect(chain.stopReason, 'all_passed', reason: '路由选空是自然收敛，不是 no_members');
    // 合并轮：群主自己跑了一轮（pass=true，无公开行），它是本轮唯一的 step。
    expect(chain.steps.length, 1);
    expect(chain.steps.single.memberId, env.a.id);
    expect(chain.steps.single.status, 'passed');
    expect(chain.rounds, 1, reason: '群主轮所在的一轮计 1（串行）');
    expect(chain.routingDecisions.single.selectedMemberIds, isEmpty);
    expect(chain.routingDecisions.single.fallback, isFalse,
        reason: '选空是正常结论（不是降级）');
    expect(chain.routingDecisions.single.reason, isNotNull, reason: '选空要说明');
    expect(_reactionCount(harness, env.a), 0);
    expect(_reactionCount(harness, env.b), 0);
    expect(_reactionCount(harness, env.c), 0);
    expect(_routeCount(harness, env.a), 1, reason: '选空也真的跑了一轮路由轮');
    await harness.dispose();
  });

  test('12.2 无上限：连续 4 次非法 group_route 后第 5 次合法 ⇒ 成功、无 failed 步骤',
      () async {
    final env = await _threeMemberGroup(ownerName: '甲');
    final harness = env.harness;
    for (var i = 0; i < 4; i++) {
      _queueRoute(harness, env.a, ['小D']);
    }
    _queueRoute(harness, env.a, ['乙']);
    _queuePass(harness, env.b);

    await harness.groups
        .send(groupId: harness.group.id, memberId: null, text: '无上限交卷');
    final chain = await harness.waitForChain();
    _obs('链终态', '${chain.status}/${chain.stopReason} '
        '${_stepView(chain.steps)}');
    _obs('路由决策', chain.routingDecisions);
    expect(_routeCount(harness, env.a), 5,
        reason: '4 次非法 + 1 次合法 = 5 次请求；无上限不得提前 failed');
    expect(chain.status, 'completed');
    expect(chain.routingDecisions, hasLength(1));
    expect(chain.routingDecisions.single.fallback, isFalse);
    expect(chain.routingDecisions.single.selectedMemberIds, [env.b.id]);
    expect(chain.steps.where((step) => step.isFailure), isEmpty,
        reason: '无上限：非法只走 tool_result，不 failed');
    expect(_reactionCount(harness, env.b), 1);
    final rows =
        await harness.support.messageRepo.queryBySession(harness.group.id);
    expect(rows.where((row) => row.content.startsWith('Error:')), isEmpty);
    await harness.dispose();
  });

  test('3.2⑥ 预算分模式：并行选中 2 人 rounds=2；串行同批 2 人 rounds=1（路由轮不计）',
      () async {
    // 并行：每起跑一名自愿成员计 1。
    final parallel = await _threeMemberGroup(
        parallelEnabled: true, ownerName: '甲', maxRounds: 3);
    _queueRoute(parallel.harness, parallel.a, ['乙', '丙']);
    _queuePass(parallel.harness, parallel.b);
    _queuePass(parallel.harness, parallel.c);
    await parallel.harness.groups.send(
        groupId: parallel.harness.group.id, memberId: null, text: '乙和丙都相关');
    final parallelChain = await parallel.harness.waitForChain();
    _obs('并行链', '${parallelChain.status}/${parallelChain.stopReason} '
        'rounds=${parallelChain.rounds} ${_stepView(parallelChain.steps)}');
    expect(parallelChain.rounds, 3,
        reason: '并行模式：群主轮计 1 + 每起跑一名成员计 1');
    expect(parallelChain.stopReason, 'all_passed');
    expect(parallelChain.routingDecisions.single.fallback, isFalse);
    expect(_reactionCount(parallel.harness, parallel.a), 0,
        reason: '群主只在合并轮里跑过（不是 group_react 反应轮）');
    expect(_routeCount(parallel.harness, parallel.a), 1);
    await parallel.harness.dispose();

    // 串行：同一反应轮跑完该批全部选中成员只计 1 轮（既有口径逐字不变）。
    // 路由输出「先丙后乙」⇒ 起跑顺序也必须是丙 → 乙（输出有序 = 优先级，D2）。
    final serial = await _threeMemberGroup(ownerName: '甲', maxRounds: 2);
    _queueRoute(serial.harness, serial.a, ['丙', '乙']);
    _queuePass(serial.harness, serial.b);
    _queuePass(serial.harness, serial.c);
    await serial.harness.groups.send(
        groupId: serial.harness.group.id, memberId: null, text: '乙和丙都相关');
    final serialChain = await serial.harness.waitForChain();
    _obs('串行链', '${serialChain.status}/${serialChain.stopReason} '
        'rounds=${serialChain.rounds} ${_stepView(serialChain.steps)}');
    expect(serialChain.rounds, 1,
        reason: '串行模式：群主轮与这一波同属一轮，计 1 轮');
    expect(serialChain.steps.length, 3,
        reason: '群主轮 + 两名被点名成员各一条 step');
    expect(serialChain.steps.first.memberId, serial.a.id,
        reason: '群主轮先跑（主持人在前）');
    expect(serialChain.steps.skip(1).map((step) => step.memberId).toList(),
        [serial.c.id, serial.b.id],
        reason: '群主输出的顺序 = 起跑优先级（先丙后乙）');
    await serial.harness.dispose();
  });

  test('3.2⑦ 群主自己被路由选中照常反应、可 PASS；被 @ 时按 mention 强制口径', () async {
    // (a) 群主被选中：同一实例先跑路由轮、再跑它自己的反应轮（可 PASS）。
    final selected = await _threeMemberGroup(ownerName: '甲');
    _queueRoute(selected.harness, selected.a, ['甲']);
    _queuePass(selected.harness, selected.a);
    await selected.harness.groups.send(
        groupId: selected.harness.group.id, memberId: null, text: '甲自己负责的事');
    final selectedChain = await selected.harness.waitForChain();
    _obs('群主被选中链', '${selectedChain.status}/${selectedChain.stopReason} '
        '${_stepView(selectedChain.steps)}');
    _obs('群主句柄上的轮型',
        '路由=${_routeCount(selected.harness, selected.a)} '
            '反应=${_reactionCount(selected.harness, selected.a)}');
    final ownerStep = selectedChain.steps.single;
    expect(ownerStep.memberId, selected.a.id);
    expect(ownerStep.source, 'reaction');
    expect(ownerStep.status, 'passed', reason: '群主也是普通成员：可 PASS');
    expect(selectedChain.rounds, 1, reason: '群主起跑照常计预算');
    expect(selectedChain.routingDecisions.single.ownerMemberId, selected.a.id);
    expect(_routeCount(selected.harness, selected.a), 1);
    expect(_reactionCount(selected.harness, selected.a), 0,
        reason: '合并轮就是它这一轮的反应（不再有第二轮的 group_react）');
    await selected.harness.dispose();

    // (b) 群主被 @：mention 强制口径（forced_pass 记失败，不是「已回应」）。
    final forced = await _threeMemberGroup(ownerName: '甲');
    _queueRoute(forced.harness, forced.a, []);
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

  test('3.2⑧ 移除群主级联清空（正常路径 / 直接软删 / addMember 回滚不误清）', () async {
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

  test('3.2⑨ 换群主模板走「先停链」级联，下一条链用重建后的实例路由', () async {
    final env = await _threeMemberGroup(ownerName: '甲');
    final harness = env.harness;

    // 起一条链并挂住**路由轮**（现在它跑在群主的成员实例上，不再是独立句柄）。
    _queueRoute(harness, env.a, ['乙']);
    harness.support.sidecar.gateNextSendFor(env.a.handle);
    await harness.groups
        .send(groupId: harness.group.id, memberId: null, text: '第一段触发');
    await _waitUntil(
        () => harness.support.sidecar.awaitingGateCountFor(env.a.handle) >= 1,
        label: '等第一段的路由轮真的挂住');
    // 第一段的路由轮已经发出（因为链先从触发起步）。
    final firstRoute = _routeRequestsOf(harness, env.a).first;
    _obs('换模板前路由请求 systemPrompt 片段',
        firstRoute.systemPrompt.split('\n').first);
    expect(firstRoute.systemPrompt, contains('你是测试模板。'));

    // 链中编辑成员：updateMember 会先停链，再销毁旧实例（dispose 会等这轮收尾），
    // 所以这里**不 await**，先确认取消已登记（cancelRequest 打到成员句柄），再放行。
    final cancelBefore = harness.support.sidecar.cancelCount;
    final updateFuture = harness.groups.updateMember(
      groupId: harness.group.id,
      memberId: env.a.id,
      templateName: 'narrow',
    );
    await _waitUntil(
        () => harness.support.sidecar.cancelCount > cancelBefore,
        label: '等 updateMember 的「先停链」取消在途路由轮');
    harness.support.sidecar.releaseGateFor(env.a.handle);
    await updateFuture;
    final stopped = await harness.waitForChain();
    _obs('结构操作后的链终态', '${stopped.status}/${stopped.stopReason}');
    expect(stopped.status, 'cancelled',
        reason: '链中编辑成员 ⇒ 既有「先停链再执行」级联（不是组设置 busy）');
    expect(stopped.routingDecisions, isEmpty,
        reason: '被取消的路由轮不记决策（取消不是降级）');

    // 下一条链：路由按新模板的生效配置执行（实例已重建 ⇒ 提示词是新的）。
    _queueRoute(harness, env.a, []);
    await harness.groups
        .send(groupId: harness.group.id, memberId: null, text: '第二段触发');
    final second = await harness.waitForChain();
    _obs('第二段链', '${second.status}/${second.stopReason} '
        '${_stepView(second.steps)}');
    final routeRequests = _routeRequestsOf(harness, env.a);
    _obs('换模板后的路由 systemPrompt 片段',
        routeRequests.last.systemPrompt.split('\n').first);
    expect(routeRequests.last.systemPrompt, contains('你是窄窗口模板。'),
        reason: '下一条链的路由必须用群主重建后的新生效提示词（换模板 = 换编排大脑）');
    expect(second.routingDecisions.single.ownerMemberId, env.a.id);
    await harness.dispose();
  });

  test('3.2⑩ 无群主走现状：无路由轮、无 routingDecisions、全员起跑（回归）', () async {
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
    });
    for (final member in [env.a, env.b, env.c]) {
      expect(_routeRequestsOf(harness, member), isEmpty,
          reason: '无群主 = 无路由轮');
      expect(_reactionCount(harness, member), 1,
          reason: '既有全员规则：每名成员都进本轮');
    }
    expect(chain.routingDecisions, isEmpty, reason: '无群主 = 无 routingDecisions 记录');
    expect(chain.steps.length, 3);
    expect(chain.rounds, 1);
    await harness.dispose();
  });

  test('3.2⑪ 身份锚守卫：路由轮请求里没有模板名，名单只含显示名', () async {
    // 用一个名字独特的模板，才能证明"模板名真的没进请求"（general 可能偶然出现在正文里）。
    final env = await _threeMemberGroup(ownerName: '甲');
    final harness = env.harness;
    final unique = await harness.groups.addMember(
        groupId: harness.group.id, name: '丁', templateName: 'narrow');
    _queueRoute(harness, env.a, ['丁']);
    _queuePass(harness, unique);

    await harness.groups
        .send(groupId: harness.group.id, memberId: null, text: '与丁相关的一条消息');
    await harness.waitForChain();
    final request = _routeRequestsOf(harness, env.a).single;
    final payload =
        '${request.systemPrompt}\n${request.messagesJson}\n${request.toolsJson}';
    _obs('路由请求 handle', request.handle);
    _obs('路由请求 payload 是否含模板名 narrow', payload.contains('narrow'));
    _obs('路由请求 payload 是否含模板名 general', payload.contains('general'));
    _obs('路由请求 messagesJson', request.messagesJson);
    expect(payload, isNot(contains('narrow')),
        reason: '模板名 MUST NOT 进模型请求（身份锚口径）');
    expect(payload, isNot(contains('general')));
    expect(payload, isNot(contains('agentTypeName')));
    // 名单只含显示名：路由轮的成员名单段在**系统提示词**里（与 `Agent.groupRosterProvider`
    // 同源，每轮现读），不手工拼进用户段。
    _obs('路由请求 systemPrompt 名单段',
        request.systemPrompt.split('\n').firstWhere((line) => line.contains('本群成员'),
            orElse: () => '(缺名单段)'));
    expect(request.systemPrompt, contains('本群成员'));
    expect(request.systemPrompt, contains('甲'));
    expect(request.systemPrompt, contains('丁'));
    expect(request.handle, env.a.handle,
        reason: '路由轮跑在群主成员的既有实例句柄上（不再有独立路由句柄）');
    expect(request.handle, isNot(unique.handle));
    await harness.dispose();
  });

  // ---------------------------------------------------------------------------
  // 3.3 新形态用例：记忆 / 私有性 / 单飞 / 取消
  // ---------------------------------------------------------------------------

  test('3.3① 记忆：第二次路由轮看得到第一次的私有决策行，且没有独立路由句柄', () async {
    final env = await _threeMemberGroup(ownerName: '甲');
    final harness = env.harness;
    // T1：路由选丙；丙回复 ⇒ T2（丙的公开行）；T2：路由选乙；乙沉默。
    _queueRoute(harness, env.a, ['丙']);
    _queueReply(harness, env.c, '丙的公开回复');
    _queueRoute(harness, env.a, ['乙']);
    _queuePass(harness, env.b);

    await harness.groups
        .send(groupId: harness.group.id, memberId: null, text: '第一条触发');
    final chain = await harness.waitForChain();
    _obs('链终态', '${chain.status}/${chain.stopReason} ${_stepView(chain.steps)}');
    _obs('路由决策', [for (final d in chain.routingDecisions) d.toJson()]);
    final routeRequests = _routeRequestsOf(harness, env.a);
    _obs('群主句柄上的路由轮请求数', routeRequests.length);
    expect(routeRequests.length, 2, reason: '两条触发各跑一次路由轮');
    expect(routeRequests[0].handle, env.a.handle);
    expect(routeRequests[1].handle, env.a.handle,
        reason: '第二次路由轮仍发在群主同一实例句柄上（记忆的物理前提）');
    // 没有独立路由句柄：全链路请求都落在真实成员句柄上（无第二个实例 / 无专用句柄）。
    final handles = {
      for (final request in harness.support.sidecar.sendRequests) request.handle,
    };
    final memberHandles = {
      for (final member in await harness.members.listByGroup(harness.group.id))
        member.handle,
    };
    _obs('全链路请求句柄', handles);
    _obs('组内成员句柄', memberHandles);
    expect(handles.difference(memberHandles), isEmpty,
        reason: '请求 handle 必须全部是成员句柄（无状态路由器的独立句柄已退役）');

    // 记忆证据（合并轮）：群主的记忆 = 公开时间线——第二次群主轮在视图里看得到
    // 丙的公开回复（第一次点名后谁说了什么）。
    const memoryText = '丙的公开回复';
    _obs('记忆证据正文', memoryText);
    _obs('第二次群主轮 messagesJson 尾部 700 字',
        routeRequests[1].messagesJson.substring(
            routeRequests[1].messagesJson.length > 700
                ? routeRequests[1].messagesJson.length - 700
                : 0));
    expect(routeRequests[1].messagesJson, contains(memoryText),
        reason: '群主下一次判断时看得到上一次点名后谁说了什么（记忆=公开时间线）');
    expect(routeRequests[0].messagesJson, isNot(contains(memoryText)),
        reason: '第一次群主轮时还没有这条记忆（证明差异来自历史积累）');

    // 第二次路由确实对应 T2（丙的公开回复），不是同一触发重复路由。
    final replyStep = chain.steps.firstWhere((step) => step.publicSeq != null);
    expect(chain.routingDecisions.length, 2);
    expect(chain.routingDecisions[1].triggerSeq, replyStep.publicSeq);
    await harness.dispose();
  });

  test('3.3② 私有性：他人的私有行不出现在群主路由轮里，自己的私有行与公开行都在', () async {
    final env = await _threeMemberGroup(ownerName: '甲');
    final harness = env.harness;
    // 群主自己的一条私有行（普通私有文本 ⇒ 投影里原样保留）。
    await harness.support.messageRepo.insert(
      sessionId: harness.group.id,
      role: 'assistant',
      content: '甲私有标记：我上次选了丙',
      author: env.a.id,
      visibility: 'private-to-author',
    );
    // 「乙」的私有证据行（thinking + tool_calls，标记唯一）。
    await harness.seedPrivateRow(memberId: env.b.id, marker: '乙私有标记');
    // 一条公开行（丙说的）：群主的投影里必须带「丙 说：」出现。
    await harness.support.messageRepo.insert(
      sessionId: harness.group.id,
      role: 'assistant',
      content: '丙的公开发言：数据库这块我来',
      author: env.c.id,
      visibility: 'public',
    );
    _queueRoute(harness, env.a, ['丙']);
    _queuePass(harness, env.c);

    await harness.groups
        .send(groupId: harness.group.id, memberId: null, text: '这条公开触发消息');
    final chain = await harness.waitForChain();
    _obs('链终态', '${chain.status}/${chain.stopReason} ${_stepView(chain.steps)}');
    final request = _routeRequestsOf(harness, env.a).single;
    _obs('路由轮请求 messagesJson', request.messagesJson);
    expect(request.messagesJson, contains('甲私有标记'),
        reason: '群主自己的私有行必须出现在它自己的路由轮上下文里');
    expect(request.messagesJson, isNot(contains('乙私有标记')),
        reason: '他人的私有行整体剔除（路由输入唯一来自逐成员投影）');
    expect(request.messagesJson, contains('丙的公开发言'),
        reason: '公开行全部出现');
    expect(request.messagesJson, contains('这条公开触发消息'),
        reason: '触发正文出现在请求尾轮');
    expect(request.messagesJson, contains('丙 说：'),
        reason: '他人公开行的归属前缀复用 projection 的唯一格式来源');
    await harness.dispose();
  });

  test('3.3③ wave：群主下一轮等本波点名成员终态（成员互不等待、新消息不打断），不降级', () async {
    final env = await _threeMemberGroup(
        parallelEnabled: true, ownerName: '甲', maxRounds: 4);
    final harness = env.harness;
    // T1：群主点名乙；T2 的第二轮群主轮（等乙终态后才起飞）点名丙。
    _queueRoute(harness, env.a, ['乙']);
    _queueRoute(harness, env.a, ['丙']);
    _queuePass(harness, env.b);
    _queuePass(harness, env.c);
    // 先挂住乙的反应轮：让 wave 一直 pending。
    harness.support.sidecar.gateNextSendFor(env.b.handle);
    await harness.groups
        .send(groupId: harness.group.id, memberId: null, text: '第一段触发');
    await _waitUntil(() => _routeCount(harness, env.a) >= 1,
        label: '等第一段群主轮跑完');
    await _waitUntil(
        () => harness.support.sidecar.awaitingGateCountFor(env.b.handle) >= 1,
        label: '等乙的反应轮挂住（wave 未完成）');
    _obs('wave pending 时的决策数 / 群主轮数', [
      harness.groups.chainOf(harness.group.id).routingDecisions.length,
      _routeCount(harness, env.a),
    ]);

    final second = await harness.groups
        .send(groupId: harness.group.id, memberId: null, text: '第二段触发（乙还没说完）');
    await _waitUntil(
        () => harness.groups.chainOf(harness.group.id).triggerSeq == second.triggerSeq,
        label: '等执行器吸收第二条用户请求');
    // wave 未完成：第二条触发的群主轮**不得**起飞（决策仍只有 1 条）。
    final duringWave = harness.groups.chainOf(harness.group.id).routingDecisions;
    _obs('wave 等待期间决策', [
      for (final d in duringWave)
        {'triggerSeq': d.triggerSeq, 'fallback': d.fallback},
    ]);
    expect(duringWave.length, 1,
        reason: 'wave 未完成 ⇒ 群主下一轮被 hold（还没记第二条决策）');
    expect(duringWave.single.fallback, isFalse);

    // 放行乙 ⇒ wave 清空 ⇒ 群主第二轮起飞（点名丙）⇒ 丙起跑。
    harness.support.sidecar.releaseGateFor(env.b.handle);
    final chain = await harness.waitForChain();
    _obs('链终态', '${chain.status}/${chain.stopReason} ${_stepView(chain.steps)}');
    _obs('路由决策', [for (final d in chain.routingDecisions) d.toJson()]);
    expect(chain.routingDecisions.length, 2,
        reason: '两条触发各一条决策（wave 等待不是跳过、不是降级）');
    expect(chain.routingDecisions.every((d) => d.fallback == false), isTrue,
        reason: 'wave 等待不是降级');
    expect(chain.routingDecisions.map((d) => d.triggerSeq).toList(),
        contains(second.triggerSeq), reason: '新触发没有被跳过（它有自己的决策）');
    expect(_routeCount(harness, env.a), 2,
        reason: '两轮群主轮都跑在群主句柄上（第二轮在 wave 之后）');
    expect(_reactionCount(harness, env.c), 1,
        reason: '第二波点名丙 ⇒ 丙真的起跑');
    await harness.dispose();
  });

  test('3.3④ 取消：路由轮在途时取消 ⇒ 链 cancelled、不记决策、不写 fallback', () async {
    final env = await _threeMemberGroup(ownerName: '甲');
    final harness = env.harness;
    harness.support.sidecar.gateNextSendFor(env.a.handle);
    await harness.groups
        .send(groupId: harness.group.id, memberId: null, text: '取消在途路由轮');
    await _waitUntil(
        () => harness.support.sidecar.awaitingGateCountFor(env.a.handle) >= 1,
        label: '等路由轮真的挂在途');
    _obs('取消前路由决策数',
        harness.groups.chainOf(harness.group.id).routingDecisions.length);

    final cancel = await harness.groups.cancel(harness.group.id);
    _obs('取消回包', cancel.toJson());
    // 兜底事件：若取消没生效，至少让这一轮以合法交卷结束（不因空事件无限提醒）。
    _queueRoute(harness, env.a, []);
    harness.support.sidecar.releaseGateFor(env.a.handle);
    final chain = await harness.waitForChain();
    _obs('链终态', '${chain.status}/${chain.stopReason} '
        '${_stepView(chain.steps)}');
    _obs('路由决策', [for (final d in chain.routingDecisions) d.toJson()]);
    expect(chain.status, 'cancelled');
    expect(chain.stopReason, 'cancelled');
    expect(chain.routingDecisions, isEmpty,
        reason: '被取消的路由轮 MUST NOT 产出一笔 routingDecisions');
    expect(chain.steps.where((step) => step.isFailure && step.memberId != env.a.id),
        isEmpty,
        reason: '取消不是降级、也不是失败（群主轮自己被取消，允许记 cancelled/failed）');
    expect(_reactionCount(harness, env.a), 0);
    expect(_reactionCount(harness, env.b), 0);
    expect(_reactionCount(harness, env.c), 0);
    await harness.dispose();
  });

  // ---------------------------------------------------------------------------
  // 二轮返工：缺陷 C（尾行守卫 / T2 / T6）与缺陷 A/B 的集成形状（T3 / T4）
  // ---------------------------------------------------------------------------

  test('3.4① 尾行守卫：公开错误行成为被点名成员视图尾行 ⇒ 请求改写它、轮次成功、日志点名 seq（能失败）',
      () async {
    await _runPoisonTailCase(private: false);
  });

  test('3.4② 尾行守卫：旧私有决策行成为被点名成员视图尾行 ⇒ 请求改写它、轮次成功、日志点名 seq（能失败）',
      () async {
    await _runPoisonTailCase(private: true);
  });

  test('3.5① T3 纠正重试：第二次路由请求里每个 tool_use 紧跟同 id 的 tool_result', () async {
    final env = await _threeMemberGroup(ownerName: '甲');
    final harness = env.harness;
    // 第 1 次：未知名（会被判非法 ⇒ 回投纠正）；第 2 次：合法。
    _queueRoute(harness, env.a, ['丁']);
    _queueRoute(harness, env.a, ['丙']);
    _queuePass(harness, env.c);

    await harness.groups
        .send(groupId: harness.group.id, memberId: null, text: '这条与丙相关');
    final chain = await harness.waitForChain();
    _obs('链终态', '${chain.status}/${chain.stopReason} '
        '${_stepView(chain.steps)}');
    _obs('路由决策', [for (final d in chain.routingDecisions) d.toJson()]);
    final requests = _routeRequestsOf(harness, env.a);
    expect(requests.length, 2, reason: '首次 + 1 次纠正');
    _obs('第二次路由请求 messagesJson', requests[1].messagesJson);
    _assertNoDanglingToolUse(requests[1].messagesJson, label: '第二次路由请求');
    expect(chain.routingDecisions.single.selectedMemberIds, [env.c.id]);
    expect(chain.routingDecisions.single.fallback, isFalse);
    await harness.dispose();
  });

  test('3.5② T4 群主轮 provider 错误 ⇒ 零新增公开行（无 Error 行）+ failed 步骤、零接话',
      () async {
    final env = await _threeMemberGroup(ownerName: '甲');
    final harness = env.harness;
    harness.support.sidecar
        .queueDoneFor(env.a.handle, code: 1, error: 'provider boom');

    await harness.groups
        .send(groupId: harness.group.id, memberId: null, text: '这条会触发失败');
    final chain = await harness.waitForChain();
    _obs('链终态', '${chain.status}/${chain.stopReason} '
        '${_stepView(chain.steps)}');
    _obs('路由决策（失败不记）', chain.routingDecisions);
    expect(chain.status, 'completed',
        reason: '群主轮 provider 失败不得让链 failed');
    expect(chain.stopReason, 'no_members', reason: '本轮零接话、不降级');
    expect(chain.routingDecisions, isEmpty, reason: '失败不产生 routingDecisions');
    final ownerStep =
        chain.steps.singleWhere((step) => step.memberId == env.a.id);
    expect(ownerStep.status, 'failed');
    expect('${ownerStep.error}', contains('provider boom'));
    expect(_reactionCount(harness, env.a), 0);
    expect(_reactionCount(harness, env.b), 0);
    expect(_reactionCount(harness, env.c), 0);

    final rows =
        await harness.support.messageRepo.queryBySession(harness.group.id);
    _obs('链后所有行', [
      for (final row in rows)
        '${row.role}/${row.visibility}/author=${row.author}/content=${row.content}',
    ]);
    expect(rows.where((row) => row.content.startsWith('Error:')), isEmpty,
        reason: '缺陷 B：群主轮失败 MUST NOT 写公开 Error 行');
    expect(rows.length, 1,
        reason: '只有用户消息一条（失败不写公开行、不记决策行）');
    await harness.dispose();
  });

  // -------------------------------------------------------------------------
  // 10.14 两次真实事故的行序复刻（2026-12-03 事故：seq 952/954/955）
  //
  // 判据（能失败）：守卫 v2 之前，尾段里任何一条无 thinking 的 assistant 都会被
  // 真实 API 400；这里断言**请求形状**（不是"模型说了什么"）——尾段逐条合规、
  // 被改写的行原样保留内容且 DB 不动、轮次成功。
  // -------------------------------------------------------------------------

  test('10.14① 决策行尾行形：无 thinking 的旧决策行成为视图尾行 ⇒ 请求尾段被守卫改写、轮成功',
      () async {
    const decisionText = '路由：丙（旧决策行，无 thinking）';
    final setup = await _startAccident(
      triggerText: '事故①：旧决策行尾行',
      poisonRows: [
        (
          role: 'assistant',
          content: decisionText,
          visibility: Message.visibilityPrivateToAuthor,
          thinkingJson: null,
        ),
      ],
    );
    try {
      final chain = await _releaseAccident(setup);
      _obs('链终态',
          '${chain.status}/${chain.stopReason} ${_stepView(chain.steps)}');
      _obs('路由决策', [for (final d in chain.routingDecisions) d.toJson()]);
      expect(chain.status, 'completed',
          reason: '守卫之后轮次必须成功（不因尾段 400）');
      expect(chain.routingDecisions.single.fallback, isFalse);
      expect(chain.routingDecisions.single.selectedMemberIds, [setup.reactor.id]);
      final reactorReactions =
          _reactionRequestsOf(setup.harness, setup.reactor);
      _obs('乙（被点名成员）反应轮请求数', reactorReactions.length);
      expect(reactorReactions, isNotEmpty,
          reason: '被点名的乙必须真的跑反应轮（事故里它是危险区的持有者）');
      final request = reactorReactions.first;
      _obs('乙反应轮 messagesJson', request.messagesJson);
      final messages = (jsonDecode(request.messagesJson) as List)
          .cast<Map<String, dynamic>>();
      final notes = [
        for (final message in messages)
          if (message['role'] == 'user' &&
              '${message['content']}'
                  .contains('（系统注：这是你刚才的公开发言，原样保留）') &&
              '${message['content']}'.contains(decisionText))
            message,
      ];
      _obs('改写成 user 注记的条数', notes.length);
      expect(notes.length, 1,
          reason: '旧决策行必须被改写为 user 注记（不丢弃内容）');
      _assertDangerZoneCompliant(request.messagesJson,
          triggerText: '事故①：旧决策行尾行', label: '事故①乙反应轮');
      expect(
          messages.any((message) =>
              message['role'] == 'assistant' &&
              '${message['content']}'.contains(decisionText)),
          isFalse,
          reason: '请求里不得再有「无 thinking 的 assistant 决策行」');
      final guardLogs =
          setup.logs.where((line) => line.contains('危险区守卫')).toList();
      _obs('守卫日志', guardLogs);
      expect(
          guardLogs.any(
              (line) => line.contains('seq=${setup.poison.single.seq}')),
          isTrue,
          reason: '每条改写的行必须点名 seq=${setup.poison.single.seq}');
      final rows = await setup.harness.support.messageRepo
          .queryBySession(setup.harness.group.id);
      final persisted =
          rows.firstWhere((row) => row.seq == setup.poison.single.seq);
      _obs('落库毒行（必须原样）', {
        'role': persisted.role,
        'visibility': persisted.visibility,
        'content': persisted.content,
      });
      expect(persisted.role, 'assistant', reason: '守卫只改本次请求，DB 不动');
      expect(persisted.visibility, Message.visibilityPrivateToAuthor);
      expect(persisted.content, decisionText);
      final reactorSteps = chain.steps
          .where((step) => step.memberId == setup.reactor.id)
          .toList();
      expect(reactorSteps, isNotEmpty);
      expect(reactorSteps.last.isFailure, isFalse,
          reason: '乙这一轮必须成功：${reactorSteps.last}');
    } finally {
      setup.restoreDebugPrint();
      setup.harness.support.sidecar.releaseGateFor(setup.owner.handle);
      await setup.harness.dispose();
    }
  });

  test('10.14①b 决策行尾行形（带 THINK）：末行旧决策行带 thinking ⇒ 原样保留、逐条合规、轮成功',
      () async {
    const decisionText = '路由：丙（旧决策行，带 thinking）';
    final setup = await _startAccident(
      triggerText: '事故①b：带 THINK 的决策行尾行',
      poisonRows: [
        (
          role: 'assistant',
          content: decisionText,
          visibility: Message.visibilityPrivateToAuthor,
          thinkingJson: jsonEncode([
            {'type': 'thinking', 'thinking': '旧一轮的判断过程', 'signature': 'sig-old'}
          ]),
        ),
      ],
    );
    try {
      final chain = await _releaseAccident(setup);
      _obs('链终态',
          '${chain.status}/${chain.stopReason} ${_stepView(chain.steps)}');
      expect(chain.status, 'completed');
      final request =
          _reactionRequestsOf(setup.harness, setup.reactor).first;
      _obs('乙反应轮 messagesJson', request.messagesJson);
      final messages = (jsonDecode(request.messagesJson) as List)
          .cast<Map<String, dynamic>>();
      final last = messages.last;
      _obs('请求尾行', last);
      expect(last['role'], 'assistant',
          reason: '带 thinking 的旧决策行合法，必须原样保留（v1 会丢弃它）');
      final blocks = (last['content'] as List).cast<Map<String, dynamic>>();
      expect(blocks.first['type'], 'thinking',
          reason: '尾行 content 首块必须是 thinking');
      expect('${last['content']}', contains(decisionText));
      expect(request.messagesJson,
          isNot(contains('（系统注：这是你刚才的公开发言，原样保留）')),
          reason: '带 thinking 的末行不需要改写');
      _assertDangerZoneCompliant(request.messagesJson,
          triggerText: '事故①b：带 THINK 的决策行尾行', label: '事故①b乙反应轮');
    } finally {
      setup.restoreDebugPrint();
      setup.harness.support.sidecar.releaseGateFor(setup.owner.handle);
      await setup.harness.dispose();
    }
  });

  test('10.14② 952/954/955 交错形：[纯文本公开回复, THINK] ⇒ 纯文本行被改写为 user 注记、轮成功',
      () async {
    const plainText = '乙：我先把结论说在前面（自己的纯文本公开回复）';
    const thinkingText = '路由：丙（旧决策行，带 thinking）';
    final setup = await _startAccident(
      triggerText: '事故②：回复夹在危险区',
      poisonRows: [
        (
          role: 'assistant',
          content: plainText,
          visibility: Message.visibilityPublic,
          thinkingJson: null,
        ),
        (
          role: 'assistant',
          content: thinkingText,
          visibility: Message.visibilityPrivateToAuthor,
          thinkingJson: jsonEncode([
            {'type': 'thinking', 'thinking': '新一轮的判断过程', 'signature': 'sig-new'}
          ]),
        ),
      ],
    );
    try {
      final chain = await _releaseAccident(setup);
      _obs('链终态',
          '${chain.status}/${chain.stopReason} ${_stepView(chain.steps)}');
      expect(chain.status, 'completed');
      final request =
          _reactionRequestsOf(setup.harness, setup.reactor).first;
      _obs('乙反应轮 messagesJson', request.messagesJson);
      final messages = (jsonDecode(request.messagesJson) as List)
          .cast<Map<String, dynamic>>();
      final notes = [
        for (final message in messages)
          if (message['role'] == 'user' &&
              '${message['content']}'
                  .contains('（系统注：这是你刚才的公开发言，原样保留）') &&
              '${message['content']}'.contains(plainText))
            message,
      ];
      _obs('改写成 user 注记的条数', notes.length);
      expect(notes.length, 1,
          reason: '危险区里的纯文本公开回复必须被改写（内容原样保留）');
      expect(messages.any((message) => message['role'] == 'assistant' &&
          '${message['content']}'.contains(thinkingText)), isTrue,
          reason: '带 thinking 的那条保持 assistant 原样');
      _assertDangerZoneCompliant(request.messagesJson,
          triggerText: '事故②：回复夹在危险区', label: '事故②乙反应轮');
      final guardLogs =
          setup.logs.where((line) => line.contains('危险区守卫')).toList();
      _obs('守卫日志', guardLogs);
      expect(
          guardLogs.any(
              (line) => line.contains('seq=${setup.poison.first.seq}')),
          isTrue,
          reason: '日志必须点名被改写的纯文本行 seq=${setup.poison.first.seq}');
      final rows = await setup.harness.support.messageRepo
          .queryBySession(setup.harness.group.id);
      for (final row in setup.poison) {
        final persisted = rows.firstWhere((entry) => entry.seq == row.seq);
        expect(persisted.role, 'assistant', reason: '守卫只改本次请求，DB 不动');
        expect(persisted.content, row.content);
        expect(persisted.visibility, row.visibility);
      }
    } finally {
      setup.restoreDebugPrint();
      setup.harness.support.sidecar.releaseGateFor(setup.owner.handle);
      await setup.harness.dispose();
    }
  });

  test('10.14③ 群主自己的公开回复不推进触发（wave 顺序前提：先跑本波成员、再总结）',
      () async {
    final env = await _threeMemberGroup(ownerName: '甲');
    final harness = env.harness;
    // 合并轮：群主自己发言 + 只安排乙。
    _queueRoute(harness, env.a, ['乙'],
        pass: false, message: '我先给结论：这条按乙的方案走，乙你接着说。');
    _queuePass(harness, env.b);
    // 若"群主公开回复推进触发"（错误语义），第二次群主轮会消耗这条哨兵事件；
    // 正确语义下它永远不该被消费（决策数仍是 1）。
    _queueRoute(harness, env.a, []);

    final started = await harness.groups.send(
        groupId: harness.group.id, memberId: null, text: '主持人串行语义');
    final chain = await harness.waitForChain();
    _obs('链终态', '${chain.status}/${chain.stopReason} '
        '${_stepView(chain.steps)}');
    _obs('路由决策', [for (final d in chain.routingDecisions) d.toJson()]);
    final ownerStep =
        chain.steps.firstWhere((step) => step.memberId == env.a.id);
    final bStep = chain.steps.firstWhere((step) => step.memberId == env.b.id);
    _obs('群主步骤 / 乙步骤', '$ownerStep / $bStep');
    expect(ownerStep.publicSeq, isNotNull,
        reason: 'pass=false + message ⇒ 群主这一轮有公开行');
    expect(bStep.triggerSeq, started.triggerSeq,
        reason: '乙响应的是原始触发，不是群主自己的公开行');
    expect(chain.routingDecisions.length, 1,
        reason: '群主自己的公开回复 MUST NOT 触发新的群主轮（否则串行会先跑群主、破坏 wave）');
    expect(chain.routingDecisions.single.triggerSeq, started.triggerSeq);
    expect(chain.routingDecisions.single.triggerSeq,
        isNot(ownerStep.publicSeq),
        reason: '决策必须挂在原始触发上，而不是群主公开行的 seq');
    expect(chain.routingDecisions.single.selectedMemberIds, [env.b.id]);
    expect(_routeCount(harness, env.a), 1);
    await harness.dispose();
  });

  // -------------------------------------------------------------------------
  // 10.14④ / 10.14⑤：**分辨力**用例（主循环变异测试的判据）
  //
  // 假 sidecar 的回合是瞬时完成的，顺序巧合会让「没有屏障 / 没有自点名过滤」也
  // 碰巧绿。下面两条不靠顺序巧合：一条用 per-handle gate 制造真实并发并把群主下一轮
  // 的门控时序钉住；一条直接断言决策名单与过滤日志。
  // -------------------------------------------------------------------------

  test('10.14④ wave 分辨力：丙被 gate 吊住时群主下一轮 group_route 请求不出现（M2 变异必红）',
      () async {
    final env = await _threeMemberGroup(
        parallelEnabled: true, ownerName: '甲', maxRounds: 4);
    final harness = env.harness;
    // 第一轮：群主点名乙、丙；乙瞬时沉默；丙的回合被 gate 吊住（真实并发）。
    _queueRoute(harness, env.a, ['乙', '丙']);
    _queuePass(harness, env.b);
    harness.support.sidecar.gateNextSendFor(env.c.handle);
    _queuePass(harness, env.c);

    final started1 = await harness.groups.send(
        groupId: harness.group.id, memberId: null, text: 'wave 分辨触发①');
    await _waitUntil(() => _routeCount(harness, env.a) >= 1,
        label: '等第一轮群主轮跑完');
    await _waitUntil(
        () => harness.support.sidecar.awaitingGateCountFor(env.c.handle) >= 1,
        label: '等丙的回合被门控吊住（wave 未完成）');
    _obs('第一轮：群主路由请求数 / 丙在途 gate',
        '${_routeCount(harness, env.a)} / '
            '${harness.support.sidecar.awaitingGateCountFor(env.c.handle)}');
    // 第二条触发的群主下一轮事件先排好：正确（有屏障）时它要等丙终态才被消费。
    _queueRoute(harness, env.a, []);
    final logs = <String>[];
    final originalDebugPrint = debugPrint;
    debugPrint = (String? message, {int? wrapWidth}) {
      if (message != null) logs.add(message);
    };
    try {
      final started2 = await harness.groups.send(
          groupId: harness.group.id, memberId: null, text: 'wave 分辨触发②');
      // 等到「群主下一轮被挡住」或「错误地提前起跑」二选一必然发生其一。
      await _waitUntil(
          () =>
              logs.any((line) => line.contains('群主轮等待 wave 收尾')) ||
              _routeCount(harness, env.a) > 1,
          label: '等群主下一轮被 wave 挡住（或错误地提前起跑）',
          limit: const Duration(seconds: 8));
      final waveLogs =
          logs.where((line) => line.contains('群主轮等待 wave 收尾')).toList();
      _obs('丙释放前的群主路由请求数',
          _routeCount(harness, env.a));
      _obs('wave 等待日志', waveLogs);
      expect(waveLogs, isNotEmpty,
          reason: 'M2 变异判据：丙未终态时群主下一轮必须被 wave 屏障挡住并留日志');
      expect(_routeCount(harness, env.a), 1,
          reason: '丙未终态前，群主第二条 group_route 请求不得出现（M2 变异会变 2）');
      expect(harness.groups.chainOf(harness.group.id).routingDecisions.length, 1,
          reason: '丙未终态前不得记第二条决策');

      // 释放丙 → wave 清空 → 群主下一轮按序出现。
      harness.support.sidecar.releaseGateFor(env.c.handle);
      final chain = await harness.waitForChain();
      _obs('链终态', '${chain.status}/${chain.stopReason} '
          '${_stepView(chain.steps)}');
      _obs('路由决策', [for (final d in chain.routingDecisions) d.toJson()]);
      expect(_routeCount(harness, env.a), 2,
          reason: '丙终态后群主下一轮必须真的发出（不能被永久 hold）');
      expect(chain.routingDecisions.length, 2);
      expect(chain.routingDecisions[1].triggerSeq, started2.triggerSeq,
          reason: '释放后的群主决策必须对应第二条触发');
      expect(chain.routingDecisions[1].fallback, isFalse);
      final cStep = chain.steps.singleWhere((step) =>
          step.memberId == env.c.id && step.triggerSeq == started1.triggerSeq);
      _obs('丙的第一波步骤', '${cStep.status}/${cStep.triggerSeq}');
      expect(cStep.status, 'passed');
      expect(chain.status, 'completed');
    } finally {
      debugPrint = originalDebugPrint;
      harness.support.sidecar.releaseGateFor(env.c.handle);
    }
    await harness.dispose();
  });

  test('10.14⑤ 自点名分辨力：members=[群主,乙] ⇒ 决策不含群主、群主不被额外起跑（M3 变异必红）',
      () async {
    final env = await _threeMemberGroup(ownerName: '甲');
    final harness = env.harness;
    // 群主把自己写进 members：产品必须过滤（只留乙）并留日志。
    _queueRoute(harness, env.a, ['甲', '乙']);
    _queuePass(harness, env.b);

    final logs = <String>[];
    final originalDebugPrint = debugPrint;
    debugPrint = (String? message, {int? wrapWidth}) {
      if (message != null) logs.add(message);
    };
    late GroupChainSnapshot chain;
    try {
      await harness.groups.send(
          groupId: harness.group.id, memberId: null, text: '自点名分辨触发');
      chain = await harness.waitForChain();
    } finally {
      debugPrint = originalDebugPrint;
    }
    _obs('链终态', '${chain.status}/${chain.stopReason} '
        '${_stepView(chain.steps)}');
    _obs('路由决策', [for (final d in chain.routingDecisions) d.toJson()]);
    final selfMentionLogs = logs
        .where((line) => line.contains('群主把自己的名字写进 members，已忽略'))
        .toList();
    _obs('自点名过滤日志', selfMentionLogs);
    expect(chain.routingDecisions.single.selectedMemberIds, [env.b.id],
        reason: 'M3 变异判据：决策的 selectedMemberIds 必须不含群主、只含乙');
    expect(chain.routingDecisions.single.selectedMemberIds,
        isNot(contains(env.a.id)));
    expect(selfMentionLogs, isNotEmpty,
        reason: '过滤必须留一行核心日志（M3 变异会红）');
    expect(_reactionCount(harness, env.a), 0,
        reason: '群主不能因自点名被当作波次成员额外起跑（它这一轮就是合并轮）');
    final ownerSteps =
        chain.steps.where((step) => step.memberId == env.a.id).toList();
    _obs('群主步骤', ownerSteps);
    expect(ownerSteps.length, 1, reason: '群主只在合并轮里跑过一次');
    expect(ownerSteps.single.source, 'reaction');
    expect(_reactionCount(harness, env.b), 1, reason: '乙是本波唯一被点名成员');
    expect(_routeCount(harness, env.a), 1);
    await harness.dispose();
  });

  test('12.2b 并行分支无上限：4 次非法后第 5 次合法 ⇒ 成功、无 failed 步骤', () async {
    final env = await _threeMemberGroup(
        parallelEnabled: true, ownerName: '甲', maxRounds: 3);
    final harness = env.harness;
    for (var i = 0; i < 4; i++) {
      _queueRoute(harness, env.a, ['小D']);
    }
    _queueRoute(harness, env.a, ['乙']);
    _queuePass(harness, env.b);
    await harness.groups.send(
        groupId: harness.group.id, memberId: null, text: '并行无上限交卷');
    final chain = await harness.waitForChain();
    _obs('链终态', '${chain.status}/${chain.stopReason} rounds=${chain.rounds} '
        '${_stepView(chain.steps)}');
    _obs('路由决策', chain.routingDecisions);
    expect(_routeCount(harness, env.a), 5);
    expect(chain.status, 'completed');
    expect(chain.steps.where((step) => step.isFailure), isEmpty);
    expect(chain.routingDecisions, hasLength(1));
    expect(chain.routingDecisions.single.selectedMemberIds, [env.b.id]);
    await harness.dispose();
  });

  test('11.1 非法 group_route 仍留响应形态日志（正文/工具/收尾 + 工具名单）', () async {
    final env = await _threeMemberGroup(ownerName: '甲');
    final harness = env.harness;
    _queueRoute(harness, env.a, ['小D']);
    _queueRoute(harness, env.a, ['乙']);
    _queuePass(harness, env.b);

    final logs = <String>[];
    final originalDebugPrint = debugPrint;
    debugPrint = (String? message, {int? wrapWidth}) {
      if (message != null) logs.add(message);
    };
    try {
      await harness.groups.send(
          groupId: harness.group.id, memberId: null, text: '11.1 响应形态现场');
      await harness.waitForChain();
    } finally {
      debugPrint = originalDebugPrint;
    }
    final shapes =
        logs.where((line) => line.contains('群主轮响应形态')).toList();
    _obs('群主轮响应形态日志', shapes);
    expect(shapes, isNotEmpty,
        reason: '非法调用必须记录模型实际响应形态（正文/工具收尾 + 工具名单），否则无法归因');
    final joined = shapes.join('\n');
    expect(joined, contains('group_route 调用=1 次'));
    expect(joined, contains('错误=invalid_group_route'));
    expect(joined, contains('工具=['));
    await harness.dispose();
  });
}
