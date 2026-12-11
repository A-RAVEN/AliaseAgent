import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:alias_agent/services/database_service.dart';
import 'package:alias_agent/services/message_repository.dart';
import 'package:alias_agent/services/send_receipt.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:sqflite_common/sqflite.dart';

import 'helpers/group_core_harness.dart';

Future<void> waitUntil(FutureOr<bool> Function() condition) async {
  final deadline = DateTime.now().add(const Duration(seconds: 5));
  while (!await condition()) {
    if (DateTime.now().isAfter(deadline)) {
      fail('Timed out waiting for the send state');
    }
    await Future<void>.delayed(const Duration(milliseconds: 5));
  }
}

Future<Map<String, dynamic>> receipt(
  WsRpcClient ws,
  String sessionId,
  String clientSendId,
) async {
  final response = await ws.request('send.status', {
    'sessionId': sessionId,
    'clientSendId': clientSendId,
  });
  expect(response['error'], isNull);
  return response['result'] as Map<String, dynamic>;
}

Future<String> createSingle(WsRpcClient ws) async {
  final response = await ws.request('session.create', {'agentType': 'general'});
  expect(response['error'], isNull);
  return response['result']['session']['id'] as String;
}

void main() {
  test('capacity rejection returns the failed receipt and keeps one user row', () async {
    final h = await GroupCoreHarness.start();
    addTearDown(h.stop);
    final sessionId = await createSingle(h.ws);
    const id = 'capacity-rejected';
    final text = 'required current input ${'X' * 400000}';
    final payload = {
      'sessionId': sessionId,
      'text': text,
      'clientSendId': id,
    };
    final response = await h.ws.request('agent.send', payload);
    expect(response['error'], isNull);
    final result = response['result'] as Map<String, dynamic>;
    expect(result['status'], 'failed');
    expect(result['error'], contains('上下文容量不足'));
    expect(result['error'], contains('输出预留 4096'));
    final status = await receipt(h.ws, sessionId, id);
    expect(status, result['receipt']);
    expect(status['status'], 'failed');
    expect(status['result']['error'], result['error']);

    final retried = await h.ws.request('agent.send', payload);
    expect(retried['result'], result);
    expect(h.sidecar.sendRequests, isEmpty);
    final rows = await MessageRepository().queryBySession(sessionId);
    final storedUser = rows.where((row) => row.role == 'user').single;
    expect(storedUser.seq, status['userSeq']);
    expect(storedUser.content, text);
  });

  test(
    'single send survives a lost reply and concurrent retries with an image',
    () async {
      final h = await GroupCoreHarness.start();
      addTearDown(h.stop);
      final sessionId = await createSingle(h.ws);
      final attachmentsDir = await Directory(
        '${h.root.path}/attachments',
      ).create(recursive: true);
      final image = await File('${attachmentsDir.path}/image.png').writeAsBytes(
        base64Decode(
          'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJ'
          'AAAADUlEQVQIHWP4z8DwHwAFgAI/ScLttAAAAABJRU5ErkJggg==',
        ),
      );
      final id = 'single-1';
      final payload = {
        'sessionId': sessionId,
        'text': 'same text',
        'attachments': [image.path],
        'clientSendId': id,
      };
      expect((await receipt(h.ws, sessionId, id))['status'], 'unknown');
      h.sidecar
        ..gateNextSend()
        ..queueChunk('first reply')
        ..queueDone();
      final lost = await WebSocket.connect(h.core.websocketUrl.toString());
      lost.add(
        jsonEncode({
          'jsonrpc': '2.0',
          'method': 'agent.send',
          'params': payload,
          'id': 1,
        }),
      );
      try {
        await waitUntil(() => h.sidecar.awaitingGateCount == 1);
        final accepted = await receipt(h.ws, sessionId, id);
        expect(accepted['status'], 'accepted');
        expect(accepted['userSeq'], isA<int>());
        await lost.close();

        final retry = h.ws.request('agent.send', payload);
        final peer = await WsRpcClient.connect(h.core.websocketUrl);
        addTearDown(peer.close);
        final secondRetry = peer.request('agent.send', payload);
        final conflict = await peer.request('agent.send', {
          ...payload,
          'attachments': <String>[],
        });
        expect(conflict['error']['code'], -32602);
        expect(h.sidecar.sendHandles, hasLength(1));

        final history = await MessageRepository().queryBySession(sessionId);
        expect(history.single.seq, accepted['userSeq']);
        expect(history.single.attachments, [image.path]);
        h.sidecar.releaseGate();
        final replies = await Future.wait([retry, secondRetry]);
        for (final response in replies) {
          expect(response['result']['finalText'], 'first reply');
          expect(response['result']['receipt']['status'], 'completed');
        }
      } finally {
        h.sidecar.releaseGate();
        await lost.close();
      }

      h.sidecar
        ..queueChunk('second reply')
        ..queueDone();
      final next = await h.ws.request('agent.send', {
        ...payload,
        'clientSendId': 'single-2',
      });
      expect(next['result']['finalText'], 'second reply');
      expect(h.sidecar.sendHandles, hasLength(2));
      final history = await MessageRepository().queryBySession(sessionId);
      expect(history.where((message) => message.role == 'user'), hasLength(2));
      final otherSession = await createSingle(h.ws);
      expect((await receipt(h.ws, otherSession, id))['status'], 'unknown');

      final deleted = await h.ws.request('session.delete', {
        'sessionId': sessionId,
      });
      expect(deleted['result']['deleted'], true);
      expect((await receipt(h.ws, sessionId, id))['status'], 'unknown');
    },
  );

  test(
    'group directed-only send returns started and deduplicates without a seq',
    () async {
      final h = await GroupCoreHarness.start();
      addTearDown(h.stop);
      final created = await h.createGroup();
      final groupId = created['result']['group']['id'] as String;
      final added = await h.addMember(groupId, 'Worker');
      final speaker = added['result']['member']['id'] as String;
      await MessageRepository().insert(
        sessionId: groupId,
        role: 'user',
        content: 'existing user message',
      );
      final payload = {
        'groupId': groupId,
        'speaker': speaker,
        'clientSendId': 'directed',
      };
      h.sidecar
        ..gateNextSend()
        ..queueChunk('group response')
        ..queueDone();
      try {
        final responses = await Future.wait([
          h.ws.request('group.send', payload),
          h.ws.request('group.send', {...payload, 'text': ' '}),
        ]);
        for (final response in responses) {
          expect(response['result']['status'], 'started');
          expect(response['result']['triggerSeq'], isNull);
          expect(response['result']['receipt']['status'], 'accepted');
        }
        await waitUntil(() => h.sidecar.awaitingGateCount == 1);
        final accepted = await receipt(h.ws, groupId, 'directed');
        expect(accepted['status'], 'accepted');
        expect(accepted.containsKey('userSeq'), false);
        final conflict = await h.ws.request('group.send', {
          ...payload,
          'speaker': 'a different member',
        });
        expect(conflict['error']['code'], -32602);
      } finally {
        h.sidecar.releaseGate();
      }
      await waitUntil(
        () async =>
            (await receipt(h.ws, groupId, 'directed'))['status'] == 'completed',
      );
      final replay = await h.ws.request('group.send', payload);
      expect(replay['result']['status'], 'started');
      expect(replay['result']['receipt']['status'], 'completed');
      expect(h.sidecar.sendHandles, hasLength(1));
      final history = await MessageRepository().queryBySession(groupId);
      expect(history.where((message) => message.role == 'user'), hasLength(1));
    },
  );

  test(
    'group text receipt and user sequence survive a lost acknowledgement',
    () async {
      final h = await GroupCoreHarness.start();
      addTearDown(h.stop);
      final created = await h.createGroup();
      final groupId = created['result']['group']['id'] as String;
      final added = await h.addMember(groupId, 'Worker');
      final payload = {
        'groupId': groupId,
        'speaker': added['result']['member']['id'],
        'text': 'group trigger',
        'clientSendId': 'group-1',
      };
      h.sidecar
        ..gateNextSend()
        ..queueChunk('group response')
        ..queueDone();
      final lost = await WebSocket.connect(h.core.websocketUrl.toString());
      lost.add(
        jsonEncode({
          'jsonrpc': '2.0',
          'method': 'group.send',
          'params': payload,
          'id': 1,
        }),
      );
      try {
        await waitUntil(() => h.sidecar.awaitingGateCount == 1);
        await lost.close();
        final retry = await h.ws.request('group.send', payload);
        final state = await receipt(h.ws, groupId, 'group-1');
        expect(retry['result']['triggerSeq'], state['userSeq']);
        expect(state['status'], 'accepted');
        final stored = await MessageRepository().queryBySession(groupId);
        expect(stored.single.seq, state['userSeq']);
        expect(stored.single.content, payload['text']);
        expect(h.sidecar.sendHandles, hasLength(1));
      } finally {
        h.sidecar.releaseGate();
        await lost.close();
      }
      await h.core.groups.waitForChain(groupId);
      expect((await receipt(h.ws, groupId, 'group-1'))['status'], 'completed');
      final deleted = await h.ws.request('group.delete', {'groupId': groupId});
      expect(deleted['result']['deleted'], true);
      expect((await receipt(h.ws, groupId, 'group-1'))['status'], 'unknown');
    },
  );

  test('被后续触发取代的任务可结束等待，不冒领下一轮证据', () async {
    final h = await GroupCoreHarness.start();
    addTearDown(h.stop);
    final created = await h.createGroup(reactionsEnabled: true, maxRounds: 1);
    final group = created['result']['group']['id'] as String;
    final member = (await h.addMember(group, '执行员'))['result']['member']['id'];
    Future<Map> send(String key, {bool directed = false}) =>
        h.ws.request('group.send', {'groupId': group, 'text': key,
          if (directed) 'speaker': member, 'clientSendId': key});
    Future<Map> task(String key) async => (await h.ws.request('group.task.get',
        {'groupId': group, 'clientSendId': key}))['result'] as Map;
    h.sidecar
      ..gateNextSend()
      ..queueGroupReact(pass: false, message: '先前在途工作完成')
      ..queueDone()
      ..queueGroupReact(pass: false, message: 'B 的交付')
      ..queueDone();
    await send('先前', directed: true);
    try {
      await waitUntil(() => h.sidecar.awaitingGateCount == 1);
      await send('A');
      await send('B');
    } finally {
      h.sidecar.releaseGate();
    }
    await h.core.groups.waitForChain(group);
    await h.restart();
    final a = await task('A'), b = await task('B'), first = await task('先前');
    // ignore: avoid_print
    print('[OBS] 取代及晚到证据: A=$a B=$b first=$first');
    expect(a['status'], 'superseded');
    for (final field in ['steps', 'routingDecisions', 'publicMessages', 'toolSummaries']) {
      expect(a[field], isEmpty);
    }
    expect(b['status'], 'completed');
    expect(b['publicMessages'].single['content'], 'B 的交付');
    expect(first['publicMessages'].single['content'], '先前在途工作完成');
  });

  test('并行 A 的晚到工具和回复仍归 A，B 的失败仅归 B', () async {
    final h = await GroupCoreHarness.start();
    addTearDown(h.stop);
    final group = (await h.createGroup(reactionsEnabled: true, parallelEnabled: true,
        maxRounds: 1))['result']['group']['id'] as String;
    final a = (await h.addMember(group, '甲'))['result']['member']['id'];
    final b = (await h.addMember(group, '乙'))['result']['member']['id'];
    final handleA = '$group::$a', handleB = '$group::$b';
    final fake = h.sidecar;
    fake
      ..gateNextSendFor(handleA)
      ..queueToolCallFor(handleA, jsonEncode({'type': 'tool_use', 'id': 'late-read',
        'name': 'read_file', 'input': {'path': 'late.txt'}}))
      ..queueDoneFor(handleA, stopReason: 'tool_use')
      ..queueGroupReactFor(handleA, pass: false, message: 'A 的晚到交付')
      ..queueDoneFor(handleA)
      ..queueDoneFor(handleB, code: 500, error: 'B member error');
    Future<Map> send(String id) => h.ws.request('group.send',
        {'groupId': group, 'text': id, 'clientSendId': id});
    Future<Map> task(String id) async => (await h.ws.request('group.task.get',
        {'groupId': group, 'clientSendId': id}))['result'] as Map;
    await send('A');
    try {
      await waitUntil(() => fake.awaitingGateCountFor(handleA) == 1);
      await send('B');
      await waitUntil(() async => ((await task('B'))['steps'] as List).isNotEmpty);
    } finally {
      fake.releaseGateFor(handleA);
    }
    await h.core.groups.waitForChain(group);
    await h.restart();
    final resultA = await task('A'), resultB = await task('B');
    // ignore: avoid_print
    print('[OBS] A/B 因果归属 $resultA $resultB');
    expect(resultA['status'], 'completed');
    expect(resultB['status'], 'failed');
    expect(resultA['publicMessages'].single['content'], 'A 的晚到交付');
    expect(resultA['toolSummaries'].where((t) => t['toolName'] == 'read_file'), hasLength(1));
    expect(resultB['toolSummaries'].where((t) => t['toolName'] == 'read_file'), isEmpty);
    expect(resultA['steps'].single['memberId'], a);
    expect(resultB['steps'].single['memberId'], b);
  });

  test(
    'v18 upgrade preserves history and rejects a second message atomically',
    () async {
      final h = await GroupCoreHarness.start();
      addTearDown(h.stop);
      final sessionId = await createSingle(h.ws);
      final repository = MessageRepository();
      final original = await repository.insert(
        sessionId: sessionId,
        role: 'user',
        content: 'old history',
      );
      final db = await DatabaseService.database;
      await db.execute('DROP TABLE send_receipts');
      await db.setVersion(18);
      await h.restart();
      expect(await (await DatabaseService.database).getVersion(), 21);
      expect(
        (await repository.queryBySession(sessionId)).single.id,
        original.id,
      );
      final key = SendReceipt(sessionId, 'duplicate', 'agent', ['new text']);
      Future<dynamic> insert() => repository.insert(
        sessionId: sessionId,
        role: 'user',
        content: 'new text',
        receipt: key,
      );
      final first = await insert();
      await expectLater(insert(), throwsA(isA<Exception>()));
      expect(await repository.queryBySession(sessionId), hasLength(2));
      expect(
        (await receipt(h.ws, sessionId, 'duplicate'))['userSeq'],
        first.seq,
      );
    },
  );

  test(
    'reopen marks a committed receipt without an outcome interrupted',
    () async {
      final h = await GroupCoreHarness.start();
      addTearDown(h.stop);
      final sessionId = await createSingle(h.ws);
      const id = 'committed-before-exit';
      final message = await MessageRepository().insert(
        sessionId: sessionId,
        role: 'user',
        content: 'accepted before process exit',
        receipt: SendReceipt(sessionId, id, 'agent', [
          'accepted before process exit',
          <String>[],
        ]),
      );
      // Recreate the durable state left by loss of the process after acceptance,
      // with no final status and no in-memory turn to drain during fixture shutdown.
      await h.restart();
      final state = await receipt(h.ws, sessionId, id);
      expect(state['status'], 'interrupted');
      expect(state['userSeq'], message.seq);
      final response = await h.ws.request('agent.send', {
        'sessionId': sessionId,
        'clientSendId': id,
        'text': message.content,
      });
      expect(response['result']['receipt'], state);
      expect(h.sidecar.sendHandles, isEmpty);
      expect(await MessageRepository().queryBySession(sessionId), hasLength(1));
    },
  );
}
