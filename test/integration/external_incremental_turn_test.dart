import 'dart:async';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:sqflite_common_ffi/sqflite_ffi.dart';

import 'package:alias_agent/models/message.dart';
import 'package:alias_agent/models/session.dart';
import 'package:alias_agent/services/database_service.dart';
import 'package:alias_agent/services/external/turn_assembly.dart';
import 'package:alias_agent/services/group_member_repository.dart';
import 'package:alias_agent/services/message_repository.dart';
import 'package:alias_agent/services/session_repository.dart';

/// 外部轮的输入装配 + 水位（change `add-external-harness-agent` 任务 4.3 / design D3/D9）。
///
/// 真 SQLite + 真仓储：首轮 bootstrap；第二轮只增量；turn 失败（不 commit）水位不动、
/// 下一轮重发同一批；"重启"（重新读库 / 新装配器）按水位续发。
void main() {
  sqfliteFfiInit();
  databaseFactory = databaseFactoryFfi;

  late Directory tempDir;
  late SessionRepository sessions;
  late GroupMemberRepository members;
  late MessageRepository messages;
  late ExternalTurnAssembler assembler;

  setUp(() async {
    tempDir = Directory.systemTemp.createTempSync('incremental_turn_');
    await DatabaseService.openAt(tempDir.path);
    sessions = SessionRepository();
    members = GroupMemberRepository();
    messages = MessageRepository();
    assembler = ExternalTurnAssembler(
      messageRepo: messages,
      sessionRepo: sessions,
      memberRepo: members,
    );
  });

  tearDown(() async {
    await DatabaseService.close();
    try {
      if (tempDir.existsSync()) tempDir.deleteSync(recursive: true);
    } catch (_) {}
  });

  void obs(String line) {
    // ignore: avoid_print
    print('  [OBS] $line');
  }

  Future<Message> msg(String sessionId,
          {required String content,
          String role = 'user',
          String? author,
          String visibility = Message.visibilityPublic}) =>
      messages.insert(
        sessionId: sessionId,
        role: role,
        content: content,
        author: author,
        visibility: visibility,
      );

  test('Codex 派工水位保留交错请求供下一次增量读取', () async {
    final group = await sessions.create(title: '水位', kind: Session.kindGroup);
    final member = await members.add(groupId: group.id, name: '甲', templateName: 'general');
    final a = await msg(group.id, content: '第一份工作');
    final b = await msg(group.id, content: '下一份工作');
    Future<ExternalTurnPlan> plan() => assembler.planForGroupMember(
        group: group, member: member, roster: [member], workspace: tempDir.path);
    final initial = await runZoned(plan, zoneValues: {#aliasGroupVisibilitySeq: a.seq});
    expect(initial.watermark, a.seq);
    await assembler.commitGroupMember(memberId: member.id, threadId: 'existing', watermark: initial.watermark);
    final older = await runZoned(plan, zoneValues: {#aliasGroupVisibilitySeq: 0});
    expect(older.watermark, a.seq);
    expect(older.text, isNot(contains(b.content)));
    final next = await runZoned(plan, zoneValues: {#aliasGroupVisibilitySeq: b.seq});
    expect(next.text, b.content);
    expect(next.watermark, b.seq);
  });

  test('Codex 首轮与增量逐条携带公开引用，私有引用不投递', () async {
    final group = await sessions.create(title: '读图', kind: Session.kindGroup);
    final a = await members.add(
      groupId: group.id,
      name: '甲',
      templateName: 'general',
    );
    final b = await members.add(
      groupId: group.id,
      name: '乙',
      templateName: 'general',
    );
    Future<Message> post(String id, {bool private = false}) => messages.insert(
      sessionId: group.id,
      author: a.id,
      role: 'assistant',
      content: '',
      visibility: private
          ? Message.visibilityPrivateToAuthor
          : Message.visibilityPublic,
      attachmentIds: [id],
    );
    Future<ExternalTurnPlan> plan() => assembler.planForGroupMember(
      group: group,
      member: b,
      roster: [a, b],
      workspace: tempDir.path,
      triggerMessage: '看图',
    );
    await post('img_first');
    await post('img_secret', private: true);
    await msg(group.id, content: '看图');
    final initial = await plan();
    expect(initial.text, contains('attachment:img_first'));
    expect(initial.text, isNot(contains('img_secret')));
    expect(initial.text, isNot(contains('base64,')));
    await assembler.commitGroupMember(
      memberId: b.id,
      threadId: 'thr',
      watermark: initial.watermark,
    );
    await post('img_second');
    final next = await plan();
    expect(next.text, contains('attachment:img_second'));
    expect(next.text, isNot(contains('img_first')));
    expect(next.text, isNot(contains('base64,')));
  });

  test('群成员：首轮 bootstrap → 只增量 → 失败不推进水位 → 重启按水位续发', () async {
    final group = await sessions.create(
        title: '周会', kind: Session.kindGroup);
    final jia = await members.add(
        groupId: group.id, name: '甲', templateName: 'general');
    final yi = await members.add(
        groupId: group.id, name: '乙', templateName: 'general');

    final first = await msg(group.id, content: '@甲 讲个笑话');
    final secret = await msg(group.id,
        content: 'THINKING_SECRET',
        role: 'assistant',
        author: yi.id,
        visibility: Message.visibilityPrivateToAuthor);
    final publicReply =
        await msg(group.id, content: '哈哈', role: 'assistant', author: yi.id);
    final roster = await members.listByGroup(group.id);

    final plan1 = await assembler.planForGroupMember(
      group: group,
      member: jia,
      roster: roster,
      workspace: r'C:\work\group',
      triggerMessage: '@甲 讲个笑话',
    );
    obs('首轮 isBootstrap=${plan1.isBootstrap} watermark=${plan1.watermark} '
        'text=${plan1.text.replaceAll('\n', ' | ')}');
    expect(plan1.isBootstrap, isTrue);
    expect(plan1.threadId, isNull);
    expect(plan1.text, contains('周会'));
    expect(plan1.text, contains('甲、乙'));
    expect(plan1.text, contains('@甲 讲个笑话'));
    expect(plan1.text, contains('更早的 native 历史不在本 thread 里'));
    expect(plan1.text, isNot(contains('THINKING_SECRET')));
    expect(plan1.watermark, publicReply.seq);

    // turn 成功后才 commit（thread id + 水位一起写）。
    await assembler.commitGroupMember(
      memberId: jia.id,
      threadId: 'thr-1',
      watermark: plan1.watermark,
    );
    final delivered = await members.get(jia.id);
    obs('commit 后：thread=${delivered!.externalThreadId} '
        'seq=${delivered.externalLastSeq}');
    expect(delivered.externalThreadId, 'thr-1');
    expect(delivered.externalLastSeq, publicReply.seq);

    // 第二轮：一条新用户消息 + 一条他人私有行。
    await msg(group.id, content: '再来一个');
    final secret2 = await msg(group.id,
        content: 'TOOL_SECRET',
        role: 'assistant',
        author: yi.id,
        visibility: Message.visibilityPrivateToAuthor);
    final plan2 = await assembler.planForGroupMember(
      group: group,
      member: (await members.get(jia.id))!,
      roster: await members.listByGroup(group.id),
      workspace: r'C:\work\group',
    );
    obs('第二轮 isBootstrap=${plan2.isBootstrap} watermark=${plan2.watermark} '
        'text=${plan2.text}');
    expect(plan2.isBootstrap, isFalse);
    expect(plan2.threadId, 'thr-1');
    expect(plan2.text, '再来一个',
        reason: '只发水位之后的新公开行；自己的行与私有行都不出现');
    expect(plan2.text, isNot(contains('TOOL_SECRET')));
    expect(plan2.watermark, secret2.seq);

    // 模拟 turn 失败：不 commit。再加一条新消息后再装配 ⇒ 重发上一批（at-least-once）。
    final third = await msg(group.id, content: '失败后的新消息');
    final plan3 = await assembler.planForGroupMember(
      group: group,
      member: (await members.get(jia.id))!,
      roster: await members.listByGroup(group.id),
      workspace: r'C:\work\group',
    );
    obs('失败重发 text=${plan3.text.replaceAll('\n', ' | ')} '
        'watermark=${plan3.watermark}');
    expect(plan3.text, contains('再来一个'));
    expect(plan3.text, contains('失败后的新消息'));
    expect(plan3.watermark, third.seq);
    expect((await members.get(jia.id))!.externalLastSeq, plan1.watermark,
        reason: '没有 commit 时水位必须停在旧值（上一次成功的水位 3）');

    await assembler.commitGroupMember(
      memberId: jia.id,
      threadId: 'thr-1',
      watermark: plan3.watermark,
    );

    // "重启"：新装配器 + 重新读库，只发水位之后的新行。
    assembler = ExternalTurnAssembler(
      messageRepo: messages,
      sessionRepo: sessions,
      memberRepo: members,
    );
    final fourth = await msg(group.id, content: '重启后的新消息');
    final plan4 = await assembler.planForGroupMember(
      group: (await sessions.get(group.id))!,
      member: (await members.get(jia.id))!,
      roster: await members.listByGroup(group.id),
      workspace: r'C:\work\group',
    );
    obs('重启后 text=${plan4.text} watermark=${plan4.watermark}');
    expect(plan4.isBootstrap, isFalse);
    expect(plan4.text, '重启后的新消息');
    expect(plan4.watermark, fourth.seq);
    // 首轮用的变量留着，避免 lint 未使用（它们证明水位跳过了更早的行）。
    expect(first.seq, lessThan(secret.seq!));
  });

  test('单聊：首轮 bootstrap，之后只发新用户消息（助手回复不回灌）', () async {
    final session = await sessions.create(title: '单聊');
    final first = await msg(session.id, content: '你好');
    final plan1 = await assembler.planForSingle(
      session: session,
      workspace: r'C:\work\single',
      triggerMessage: '你好',
    );
    obs('单聊首轮 isBootstrap=${plan1.isBootstrap} watermark=${plan1.watermark} '
        'text=${plan1.text.replaceAll('\n', ' | ')}');
    expect(plan1.isBootstrap, isTrue);
    expect(plan1.text, contains('单聊'));
    expect(plan1.text, contains('你好'));
    expect(plan1.text, contains('更早的 native 历史不在本 thread 里'));
    expect(plan1.watermark, first.seq);

    await assembler.commitSession(
      sessionId: session.id,
      threadId: 'thr-single',
      watermark: plan1.watermark,
    );

    await msg(session.id, content: '助手回复', role: 'assistant');
    final second = await msg(session.id, content: '第二个问题');
    final plan2 = await assembler.planForSingle(
      session: (await sessions.get(session.id))!,
      workspace: r'C:\work\single',
    );
    obs('单聊第二轮 isBootstrap=${plan2.isBootstrap} text=${plan2.text} '
        'watermark=${plan2.watermark}');
    expect(plan2.isBootstrap, isFalse);
    expect(plan2.threadId, 'thr-single');
    expect(plan2.text, '第二个问题');
    expect(plan2.watermark, second.seq);

    final saved = await sessions.get(session.id);
    expect(saved!.externalThreadId, 'thr-single');
    expect(saved.externalLastSeq, first.seq);
  });
}
