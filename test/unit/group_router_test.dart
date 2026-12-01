// 群主路由的**输出解析与校验**（change `group-smart-routing` 任务 2.2 / design D2 / D4）。
//
// 红先口径（实现前跑这条用例会红）：`parseGroupRouterOutput` 尚未实现（抛
// `UnimplementedError`），下面每条断言都拿不到结果。
//
// 纯逻辑：不碰 DB、不碰 sidecar —— 成员名单用真实的 `GroupMember` 值对象构造，
// 名字映射口径（只认显示名、只认未移除成员）在这里钉死，调度器不再复制一份。
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:sqflite_common_ffi/sqflite_ffi.dart';

import 'package:alias_agent/models/group_member.dart';
import 'package:alias_agent/models/session.dart';
import 'package:alias_agent/services/database_service.dart';
import 'package:alias_agent/services/group_member_repository.dart';
import 'package:alias_agent/services/group_router.dart';
import 'package:alias_agent/services/message_repository.dart';
import 'package:alias_agent/services/session_repository.dart';

import '../integration/helpers/fake_sidecar.dart';

void _obs(String label, Object? value) {
  // ignore: avoid_print
  print('[OBS] $label: $value');
}

GroupMember _member(String id, String name,
        {int createdAt = 0, int? removedAt}) =>
    GroupMember(
      id: id,
      groupSessionId: 'g-1',
      name: name,
      templateName: 'general',
      createdAt: createdAt,
      removedAt: removedAt,
    );

void main() {
  final members = [
    _member('m-a', '甲', createdAt: 1),
    _member('m-b', '乙', createdAt: 2),
    _member('m-c', '丙', createdAt: 3),
    _member('m-gone', '丁', createdAt: 4, removedAt: 99),
  ];

  test('2.2 合法输出：名字映射回 memberId、保持顺序；空数组合法', () {
    final ordered = parseGroupRouterOutput('{"react": ["丙", "乙"]}', members);
    _obs('有序选中的 memberId', ordered.memberIds);
    expect(ordered.isOk, isTrue, reason: '合法输出不得判非法：${ordered.error}');
    expect(ordered.memberIds, ['m-c', 'm-b'], reason: '顺序 = 起跑优先级，必须保留');

    final empty = parseGroupRouterOutput('{"react": []}', members);
    _obs('空数组', empty.memberIds);
    expect(empty.isOk, isTrue);
    expect(empty.memberIds, isEmpty, reason: '选空是合法结果（无人需要回应）');
  });

  test('2.2 允许一个代码块包裹；但前后带文字 / 非 JSON ⇒ 非法', () {
    final fenced =
        parseGroupRouterOutput('```json\n{"react": ["乙"]}\n```', members);
    _obs('代码块包裹', fenced.memberIds);
    expect(fenced.isOk, isTrue, reason: '模型把 JSON 包进一个代码块是实测常见形态');
    expect(fenced.memberIds, ['m-b']);

    for (final bad in [
      '我觉得应该由乙回应。{"react": ["乙"]}',
      '{"react": ["乙"]}\n以上。',
      'react: 乙',
      '',
      '   ',
      '{"react": ["乙"]',
    ]) {
      final parsed = parseGroupRouterOutput(bad, members);
      _obs('非法输出「$bad」', parsed.error);
      expect(parsed.isOk, isFalse, reason: '非严格 JSON 必须判非法：$bad');
      expect(parsed.error, isNotEmpty);
    }
  });

  test('2.2 未知名字 / 已移除成员的名字 ⇒ 非法，且原因点名该名字', () {
    final unknown = parseGroupRouterOutput('{"react": ["戊"]}', members);
    _obs('未知名字', unknown.error);
    expect(unknown.isOk, isFalse);
    expect(unknown.error, contains('戊'));

    final removed = parseGroupRouterOutput('{"react": ["丁"]}', members);
    _obs('已移除成员', removed.error);
    expect(removed.isOk, isFalse, reason: '已移除成员不在名单里，不能被选中');
    expect(removed.error, contains('丁'));
  });

  test('2.2 形状不对 ⇒ 非法；重复名字去重；额外键忽略', () {
    for (final bad in [
      '{"react": "乙"}',
      '{"react": [1, 2]}',
      '{"react": null}',
      '["乙"]',
      '{"members": ["乙"]}',
      '{}',
      'null',
    ]) {
      final parsed = parseGroupRouterOutput(bad, members);
      _obs('形状不对「$bad」', parsed.error);
      expect(parsed.isOk, isFalse, reason: '形状不对必须判非法：$bad');
    }

    final duplicated =
        parseGroupRouterOutput('{"react": ["乙", "丙", "乙"]}', members);
    _obs('重复名字去重', duplicated.memberIds);
    expect(duplicated.isOk, isTrue);
    expect(duplicated.memberIds, ['m-b', 'm-c'], reason: '去重且保持首次出现顺序');

    final extraKeys = parseGroupRouterOutput(
        '{"react": ["乙"], "reason": "只有乙相关"}', members);
    _obs('额外键', extraKeys.memberIds);
    expect(extraKeys.isOk, isTrue, reason: '额外键是模型噪声，不该触发纠正重试');
    expect(extraKeys.memberIds, ['m-b']);
  });

  // ---------------------------------------------------------------------------
  // 2.3 纠正重试与可见降级（真临时库 + 假 sidecar；路由调用本身不碰真模型）
  // ---------------------------------------------------------------------------

  group('2.3 纠正重试与可见降级', () {
    sqfliteFfiInit();
    databaseFactory = databaseFactoryFfi;

    late Directory tempDir;
    late FakeSidecar sidecar;
    late MessageRepository messageRepo;
    late Session group;
    late GroupMember owner;
    late List<GroupMember> allMembers;
    late int triggerSeq;

    setUp(() async {
      tempDir = Directory.systemTemp.createTempSync('group_router_');
      await DatabaseService.openAt(tempDir.path);
      sidecar = FakeSidecar();
      messageRepo = MessageRepository();
      final memberRepo = GroupMemberRepository();
      group = await SessionRepository().create(title: '路由组', kind: Session.kindGroup);
      owner = await memberRepo.add(
          groupId: group.id, name: '甲', templateName: 'general');
      final b = await memberRepo.add(
          groupId: group.id, name: '乙', templateName: 'general');
      final c = await memberRepo.add(
          groupId: group.id, name: '丙', templateName: 'general');
      allMembers = await memberRepo.listByGroup(group.id);
      final trigger = await messageRepo.insert(
          sessionId: group.id, role: 'user', content: '讲个与丙负责的模块相关的问题');
      triggerSeq = trigger.seq!;
      expect([owner.id, b.id, c.id].length, 3);
    });

    tearDown(() async {
      await DatabaseService.close();
      if (tempDir.existsSync()) {
        try {
          tempDir.deleteSync(recursive: true);
        } catch (_) {}
      }
    });

    GroupRouter router() => GroupRouter(
          sidecar: sidecar,
          messageRepo: messageRepo,
          resolveOwner: (_) => const GroupRouterOwnerConfig(
            model: 'stub-model',
            apiKey: 'stub-key',
            baseUrl: 'http://127.0.0.1:1',
            systemPrompt: '你是群主。',
          ),
        );

    test('2.3 非法输出按 kMaxGroupReactRetries 回投纠正；第 3 次合法 ⇒ 采用该结果', () async {
      sidecar.queueChunk('我觉得应该由乙回应。');
      sidecar.queueDone(inputTokens: 7, outputTokens: 3);
      sidecar.queueChunk('{"react": ["庚"]}');
      sidecar.queueDone(inputTokens: 7, outputTokens: 3);
      sidecar.queueChunk('{"react": ["丙", "乙"]}');
      sidecar.queueDone(inputTokens: 7, outputTokens: 3);

      final decision = await router().route(
        group: group,
        owner: owner,
        allMembers: allMembers,
        triggerSeq: triggerSeq,
      );
      _obs('决策', decision.toJson());
      expect(decision.fallback, isFalse, reason: '纠正后拿到合法输出 ⇒ 不是降级');
      expect(decision.selectedMemberIds,
          [allMembers.firstWhere((m) => m.name == '丙').id,
           allMembers.firstWhere((m) => m.name == '乙').id]);
      expect(sidecar.sendRequests.length, 3, reason: '首次 + 2 次纠正重试');
      expect(decision.inputTokens, 21, reason: '多次尝试的 token 累计计量');
      expect(decision.outputTokens, 9);
      // 第 2 / 3 次请求带着上一轮的错误回投（纠正有效，不是原样重发）。
      final second = sidecar.sendRequests[1].messagesJson;
      _obs('第二次请求 messages 片段', second);
      expect(second, contains('纠正'));
      expect(second, contains('严格 JSON'));
    });

    test('2.3 重试后仍非法 ⇒ 降级全员 + fallback:true + reason（不抛异常）', () async {
      for (var i = 0; i < 3; i++) {
        sidecar.queueChunk('{"react": "不是数组"}');
        sidecar.queueDone(inputTokens: 5, outputTokens: 2);
      }
      final decision = await router().route(
        group: group,
        owner: owner,
        allMembers: allMembers,
        triggerSeq: triggerSeq,
      );
      _obs('降级决策', decision.toJson());
      expect(decision.fallback, isTrue, reason: '仍非法 ⇒ 可见降级');
      expect(decision.selectedMemberIds, allMembers.map((m) => m.id).toList(),
          reason: '降级 = 全员可反应（按加入顺序）');
      expect(decision.reason, isNotNull);
      expect(decision.reason, contains('非法'));
      expect(sidecar.sendRequests.length, 3,
          reason: '首次 + 最多 kMaxGroupReactRetries(=2) 次纠正');
      expect(decision.inputTokens, 15);
    });

    test('2.3 群主模型调用失败 ⇒ 立即降级（不重试），reason 带真因', () async {
      sidecar.queueDone(code: 1, error: 'boom-provider');
      final decision = await router().route(
        group: group,
        owner: owner,
        allMembers: allMembers,
        triggerSeq: triggerSeq,
      );
      _obs('调用失败降级', decision.toJson());
      expect(decision.fallback, isTrue);
      expect(decision.reason, contains('boom-provider'));
      expect(sidecar.sendRequests.length, 1,
          reason: 'provider 失败不重试（重试只纠正输出非法）');
      expect(decision.selectedMemberIds.length, 3);
    });

    test('2.3 桥抛错同样降级（链不会因此阻塞）', () async {
      sidecar.nextSendError = 'bridge exploded';
      final decision = await router().route(
        group: group,
        owner: owner,
        allMembers: allMembers,
        triggerSeq: triggerSeq,
      );
      _obs('桥抛错降级', decision.toJson());
      expect(decision.fallback, isTrue);
      expect(decision.reason, contains('bridge exploded'));
    });

    test('2.1 输入装配：只含显示名 + 最近 5 条公开行（更早的不进请求）', () async {
      // 在触发消息之前再种 8 条公开行（用户 / 成员混排），验证窗口取**最后 5 条**。
      final memberIds = {for (final member in allMembers) member.name: member.id};
      for (var i = 1; i <= 8; i++) {
        await messageRepo.insert(
          sessionId: group.id,
          role: i.isEven ? 'assistant' : 'user',
          content: '第 $i 条历史正文',
          author: i.isEven ? memberIds['乙'] : null,
          visibility: 'public',
        );
      }
      // 更早的触发（seq 1）换成最新一条，窗口才看得到新种的行。
      final rows = await messageRepo.queryBySession(group.id);
      final latestTrigger =
          rows.where((row) => row.role == 'user').last.seq!;
      _obs('触发 seq / 公开行数', '$latestTrigger / ${rows.length}');
      sidecar.queueChunk('{"react": ["丙"]}');
      sidecar.queueDone(inputTokens: 3, outputTokens: 2);
      final decision = await router().route(
        group: group,
        owner: owner,
        allMembers: allMembers,
        triggerSeq: latestTrigger,
      );
      final request = sidecar.sendRequests.single;
      final payload = '${request.systemPrompt}\n${request.messagesJson}';
      _obs('路由请求 systemPrompt 首行', request.systemPrompt.split('\n').first);
      _obs('路由请求 messagesJson 片段', request.messagesJson);
      _obs('决策', decision.toJson());
      expect(request.handle, GroupRouter.handleFor(group.id),
          reason: '独立 handle：不复用群主成员 handle');
      expect(payload, contains('【本群成员】'));
      expect(payload, contains('甲、乙、丙'), reason: '成员名单只含显示名');
      expect(payload, isNot(contains('general')), reason: '模板名不得进模型请求');
      expect(request.systemPrompt, contains('你是群主。'),
          reason: '系统提示 = 群主生效提示词 + 路由指令段');
      expect(request.systemPrompt, contains('{"react": ["显示名", ...]}'),
          reason: '路由指令段要求严格 JSON');
      // 窗口 = 触发之前的最后 5 条（seq 3..7 ⇒ 第 2..6 条在；第 1 条与触发器之后的
      // 第 8 条都不在）。
      for (final included in ['第 2 条历史正文', '第 6 条历史正文']) {
        expect(payload, contains(included), reason: '最近 5 条窗口内必须包含 $included');
      }
      for (final excluded in ['第 1 条历史正文', '第 8 条历史正文']) {
        expect(payload, isNot(contains(excluded)),
            reason: '更早 / 触发之后的公开行不在路由输入里（窗口 = '
                '$kGroupRouterRecentPublicLines 条）：$excluded 不该出现');
      }
      // 触发消息正文必须单独给出（最新一条用户消息 = 第 7 条）。
      expect(payload, contains('【本次触发消息】'));
      expect(payload, contains('第 7 条历史正文'));
    });
  });
}
