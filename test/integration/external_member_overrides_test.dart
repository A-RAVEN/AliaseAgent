import 'package:flutter/foundation.dart';
import 'package:flutter_test/flutter_test.dart';

import 'package:alias_agent/models/group_member.dart';
import 'package:alias_agent/services/group_member_repository.dart';

import 'helpers/external_group_harness.dart';

/// 外部成员的覆盖层与重建（change `add-external-harness-agent` 任务 8.5 / 14.5）。
///
/// 2026-12-05 用户裁定后 `tools` 子集与内置同语义：收窄该成员经 MCP 桥暴露的应用
/// 工具面；未知工具照常拒绝。提示词追加 + 思考强度照常生效；重建清空 external 状态。
void main() {
  late ExternalGroupHarness harness;
  late List<String> logs;

  setUp(() async {
    logs = <String>[];
    final original = debugPrint;
    debugPrint = (String? message, {int? wrapWidth}) {
      if (message != null) logs.add(message);
    };
    addTearDown(() => debugPrint = original);
    harness = await ExternalGroupHarness.start(
      reactScript: 'valid',
      externalTools: const ['read_file', 'list_dir'],
      extraEnv: const ['set FAKE_CODEX_LIST_TOOLS=1'],
    );
  });

  tearDown(() async {
    await harness.stop();
  });

  void obs(String line) {
    // ignore: avoid_print
    print('  [OBS] $line');
  }

  List<String> listedTools() {
    final lists = harness.mcpToolLists();
    if (lists.isEmpty) return const [];
    final tools =
        ((lists.last['response'] as Map)['result'] as Map)['tools'] as List;
    return [for (final tool in tools) (tool as Map)['name'] as String];
  }

  test('覆盖层：未知工具拒绝；合法子集生效并收窄桥上的工具面；重建清空 thread', () async {
    final groupId = await harness.createGroup(title: '覆盖层组');
    final externalId =
        await harness.addMember(groupId, '外部', templateName: 'external');
    await harness.setExternalState(externalId,
        threadId: 'thr-old', lastSeq: 9);

    final rejected = await harness.ws.request('group.member.update', {
      'groupId': groupId,
      'memberId': externalId,
      'overrides': {
        'toolsSubset': ['ghost_tool'],
      },
    });
    obs('未知工具 update ⇒ error=${rejected['error']}');
    expect(rejected['error'], isNotNull,
        reason: '外部成员的 tools 子集与内置同语义：未知工具必须拒绝');

    final updated = await harness.ws.request('group.member.update', {
      'groupId': groupId,
      'memberId': externalId,
      'overrides': {
        'systemPromptAppend': '追加提示词：只吃素。',
        'thinkingEffort': 'ultra',
        'toolsSubset': ['read_file'],
      },
    });
    obs('update 结果=${updated['result']} error=${updated['error']}');
    expect(updated['error'], isNull);

    final member = await GroupMemberRepository().get(externalId);
    obs('重建后 external thread=${member!.externalThreadId} '
        'seq=${member.externalLastSeq}');
    expect(member.externalThreadId, isNull, reason: '重建实例必须清空旧 thread');
    expect(member.externalLastSeq, isNull);
    expect(logs.any((l) => l.contains('tools 子集')), isFalse,
        reason: 'tools 子集不再被忽略，不得再打「忽略」日志');

    // 下一次轮：thread/start 的 developerInstructions 含追加提示词；effort=ultra；
    // 桥上的工具面 = 模板 ∩ 子集（read_file 保留、list_dir 被收紧掉）。
    await harness.ws.request('group.send', {
      'groupId': groupId,
      'speaker': externalId,
      'text': '继续',
    });
    await harness.waitForChain(groupId);
    final requests = harness.appServerRequests();
    final threadStart = requests
        .lastWhere((e) =>
            e['direction'] == 'in' &&
            (e['payload'] as Map)['method'] == 'thread/start')
        ['payload'] as Map;
    final params = threadStart['params'] as Map;
    final instructions = '${params['developerInstructions']}';
    final turnStart = requests
        .lastWhere((e) =>
            e['direction'] == 'in' &&
            (e['payload'] as Map)['method'] == 'turn/start')
        ['payload'] as Map;
    final turnParams = turnStart['params'] as Map;
    obs('developerInstructions=$instructions');
    obs('turn effort=${turnParams['effort']}');
    expect(instructions, contains('追加提示词：只吃素。'));
    expect(turnParams['effort'], 'ultra');

    final tools = listedTools();
    obs('成员工具面=$tools');
    expect(tools, contains('read_file'));
    expect(tools, isNot(contains('list_dir')),
        reason: '覆盖层子集必须收窄桥上的工具面');
    expect(tools, contains('group_react'));

    // 成员句柄（工具执行上下文）与模板里的显式工具选择一致。
    final handle = GroupMember.memberHandle(groupId, externalId);
    expect(harness.sidecar.getWorkspace(handle).ok, isTrue,
        reason: '外部成员的工具执行上下文必须存在（14.2）');
  });
}
