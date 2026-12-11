import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';

import 'package:alias_agent/models/group_member.dart';
import 'package:alias_agent/services/group_router.dart';

import 'helpers/external_group_harness.dart';

/// 外部成员担任群主（change `add-external-harness-agent` 任务 14.4 / design D3）。
///
/// 真无头核心 + 真 WS + 假 sidecar + 假 App Server：外部群主的合并轮由 runner 执行，
/// `group_route` 经 MCP 桥交卷；名字收窄 / 自提名过滤 / 波次屏障 / 预算全部复用
/// `group_service` 既有逻辑。交卷纪律与 `group_react` 同款。
void main() {
  late ExternalGroupHarness harness;

  tearDown(() async {
    await harness.stop();
  });

  void obs(String line) {
    // ignore: avoid_print
    print('  [OBS] $line');
  }

  Future<({String groupId, String externalId, String builtinId})> buildGroup({
    required String script,
    String routeMembers = '内置',
    bool parallel = false,
    int maxRounds = 1,
    bool setOwner = true,
    List<String> extraEnv = const [],
    List<String> externalTools = const [],
  }) async {
    harness = await ExternalGroupHarness.start(
      reactScript: script,
      parallel: parallel,
      externalTools: externalTools,
      extraEnv: [
        'set FAKE_CODEX_ROUTE_MEMBERS_B64=${base64Encode(utf8.encode(routeMembers))}',
        ...extraEnv,
      ],
    );
    final groupId = await harness.createGroup(
      title: '外部群主组',
      reactionsEnabled: true,
      maxRounds: maxRounds,
      parallelEnabled: parallel,
    );
    final externalId =
        await harness.addMember(groupId, '外部', templateName: 'external');
    final builtinId = await harness.addMember(groupId, '内置');
    if (!setOwner) {
      return (groupId: groupId, externalId: externalId, builtinId: builtinId);
    }
    final updated = await harness.ws.request('group.update', {
      'groupId': groupId,
      'ownerMemberId': externalId,
    });
    obs('group.update owner=${updated['result']} error=${updated['error']}');
    expect(updated['error'], isNull,
        reason: '外部成员与内置成员同语义：可被设为群主（2026-12-05 用户裁定）');
    final group = ((updated['result'] as Map)['group'] as Map);
    expect(group['ownerMemberId'], externalId);
    return (groupId: groupId, externalId: externalId, builtinId: builtinId);
  }

  void queueBuiltinReply(String groupId, String builtinId, String message) {
    final handle = GroupMember.memberHandle(groupId, builtinId);
    harness.sidecar
      ..queueGroupReactFor(handle, pass: false, message: message)
      ..queueDoneFor(handle);
  }

  test(
    'warmed Codex refreshes its thread catalog on promotion and revocation',
    () async {
      final ids = await buildGroup(
        script: 'route-by-role',
        setOwner: false,
        extraEnv: ['set FAKE_CODEX_CACHE_TOOLS=1'],
        externalTools: ['read_file'],
      );
      Future<void> setOwner(String? owner) async {
        final updated = await harness.ws.request('group.update', {
          'groupId': ids.groupId,
          'ownerMemberId': owner,
        });
        expect(updated['error'], isNull);
      }

      Future<Map<String, dynamic>> send(
        String text, {
        bool ordinary = false,
      }) async {
        if (ordinary) {
          final handle = GroupMember.memberHandle(ids.groupId, ids.builtinId);
          harness.sidecar
            ..queueGroupReactFor(handle, pass: true)
            ..queueDoneFor(handle);
        }
        final result = await harness.ws.request('group.send', {
          'groupId': ids.groupId,
          'text': text,
          if (ordinary) 'speaker': ids.externalId,
        });
        expect(result['error'], isNull);
        return harness.waitForChain(ids.groupId);
      }

      final repo = harness.core.groups.memberRepo;
      List<Object?> listedNames(int index) {
        final response = harness.mcpToolLists()[index]['response'] as Map;
        return (response['result']['tools'] as List)
            .map((tool) => (tool as Map)['name'])
            .toList();
      }

      await send('ORDINARY_BASELINE', ordinary: true);
      final baseline = (await repo.get(ids.externalId))!;
      expect(baseline.externalThreadId, isNotNull);
      expect(baseline.externalLastSeq, isNotNull);
      expect(listedNames(0), unorderedEquals(['read_file', 'group_react']));

      await setOwner(ids.externalId);
      queueBuiltinReply(ids.groupId, ids.builtinId, '接到派工');
      final routed = await send('PROMOTED_TRIGGER');
      expect((routed['routingDecisions'] as List).single['selectedMemberIds'], [
        ids.builtinId,
      ]);
      expect(harness.turnInputs().last, contains(kGroupRouteInstruction));
      expect(harness.turnInputs().last, isNot(contains('ORDINARY_BASELINE')));
      final promoted = (await repo.get(ids.externalId))!;
      expect(promoted.externalThreadId, baseline.externalThreadId);
      expect(promoted.externalLastSeq, greaterThan(baseline.externalLastSeq!));
      expect(
        listedNames(harness.mcpToolLists().length - 1),
        unorderedEquals(['read_file', 'group_react', 'group_route']),
      );

      await setOwner(null);
      await send('DEMOTED_TRIGGER', ordinary: true);
      final demoted = (await repo.get(ids.externalId))!;
      expect(demoted.externalThreadId, baseline.externalThreadId);
      expect(demoted.externalLastSeq, greaterThan(promoted.externalLastSeq!));
      final attempted =
          harness.mcpCalls().lastWhere(
                (call) => call['tool'] == 'group_route',
              )['response']
              as Map;
      expect(attempted['result']['isError'], isTrue);
      expect(attempted['result']['content'].single['text'], contains('只有群主'));
      expect(
        listedNames(harness.mcpToolLists().length - 1),
        unorderedEquals(['read_file', 'group_react']),
      );

      await setOwner(ids.externalId);
      queueBuiltinReply(ids.groupId, ids.builtinId, '再次接到派工');
      final routedAgain = await send('REPROMOTED_TRIGGER');
      expect(
        (routedAgain['routingDecisions'] as List).single['selectedMemberIds'],
        [ids.builtinId],
      );
      expect(
        (await repo.get(ids.externalId))!.externalThreadId,
        baseline.externalThreadId,
      );
    },
  );

  for (final (env, expected) in [
    ('FAKE_CODEX_MISSING_ROUTE=1', '缺少 group_route'),
    ('FAKE_CODEX_HANG_METHOD=mcpServerStatus/list', '工具目录超时'),
    ('FAKE_CODEX_CATALOG_MODE=missing-server', '未发现 AliasAgent 工具服务'),
    ('FAKE_CODEX_CATALOG_MODE=server-error', 'AliasAgent 工具服务返回错误'),
    ('FAKE_CODEX_CATALOG_MODE=invalid-tools', '响应无效或不完整'),
    ('FAKE_CODEX_CATALOG_MODE=bridge-failure', '无法连接本地工具服务'),
  ]) {
    test(
      'owner discovery failure ends without reminder turns ($expected)',
      () async {
        final ids = await buildGroup(script: 'valid', extraEnv: ['set $env']);
        final response = await harness.ws.request('group.send', {
          'groupId': ids.groupId,
          'text': '尝试派工',
        });
        expect(response['error'], isNull);
        if (env.startsWith('FAKE_CODEX_HANG_METHOD')) {
          final rejected = await harness.ws.request('group.update', {
            'groupId': ids.groupId,
            'ownerMemberId': ids.builtinId,
          });
          expect(rejected['error'].toString(), contains('busy'));
          expect((await harness.core.groups.sessionRepo.get(ids.groupId))!.ownerMemberId,
              ids.externalId);
        }
        final chain = await harness.waitForChain(ids.groupId);
        expect(chain['status'], 'completed');
        final step = (chain['steps'] as List).single;
        expect(step['correctionsUsed'], isNull);
        final error = step['error'];
        expect(error, contains(expected));
        expect(error, contains('重新发送'));
        expect(chain['routingDecisions'], isEmpty);
        expect(harness.turnInputs(), isEmpty);
        if (env.startsWith('FAKE_CODEX_MISSING_ROUTE')) {
          final bridgeList = harness.mcpToolLists().single['response'] as Map;
          expect(
            (bridgeList['result']['tools'] as List).map((tool) => tool['name']),
            contains('group_route'),
          );
        }
        final cleared = await harness.ws.request('group.update', {
          'groupId': ids.groupId,
          'ownerMemberId': null,
        });
        expect(cleared['error'], isNull);
        queueBuiltinReply(ids.groupId, ids.builtinId, '继续接话');
        final sent = await harness.ws.request('group.send', {
          'groupId': ids.groupId,
          'text': '继续发送',
          'speaker': ids.builtinId,
        });
        expect(sent['error'], isNull);
        await harness.waitForChain(ids.groupId);
      },
    );
  }

  test('transient MCP initialization failure retries before the first model turn', () async {
    final ids = await buildGroup(
      script: 'route',
      extraEnv: ['set FAKE_CODEX_CATALOG_MODE=bridge-fail-once'],
    );
    queueBuiltinReply(ids.groupId, ids.builtinId, '接到派工');
    final sent = await harness.ws.request('group.send', {
      'groupId': ids.groupId,
      'text': '只执行一次这项派工',
    });
    expect(sent['error'], isNull);
    final chain = await harness.waitForChain(ids.groupId);
    expect((chain['routingDecisions'] as List).single['selectedMemberIds'], [
      ids.builtinId,
    ]);
    expect(harness.turnInputs(), hasLength(1));
    expect(harness.mcpCalls().where((call) => call['tool'] == 'group_route'),
        hasLength(1));
  });

  test('recovery keeps the warmed thread and preserves the delivery watermark', () async {
    final ids = await buildGroup(
      script: 'route-by-role',
      setOwner: false,
      extraEnv: [
        'set FAKE_CODEX_CATALOG_MODE=bridge-toggle',
        'set FAKE_CODEX_CACHE_TOOLS=1',
      ],
    );
    Future<Map<String, dynamic>> send(String text, {String? speaker}) async {
      final response = await harness.ws.request('group.send', {
        'groupId': ids.groupId,
        'text': text,
        'speaker': ?speaker,
      });
      expect(response['error'], isNull);
      return harness.waitForChain(ids.groupId);
    }

    final builtin = GroupMember.memberHandle(ids.groupId, ids.builtinId);
    harness.sidecar
      ..queueGroupReactFor(builtin, pass: true)
      ..queueDoneFor(builtin);
    await send('WARMED_TRIGGER', speaker: ids.externalId);
    final repo = harness.core.groups.memberRepo;
    final ordinary = (await repo.get(ids.externalId))!;
    expect(ordinary.externalThreadId, isNotNull);
    final updated = await harness.ws.request('group.update', {
      'groupId': ids.groupId,
      'ownerMemberId': ids.externalId,
    });
    expect(updated['error'], isNull);
    queueBuiltinReply(ids.groupId, ids.builtinId, '初次派工成功');
    final warmOwner = await send('OWNER_WARMED_TRIGGER');
    expect(warmOwner['routingDecisions'], hasLength(1));
    final baseline = (await repo.get(ids.externalId))!;
    expect(baseline.externalThreadId, ordinary.externalThreadId);

    final block = File('${harness.appServerLog.path}.mcp-init-failure')
      ..writeAsStringSync('block');
    final failed = await send('FAILED_TRIGGER');
    expect((failed['steps'] as List).single['error'], contains('无法连接本地工具服务'));
    expect(failed['routingDecisions'], isEmpty);
    final afterFailure = (await repo.get(ids.externalId))!;
    expect(afterFailure.externalThreadId, baseline.externalThreadId);
    expect(afterFailure.externalLastSeq, baseline.externalLastSeq);
    expect(harness.turnInputs(), hasLength(2));

    block.deleteSync();
    queueBuiltinReply(ids.groupId, ids.builtinId, '连接恢复后接到派工');
    final recovered = await send('RECOVERED_TRIGGER');
    expect((recovered['routingDecisions'] as List).single['selectedMemberIds'], [
      ids.builtinId,
    ]);
    final afterRecovery = (await repo.get(ids.externalId))!;
    expect(afterRecovery.externalThreadId, baseline.externalThreadId);
    expect(afterRecovery.externalLastSeq, greaterThan(baseline.externalLastSeq!));
    expect(harness.turnInputs(), hasLength(3));
    expect(harness.turnInputs().last, contains('RECOVERED_TRIGGER'));
    expect(harness.turnInputs().last, isNot(contains('WARMED_TRIGGER')));
  });

  test('cancellation during catalog discovery cannot submit a late model turn', () async {
    final ids = await buildGroup(
      script: 'valid',
      extraEnv: [
        'set FAKE_CODEX_DELAY_METHOD=mcpServerStatus/list',
        'set FAKE_CODEX_DELAY_MS=8000',
      ],
    );
    final response = await harness.ws.request('group.send', {
      'groupId': ids.groupId,
      'text': '取消这次派工',
    });
    expect(response['error'], isNull);
    final deadline = DateTime.now().add(const Duration(seconds: 12));
    while (!harness.appServerRequests().any((entry) =>
        entry['direction'] == 'in' &&
        (entry['payload'] as Map)['method'] == 'mcpServerStatus/list')) {
      if (DateTime.now().isAfter(deadline)) fail('catalog request was never sent');
      await Future<void>.delayed(const Duration(milliseconds: 20));
    }
    final cancelled = await harness.ws.request('agent.cancel', {
      'sessionId': ids.groupId,
    });
    expect(cancelled['error'], isNull);
    expect((cancelled['result'] as Map)['cancelled'], isTrue);
    final chain = await harness.waitForChain(ids.groupId);
    expect(chain['routingDecisions'], isEmpty);
    expect(harness.turnInputs(), isEmpty);
    final member = (await harness.core.groups.memberRepo.get(ids.externalId))!;
    expect(member.externalLastSeq, isNull);
  });

  test('ready owner catalog preserves the reminder for an omitted call', () async {
    final ids = await buildGroup(script: 'text;route');
    queueBuiltinReply(ids.groupId, ids.builtinId, '内置接话');
    await harness.ws.request('group.send', {
      'groupId': ids.groupId,
      'text': '开会',
    });
    final chain = await harness.waitForChain(ids.groupId);
    expect(chain['routingDecisions'], hasLength(1));
    expect(harness.turnInputs(), hasLength(2));
    expect(harness.turnInputs().last, '请以 group_route 收尾。');
  });

  test('群主同一 turn 耗尽后停止且没有业务派发', () async {
    final ids = await buildGroup(script: 'five-invalid;route-pass', routeMembers: '');
    await harness.ws.request('group.send', {'groupId': ids.groupId, 'text': '开会'});
    final chain = await harness.waitForChain(ids.groupId);
    final step = (chain['steps'] as List).single;
    expect(step['status'], 'failed');
    expect(step['reasonCode'], 'protocol_corrections_exhausted');
    expect(step['correctionsUsed'], 4);
    expect(step['error'], contains('pass'));
    expect(chain['routingDecisions'], isEmpty);
    expect(harness.turnInputs(), hasLength(1));
    expect(harness.mcpCalls().last['response']['result']['isError'], isTrue);
    expect(harness.appServerRequests().where((e) => e['direction'] == 'in' &&
        e['payload']['method'] == 'turn/interrupt'), hasLength(1));
    expect(step['canRetry'], isTrue);
    final retried = await harness.ws.request('group.step.retry', {
      'groupId': ids.groupId, 'stepId': step['stepId'], 'attemptId': step['attemptId'],
    });
    expect(retried['error'], isNull);
    final resumed = await harness.waitForChain(ids.groupId);
    expect(resumed['routingDecisions'], hasLength(1));
    expect(harness.turnInputs(), hasLength(2));
    expect(harness.turnInputs().last, kGroupRouteReminder);
    final threadRequests = harness.appServerRequests().where((e) =>
        e['direction'] == 'in' && e['payload']['method'] == 'thread/start');
    expect(threadRequests, hasLength(1));
  });

  test('外部群主主持一轮：group_route 收窄成员起跑、波次顺序与公开行正确', () async {
    final ids = await buildGroup(
      script: 'route',
      routeMembers: '外部,内置', // 写自己必须被过滤
    );
    queueBuiltinReply(ids.groupId, ids.builtinId, '内置接话');
    await harness.ws.request(
        'group.send', {'groupId': ids.groupId, 'text': '大家开会'});
    final chain = await harness.waitForChain(ids.groupId);
    final steps = (chain['steps'] as List).cast<Map>();
    obs('链=${chain['status']} steps='
        '${steps.map((s) => '${s['memberId']}/${s['status']}/${s['source']}').toList()}');
    expect(chain['status'], 'completed');
    expect(steps, hasLength(2));

    // 波次顺序：群主先交卷（replied），被选中的内置成员随后 replied。
    expect(steps[0]['memberId'], ids.externalId);
    expect(steps[0]['status'], 'replied');
    expect(steps[1]['memberId'], ids.builtinId);
    expect(steps[1]['status'], 'replied');

    final decisions = (chain['routingDecisions'] as List).cast<Map>();
    obs('routingDecisions=$decisions');
    expect(decisions, hasLength(1));
    expect(decisions.single['ownerMemberId'], ids.externalId);
    expect((decisions.single['selectedMemberIds'] as List), [ids.builtinId],
        reason: '自提名（外部）必须被过滤，只选中内置成员');
    expect(decisions.single['fallback'], isFalse);

    final messages = (await harness.ws.request('message.query', {
      'sessionId': ids.groupId,
      'pageSize': 100,
    }))['result'] as Map;
    final rows = (messages['messages'] as List).cast<Map>();
    final publicAssistant = rows
        .where((m) => m['role'] == 'assistant' && m['visibility'] == 'public')
        .toList();
    obs('公开回复=${publicAssistant.map((m) => '${m['author']}/"${m['content']}"').toList()}');
    expect(publicAssistant, hasLength(2));
    expect(publicAssistant.first['author'], ids.externalId);
    expect(publicAssistant.first['content'], '第 1 轮群主发言');
    expect(publicAssistant.last['author'], ids.builtinId);
    expect(publicAssistant.last['content'], '内置接话');

    // 合并轮 turn 输入 = 路由纪律段 + 群名册（含自己），与内置同语义。
    final inputs = harness.turnInputs();
    obs('turn 输入首段=${inputs.first.split('\n').take(3).toList()}');
    expect(inputs.first, contains(kGroupRouteInstruction));
    expect(inputs.first, contains('本群成员：外部、内置。'));
    expect(inputs.first, contains('你是「外部」。'));
    expect(inputs.first, contains('大家开会'));
  });

  test('非法 group_route 回 isError；提醒 turn 恰为「请以 group_route 收尾。」后合法交卷',
      () async {
    final ids = await buildGroup(script: 'route-invalid;route');
    queueBuiltinReply(ids.groupId, ids.builtinId, '内置接话');
    await harness.ws.request(
        'group.send', {'groupId': ids.groupId, 'text': '开会'});
    final chain = await harness.waitForChain(ids.groupId);
    final steps = (chain['steps'] as List).cast<Map>();
    expect(chain['status'], 'completed');
    expect(steps.first['status'], 'replied',
        reason: '非法调用可修正；提醒后合法交卷');
    expect(steps.first['error'], isNull);

    final inputs = harness.turnInputs();
    obs('turn 输入（${inputs.length} 轮）=${inputs.map((i) => i.split('\n').first).toList()}');
    expect(inputs, hasLength(2));
    expect(inputs[1], '请以 group_route 收尾。',
        reason: '提醒轮输入必须恰为这一句');
    final routeCalls =
        harness.mcpCalls().where((c) => c['tool'] == 'group_route').toList();
    obs('route 调用=${routeCalls.map((c) => c['response']).toList()}');
    expect(routeCalls, hasLength(2));
    final first = ((routeCalls[0]['response'] as Map)['result'] as Map);
    expect(first['isError'], isTrue);
    final firstText = '${(first['content'] as List).single['text']}';
    expect(firstText, contains('修正后重新调用 group_route。'));
    expect(firstText, contains('名单：外部、内置'));
    final second = ((routeCalls[1]['response'] as Map)['result'] as Map);
    expect(second['isError'], isFalse);
  });

  test('首个合法 group_route 闩锁：同 turn 后续调用回「本轮已交卷」', () async {
    final ids = await buildGroup(script: 'route-extra');
    queueBuiltinReply(ids.groupId, ids.builtinId, '内置接话');
    await harness.ws.request(
        'group.send', {'groupId': ids.groupId, 'text': '开会'});
    final chain = await harness.waitForChain(ids.groupId);
    expect(chain['status'], 'completed');
    final routeCalls =
        harness.mcpCalls().where((c) => c['tool'] == 'group_route').toList();
    expect(routeCalls, hasLength(2));
    final second = ((routeCalls[1]['response'] as Map)['result'] as Map);
    obs('第二次 route 响应=${second['content']}');
    expect(second['isError'], isTrue);
    expect((second['content'] as List).single['text'],
        '本轮已交卷，后续调用被忽略。');
  });

  test('群主轮调用 group_react：isError 一行点名本轮该用 group_route', () async {
    final ids = await buildGroup(script: 'route-then-react');
    queueBuiltinReply(ids.groupId, ids.builtinId, '内置接话');
    await harness.ws.request(
        'group.send', {'groupId': ids.groupId, 'text': '开会'});
    await harness.waitForChain(ids.groupId);
    final reactCalls =
        harness.mcpCalls().where((c) => c['tool'] == 'group_react').toList();
    expect(reactCalls, hasLength(1));
    final result = ((reactCalls.single['response'] as Map)['result'] as Map);
    obs('group_react 响应=${result['content']}');
    expect(result['isError'], isTrue);
    expect('${(result['content'] as List).single['text']}',
        contains('本轮是群主合并轮：请用 group_route 交卷'));
  });
}
