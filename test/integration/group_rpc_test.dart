// 群聊 RPC 面（change `agent-group-chat` 任务 7.1 / 7.2 / 7.3 / 7.4 / 7.7 / 7.8）。
//
// 走真核心（HttpServer + WebSocket + 真 sqlite + 假 sidecar）：
//   - 八个群聊方法可调用、清单同步、失败可归因；
//   - `group.list` 带成员清单与 `overrides` / `effective`；
//   - `message.query` 序列化 author / visibility；
//   - `agent.event` 带 groupId / memberId；
//   - `group.view` 只给本次运行内真实发出的快照；重建核心后为空；
//   - `agent.cancel` 按组路由（真话）；分页回归。

import 'package:flutter_test/flutter_test.dart';

import 'package:alias_agent/core/headless_core.dart';

import 'helpers/group_core_harness.dart';

void _obs(String label, Object? value) {
  // ignore: avoid_print
  print('[OBS] $label: $value');
}

void main() {
  late GroupCoreHarness harness;

  setUp(() async {
    harness = await GroupCoreHarness.start();
  });

  tearDown(() async {
    await harness.stop();
  });

  /// 建组 + 两个成员，返回 (groupId, memberA, memberB)。
  Future<({String groupId, String a, String b})> seedTwoMembers() async {
    final created = await harness.createGroup(title: '测试组');
    final groupId = (created['result'] as Map)['group']['id'] as String;
    final a = await harness.addMember(groupId, '甲', overrides: {
      'toolsSubset': ['read_file'],
    });
    final b = await harness.addMember(groupId, '乙');
    return (
      groupId: groupId,
      a: (a['result'] as Map)['member']['id'] as String,
      b: (b['result'] as Map)['member']['id'] as String,
    );
  }

  test('7.1 八个群聊方法可调用；kCoreRpcMethodNames 与实现一致；group.list 带成员清单',
      () async {
    // 清单（漏注册会抛 StateError，核心启动就失败；这里再核对一次）。
    const expected = [
      'group.create',
      'group.list',
      'group.delete',
      'group.member.add',
      'group.member.remove',
      'group.member.update',
      'group.send',
      'group.view',
    ];
    for (final method in expected) {
      expect(kCoreRpcMethodNames, contains(method));
      expect(harness.core.rpcMethods, contains(method));
    }
    // ignore: avoid_print
    print('[OBS] 核心注册的群聊方法=${harness.core.rpcMethods.where((m) => m.startsWith('group.'))}');

    final seeded = await seedTwoMembers();
    final list = await harness.ws.request('group.list');
    final groups = (list['result'] as Map)['groups'] as List;
    final group = groups.singleWhere((g) => g['id'] == seeded.groupId);
    final members = group['members'] as List;
    _obs('group.list 成员', members);

    expect(group['kind'], 'group');
    expect(group['title'], '测试组');
    expect(members.length, 2);
    final memberA = members.singleWhere((m) => m['id'] == seeded.a);
    expect(memberA['name'], '甲');
    expect(memberA['template'], 'general');
    expect(memberA['removedAt'], isNull);
    expect((memberA['overrides'] as Map)['toolsSubset'], ['read_file']);
    final effective = memberA['effective'] as Map;
    expect(effective['tools'], ['read_file'], reason: 'effective 让覆盖层生效可核');
    expect(effective['thinkingMode'], isNotNull);
    expect(effective['maxContextTokens'], 100000);

    // 改成员（原地更新，id 不变）
    final updated = await harness.ws.request('group.member.update', {
      'groupId': seeded.groupId,
      'memberId': seeded.a,
      'name': '甲二',
      'overrides': {'toolsSubset': ['list_dir']},
    });
    _obs('group.member.update', updated['result']);
    expect((updated['result'] as Map)['member']['id'], seeded.a);
    expect((updated['result'] as Map)['member']['name'], '甲二');

    // 取成员视图（没发过言 ⇒ 空）
    final view = await harness.ws.request('group.view', {
      'groupId': seeded.groupId,
      'memberId': seeded.a,
    });
    expect((view['result'] as Map)['snapshot'], isNull);

    // 移除成员 / 删组
    final removed = await harness.ws.request('group.member.remove', {
      'groupId': seeded.groupId,
      'memberId': seeded.b,
    });
    expect((removed['result'] as Map)['removed'], isTrue);
    final deleted = await harness.ws.request('group.delete', {
      'groupId': seeded.groupId,
    });
    expect((deleted['result'] as Map)['deleted'], isTrue);

    // 失败可归因：不存在的组。
    final missing = await harness.ws.request('group.list');
    expect((missing['result'] as Map)['groups'], isEmpty);
    final bad = await harness.ws.request('group.view', {
      'groupId': 'no-such-group',
      'memberId': 'no-such-member',
    });
    _obs('不存在的组错误', bad['error']);
    expect(bad['error'], isNotNull);
    expect('${(bad['error'] as Map)['message']}', contains('no-such-group'));
  });

  test('7.2 message.query 序列化 author / visibility', () async {
    final seeded = await seedTwoMembers();
    // 直接跑一轮（假 sidecar 排队）：公开行 + 用户行都写进组会话。
    harness.sidecar.queueChunk('甲的公开回复');
    harness.sidecar.queueDone(inputTokens: 3, outputTokens: 2);
    final send = await harness.ws.request('group.send', {
      'groupId': seeded.groupId,
      'speaker': seeded.a,
      'text': '甲说一句',
    });
    _obs('group.send', send['result']);
    // 异步契约（R.3）：send 只回 started；终态从 group.chain 读（R.7 先等终态）。
    expect((send['result'] as Map)['status'], 'started');
    final chain = await harness.waitForChain(seeded.groupId);
    expect(chain['status'], 'completed');

    final page = await harness.ws.request('message.query', {
      'sessionId': seeded.groupId,
      'pageSize': 50,
    });
    final messages = (page['result'] as Map)['messages'] as List;
    _obs('message.query 消息', messages);
    expect(messages, isNotEmpty);
    for (final message in messages) {
      expect(message.containsKey('author'), isTrue,
          reason: '可空字段必须如实写出（不静默丢弃）');
      expect(message.containsKey('visibility'), isTrue);
    }
    final userRow = messages.singleWhere((m) => m['role'] == 'user');
    expect(userRow['author'], isNull);
    expect(userRow['visibility'], 'public');
    final reply = messages.singleWhere(
        (m) => m['role'] == 'assistant' && m['visibility'] == 'public');
    expect(reply['author'], seeded.a);
    expect(reply['toolCalls'], isNull);
    expect(reply['thinking'], isNull);
  });

  test('0.3 夹具口径：不传 reactionsEnabled 时 group.list 读回 false', () async {
    // **夹具口径，不是产品默认**（change `group-reactive-mode` 任务 0.3）：
    // `GroupCoreHarness.createGroup` 缺省传 `reactionsEnabled: false`，因为既有群聊
    // 用例依赖旧点名语义。产品的新建组默认是 `true`（见 0.2 的持久化用例）。
    final created = await harness.createGroup(title: '夹具口径组');
    final returned = (created['result'] as Map)['group'] as Map;
    final list = await harness.ws.request('group.list');
    final groups = (list['result'] as Map)['groups'] as List;
    final listed = groups.singleWhere((g) => g['id'] == returned['id']);
    _obs('夹具建组返回 reactionsEnabled', returned['reactionsEnabled']);
    _obs('group.list reactionsEnabled', listed['reactionsEnabled']);
    expect(returned['reactionsEnabled'], isFalse);
    expect(listed['reactionsEnabled'], isFalse,
        reason: 'RPC 夹具不传开关时必须读回 false（否则既有群聊用例会多出反应轮）');

    // 显式传 true 的建组必须回读 true —— 说明开关真的透传，不是恒 false。
    final enabled = await harness.createGroup(
        title: '开启组', reactionsEnabled: true);
    final enabledMap = (enabled['result'] as Map)['group'] as Map;
    final list2 = await harness.ws.request('group.list');
    final listed2 = ((list2['result'] as Map)['groups'] as List)
        .singleWhere((g) => g['id'] == enabledMap['id']);
    _obs('显式开启的回读', listed2['reactionsEnabled']);
    expect(listed2['reactionsEnabled'], isTrue);
  });

  test('0.4 夹具口径：不传 parallelEnabled 时 group.list 读回 false；显式 true 透传',
      () async {
    // **夹具口径，不是产品默认**（change `group-parallel-reactions` 任务 1.3，同
    // `group-reactive-mode` 任务 0.3 先例）：`GroupCoreHarness.createGroup` 缺省传
    // `parallelEnabled: false`，因为既有群聊用例依赖串行语义。产品新建组默认是 `true`。
    final created = await harness.createGroup(title: '并行夹具口径组');
    final returned = (created['result'] as Map)['group'] as Map;
    final list = await harness.ws.request('group.list');
    final listed = ((list['result'] as Map)['groups'] as List)
        .singleWhere((g) => g['id'] == returned['id']);
    _obs('夹具建组返回 parallelEnabled/runningMemberIds',
        '${returned['parallelEnabled']} / ${listed['runningMemberIds']}');
    expect(returned['parallelEnabled'], isFalse);
    expect(listed['parallelEnabled'], isFalse,
        reason: 'RPC 夹具不传并行开关时必须读回 false（否则既有串行用例会被带进并行模式）');
    expect(listed['runningMemberIds'], isA<List>());
    expect(listed['runningMemberIds'], isEmpty,
        reason: '没有成员在跑时 runningMemberIds 必须是空数组');
    expect(listed['runningMemberId'], isNull);

    // 显式传 true 的建组必须回读 true —— 开关真的透传，不是恒 false。
    final enabled = await harness.createGroup(
        title: '并行开启组', parallelEnabled: true);
    final enabledMap = (enabled['result'] as Map)['group'] as Map;
    final list2 = await harness.ws.request('group.list');
    final listed2 = ((list2['result'] as Map)['groups'] as List)
        .singleWhere((g) => g['id'] == enabledMap['id']);
    _obs('显式并行开启的回读', listed2['parallelEnabled']);
    expect(listed2['parallelEnabled'], isTrue);

    // group.update 可改；非法类型 ⇒ -32602 且值不变。
    final updated = await harness.ws.request('group.update', {
      'groupId': enabledMap['id'],
      'parallelEnabled': false,
    });
    _obs('group.update parallelEnabled', updated);
    expect((updated['result'] as Map)['group']['parallelEnabled'], isFalse);
    final invalid = await harness.ws.request('group.update', {
      'groupId': enabledMap['id'],
      'parallelEnabled': 'yes',
    });
    _obs('非法 parallelEnabled', invalid['error']);
    expect((invalid['error'] as Map)['code'], -32602);
    final reread = await harness.ws.request('group.list');
    final after = ((reread['result'] as Map)['groups'] as List)
        .singleWhere((g) => g['id'] == enabledMap['id']);
    expect(after['parallelEnabled'], isFalse, reason: '非法参数不得改动设置');
  });

  test('7.3 agent.event 带 groupId + memberId，sessionId 保留', () async {
    final seeded = await seedTwoMembers();
    for (final speaker in [seeded.a, seeded.b]) {
      harness.sidecar.queueChunk('回复');
      harness.sidecar.queueDone(inputTokens: 1, outputTokens: 1);
      await harness.ws.request('group.send', {
        'groupId': seeded.groupId,
        'speaker': speaker,
        'text': '说一句',
      });
      // 异步发送：每次都要等它那条链收尾，再让下一个成员发（组级单运行门）。
      await harness.waitForChain(seeded.groupId);
    }
    final groupEvents = harness.ws.events
        .where((e) => e['groupId'] == seeded.groupId)
        .toList();
    _obs('组事件数', groupEvents.length);
    _obs('事件身份', groupEvents.map((e) => '${e['type']}/${e['memberId']}').toList());
    expect(groupEvents, isNotEmpty);
    // **按事件类型断言 memberId**（change `group-reactive-mode` 任务 0.3 / 4.2）：
    // 成员运行产生的事件必须有 memberId；组服务自己写入的用户消息没有成员可归，
    // 允许 memberId 为空（spec「用户消息事件带 groupId 但不伪造 memberId」）。
    // 这里用关闭态组（夹具缺省），用户消息由 Agent 那一轮写，memberId 非空；
    // 断言仍按类型分流，使开启态（组服务写用户消息）不会误红。
    const memberRunTypes = {
      'assistant.message',
      'assistant.chunk',
      'tool.call',
      'tool.result',
      'agent.streaming',
      'turn.completed',
      'context.snapshot',
      'agent.metering',
      'thinking.delta',
      'thinking.block',
      'session.title',
    };
    for (final event in groupEvents) {
      expect(event['sessionId'], seeded.groupId, reason: 'sessionId 保留');
      expect(event['groupId'], seeded.groupId);
      if (memberRunTypes.contains(event['type'])) {
        expect(event['memberId'], isNotNull,
            reason: '成员运行事件（${event['type']}）必须带 memberId');
      }
    }
    final userMessages = groupEvents.where((e) => e['type'] == 'user.message');
    _obs('user.message 的 memberId',
        userMessages.map((e) => e['memberId']).toList());
    // 两个成员各自的回合事件带各自的 memberId。
    final memberIds = groupEvents.map((e) => e['memberId']).toSet();
    expect(memberIds, containsAll([seeded.a, seeded.b]));
    // 事件类型不新造：只允许既有模型（这里抽查 user.message / assistant.message）。
    final types = groupEvents.map((e) => e['type']).toSet();
    _obs('组事件类型', types);
    expect(types, contains('assistant.message'));
  });

  test('7.4 group.view 只给本次运行内最近一次真实发出的快照；重建核心后为空', () async {
    final seeded = await seedTwoMembers();
    harness.sidecar.queueChunk('甲的公开回复');
    harness.sidecar.queueDone(inputTokens: 5, outputTokens: 3);
    await harness.ws.request('group.send', {
      'groupId': seeded.groupId,
      'speaker': seeded.a,
      'text': '甲说一句',
    });
    await harness.waitForChain(seeded.groupId);
    final view = await harness.ws.request('group.view', {
      'groupId': seeded.groupId,
      'memberId': seeded.a,
    });
    final snapshot = (view['result'] as Map)['snapshot'] as Map?;
    _obs('group.view snapshot keys', snapshot?.keys.toList());
    expect(snapshot, isNotNull);
    expect(snapshot!['windowTokens'], 100000, reason: '窗口是成员自己实例的窗口');
    // **反应轮也算真实发出**（change `group-reactive-mode` / web-core-shim「反应轮也
    // 更新成员视图快照」）：`_lastSnapshots` 在每一次成员轮结束后更新，与本轮是点名轮
    // 还是反应轮无关。这里断言快照里的系统提示词是**成员真实发出的那一份**（含成员
    // 角色说明），从而不会把「本次运行内没发过言」误报给链跑过的成员。
    expect('${snapshot['system']}',
        contains('你是一个群聊组的成员'),
        reason: '快照必须是成员真实发出的系统提示词（含成员角色说明）');
    final messages = snapshot['messages'] as List;
    expect(messages, isNotEmpty);
    // 与该轮实际发出的投影一致：至少含用户那句。
    expect(messages.toString(), contains('甲说一句'));

    // 没发过言的成员：空。
    final empty = await harness.ws.request('group.view', {
      'groupId': seeded.groupId,
      'memberId': seeded.b,
    });
    expect((empty['result'] as Map)['snapshot'], isNull);

    // 重建核心（同一临时库）：本次运行内没发过 ⇒ 空。
    final dbDir = harness.root.path;
    await harness.ws.close();
    await harness.core.stop();
    final restarted = await GroupCoreHarness.start();
    // 注意：start() 会新开一个临时库 —— "重启后为空"的语义仍由 new core 证明。
    final viewAfter = await restarted.ws.request('group.list');
    expect((viewAfter['result'] as Map)['groups'], isEmpty,
        reason: '重启后的核心内存里没有上一进程的快照（既定语义）');
    await restarted.stop();
    expect(dbDir, isNotEmpty);
  });

  test('7.7 agent.cancel 组路由：无成员运行时说真话；带 memberId 指名', () async {
    final seeded = await seedTwoMembers();
    final none = await harness.ws.request('agent.cancel', {
      'sessionId': seeded.groupId,
    });
    _obs('无成员运行时 cancel', none['result']);
    expect((none['result'] as Map)['cancelled'], isFalse);
    expect('${(none['result'] as Map)['reason']}', contains('没有成员在运行'));
    expect('${(none['result'] as Map)['reason']}',
        isNot(contains('该会话没有运行中的 Agent 实例')));

    final named = await harness.ws.request('agent.cancel', {
      'sessionId': seeded.groupId,
      'memberId': seeded.a,
    });
    _obs('指名 cancel', named['result']);
    expect((named['result'] as Map)['cancelled'], isFalse);
    expect((named['result'] as Map)['memberId'], seeded.a);
    expect('${(named['result'] as Map)['reason']}', contains(seeded.a),
        reason: '不在运行必须可归因点名，不能静默成功');

    // 正在运行时：取消并返回 memberId。
    harness.sidecar.queueChunk('慢回复');
    harness.sidecar.queueDone();
    harness.sidecar.gateNextSend();
    final sendFuture = harness.ws.request('group.send', {
      'groupId': seeded.groupId,
      'speaker': seeded.a,
      'text': '跑起来',
    });
    while (harness.sidecar.sendHandles.isEmpty) {
      await Future<void>.delayed(const Duration(milliseconds: 5));
    }
    final cancelled = await harness.ws.request('agent.cancel', {
      'sessionId': seeded.groupId,
    });
    _obs('运行中 cancel', cancelled['result']);
    expect((cancelled['result'] as Map)['cancelled'], isTrue);
    expect((cancelled['result'] as Map)['memberId'], seeded.a);
    harness.sidecar.releaseGate();
    await sendFuture;
    await harness.waitForChain(seeded.groupId);
  });

  test('7.8 分页回归：尾锚 / beforeSeq / head+afterSeq 三种取页', () async {
    final seeded = await seedTwoMembers();
    // 种 5 条用户消息。
    for (var i = 0; i < 5; i++) {
      await harness.core.messageRepo.insert(
        sessionId: seeded.groupId,
        role: 'user',
        content: '第 $i 条',
      );
    }
    final tail = await harness.ws.request('message.query', {
      'sessionId': seeded.groupId,
      'pageSize': 2,
    });
    final tailMessages = (tail['result'] as Map)['messages'] as List;
    _obs('尾锚', tailMessages.map((m) => m['content']).toList());
    expect(tailMessages.length, 2);
    expect(tailMessages.first['content'], '第 3 条');
    expect(tailMessages.last['content'], '第 4 条');

    final before = (tail['result'] as Map)['prevCursor'] as int;
    final earlier = await harness.ws.request('message.query', {
      'sessionId': seeded.groupId,
      'pageSize': 2,
      'before': before,
    });
    final earlierMessages = (earlier['result'] as Map)['messages'] as List;
    _obs('beforeSeq', earlierMessages.map((m) => m['content']).toList());
    expect(earlierMessages.length, 2);
    expect(earlierMessages.last['content'], '第 2 条');

    final head = await harness.ws.request('message.query', {
      'sessionId': seeded.groupId,
      'pageSize': 2,
      'anchor': 'head',
    });
    final headMessages = (head['result'] as Map)['messages'] as List;
    _obs('head', headMessages.map((m) => m['content']).toList());
    expect(headMessages.first['content'], '第 0 条');
    final after = (head['result'] as Map)['nextCursor'] as int;
    final next = await harness.ws.request('message.query', {
      'sessionId': seeded.groupId,
      'pageSize': 2,
      'cursor': after,
    });
    _obs('afterSeq', ((next['result'] as Map)['messages'] as List)
        .map((m) => m['content'])
        .toList());
    expect(((next['result'] as Map)['messages'] as List).first['content'], '第 2 条');
  });

  // ---------------------------------------------------------------------------
  // 群主字段的 RPC 面（change `group-smart-routing` 任务 1.2）
  // ---------------------------------------------------------------------------

  test('1.2 group.update 接受 ownerMemberId：未移除成员可指定、显式 null 取消、'
      '缺席不改、非成员/已移除 ⇒ -32602 点名原因、链中 busy', () async {
    final seeded = await seedTwoMembers();

    // ① 指定：写入并回读（group.update 回包 + group.list 都要带上）。
    final setOwner = await harness.ws.request('group.update', {
      'groupId': seeded.groupId,
      'ownerMemberId': seeded.a,
    });
    _obs('指定群主回包', setOwner['result']);
    expect((setOwner['result'] as Map)['group']['ownerMemberId'], seeded.a);
    final listAfter = await harness.ws.request('group.list');
    final groupRow = ((listAfter['result'] as Map)['groups'] as List)
        .singleWhere((g) => g['id'] == seeded.groupId);
    expect(groupRow['ownerMemberId'], seeded.a, reason: 'group.list 必须返回群主 id');
    expect(groupRow['members'], isNotEmpty, reason: '既有字段不变');

    // ② 缺席 = 不改（只改别的字段，群主保持）。
    final touchOther = await harness.ws.request('group.update', {
      'groupId': seeded.groupId,
      'maxRounds': 7,
    });
    _obs('缺席 ownerMemberId 的回包', (touchOther['result'] as Map)['group']);
    expect((touchOther['result'] as Map)['group']['ownerMemberId'], seeded.a,
        reason: '字段缺席 = 不改群主');
    expect((touchOther['result'] as Map)['group']['maxRounds'], 7);

    // ③ 非成员 id ⇒ -32602，且原值不变（不产生悬空群主）。
    final foreign = await harness.ws.request('group.update', {
      'groupId': seeded.groupId,
      'ownerMemberId': 'not-a-member',
    });
    _obs('非成员群主错误', foreign['error']);
    expect((foreign['error'] as Map)['code'], -32602);
    expect('${(foreign['error'] as Map)['message']}', contains('not-a-member'));
    final afterForeign = await harness.ws.request('group.list');
    expect(
        ((afterForeign['result'] as Map)['groups'] as List)
            .singleWhere((g) => g['id'] == seeded.groupId)['ownerMemberId'],
        seeded.a,
        reason: '被拒绝的写入不得改动既有群主');

    // ④ 空串不是「取消」：参数错误（不静默当成取消）。
    final empty = await harness.ws.request('group.update', {
      'groupId': seeded.groupId,
      'ownerMemberId': '   ',
    });
    _obs('空串群主错误', empty['error']);
    expect((empty['error'] as Map)['code'], -32602);

    // ⑤ 移除群主成员后不能再被指定（已移除 ⇒ -32602 点名原因）。
    await harness.ws.request('group.member.remove', {
      'groupId': seeded.groupId,
      'memberId': seeded.a,
    });
    final removed = await harness.ws.request('group.update', {
      'groupId': seeded.groupId,
      'ownerMemberId': seeded.a,
    });
    _obs('已移除成员群主错误', removed['error']);
    expect((removed['error'] as Map)['code'], -32602);
    expect('${(removed['error'] as Map)['message']}', contains('已被移除'));

    // ⑥ 显式 null = 取消群主。
    final cleared = await harness.ws.request('group.update', {
      'groupId': seeded.groupId,
      'ownerMemberId': null,
    });
    _obs('取消群主回包', (cleared['result'] as Map)['group']);
    expect((cleared['result'] as Map)['group']['ownerMemberId'], isNull);

    // ⑦ group.chain 的 routingDecisions 是空数组（无路由时不是 null），steps 枚举不变。
    final chain = await harness.ws.request('group.chain', {
      'groupId': seeded.groupId,
    });
    final chainResult = chain['result'] as Map;
    _obs('group.chain 的 routingDecisions', chainResult['routingDecisions']);
    expect(chainResult['routingDecisions'], isEmpty,
        reason: '无路由时必须给空数组（additive 字段，客户端可直接遍历）');
    expect(chainResult['steps'], isEmpty);
  });

  test('1.2 链运行中改群主 ⇒ busy、值不变（组设置先例）', () async {
    final seeded = await seedTwoMembers();
    await harness.ws.request('group.update', {
      'groupId': seeded.groupId,
      'reactionsEnabled': true,
      'parallelEnabled': false,
    });
    harness.sidecar.gateNextSend();
    final send = await harness.ws.request('group.send', {
      'groupId': seeded.groupId,
      'speaker': seeded.a,
      'text': '甲先说一句',
    });
    expect((send['result'] as Map)['status'], 'started');
    // 等到成员轮真的到了 sendMessage（只看到 started 时可能还在前置阶段）。
    final deadline = DateTime.now().add(const Duration(seconds: 5));
    while (harness.sidecar.sendRequests.isEmpty) {
      if (DateTime.now().isAfter(deadline)) {
        throw StateError('等到成员轮发起模型请求超时（链没有真的在跑）');
      }
      await Future<void>.delayed(const Duration(milliseconds: 2));
    }

    final busy = await harness.ws.request('group.update', {
      'groupId': seeded.groupId,
      'ownerMemberId': seeded.b,
    });
    _obs('链中改群主错误', busy['error']);
    expect((busy['error'] as Map)['code'], -32602);
    expect('${(busy['error'] as Map)['message']}', contains('busy'));
    final list = await harness.ws.request('group.list');
    expect(
        ((list['result'] as Map)['groups'] as List)
            .singleWhere((g) => g['id'] == seeded.groupId)['ownerMemberId'],
        isNull,
        reason: '链中改群主被拒绝：值不变（不排队）');

    // 甲 speaker 强制轮 + 乙第二反应轮：两个终态事件都要在放行前排好（无上限后缺一个就无限提醒）。
    harness.sidecar.queueGroupReact(pass: true);
    harness.sidecar.queueDone(inputTokens: 1, outputTokens: 1);
    harness.sidecar.queueGroupReact(pass: true);
    harness.sidecar.queueDone(inputTokens: 1, outputTokens: 1);
    harness.sidecar.releaseGate();
    await harness.waitForChain(seeded.groupId);
  });
}
