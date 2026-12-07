import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:sqflite_common_ffi/sqflite_ffi.dart';

import 'package:alias_agent/models/message.dart';
import 'package:alias_agent/models/session.dart';
import 'package:alias_agent/services/database_service.dart';
import 'package:alias_agent/services/external/codex_event_translator.dart';
import 'package:alias_agent/services/external/external_history_writer.dart';
import 'package:alias_agent/services/generated_image_store.dart';
import 'package:alias_agent/services/local_image_delivery.dart';
import 'package:alias_agent/services/legacy_codex_images.dart';
import 'package:alias_agent/services/group_member_repository.dart';
import 'package:alias_agent/services/message_repository.dart';
import 'package:alias_agent/services/session_repository.dart';

/// 外部事件的落库形状（change `add-external-harness-agent` 任务 5.2 / design D7）。
///
/// 群成员：thinking / tool ⇒ `private-to-author`；最终公开行只存正文（tool_calls 与
/// thinking_json 为 NULL）、author = 成员 id。单聊：中间 assistant 行带 toolCallsJson，
/// 最终 assistant 行聚合 toolCallsJson / thinkingJson（与内置既有形态一致）。
void main() {
  sqfliteFfiInit();
  databaseFactory = databaseFactoryFfi;

  late Directory tempDir;
  late SessionRepository sessions;
  late GroupMemberRepository members;
  late MessageRepository messages;
  late Session groupSession;
  late String memberId;

  setUp(() async {
    tempDir = Directory.systemTemp.createTempSync('external_history_');
    await DatabaseService.openAt(tempDir.path);
    sessions = SessionRepository();
    members = GroupMemberRepository();
    messages = MessageRepository();
    groupSession = await sessions.create(title: '组', kind: Session.kindGroup);
    final member = await members.add(
        groupId: groupSession.id, name: '甲', templateName: 'general');
    memberId = member.id;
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

  Future<List<Message>> allRows(String sessionId) =>
      messages.queryBySession(sessionId);

  test('native output stays private until a linked local copy is shared; bytes survive deletion', () async {
    final outside = Directory.systemTemp.createTempSync('codex_files_');
    addTearDown(() => outside.deleteSync(recursive: true));
    const png = 'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+aV1sAAAAASUVORK5CYII=';
    final file = File('${outside.path}/草图 (A).png')..writeAsBytesSync(base64Decode(png));
    final writer = ExternalHistoryWriter(messageRepo: messages, sessionRepo: sessions,
        sessionId: groupSession.id, memberId: memberId);
    final actions = CodexEventTranslator().translate({
      'method':'item/completed', 'params':{'item':{
        'id':'native-call', 'type':'imageGeneration', 'status':'completed', 'savedPath':file.path,
      }},
    });
    final activity = await writer.recordToolEnd(actions.single as ToolEndAction);
    final id = jsonDecode(activity!.result!)['attachment_id'];
    final private = (await allRows(groupSession.id)).single;
    expect(private.visibility, Message.visibilityPrivateToAuthor);
    expect(private.toolCallsJson, isNot(contains(png)));
    expect(GeneratedImageStore.current.owns(groupSession.id, 'other-member', id), isFalse);
    final copy = await file.copy('${outside.path}/副本 B.png');
    final share = await writer.writeFinal('文字 A\n\n[看图](<${copy.path}>)\n\n文字 B');
    expect(share.attachmentIds, [id]);
    expect(share.content, '文字 A\n\n![看图](attachment:$id)\n\n文字 B');
    await file.delete();
    await copy.delete();
    expect((await GeneratedImageStore.current.read(groupSession.id, memberId, id))['base64'], png);

    final single = await sessions.create(title:'单聊');
    final singleWriter = ExternalHistoryWriter(messageRepo:messages, sessionRepo:sessions, sessionId:single.id);
    final inline = CodexEventTranslator().translate({'method':'item/completed', 'params':{'item':{
      'id':'inline','type':'imageGeneration','status':'completed','result':png,
    }}});
    final singleTool = await singleWriter.recordToolEnd(inline.single as ToolEndAction);
    final singleId = jsonDecode(singleTool!.result!)['attachment_id'];
    expect((await GeneratedImageStore.current.read(single.id, null, singleId))['base64'], png);
    await file.writeAsBytes(base64Decode(png));
    final linked = await singleWriter.writeFinal('单聊插图 ![草图](<${file.path}>)');
    expect(linked.attachmentIds, [singleId]);
    expect(linked.content, contains('![草图](attachment:$singleId)'));
  });

  test('historical links must match native bytes from the same author and round', () async {
    const png = 'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+aV1sAAAAASUVORK5CYII=';
    final thread = 'test-' + memberId;
    await members.updateExternalState(memberId, threadId:thread, lastSeq:null);
    final source = File(nativeImageCandidates(thread, 'exec-1', memberId).last);
    await source.parent.create(recursive:true);
    addTearDown(() => source.parent.deleteSync(recursive:true));
    await source.writeAsBytes(base64Decode(png));
    final copy = await source.copy('${tempDir.path}/published.png');
    final other = File('${tempDir.path}/another.png')..writeAsBytesSync([...base64Decode(png), 1]);
    await messages.insert(sessionId:groupSession.id, author:memberId, role:'assistant',
        visibility:Message.visibilityPrivateToAuthor,content:'[外部事件] imageGeneration（未知 item 类型 "imageGeneration"（id=exec-1））');
    final prior = await messages.insert(sessionId:groupSession.id,author:memberId,role:'assistant',
        content:'[公开图](<${copy.path}>) 和 `![例子](<${copy.path}>)` [其他](<${other.path}>)');
    final recovered = await restoreNativeImageLinks(prior, null);
    expect(recovered.attachmentIds, hasLength(1));
    expect(recovered.content, contains('![公开图](attachment:'));
    expect(recovered.content, contains('`![例子](<${copy.path}>)`'));
    expect(recovered.content, contains('[其他](<${other.path}>)'));
    expect((await allRows(groupSession.id)).last.attachmentIds, recovered.attachmentIds);
  });

  group('群成员', () {
    late ExternalHistoryWriter writer;

    setUp(() {
      writer = ExternalHistoryWriter(
        messageRepo: messages,
        sessionRepo: sessions,
        sessionId: groupSession.id,
        memberId: memberId,
      );
    });

    test('thinking / tool 落 private-to-author；最终公开行只存正文', () async {
      // 让 touch 可观察：把 updated_at 拨到很老。
      final db = await DatabaseService.database;
      await db.update('sessions', {'updated_at': 1},
          where: 'id = ?', whereArgs: [groupSession.id]);

      await writer.recordThinking(const ThinkingAction('先想一下'));
      writer.recordToolStart(const ToolStartAction(
        id: 'c1',
        toolName: 'command',
        input: {'command': 'echo hi'},
      ));
      await writer.recordToolEnd(const ToolEndAction(
        id: 'c1',
        toolName: 'command',
        result: 'hi',
        isError: false,
      ));
      writer.recordUsage(const UsageAction(
        inputTokens: 12,
        outputTokens: 7,
        cachedInputTokens: 0,
        reasoningOutputTokens: 0,
        totalTokens: 19,
        modelContextWindow: 200000,
        missingFields: [],
      ));
      final finalMessage = await writer.writeFinal('结论是 A');

      final recorded = await allRows(groupSession.id);
      obs('落库行=${recorded.map((m) => '${m.role}/author=${m.author}/'
          'vis=${m.visibility}/content="${m.content}"/'
          'tc=${m.toolCallsJson}/th=${m.thinkingJson}').join(' | ')}');
      expect(recorded, hasLength(3));
      final thinkingRow = recorded[0];
      expect(thinkingRow.role, 'assistant');
      expect(thinkingRow.author, memberId);
      expect(thinkingRow.visibility, Message.visibilityPrivateToAuthor);
      expect(thinkingRow.content, '');
      expect(thinkingRow.thinkingJson, isNotNull);
      expect(thinkingRow.toolCallsJson, isNull);
      expect(thinkingRow.thinkingJson, contains('先想一下'));

      final toolRow = recorded[1];
      expect(toolRow.visibility, Message.visibilityPrivateToAuthor);
      expect(toolRow.author, memberId);
      expect(toolRow.toolCallsJson, isNotNull);
      final calls = jsonDecode(toolRow.toolCallsJson!) as List;
      expect((calls.single as Map)['toolName'], 'command');
      expect((calls.single as Map)['result'], 'hi');
      expect((calls.single as Map)['status'], 'done');
      expect(toolRow.thinkingJson, isNull);

      final publicRow = recorded[2];
      expect(publicRow.id, finalMessage.id);
      expect(publicRow.role, 'assistant');
      expect(publicRow.author, memberId);
      expect(publicRow.visibility, Message.visibilityPublic);
      expect(publicRow.content, '结论是 A');
      expect(publicRow.toolCallsJson, isNull,
          reason: '群成员最终公开行只存正文（隐私证据只在 private 行）');
      expect(publicRow.thinkingJson, isNull);
      expect(recorded.every((row) => row.displayPartsJson == null), isTrue);
      expect(publicRow.tokenCount, 12);
      expect(publicRow.outputTokenCount, 7);

      final session = await sessions.get(groupSession.id);
      obs('touch 后 updated_at=${session!.updatedAt}（原 1）');
      expect(session.updatedAt, greaterThan(1), reason: '写历史后要 touch 会话');
    });

    test('未知事件写一条可见的私有文本行（带类型名）', () async {
      await writer.recordUnknown(
          const UnknownAction(type: 'futureThing', detail: '未知 item 类型'));
      final recorded = await allRows(groupSession.id);
      obs('未知事件行=${recorded.map((m) => '${m.visibility}/"${m.content}"')}');
      expect(recorded, hasLength(1));
      expect(recorded.single.visibility, Message.visibilityPrivateToAuthor);
      expect(recorded.single.author, memberId);
      expect(recorded.single.content, contains('futureThing'));
    });
  });

  group('单聊', () {
    late Session single;
    late ExternalHistoryWriter writer;

    setUp(() async {
      single = await sessions.create(title: '单聊');
      writer = ExternalHistoryWriter(
        messageRepo: messages,
        sessionRepo: sessions,
        sessionId: single.id,
      );
    });

    test(
      'SQLite reopen keeps ordered parts and the original model text',
      () async {
        final user = await messages.insert(
          sessionId: single.id,
          role: 'user',
          content: 'Run command',
        );
        writer = ExternalHistoryWriter(
          messageRepo: messages,
          sessionRepo: sessions,
          sessionId: single.id,
          userMessageId: user.id,
        );
        final display = writer.display!;
        display.completeText('intro', 'A');
        final thought = display.thinking('thinking', 0, 'Check the command');
        await writer.recordThinking(
          const ThinkingAction('Check the command'),
          displayPart: thought,
        );
        await writer.recordToolEnd(
          const ToolEndAction(
            id: 'end-only',
            toolName: 'command',
            result: 'output',
            isError: false,
          ),
        );
        final notice = await writer.recordUnknown(
          const UnknownAction(type: 'newItem', detail: 'test'),
        );
        display.completeText('reply', 'B');
        await writer.writeFinal('B');

        await DatabaseService.close();
        await DatabaseService.openAt(tempDir.path);
        final rows = await allRows(single.id);
        expect(rows.map((row) => row.content), ['Run command', '', notice.content, 'B']);
        final endOnly = (jsonDecode(rows[1].toolCallsJson!) as List).single as Map;
        expect(endOnly['inputAvailable'], isFalse);
        final parts = [
          for (final row in rows)
            if (row.displayPartsJson case final String json)
              ...(jsonDecode(json) as List).cast<Map>(),
        ]..sort((a, b) => (a['order'] as int).compareTo(b['order'] as int));
        expect(parts.map((part) => part['kind']), [
          'text',
          'thinking',
          'tool',
          'text',
          'text',
        ]);
        expect(parts.map((part) => part['text'] ?? part['toolId']), [
          'A',
          'Check the command',
          'end-only',
          notice.content,
          'B',
        ]);
        expect(parts.every((part) => part['turnId'] == user.id), isTrue);
      },
    );

    test('中间 assistant 行带 toolCallsJson，最终行聚合 toolCallsJson / thinkingJson', () async {
      await writer.recordThinking(const ThinkingAction('第一段思考'));
      writer.recordToolStart(const ToolStartAction(
        id: 'c1',
        toolName: 'command',
        input: {'command': 'echo hi'},
      ));
      await writer.recordToolEnd(const ToolEndAction(
        id: 'c1',
        toolName: 'command',
        result: 'hi',
        isError: false,
      ));
      await writer.recordThinking(const ThinkingAction('第二段思考'));
      writer.recordUsage(const UsageAction(
        inputTokens: 30,
        outputTokens: 9,
        cachedInputTokens: 0,
        reasoningOutputTokens: 0,
        totalTokens: 39,
        modelContextWindow: null,
        missingFields: [],
      ));
      await writer.writeFinal('最终回答');

      final recorded = await allRows(single.id);
      obs('落库行=${recorded.map((m) => '${m.role}/vis=${m.visibility}/'
          'content="${m.content}"/tc=${m.toolCallsJson}/'
          'th=${m.thinkingJson}/tok=${m.tokenCount}/${m.outputTokenCount}').join(' | ')}');
      expect(recorded, hasLength(2));
      final intermediate = recorded[0];
      expect(intermediate.role, 'assistant');
      expect(intermediate.visibility, Message.visibilityPublic);
      expect(intermediate.author, isNull);
      expect(intermediate.toolCallsJson, isNotNull);
      expect(intermediate.thinkingJson, contains('第一段思考'));
      expect((jsonDecode(intermediate.toolCallsJson!) as List).single['toolName'],
          'command');

      final finalRow = recorded[1];
      expect(finalRow.content, '最终回答');
      expect(finalRow.visibility, Message.visibilityPublic);
      expect(finalRow.toolCallsJson, isNotNull,
          reason: '单聊最终行聚合整轮工具调用（与内置一致）');
      expect((jsonDecode(finalRow.toolCallsJson!) as List).single['id'], 'c1');
      expect(finalRow.thinkingJson, contains('第二段思考'),
          reason: '最终行带最后一轮的思考');
      expect(finalRow.thinkingJson, isNot(contains('第一段思考')),
          reason: '第一段思考已落在中间行（与内置的分轮口径一致）');
      expect(finalRow.tokenCount, 30);
      expect(finalRow.outputTokenCount, 9);
    });

    test('没有工具调用时：最终行不带空 toolCallsJson / thinkingJson 键', () async {
      await writer.writeFinal('只有正文');
      final recorded = await allRows(single.id);
      obs('无工具最终行=${recorded.single.toRow()}');
      expect(recorded.single.toolCallsJson, isNull);
      expect(recorded.single.thinkingJson, isNull);
    });
  });
}
