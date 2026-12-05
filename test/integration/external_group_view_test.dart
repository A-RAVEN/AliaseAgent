import 'package:flutter_test/flutter_test.dart';

import 'helpers/external_group_harness.dart';

/// 外部成员的 effective / 成员视图（change `add-external-harness-agent` 任务 8.4）。
void main() {
  late ExternalGroupHarness harness;

  setUp(() async {
    harness = await ExternalGroupHarness.start(reactScript: 'valid');
  });

  tearDown(() async {
    await harness.stop();
  });

  void obs(String line) {
    // ignore: avoid_print
    print('  [OBS] $line');
  }

  test('group.list：外部成员 effective 给 providerKind/model/thinkingEffort，不声称工具/窗口', () async {
    final groupId = await harness.createGroup(
      title: '混合',
      reactionsEnabled: true,
      maxRounds: 1,
    );
    final builtinId = await harness.addMember(groupId, '内置');
    final externalId =
        await harness.addMember(groupId, '外部', templateName: 'external');

    final listed = await harness.ws.request('group.list');
    final groups = ((listed['result'] as Map)['groups'] as List).cast<Map>();
    final group = groups.firstWhere((g) => g['id'] == groupId);
    final members = (group['members'] as List).cast<Map>();
    final builtin = members.firstWhere((m) => m['id'] == builtinId);
    final external =
        members.firstWhere((m) => m['id'] == externalId);
    obs('内置 effective=${builtin['effective']}');
    obs('外部 effective=${external['effective']}');

    final externalEffective = external['effective'] as Map;
    expect(externalEffective['providerKind'], 'codex');
    expect(externalEffective['model'], 'gpt-6.2-sol');
    expect(externalEffective.containsKey('tools'), isFalse, reason: '外部成员不声称本产品工具清单');
    expect(externalEffective.containsKey('maxContextTokens'), isFalse,
        reason: '外部成员不声称本产品窗口');

    final builtinEffective = builtin['effective'] as Map;
    expect(builtinEffective['tools'], isA<List>());
    expect(builtinEffective.containsKey('maxContextTokens'), isTrue,
        reason: 'HTTP 成员的 effective 逐字不变');
  });

  test('group.view：外部成员返回 external 占位，不是历史拼的假快照', () async {
    final groupId = await harness.createGroup(
      title: '占位组',
      reactionsEnabled: true,
      maxRounds: 1,
    );
    final externalId =
        await harness.addMember(groupId, '外部', templateName: 'external');
    // 先让外部成员真实跑一轮（有历史，但不该被拼成快照）。
    await harness.ws.request('group.send', {
      'groupId': groupId,
      'text': '@外部 你好',
    });
    await harness.waitForChain(groupId);

    final view = await harness.ws.request('group.view', {
      'groupId': groupId,
      'memberId': externalId,
    });
    final result = view['result'] as Map;
    obs('group.view=${result}');
    expect(result['external'], isTrue);
    expect(result['snapshot'], isNull);
    expect('${result['note']}', contains('Codex 原生 thread'));
    expect('${result['note']}', contains('占用环'));
    expect('${result['note']}', contains('native 历史'));
    expect('${result['note']}', isNot(contains('本次运行内没发过言')));
  });
}
