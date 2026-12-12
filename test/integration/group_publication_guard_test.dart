import 'dart:async';

import 'package:alias_agent/services/database_service.dart';
import 'package:alias_agent/services/group_task_store.dart';
import 'package:alias_agent/services/message_repository.dart';
import 'package:alias_agent/services/send_receipt.dart';
import 'package:flutter_test/flutter_test.dart';

import 'group_harness.dart';

void main() {
  test('public group delivery validates inside its transaction and ACK follows durable task evidence', () async {
    final harness = await GroupHarness.create();
    addTearDown(harness.dispose);
    final groupId = harness.group.id;
    final member = await harness.addMember('合成提交测试成员');
    final db = await DatabaseService.database;
    final task = GroupTaskStore(groupId, 'synthetic-publication');
    await SendReceipt(groupId, task.clientSendId, 'group', const []).acceptWithoutMessage();
    await task.setStatus('running');
    final repo = MessageRepository();
    final acknowledgments = <int?>[];
    var grant = false;
    var currentMember = false;
    var validationCalls = 0;
    final guard = GroupPublicationGuard(
      groupId: groupId,
      memberId: member.id,
      prepare: () async => grant,
      validate: (txn) async {
        validationCalls++;
        return currentMember;
      },
      acknowledge: (seq) async {
        acknowledgments.add(seq);
        if (seq != null) {
          final link = await db.query('group_task_evidence',
              where: 'group_id = ? AND client_send_id = ? AND kind = ? AND ref = ?',
              whereArgs: [groupId, task.clientSendId, 'publicMessages', '$seq']);
          expect(link, hasLength(1));
          expect((await repo.queryBySession(groupId)).single.seq, seq);
        }
      },
    );

    Future<void> insert() => runZoned(
      () async {
        await repo.insert(sessionId: groupId, role: 'assistant', content: '实际提交', author: member.id);
      },
      zoneValues: {
        GroupPublicationGuard.zoneKey: guard,
        GroupTaskStore.zoneKey: task,
      },
    );
    await expectLater(insert(), throwsStateError);
    expect(validationCalls, 0);
    expect(acknowledgments, isEmpty);
    grant = true;
    await expectLater(insert(), throwsStateError);
    expect(acknowledgments, [null]);
    expect(await repo.queryBySession(groupId), isEmpty);
    expect(await db.query('group_task_evidence'), isEmpty);
    currentMember = true;
    await insert();
    expect(validationCalls, 2);
    expect(acknowledgments, [null, isA<int>()]);
  });
}
