import 'package:flutter_test/flutter_test.dart';

import 'package:alias_agent/models/message.dart';
import 'package:alias_agent/services/group_member_repository.dart';

import 'helpers/external_group_harness.dart';

/// 外部成员的增量投递（change `add-external-harness-agent` 任务 8.2 / design D3）。
///
/// 抓**实际发给假 App Server 的 turn 文本**：私有行不投递、自己的公开行不回声、
/// 水位之前的旧行不重发；首轮 bootstrap 含群名册 + 触发消息 + 历史边界。
void main() {
  late ExternalGroupHarness harness;
  late String groupId;
  late String externalId;
  late String builtinId;

  setUp(() async {
    harness = await ExternalGroupHarness.start(reactScript: 'valid');
    groupId = await harness.createGroup(title: '投递组');
    builtinId = await harness.addMember(groupId, '内置');
    externalId = await harness.addMember(groupId, '外部', templateName: 'external');
  });

  tearDown(() async {
    await harness.stop();
  });

  void obs(String line) {
    // ignore: avoid_print
    print('  [OBS] $line');
  }

  test('增量轮：只发水位之后的新公开行；私有行/自己的行/旧行都不出现', () async {
    final old = await harness.insertMessage(
        sessionId: groupId, content: '@外部 旧消息');
    final secret = await harness.insertMessage(
      sessionId: groupId,
      content: 'THINKING_SECRET',
      role: 'assistant',
      author: builtinId,
      visibility: Message.visibilityPrivateToAuthor,
    );
    final publicReply = await harness.insertMessage(
      sessionId: groupId,
      content: '旧公开回复',
      role: 'assistant',
      author: builtinId,
    );
    final own = await harness.insertMessage(
      sessionId: groupId,
      content: '我自己以前说的',
      role: 'assistant',
      author: externalId,
    );
    await harness.setExternalState(
      externalId,
      threadId: 'thr-prev',
      lastSeq: own.seq,
    );

    final sent = await harness.ws.request('group.send', {
      'groupId': groupId,
      'speaker': externalId,
      'text': '新的公开消息',
    });
    obs('group.send=${sent['result']} 历史 seq=${[old.seq, secret.seq, publicReply.seq, own.seq]}');
    final chain = await harness.waitForChain(groupId);
    final steps = (chain['steps'] as List).cast<Map>();
    obs('链=${chain['status']} steps=${steps.map((s) => '${s['memberId']}/${s['status']}').toList()}');

    final inputs = harness.turnInputs();
    obs('实际 turn 输入=${inputs.map((i) => i.replaceAll('\n', ' | ')).toList()}');
    expect(inputs, hasLength(1));
    final text = inputs.single;
    expect(text, '新的公开消息');
    expect(text, isNot(contains('THINKING_SECRET')));
    expect(text, isNot(contains('我自己以前说的')));
    expect(text, isNot(contains('旧公开回复')));
    expect(text, isNot(contains('@外部 旧消息')));

    final member = await GroupMemberRepository().get(externalId);
    obs('水位=${member!.externalLastSeq} thread=${member.externalThreadId}');
    expect(member.externalThreadId, 'thr-prev', reason: '续用原 thread');
    expect(member.externalLastSeq, greaterThan(own.seq!));
  });

  test('首轮 bootstrap：群名册 + 触发消息 + 历史边界；不含私有行', () async {
    await harness.insertMessage(
      sessionId: groupId,
      content: '@外部 第一条',
      visibility: Message.visibilityPublic,
    );
    await harness.insertMessage(
      sessionId: groupId,
      content: 'TOOL_SECRET',
      role: 'assistant',
      author: builtinId,
      visibility: Message.visibilityPrivateToAuthor,
    );
    await harness.ws.request('group.send', {
      'groupId': groupId,
      'speaker': externalId,
      'text': '最近一条提问',
    });
    await harness.waitForChain(groupId);
    final inputs = harness.turnInputs();
    obs('bootstrap 输入=${inputs.single.replaceAll('\n', ' | ')}');
    expect(inputs, hasLength(1));
    final text = inputs.single;
    expect(text, contains('投递组'));
    expect(text, contains('内置'));
    expect(text, contains('外部'));
    expect(text, contains('最近一条提问'));
    expect(text, contains('更早的 native 历史不在本 thread 里'));
    expect(text, isNot(contains('TOOL_SECRET')));
  });
}
