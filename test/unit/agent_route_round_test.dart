// 群主**合并轮**与危险区守卫的单元验收（change `persistent-group-owner` 第 10 节）。
//
// 形态：直接构造成员 `Agent` + 假 sidecar（不碰真模型；视图行用 `FakeMessageRepository`
// 预置 seq 模拟，守卫只改请求、不改库）。
import 'dart:convert';

import 'package:flutter/foundation.dart' show debugPrint;
import 'package:flutter_test/flutter_test.dart';

import 'package:alias_agent/models/agent_type_config.dart';
import 'package:alias_agent/models/message.dart';
import 'package:alias_agent/models/provider_config.dart';
import 'package:alias_agent/models/resolved_agent_config.dart';
import 'package:alias_agent/services/agent.dart';
import 'package:alias_agent/services/compaction/guard_anchors.dart';
import 'package:alias_agent/services/compaction/model_summary_provider.dart';
import 'package:alias_agent/services/group_member_context.dart';
import 'package:alias_agent/services/group_reaction.dart';
import 'package:alias_agent/services/group_router.dart';
import 'package:alias_agent/services/generated_image_store.dart';
import 'package:alias_agent/services/group_view_loader.dart';
import 'package:alias_agent/services/summary_node_repository.dart';
import 'package:alias_agent/services/tool_catalog.dart';

import '../integration/helpers/fake_sidecar.dart';
import '../widget/helpers/fakes.dart';

const String _groupId = 'g-owner';
const String _ownerId = 'm-owner';
const String _ownerHandle = 'g-owner::m-owner';

ResolvedAgentConfig _resolved({bool thinking = false}) => ResolvedAgentConfig(
      templateName: 'general',
      providerName: 'test-provider',
      model: 'test-model',
      thinkingMode: thinking ? 'adaptive' : 'disabled',
      thinkingEffort: thinking ? 'medium' : '',
      systemPrompt: '你是测试模板。',
      tools: const ['read_file'],
      maxContextTokens: 200000,
      compactionThresholdPercent: 25,
      compactionWaitThresholdPercent: 75,
      inputModalities: const ['text'],
      commandTimeoutMs: 120000,
      commandMaxTimeoutMs: 600000,
      standingRequirements: const [],
      spillPreviewChars: 1000,
    );

const AgentTypeConfig _template = AgentTypeConfig(
  name: 'general',
  provider: 'test-provider',
  model: 'test-model',
  systemPrompt: '你是测试模板。',
  tools: ['read_file'],
  maxContextTokens: 200000,
);

void _obs(String label, Object? value) {
  // ignore: avoid_print
  print('[OBS] $label: $value');
}

Message _row({
  required int seq,
  required String role,
  required String content,
  String? author,
  String visibility = Message.visibilityPublic,
  String? thinkingJson,
}) =>
    Message(
      id: 'seed-$seq',
      seq: seq,
      sessionId: _groupId,
      role: role,
      content: content,
      author: author,
      visibility: visibility,
      thinkingJson: thinkingJson,
      createdAt: seq,
    );

void main() {
  late FakeSidecar sidecar;
  late FakeSessionRepository sessionRepo;
  late FakeMessageRepository msgRepo;

  setUp(() {
    sidecar = FakeSidecar();
    sessionRepo = FakeSessionRepository([]);
    msgRepo = FakeMessageRepository([
      _row(seq: 1, role: 'user', content: '这条只与丙负责的模块相关'),
    ]);
    ToolCatalog.instance.seed({
      'read_file': {'name': 'read_file'},
    });
  });

  Agent buildMember({bool thinking = false, List<Message>? seed}) {
    if (seed != null) {
      msgRepo.messages
        ..clear()
        ..addAll(seed);
    }
    return Agent(
      sessionId: _groupId,
      handle: _ownerHandle,
      agentTypeName: 'general',
      config: _resolved(thinking: thinking),
      template: _template,
      provider: const ProviderConfig(apiKey: 'k', baseUrl: 'http://127.0.0.1:9'),
      sessionRepo: sessionRepo,
      messageRepo: msgRepo,
      summaryNodeRepo: SummaryNodeRepository(),
      sidecar: sidecar,
      summaryProvider: FakeSummaryProvider(),
      seamSelector: null,
      guard: GuardAnchors(),
      backgroundFoldEnabled: false,
      summaryStoreOpen: false,
      member: const GroupMemberContext(
        groupId: _groupId,
        memberId: _ownerId,
        displayName: '甲',
        templateName: 'general',
      ),
      viewLoader: GroupViewLoader(groupId: _groupId, messageRepo: msgRepo),
      groupRosterProvider: () async => ['甲', '乙', '丙'],
    );
  }

  Future<AgentRunResult> ownerRound(Agent agent, {bool mustRespond = false}) =>
      agent.send('',
          writeUserMessage: false,
          reaction: true,
          groupRoute: true,
          mustRespond: mustRespond);

  List<Message> newRows() => [
        for (final row in msgRepo.messages)
          if (!row.id.startsWith('seed-')) row,
      ];

  for (final owner in [false, true]) {
    test('空流只发一次模型请求（群主=$owner）', () async {
      sidecar.queueDoneFor(_ownerHandle);
      // Prevent a broken correction loop from running indefinitely in this test.
      sidecar.queueDoneFor(_ownerHandle, code: 1, error: 'unexpected retry');
      final agent = buildMember();

      final result = await agent.send('', writeUserMessage: false,
          reaction: true, groupRoute: owner, mustRespond: true);

      expect(result.isFailed, isTrue);
      expect(result.error, contains('模型响应没有可识别'));
      expect(sidecar.sendRequests, hasLength(1));
      expect(agent.isStreaming, isFalse);
      final publicRows = newRows()
          .where((row) => row.visibility == Message.visibilityPublic);
      if (owner) {
        expect(publicRows, isEmpty);
      } else {
        expect(publicRows.single.content, contains('模型响应没有可识别'));
      }
    });
  }

  test('群主以图片交卷并派单，混入他人私图的首次交卷整次拒绝', () async {
    final store = GeneratedImageStore.current;
    final png = base64Decode('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+aV1sAAAAASUVORK5CYII=');
    final own = store.save(_groupId, _ownerId, png)['attachment_id'];
    final other = store.save(_groupId, '乙', png)['attachment_id'];
    void submit(String id, List<Object?> pictures, String target) {
      sidecar.queueToolCallFor(_ownerHandle, jsonEncode({
        'type':'tool_use', 'name':'group_route', 'id':id,
        'input':{'pass':false,'message':'','members':[target],'attachment_ids':pictures}
      }));
      sidecar.queueDoneFor(_ownerHandle);
    }
    submit('bad', [own,other], '乙');
    submit('ok', [own], '丙');
    final result = await ownerRound(buildMember());
    expect(result.isCompleted, isTrue);
    expect(result.routeNames, ['丙']);
    expect(result.publicMessage!.attachmentIds, [own]);
    expect(newRows().where((m) => m.visibility == Message.visibilityPublic), hasLength(1));
    expect(result.publicMessage!.content, isEmpty);
  });

  test('10.3 合并轮工具面：生效工具 + group_route，不注入 group_react；提示词含合并轮段',
      () async {
    sidecar.queueGroupRouteFor(_ownerHandle,
        members: ['丙'], pass: false, message: '我来安排');
    sidecar.queueDoneFor(_ownerHandle, inputTokens: 9, outputTokens: 5);
    final agent = buildMember();

    final result = await ownerRound(agent);
    final request = sidecar.sendRequests.single;
    _obs('结果', result);
    _obs('工具面', request.toolsJson);
    final tools = (jsonDecode(request.toolsJson) as List)
        .cast<Map<String, dynamic>>()
        .map((tool) => tool['name'])
        .toList();
    expect(tools, containsAll(['read_file', 'group_route']));
    expect(tools, isNot(contains('group_react')),
        reason: '群主轮的终态工具是 group_route，不注入 group_react');
    expect(request.systemPrompt, contains(kGroupRouteInstruction),
        reason: '合并轮纪律段必须追加在系统提示词末尾');

    expect(result.isCompleted, isTrue);
    expect(result.routeNames, ['丙']);
    expect(result.reactionPassed, isFalse);
    expect(result.publicMessage, isNotNull, reason: 'pass=false + message ⇒ 公开回复');
    final rows = newRows();
    _obs('新增行', [
      for (final row in rows)
        '${row.role}/${row.visibility}/author=${row.author}/${row.content}',
    ]);
    expect(rows.length, 1, reason: '合并轮只写一条公开行，不写私有决策行');
    expect(rows.single.content, '我来安排');
    expect(rows.single.visibility, Message.visibilityPublic);
    expect(rows.single.author, _ownerId);
    expect(rows.single.toolCallsJson, isNull);
  });

  test('10.3 pass=true ⇒ 沉默（无公开行）；members 原样回传（自点名过滤在调度方）', () async {
    sidecar.queueGroupRouteFor(_ownerHandle,
        members: ['甲', '丙'], pass: true, message: '（忽略）');
    sidecar.queueDoneFor(_ownerHandle, inputTokens: 5, outputTokens: 2);
    final agent = buildMember();

    final result = await ownerRound(agent);
    _obs('结果', result);
    expect(result.isCompleted, isTrue);
    expect(result.reactionPassed, isTrue);
    expect(result.publicMessage, isNull);
    expect(result.routeNames, ['甲', '丙'],
        reason: '校验层不拒绝自点名（调度方消费时过滤）');
    expect(newRows(), isEmpty, reason: '沉默轮不写任何行');
  });

  test('10.3 被拒调用先回投纠正（补 tool_result）；第二次合法即采用', () async {
    sidecar.queueGroupRouteFor(_ownerHandle, members: ['丁'], pass: true);
    sidecar.queueDoneFor(_ownerHandle, inputTokens: 7, outputTokens: 3);
    sidecar.queueGroupRouteFor(_ownerHandle, members: ['丙'], pass: true);
    sidecar.queueDoneFor(_ownerHandle, inputTokens: 7, outputTokens: 3);
    final agent = buildMember();

    final result = await ownerRound(agent);
    _obs('结果', result);
    _obs('第二次请求 messagesJson', sidecar.sendRequests[1].messagesJson);
    expect(result.isCompleted, isTrue);
    expect(result.routeNames, ['丙']);
    final second = (jsonDecode(sidecar.sendRequests[1].messagesJson) as List)
        .cast<Map<String, dynamic>>();
    var toolUseCount = 0;
    for (var i = 0; i < second.length; i++) {
      final content = second[i]['content'];
      if (second[i]['role'] != 'assistant' || content is! List) continue;
      for (final block in content) {
        if (block is! Map || block['type'] != 'tool_use') continue;
        toolUseCount++;
        final next = i + 1 < second.length ? second[i + 1] : null;
        final nextContent = next == null ? null : next['content'];
        expect(
            nextContent is List &&
                nextContent.any((result) =>
                    result is Map &&
                    result['type'] == 'tool_result' &&
                    result['tool_use_id'] == block['id']),
            isTrue,
            reason: 'tool_use ${block['id']} 后必须紧跟同 id 的 tool_result');
      }
    }
    expect(toolUseCount, greaterThan(0), reason: '必须走到回显被拒调用的路径');
    expect(second.toString(), contains('修正后重新调用 group_route'));
  });

  test('10.3 provider 错误 ⇒ failed 且不写任何公开行', () async {
    sidecar.queueDoneFor(_ownerHandle, code: 1, error: 'boom-provider');
    final agent = buildMember();

    final result = await ownerRound(agent);
    _obs('结果', result);
    expect(result.isFailed, isTrue);
    expect(newRows(), isEmpty);
    expect(msgRepo.messages.any((row) => row.content.startsWith('Error:')), isFalse);
  });

  test('11.7a 合并轮允许先干活：工具轮先执行，下一轮再 group_route 收尾（不误判 missing）',
      () async {
    // 第一次响应：只调用普通工具 read_file（没有 group_route）。
    sidecar.queueToolCallFor(
        _ownerHandle,
        jsonEncode({
          'type': 'tool_use',
          'id': 'tool_work_1',
          'name': 'read_file',
          'input': {'path': 'db/pool.md'},
        }));
    sidecar.queueDoneFor(_ownerHandle, inputTokens: 6, outputTokens: 3);
    sidecar.stubReadFile('{"ok":true,"content":"maxPoolSize=40"}');
    // 第二次响应：干活结束后调用 group_route 收尾。
    sidecar.queueGroupRouteFor(_ownerHandle, members: ['丙'], pass: true);
    sidecar.queueDoneFor(_ownerHandle, inputTokens: 7, outputTokens: 2);
    final agent = buildMember();

    final result = await ownerRound(agent);
    _obs('结果', result);
    _obs('请求数', sidecar.sendRequests.length);
    expect(result.isCompleted, isTrue, reason: '干活后交卷必须成功');
    expect(result.routeNames, ['丙']);
    expect(sidecar.sendRequests.length, 2,
        reason: '工具轮 + 收尾轮 = 2 次模型请求（工具调用不被当 missing 纠正）');
    final second = (jsonDecode(sidecar.sendRequests[1].messagesJson) as List)
        .cast<Map<String, dynamic>>();
    _obs('第二次请求 messagesJson', sidecar.sendRequests[1].messagesJson);
    expect(second.toString(), contains('tool_result'),
        reason: '第一次 read_file 必须真的执行并把 tool_result 回投给模型');
    expect(second.toString(), isNot(contains('修正后重新调用 group_route')),
        reason: '工具轮不得触发 group_route 错误返回值');
    expect(second.toString(), isNot(contains('你没有正确调用')),
        reason: '工具轮不得触发任何纠正回投');
  });

  test('12.1 非法 group_route ⇒ is_error tool_result 极简一行；无纠正提示词文本块', () async {
    sidecar.queueGroupRouteFor(_ownerHandle, members: ['小D'], pass: true);
    sidecar.queueDoneFor(_ownerHandle, inputTokens: 5, outputTokens: 2);
    sidecar.queueGroupRouteFor(_ownerHandle, members: ['丙'], pass: true);
    sidecar.queueDoneFor(_ownerHandle, inputTokens: 5, outputTokens: 2);
    final agent = buildMember();
    final logs = <String>[];
    final original = debugPrint;
    debugPrint = (String? message, {int? wrapWidth}) {
      if (message != null) logs.add(message);
    };
    late AgentRunResult result;
    try {
      result = await ownerRound(agent);
    } finally {
      debugPrint = original;
    }
    _obs('结果', result);
    _obs('第二次请求', sidecar.sendRequests[1].messagesJson);
    expect(result.isCompleted, isTrue);
    expect(result.routeNames, ['丙']);
    final second =
        (jsonDecode(sidecar.sendRequests[1].messagesJson) as List)
            .cast<Map<String, dynamic>>();
    final toolResults = [
      for (final message in second)
        if (message['content'] is List)
          for (final block in (message['content'] as List))
            if (block is Map && block['type'] == 'tool_result') block,
    ];
    _obs('tool_result', toolResults);
    expect(toolResults, hasLength(1));
    expect(toolResults.single['is_error'], isTrue);
    final content = '${toolResults.single['content']}';
    expect(content, contains('小D'));
    expect(content, contains('名单：甲、乙、丙'));
    expect(content, contains('修正后重新调用 group_route'));
    expect(content, isNot(contains('\n')), reason: '错误内容必须只有一行');
    expect(content, isNot(contains('input_schema')));
    expect(content, isNot(contains('parameters')), reason: '不复述 schema');
    expect(sidecar.sendRequests[1].messagesJson,
        isNot(contains('你没有正确调用')), reason: '不得再追加纠正提示词文本块');
    expect(logs.any((line) => line.contains('纠正重试')), isFalse,
        reason: '不得再有重试计数日志');
  });

  test('12.2 连续 4 次非法后第 5 次合法 ⇒ 成功', () async {
    for (var i = 0; i < 4; i++) {
      sidecar.queueGroupRouteFor(_ownerHandle, members: ['小D'], pass: true);
      sidecar.queueDoneFor(_ownerHandle, inputTokens: 2, outputTokens: 1);
    }
    sidecar.queueGroupRouteFor(_ownerHandle, members: ['丙'], pass: true);
    sidecar.queueDoneFor(_ownerHandle, inputTokens: 5, outputTokens: 2);
    final agent = buildMember();
    final logs = <String>[];
    final original = debugPrint;
    debugPrint = (String? message, {int? wrapWidth}) {
      if (message != null) logs.add(message);
    };
    late AgentRunResult result;
    try {
      result = await ownerRound(agent);
    } finally {
      debugPrint = original;
    }
    _obs('结果', result);
    _obs('请求数', sidecar.sendRequests.length);
    expect(sidecar.sendRequests.length, 5,
        reason: '最后一次机会仍然可以正常交卷');
    expect(result.isCompleted, isTrue);
    expect(result.routeNames, ['丙']);
    expect(result.isFailed, isFalse);
    expect(logs.any((line) => line.contains('超限')), isFalse);
    final rows = newRows();
    expect(rows.where((row) => row.content.contains('小D')), isEmpty);
  });

  for (final owner in [false, true]) {
    final expected = owner ? kGroupRouteToolName : kGroupReactToolName;
    final wrong = owner ? kGroupReactToolName : kGroupRouteToolName;
    test('错用 $wrong 每批计一次，保留普通工具与原 id', () async {
      for (var i = 0; i < 5; i++) {
        if (i == 4) {
          sidecar.queueToolCallFor(_ownerHandle, jsonEncode({
            'id': 'read-once', 'name': 'read_file', 'input': {'path': 'notes.md'},
          }));
        }
        for (var j = 0; j < 2; j++) {
          sidecar.queueToolCallFor(_ownerHandle, jsonEncode({
            'id': 'wrong-$i-$j', 'name': wrong, 'input': {'pass': true, 'members': []},
          }));
        }
        sidecar.queueDoneFor(_ownerHandle);
      }
      if (owner) {
        sidecar.queueGroupRouteFor(_ownerHandle, members: [], pass: true);
      } else {
        sidecar.queueGroupReactFor(_ownerHandle, pass: true);
      }
      sidecar.queueDoneFor(_ownerHandle);
      final agent = buildMember();
      final paused = await agent.send('', reaction: true, groupRoute: owner, writeUserMessage: false);
      expect(paused.isProtocolExhausted, isTrue);
      expect(paused.correctionsUsed, 4);
      expect(paused.error, contains(expected));
      expect(sidecar.sendRequests, hasLength(5));
      expect(sidecar.countOf('read_file'), 1);
      expect(sidecar.countOf(wrong), 0);
      final resumed = await paused.resumeProtocolStep!();
      expect(resumed.isCompleted, isTrue);
      expect(sidecar.countOf('read_file'), 1);
      final messages = jsonDecode(sidecar.sendRequests.last.messagesJson) as List;
      final calls = (messages[messages.length - 2]['content'] as List).cast<Map>();
      final results = (messages.last['content'] as List).cast<Map>();
      for (var j = 0; j < 2; j++) {
        final id = 'wrong-4-$j';
        expect(calls.singleWhere((b) => b['id'] == id)['name'], wrong);
        expect(results.singleWhere((b) => b['tool_use_id'] == id)['is_error'], isTrue);
      }
      expect(results.where((b) => b['tool_use_id'] == 'read-once'), hasLength(1));
    });
  }

  for (final mode in ['text', 'invalid', 'mixed']) {
    test('群主超出交卷预算后暂停并可继续原工作记录：$mode', () async {
      for (var i = 0; i < 5; i++) {
        if (i == 2) {
          sidecar.queueToolCallFor(_ownerHandle, jsonEncode({
            'type': 'tool_use',
            'id': 'ordinary-read',
            'name': 'read_file',
            'input': {'path': 'notes.md'},
          }));
          sidecar.queueDoneFor(_ownerHandle);
        }
        if (mode == 'text' || (mode == 'mixed' && i.isEven)) {
          sidecar.queueChunkFor(_ownerHandle, 'still working');
        } else {
          sidecar.queueGroupRouteFor(_ownerHandle, members: ['unknown'], pass: true);
        }
        sidecar.queueDoneFor(_ownerHandle);
      }
      sidecar.queueGroupRouteFor(_ownerHandle, members: ['丙'], pass: true);
      sidecar.queueDoneFor(_ownerHandle);
      final agent = buildMember();
      final paused = await ownerRound(agent);
      expect(paused.isFailed, isTrue);
      expect(paused.isProtocolExhausted, isTrue);
      expect(paused.correctionsUsed, 4);
      expect(paused.routeNames, isNull);
      expect(paused.publicMessage, isNull);
      expect(agent.isStreaming, isFalse);
      expect(sidecar.sendRequests, hasLength(6)); // 1 work + initial + 4 corrections.
      expect(newRows().single.toolCallsJson, contains('ordinary-read'));
      final resumed = await paused.resumeProtocolStep!();
      expect(resumed.routeNames, ['丙']);
      expect(sidecar.sendRequests.last.messagesJson, contains('ordinary-read'));
      expect(sidecar.countOf('read_file'), 1);
      expect((await paused.resumeProtocolStep!()).isFailed, isTrue);
      expect(sidecar.sendRequests, hasLength(7));
    });
  }

  test('12.3 纯文本轮：每轮追加固定一句话提醒（3 次纯文本 + 第 4 次交卷）',
      () async {
    for (var i = 0; i < 3; i++) {
      sidecar.queueChunkFor(_ownerHandle, '我先想一想，稍后再说。');
      sidecar.queueDoneFor(_ownerHandle, inputTokens: 2, outputTokens: 1);
    }
    sidecar.queueGroupRouteFor(_ownerHandle, members: ['丙'], pass: true);
    sidecar.queueDoneFor(_ownerHandle, inputTokens: 5, outputTokens: 2);
    final agent = buildMember();
    final result = await ownerRound(agent);
    _obs('结果', result);
    _obs('请求数', sidecar.sendRequests.length);
    expect(sidecar.sendRequests.length, 4);
    for (var i = 1; i < sidecar.sendRequests.length; i++) {
      final request = sidecar.sendRequests[i].messagesJson;
      _obs('第 ${i + 1} 次请求尾段', request);
      expect(request, contains('请以 group_route 收尾。'),
          reason: '每次纯文本后都必须追加固定一句话提醒');
      expect(request, isNot(contains(kGroupRouteInstruction)),
          reason: '提醒不落库、也不夹带系统段指令');
    }
    expect(result.isCompleted, isTrue);
    expect(result.routeNames, ['丙']);
    expect(newRows(), isEmpty, reason: '提醒与纯文本都不落库');
  });

  test('11.3 交卷纪律收敛到工具描述与纠正提示；合并轮不新增尾部指令消息', () async {
    // ① 工具描述：纪律必须写在模型每次都能看到的 schema 描述里。
    final description = '${kGroupRouteToolDefinition['description']}';
    _obs('group_route 工具描述', description);
    for (final anchor in <String>[
      '最后一次输出',
      '恰好一次',
      'group_route',
      '本轮作废',
      '可以先用工具',
    ]) {
      expect(description, contains(anchor),
          reason: '工具描述缺少交卷纪律锚点「$anchor」（负载下模型不收尾的根因）');
    }
    // ② 错误返回值：极简一行（原因 + 名单 + 重调），不复述 schema。
    final errorResult = groupRouteErrorResult(
        'invalid_group_route：未知成员名「小D」（不在本群未移除成员名单里）',
        ['甲', '乙', '丙']);
    _obs('group_route 错误返回值', errorResult);
    expect(errorResult, contains('小D'));
    expect(errorResult, contains('名单：甲、乙、丙'));
    expect(errorResult, contains('修正后重新调用 group_route'));
    expect(errorResult, isNot(contains('input_schema')),
        reason: '错误返回值不复述 schema');
    // ③ 不加每轮尾部指令：指令在系统提示词里，请求 messages 的最后一条仍是触发 user。
    sidecar.queueGroupRouteFor(_ownerHandle, members: ['丙'], pass: true);
    sidecar.queueDoneFor(_ownerHandle, inputTokens: 5, outputTokens: 2);
    final agent = buildMember();
    final result = await ownerRound(agent);
    _obs('结果', result);
    final request = sidecar.sendRequests.single;
    _obs('合并轮 systemPrompt 是否含指令',
        request.systemPrompt.contains(kGroupRouteInstruction));
    expect(request.systemPrompt, contains(kGroupRouteInstruction),
        reason: '系统段 kGroupRouteInstruction 保留（不在请求尾部另加一份）');
    expect(request.messagesJson, isNot(contains(kGroupRouteInstruction)),
        reason: '防呆断言：MUST NOT 增加每轮尾部指令消息（冗余层 + 每轮噪音 + 破坏缓存前缀）');
    final messages = (jsonDecode(request.messagesJson) as List)
        .cast<Map<String, dynamic>>();
    expect(messages.last['role'], 'user');
    expect('${messages.last['content']}', contains('这条只与丙负责的模块相关'),
        reason: '最后一条仍是装配视图里的触发消息，不是追加的指令');
    expect(result.isCompleted, isTrue);
  });

  test('10.13 危险区守卫 v2：P1[纯文本, THINK] ⇒ 纯文本改写为 user 注记、THINK 原样、DB 不动',
      () async {
    final seed = [
      _row(seq: 1, role: 'user', content: '触发正文'),
      _row(
          seq: 2,
          role: 'assistant',
          content: '甲刚发的公开回复',
          author: _ownerId),
      _row(
          seq: 3,
          role: 'assistant',
          content: '甲上一轮的私有决策行',
          author: _ownerId,
          visibility: Message.visibilityPrivateToAuthor,
          thinkingJson:
              jsonEncode([{'type': 'thinking', 'thinking': '旧思考', 'signature': 's'}])),
    ];
    final agent = buildMember(thinking: true, seed: seed);
    sidecar.queueGroupReactFor(_ownerHandle, pass: true);
    sidecar.queueDoneFor(_ownerHandle, inputTokens: 5, outputTokens: 2);
    final logs = <String>[];
    final original = debugPrint;
    debugPrint = (String? message, {int? wrapWidth}) {
      if (message != null) logs.add(message);
    };
    try {
      final result =
          await agent.send('', writeUserMessage: false, reaction: true);
      _obs('结果', result);
      final messages =
          (jsonDecode(sidecar.sendRequests.last.messagesJson) as List)
              .cast<Map<String, dynamic>>();
      _obs('请求 messagesJson', sidecar.sendRequests.last.messagesJson);
      final rewritten = messages.where((message) =>
          message['role'] == 'user' &&
          '${message['content']}'
              .contains('（系统注：这是你刚才的公开发言，原样保留）'));
      expect(rewritten.length, 1,
          reason: 'P1 里的纯文本 assistant 必须被改写为 user 注记');
      expect('${rewritten.single['content']}', contains('甲刚发的公开回复'),
          reason: '改写必须保留原文（不丢内容）');
      var lastUser = -1;
      for (var i = 0; i < messages.length; i++) {
        if (messages[i]['role'] == 'user') lastUser = i;
      }
      for (var i = lastUser + 1; i < messages.length; i++) {
        if (messages[i]['role'] != 'assistant') continue;
        final blocks =
            (messages[i]['content'] as List).cast<Map<String, dynamic>>();
        expect(blocks.any((block) => block['type'] == 'thinking'), isTrue,
            reason: '尾段里的 assistant 必须都带 thinking');
      }
      _obs('守卫日志', logs.where((line) => line.contains('危险区守卫')).toList());
      expect(logs.any((line) => line.contains('危险区守卫')), isTrue);
      expect(logs.any((line) => line.contains('seq=2')), isTrue,
          reason: '日志必须点名被改写行的 seq');
      expect(msgRepo.messages.map((row) => row.content).toList(),
          contains('甲刚发的公开回复'));
      expect(msgRepo.messages.where((row) => row.visibility == 'public').length, 2);
    } finally {
      debugPrint = original;
    }
  });

  test('10.13 危险区守卫 v2：P3[THINK, 纯文本] ⇒ 纯文本改写为 user 注记（尾行变 user）',
      () async {
    final seed = [
      _row(seq: 1, role: 'user', content: '触发正文'),
      _row(
          seq: 2,
          role: 'assistant',
          content: '思考行',
          author: _ownerId,
          thinkingJson:
              jsonEncode([{'type': 'thinking', 'thinking': '思考', 'signature': 's'}])),
      _row(
          seq: 3,
          role: 'assistant',
          content: '甲的纯文本回复',
          author: _ownerId),
    ];
    final agent = buildMember(thinking: true, seed: seed);
    sidecar.queueGroupReactFor(_ownerHandle, pass: true);
    sidecar.queueDoneFor(_ownerHandle, inputTokens: 5, outputTokens: 2);

    final result =
        await agent.send('', writeUserMessage: false, reaction: true);
    _obs('结果', result);
    final messages =
        (jsonDecode(sidecar.sendRequests.last.messagesJson) as List)
            .cast<Map<String, dynamic>>();
    final last = messages.last;
    _obs('尾行', last);
    expect(last['role'], 'user',
        reason: 'P3 的纯文本 assistant 被改写后成为尾行（user）');
    expect('${last['content']}', contains('甲的纯文本回复'));
  });

  test('10.13 非思考模式不动：危险区里的纯文本 assistant 原样', () async {
    final seed = [
      _row(seq: 1, role: 'user', content: '触发正文'),
      _row(seq: 2, role: 'assistant', content: '纯文本回复', author: _ownerId),
    ];
    final agent = buildMember(thinking: false, seed: seed);
    sidecar.queueGroupReactFor(_ownerHandle, pass: true);
    sidecar.queueDoneFor(_ownerHandle, inputTokens: 5, outputTokens: 2);

    await agent.send('', writeUserMessage: false, reaction: true);
    final messages =
        (jsonDecode(sidecar.sendRequests.last.messagesJson) as List)
            .cast<Map<String, dynamic>>();
    final last = messages.last;
    _obs('尾行', last);
    expect(last['role'], 'assistant',
        reason: '思考关闭时不改写（该模式不要求回传 thinking）');
    expect('${last['content']}', contains('纯文本回复'));
  });
}
