import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:alias_agent/services/database_service.dart';
import 'package:alias_agent/services/group_activity_repository.dart';
import 'package:alias_agent/services/group_task_store.dart';
import 'package:alias_agent/services/message_repository.dart';
import 'package:alias_agent/services/send_receipt.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:sqflite_common/sqflite.dart';

import 'helpers/group_core_harness.dart';

void main() {
  test(
    'group.task.get pages public evidence by request and preserves the receipt across retry',
    () async {
      final h = await GroupCoreHarness.start();
      addTearDown(h.stop);
      final group = (await h.createGroup())['result']['group']['id'] as String;
      final otherGroup =
          (await h.createGroup())['result']['group']['id'] as String;
      final member =
          (await h.addMember(group, 'reader'))['result']['member']['id']
              as String;
      const key = 'same-id';
      Future<Map<String, dynamic>> query(
        String group, {
        int cursor = 0,
        int pageSize = 50,
      }) async {
        final reply = await h.ws.request('group.task.get', {
          'groupId': group,
          'clientSendId': key,
          'cursor': cursor,
          'pageSize': pageSize,
        });
        expect(reply['error'], isNull);
        return reply['result'] as Map<String, dynamic>;
      }

      final receipt = SendReceipt(group, key, 'group', ['fixture']);
      await receipt.acceptWithoutMessage();
      await SendReceipt(otherGroup, key, 'group', [
        'fixture B',
      ]).acceptWithoutMessage();
      final store = GroupTaskStore(group, key);
      final messages = MessageRepository();
      // The process can stop after publishing a reply and before step settlement.
      await runZoned(
        () => messages.insert(
          sessionId: otherGroup,
          role: 'assistant',
          author: 'other',
          content: 'committed before interruption',
        ),
        zoneValues: {GroupTaskStore.zoneKey: GroupTaskStore(otherGroup, key)},
      );
      final public = await messages.insert(
        sessionId: group,
        role: 'assistant',
        author: member,
        content: '交付内容',
      );
      final private = await messages.insert(
        sessionId: group,
        role: 'assistant',
        author: member,
        content: 'PRIVATE_BODY',
        visibility: 'private-to-author',
      );
      await store.route({
        'ownerMemberId': 'owner',
        'selectedMemberIds': [member],
        'triggerSeq': 1,
      });
      await store.step({
        'memberId': member,
        'stepId': 's',
        'attemptId': 'one',
        'status': 'failed',
        'error': 'retry',
        'publicSeq': private.seq,
        'finalText': 'PRIVATE_BODY',
      });
      await receipt.finish('failed', {'status': 'failed'});
      await store.setStatus('failed', stopReason: 'failed');
      expect((await query(group))['status'], 'failed');

      await store.setStatus('running');
      final activities = GroupActivityRepository();
      for (final name in ['group_route', 'read_file']) {
        for (final start in [true, false]) {
          await activities.record(
            groupId: group,
            memberId: member,
            runId: 'run',
            callId: name,
            toolName: name,
            isStart: start,
            status: start ? 'executing' : 'done',
            task: store,
          );
        }
      }
      await store.step({
        'memberId': member,
        'stepId': 's',
        'attemptId': 'two',
        'status': 'replied',
        'publicSeq': public.seq,
      });
      await store.setStatus('completed', stopReason: 'all_passed');
      await h.restart();
      var cursor = 0;
      final seen = <int>{};
      final replies = <dynamic>[],
          steps = <dynamic>[],
          routes = <dynamic>[],
          tools = <dynamic>[];
      while (true) {
        final page = await query(group, cursor: cursor, pageSize: 1);
        expect(page['status'], 'completed');
        expect(page['receipt']['status'], 'failed');
        expect(jsonEncode(page), isNot(contains('PRIVATE_BODY')));
        replies.addAll(page['publicMessages'] as List);
        steps.addAll(page['steps'] as List);
        routes.addAll(page['routingDecisions'] as List);
        tools.addAll(page['toolSummaries'] as List);
        if (page['nextCursor'] == null) break;
        cursor = page['nextCursor'] as int;
        expect(seen.add(cursor), isTrue);
      }
      stdout.writeln(
        'task pages=${seen.length + 1} steps=$steps routes=$routes tools=$tools public=$replies',
      );
      expect(replies.single['content'], '交付内容');
      expect(steps.map((s) => s['attemptId']), ['one', 'two']);
      expect(routes.single['selectedMemberIds'], [member]);
      expect(tools.single['toolName'], 'read_file');
      expect(tools.single['status'], 'done');
      final other = await query(otherGroup);
      expect(other['status'], 'interrupted');
      expect(other['steps'], isEmpty);
      expect(
        other['publicMessages'].single['content'],
        'committed before interruption',
      );
      await h.ws.request('group.delete', {'groupId': group});
      expect((await query(group))['status'], 'unknown');
      final db = await DatabaseService.database;
      expect(
        await db.query(
          'group_task_evidence',
          where: 'group_id = ?',
          whereArgs: [group],
        ),
        isEmpty,
      );
    },
  );

  test(
    'upgrading a real v20-shaped receipt does not invent per-request evidence',
    () async {
      final h = await GroupCoreHarness.start();
      addTearDown(h.stop);
      final group = (await h.createGroup())['result']['group']['id'] as String;
      final db = await DatabaseService.database;
      await db.execute('DROP TRIGGER accept_group_task');
      await db.execute('DROP TABLE group_task_evidence');
      await db.execute('DROP TABLE group_tasks');
      final old = SendReceipt(group, 'v20', 'group', []);
      await old.acceptWithoutMessage();
      await old.finish('completed', {
        'status': 'completed',
        'stopReason': 'no_members',
      });
      await db.setVersion(20);
      await h.restart();
      final result = (await h.ws.request('group.task.get', {
        'groupId': group,
        'clientSendId': 'v20',
      }))['result'];
      stdout.writeln('v20 legacy result=$result');
      expect(result['status'], 'indeterminate');
      expect(result['receipt']['status'], 'completed');
      expect(result['evidenceCompleteness'], 'limited');
      expect(result['stopReason'], 'no_members');
      expect(result['steps'], isEmpty);
      final unknown = (await h.ws.request('group.task.get', {
        'groupId': group,
        'clientSendId': 'not-sent',
      }))['result'];
      expect(unknown['status'], 'unknown');
      expect(unknown['receipt']['status'], 'unknown');
      for (final params in [
        {'pageSize': 101},
        {'cursor': -1},
      ]) {
        final invalid = await h.ws.request('group.task.get', {
          'groupId': group,
          'clientSendId': 'v20',
          ...params,
        });
        expect(invalid['error']['code'], -32602);
      }
    },
  );
}
