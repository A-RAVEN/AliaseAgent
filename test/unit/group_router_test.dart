// 群主路由轮的**工具契约**（change `persistent-group-owner` 任务 1.1 / design D2 / D3 / D13）。
//
// 红先口径（实现前跑这条用例会红）：`kGroupRouteToolName` / `kGroupRouteToolDefinition` /
// `kGroupRouteInstruction` / `kGroupRouteReminder` / `parseGroupRouteCalls` 尚未实现，
// 文件连编译都过不去。
//
// 纯逻辑：不碰 DB、不碰 sidecar —— 名单用**显示名列表**（与 `Agent.groupRosterProvider`
// 同源），显示名 → memberId 的映射留给调度方（`GroupService`），这里只把名字收干净。
//
// 6.1 追加 `GroupRoutingDecision.toJson()` 的形状守卫（8 键、键恒在、顺序保留）。
import 'dart:convert';

import 'package:flutter_test/flutter_test.dart';

import 'package:alias_agent/services/group_reaction.dart'
    show kReactionStepSources;
import 'package:alias_agent/services/group_router.dart';
import 'package:alias_agent/services/group_service.dart'
    show GroupChainSnapshot, GroupSendStep;
import 'package:alias_agent/services/tool_catalog.dart';

void _obs(String label, Object? value) {
  // ignore: avoid_print
  print('[OBS] $label: $value');
}

/// 一个 `group_route` 的原始 `tool_use`（Agent 的 `onToolCall` 拦截到的就是这形状）。
Map<String, dynamic> _call(Object? members,
        {String id = 'route-1', bool pass = true, String message = ''}) =>
    {
      'type': 'tool_use',
      'id': id,
      'name': kGroupRouteToolName,
      'input': {'pass': pass, 'message': message, 'members': members},
    };

void main() {
  // 未移除成员的显示名（已移除的「丁」不在名单里 —— 名单来自每轮现读的 provider）。
  const roster = ['甲', '乙', '丙'];

  test('1.1 工具名与 input_schema：pass/message/members 三必填', () {
    _obs('工具名常量', kGroupRouteToolName);
    expect(kGroupRouteToolName, 'group_route');

    final schema = kGroupRouteToolDefinition['input_schema'] as Map;
    _obs('input_schema', kGroupRouteToolDefinition['input_schema']);
    expect(schema['type'], 'object');
    final properties = schema['properties'] as Map;
    expect((properties['pass'] as Map)['type'], 'boolean',
        reason: 'pass 是群主自己这轮说不说');
    expect((properties['message'] as Map)['type'], 'string',
        reason: 'message 是群主自己这轮的公开内容');
    final members = properties['members'] as Map;
    expect(members['type'], 'array', reason: 'members 必须是数组');
    expect((members['items'] as Map)['type'], 'string',
        reason: 'members 的项必须是字符串（显示名）');
    expect(schema['required'], ['pass', 'message', 'members'],
        reason: '三字段都必填（合并轮）');

    final description = kGroupRouteToolDefinition['description'] as String;
    _obs('工具描述', description);
    for (final anchor in ['有序', '空数组', '空白不敏感', 'pass']) {
      expect(description, contains(anchor), reason: '工具描述必须写清「$anchor」');
    }

    // 终态控制工具不进工具目录（与 `group_react` 同口径）。
    _obs('工具目录里是否有 group_route',
        ToolCatalog.instance.nameSet.contains(kGroupRouteToolName));
    expect(ToolCatalog.instance.nameSet, isNot(contains(kGroupRouteToolName)),
        reason: 'group_route 是终态控制工具，MUST NOT 进 ToolCatalog');
  });

  test('1.1 合法调用：pass/message 回传、显示名有序、空数组合法、空白不敏感', () {
    final ordered = parseGroupRouteCalls(
        [_call(['丙', '乙'], pass: false, message: '我来总结')], roster);
    _obs('有序选中的显示名', ordered.names);
    expect(ordered.isOk, isTrue, reason: '合法调用不得判非法：${ordered.error}');
    expect(ordered.pass, isFalse);
    expect(ordered.message, '我来总结');
    expect(ordered.names, ['丙', '乙'], reason: '顺序 = 起跑优先级，必须保留');

    final empty = parseGroupRouteCalls([_call([])], roster);
    _obs('空数组', empty.names);
    expect(empty.isOk, isTrue, reason: '[] = 无人需要接话，是合法结论（不是失败）');
    expect(empty.names, isEmpty);
    expect(empty.pass, isTrue);

    final padded = parseGroupRouteCalls([_call([' 乙 '])], roster);
    _obs('首尾空白', padded.names);
    expect(padded.isOk, isTrue, reason: '元素 trim + 空白不敏感匹配');
    expect(padded.names, ['乙']);
  });

  test('1.1 重复名字去重（保持首次出现顺序）', () {
    final duplicated = parseGroupRouteCalls([_call(['乙', '丙', '乙'])], roster);
    _obs('去重结果', duplicated.names);
    expect(duplicated.isOk, isTrue);
    expect(duplicated.names, ['乙', '丙'], reason: '去重且保持首次出现顺序');
  });

  test('1.1 缺调用 ⇒ kMissingGroupRouteError', () {
    final missing = parseGroupRouteCalls(const [], roster);
    _obs('缺调用', missing.error);
    expect(missing.isOk, isFalse);
    expect(missing.error, kMissingGroupRouteError);
  });

  test('1.1 多次调用 / 形状非法 ⇒ kInvalidGroupRouteError（含 pass/message 缺失）', () {
    Map<String, dynamic> raw(Object? input) => {
          'type': 'tool_use',
          'id': 'raw',
          'name': kGroupRouteToolName,
          'input': input,
        };
    for (final (label, calls) in <(String, List<Map<String, dynamic>>)>[
      ('多次调用', [_call(['乙'], id: 'a'), _call(['丙'], id: 'b')]),
      ('members 不是数组', [_call('乙')]),
      ('members 为 null', [_call(null)]),
      ('members 里有非字符串项', [_call([1, 2])]),
      ('members 里有空名字', [_call(['  '])]),
      ('input 不是对象', [raw('x')]),
      ('缺 pass', [
        raw({'message': '', 'members': <String>[]}),
      ]),
      ('缺 message', [
        raw({'pass': true, 'members': <String>[]}),
      ]),
      ('pass 不是布尔', [
        raw({'pass': 'yes', 'message': '', 'members': <String>[]}),
      ]),
      ('message 不是字符串', [
        raw({'pass': true, 'message': 1, 'members': <String>[]}),
      ]),
    ]) {
      final parsed = parseGroupRouteCalls(calls, roster);
      _obs('非法形态「$label」', parsed.error);
      expect(parsed.isOk, isFalse, reason: '「$label」必须判非法');
      expect(parsed.error, contains(kInvalidGroupRouteError),
          reason: '「$label」必须给可归因错误码');
    }
  });

  test('1.1 未知名字 / 已移除成员的名字 ⇒ 非法，且原因点名该名字', () {
    final unknown = parseGroupRouteCalls([_call(['戊'])], roster);
    _obs('未知名字', unknown.error);
    expect(unknown.isOk, isFalse);
    expect(unknown.error, contains('戊'), reason: '原因必须点名具体名字');

    // 「丁」已被移除 ⇒ 不在名单里：路由选它同样非法（不能把已移除成员拉回来起跑）。
    final removed = parseGroupRouteCalls([_call(['丁'])], roster);
    _obs('已移除成员', removed.error);
    expect(removed.isOk, isFalse);
    expect(removed.error, contains('丁'));

    // 模板名 / 成员 id 不算命中（只有显示名算）。
    for (final invalid in ['general', 'm-c']) {
      final parsed = parseGroupRouteCalls([_call([invalid])], roster);
      _obs('非显示名「$invalid」', parsed.error);
      expect(parsed.isOk, isFalse, reason: '「$invalid」不是显示名');
      expect(parsed.error, contains(invalid));
    }
  });

  test('12 合并轮指令、错误返回值与一句话提醒含要求的锚点', () {
    _obs('合并轮指令', kGroupRouteInstruction);
    for (final anchor in ['主持人', 'pass', 'members', '[]', '空白不敏感']) {
      expect(kGroupRouteInstruction, contains(anchor),
          reason: '合并轮指令必须含「$anchor」');
    }

    final errorResult = groupRouteErrorResult(
        'invalid_group_route：未知成员名「丁」（不在本群未移除成员名单里）',
        ['甲', '乙', '丙']);
    _obs('错误返回值', errorResult);
    for (final anchor in ['丁', '名单：甲、乙、丙', '修正后重新调用 group_route']) {
      expect(errorResult, contains(anchor),
          reason: '错误返回值必须含「$anchor」');
    }
    expect(errorResult, isNot(contains('input_schema')),
        reason: '错误返回值不复述 schema');
    expect(kGroupRouteReminder, '请以 group_route 收尾。');
  });

  // ---------------------------------------------------------------------------
  // 6.1 归因形状守卫（web 契约：`group.chain.routingDecisions` 的 8 个键）
  // ---------------------------------------------------------------------------

  test('6.1 GroupRoutingDecision.toJson() 恰好 8 键、reason 键恒在、顺序保留', () {
    final decision = const GroupRoutingDecision(
      triggerSeq: 7,
      ownerMemberId: 'm-a',
      selectedMemberIds: ['m-c', 'm-b'],
      fallback: false,
      model: 'test-model',
      inputTokens: 11,
      outputTokens: 4,
    );
    final json = decision.toJson();
    _obs('决策 JSON', jsonEncode(json));
    expect(json.keys.toSet(), {
      'triggerSeq',
      'ownerMemberId',
      'selectedMemberIds',
      'fallback',
      'reason',
      'model',
      'inputTokens',
      'outputTokens',
    }, reason: '键集合必须与 web protocol.ts 的契约完全一致（不许顺手加键）');
    expect(json['reason'], isNull, reason: 'reason 可为 null，但键必须恒在');
    expect(json['selectedMemberIds'], ['m-c', 'm-b'],
        reason: 'selectedMemberIds 必须保持顺序（= 起跑优先级）');

    final degraded = const GroupRoutingDecision(
      triggerSeq: 8,
      ownerMemberId: 'm-a',
      selectedMemberIds: ['m-a', 'm-b'],
      fallback: true,
      reason: '群主路由输出非法',
      model: 'test-model',
    ).toJson();
    _obs('降级决策 JSON', jsonEncode(degraded));
    expect(degraded.containsKey('reason'), isTrue,
        reason: '降级记录的 reason 键必须在');
    expect(degraded['reason'], isNotNull, reason: '降级必须有可归因原因');

    // `group.chain` 的输出形状：`routingDecisions` 是数组、路由记录**不进 steps**。
    final snapshot = GroupChainSnapshot(
      groupId: 'g-1',
      status: 'completed',
      rounds: 1,
      steps: const [
        GroupSendStep(memberId: 'm-b', source: 'reaction', status: 'replied'),
      ],
      stopReason: 'all_passed',
      routingDecisions: [decision],
    );
    final chainJson = snapshot.toJson();
    _obs('group.chain JSON', jsonEncode(chainJson));
    expect(chainJson['routingDecisions'], isA<List<dynamic>>(),
        reason: 'routingDecisions 必须是数组（additive 字段）');
    expect((chainJson['routingDecisions'] as List).single, json,
        reason: '链输出里的决策必须逐键等于 toJson() 的结果');
    final stepMaps =
        (chainJson['steps'] as List).cast<Map<String, dynamic>>();
    for (final step in stepMaps) {
      _obs('step', step);
      expect(step.containsKey('routingDecisions'), isFalse,
          reason: '路由记录 MUST NOT 混进 steps');
      expect(kReactionStepSources, contains(step['source']),
          reason: 'steps.source 只来自封闭枚举（不新增路由 step）');
    }
  });

  // ---------------------------------------------------------------------------
  // 二轮返工 2.5（缺陷 D / T5）：显示名是标签不是标识符 —— 空白不敏感匹配
  // ---------------------------------------------------------------------------

  test('2.5 空白不敏感匹配：小C 命中「小 C」并按名单规范名返回，未知名仍报原名', () {
    const spacedRoster = ['小 C', '小B', '甲'];

    final noSpace = parseGroupRouteCalls([_call(['小C'])], spacedRoster);
    _obs('「小C」→', noSpace.names);
    expect(noSpace.isOk, isTrue,
        reason: '显示名是标签：模型漏一个空格不能算未知成员（2026-12-02 实测事故）');
    expect(noSpace.names, ['小 C'],
        reason: '命中后必须按名单里的规范名返回（下游按规范名映射 memberId）');

    for (final variant in ['小   C', '  小C  ', '小\tC']) {
      final parsed = parseGroupRouteCalls([_call([variant])], spacedRoster);
      _obs('空白变体「$variant」→', parsed.names);
      expect(parsed.isOk, isTrue, reason: '空白变体必须命中：$variant');
      expect(parsed.names, ['小 C']);
    }

    // 规范化后仍不在名单 ⇒ 未知，原因必须带**原输入名**（不是归一化后的名字）。
    final unknown = parseGroupRouteCalls([_call(['小D'])], spacedRoster);
    _obs('未知名「小D」→', unknown.error);
    expect(unknown.isOk, isFalse);
    expect(unknown.error, contains(kInvalidGroupRouteError));
    expect(unknown.error, contains('小D'));

    // 只有空白的名字仍算空名字（不是"空白不敏感"的遗漏）。
    final blank = parseGroupRouteCalls([_call(['   '])], spacedRoster);
    expect(blank.isOk, isFalse);
    expect(blank.error, contains('空名字'));

    // 去重按规范名收敛：两种空格写法选同一人只出现一次。
    final deduped =
        parseGroupRouteCalls([_call(['小C', '小 C'])], spacedRoster);
    _obs('空白变体去重 →', deduped.names);
    expect(deduped.isOk, isTrue);
    expect(deduped.names, ['小 C'], reason: '规范名相同只保留一次');
  });
}
