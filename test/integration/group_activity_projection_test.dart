import 'dart:convert';

import 'package:alias_agent/models/group_member.dart';
import 'package:alias_agent/services/external/codex_event_translator.dart';
import 'package:alias_agent/services/external/external_history_writer.dart';
import 'package:alias_agent/services/group_activity_repository.dart';
import 'package:flutter_test/flutter_test.dart';

import 'helpers/group_core_harness.dart';

void main() {
  test(
    'The group projection keeps first position and scopes reused call IDs',
    () async {
      final harness = await GroupCoreHarness.start();
      addTearDown(harness.stop);
      final group = await harness.createGroup();
      final groupId = group['result']['group']['id'] as String;

      Future<String> addMember(String name) async {
        final response = await harness.addMember(groupId, name);
        return response['result']['member']['id'] as String;
      }

      final a = await addMember('甲');
      final b = await addMember('乙');
      final repo = GroupActivityRepository();

      Future<Map<String, Object?>?> record(
        String memberId,
        String callId,
        String status, {
        String runId = 'run',
        String toolName = 'command',
      }) => repo
          .record(
            groupId: groupId,
            memberId: memberId,
            runId: runId,
            callId: callId,
            toolName: toolName,
            isStart: status == 'executing',
            status: status,
          )
          .then((update) => update.summary);

      final prompt = await harness.core.messageRepo.insert(
        sessionId: groupId,
        role: 'user',
        content: 'prompt',
      );
      final first = (await record(a, 'private-local-id', 'executing'))!;
      final second = (await record(b, 'private-local-id', 'executing'))!;
      expect(first['id'], isNot(second['id']));
      expect(first['callId'], isNot('private-local-id'));
      expect(first['afterSeq'], prompt.seq);
      expect(second['afterSeq'], prompt.seq);

      final speech = await harness.core.messageRepo.insert(
        sessionId: groupId,
        role: 'assistant',
        content: 'speech',
        author: a,
      );
      final secondEnd = await record(b, 'private-local-id', 'error');
      expect(secondEnd, {...second, 'status': 'error'});
      expect(await record(b, 'private-local-id', 'done'), isNull);
      expect(await record(a, 'private-local-id', 'executing'), isNull);
      final third = (await record(b, 'next', 'executing'))!;
      expect(third['afterSeq'], speech.seq);
      expect(await record(a, 'private-local-id', 'done'), {
        ...first,
        'status': 'done',
      });

      expect(await record(a, 'result-only', 'done'), isNull);
      expect(await record(a, 'result-only', 'executing'), isNull);
      expect(
        await record(a, 'control', 'executing', toolName: 'group_route'),
        isNull,
      );
      expect(
        await record(a, 'control', 'done', toolName: 'group_route'),
        isNull,
      );
      final routeError = (await record(
        a,
        'failed-control',
        'error',
        toolName: 'group_route',
      ))!;
      expect(routeError['status'], 'error');
      final interrupted = (await record(
        a,
        'private-local-id',
        'executing',
        runId: 'new-run',
      ))!;
      expect(interrupted['id'], isNot(first['id']));

      final reloaded = GroupActivityRepository();
      expect(
        (await repo.page(
          groupId,
        )).firstWhere((row) => row['id'] == third['id'])['status'],
        'executing',
      );
      expect(
        (await reloaded.page(
          groupId,
        )).firstWhere((row) => row['id'] == third['id'])['status'],
        'unknown',
      );
      expect(
        (await repo.page(groupId, upper: speech.seq)).map((row) => row['id']),
        [first['id'], second['id']],
      );
      expect(
        (await repo.page(groupId, lower: speech.seq)).first['id'],
        third['id'],
      );
      expect(await repo.finish(groupId, b, 'run'), [
        {...third, 'status': 'unknown'},
      ]);
      // The open invocation has no terminal write. Recreate the core on
      // the same SQLite file and read the projection through the RPC.
      await harness.restart();
      final result = await harness.ws.request('message.query', {
        'sessionId': groupId,
        'pageSize': 1,
      });
      final page = result['result'] as Map;
      expect(page['prevCursor'], speech.seq);
      final latest = (page['groupActivities'] as List).cast<Map>();
      expect(latest.singleWhere((row) => row['id'] == interrupted['id']), {
        ...interrupted,
        'status': 'unknown',
      });
      final previous = await harness.ws.request('message.query', {
        'sessionId': groupId,
        'pageSize': 1,
        'before': page['prevCursor'],
      });
      final earlier = (previous['result']['groupActivities'] as List)
          .cast<Map>();
      expect(earlier, [
        {...first, 'status': 'done'},
        {...second, 'status': 'error'},
      ]);
    },
  );

  test(
    'Private tool payload stays in the author history and out of other requests',
    () async {
      final harness = await GroupCoreHarness.start();
      addTearDown(harness.stop);
      final group = await harness.createGroup(reactionsEnabled: true);
      final groupId = group['result']['group']['id'] as String;

      Future<String> addMember(String name) async {
        final response = await harness.addMember(groupId, name);
        return response['result']['member']['id'] as String;
      }

      final a = await addMember('甲');
      final b = await addMember('乙');
      const markers = [
        'PRIVATE_COMMAND',
        'PRIVATE_PATH',
        'PRIVATE_OUTPUT',
        'PRIVATE_THINKING',
        'PRIVATE_ERROR',
        'PRIVATE_CALL_ID',
      ];
      harness.sidecar.queueThinking(
        jsonEncode({
          'type': 'thinking',
          'index': 0,
          'thinking': markers[3],
          'signature': 'test-signature',
        }),
      );
      harness.sidecar.queueToolCall(
        jsonEncode({
          'type': 'tool_use',
          'id': markers[5],
          'name': 'run_command',
          'input': {'command': markers[0], 'cwd': markers[1]},
        }),
      );
      harness.sidecar.stubRunCommand(
        jsonEncode({
          'ok': false,
          'output': markers[2],
          'content': markers[2],
          'error': markers[4],
        }),
      );
      harness.sidecar.queueDone(inputTokens: 3, outputTokens: 2);

      void react(String id, {String? speech}) {
        harness.sidecar.queueToolCall(
          jsonEncode({
            'type': 'tool_use',
            'id': id,
            'name': 'group_react',
            'input': {'pass': speech == null, 'message': speech ?? ''},
          }),
        );
        harness.sidecar.queueDone(inputTokens: 3, outputTokens: 2);
      }

      harness.sidecar.queueToolCall(
        jsonEncode({
          'type': 'tool_use',
          'id': 'successful-private-tool',
          'name': 'read_file',
          'input': {'path': markers[1]},
        }),
      );
      harness.sidecar.stubReadFile(
        jsonEncode({
          'ok': true,
          'content': markers[2],
          'total_lines': 1,
          'start_line': 1,
          'end_line': 1,
        }),
      );
      harness.sidecar.queueDone(inputTokens: 3, outputTokens: 2);
      react('speak', speech: 'public speech');
      react('pass');
      react('pass-again');

      final sent = await harness.ws.request('group.send', {
        'groupId': groupId,
        'speaker': a,
        'text': 'public prompt',
      });
      final trigger = sent['result']['triggerSeq'];
      final chain = await harness.waitForChain(groupId);
      expect(chain['status'], 'completed');
      expect(chain['rounds'], 1);

      Future<Map> page() async {
        final response = await harness.ws.request('message.query', {
          'sessionId': groupId,
          'pageSize': 50,
        });
        return response['result'] as Map;
      }

      final contents = await page();
      final activities = (contents['groupActivities'] as List).cast<Map>();
      expect(activities.map((activity) => activity['status']), [
        'error',
        'done',
      ]);
      final activity = activities.first;
      expect(activity['afterSeq'], trigger);
      expect(activity['status'], 'error');
      expect(activity['memberId'], a);
      final messages = (contents['messages'] as List).cast<Map>();
      final public = messages
          .where((row) => row['visibility'] == 'public')
          .toList();
      expect(public.map((row) => row['content']), [
        'public prompt',
        'public speech',
      ]);
      final bStep = (chain['steps'] as List).cast<Map>().singleWhere(
        (step) => step['memberId'] == b,
      );
      expect(bStep['triggerSeq'], public.last['seq']);
      final rowsForA = messages.where((row) => row['author'] == a);
      final requestsForB = harness.sidecar.sendRequests.where(
        (request) => request.handle == GroupMember.memberHandle(groupId, b),
      );
      expect(requestsForB, isNotEmpty);
      for (final marker in markers) {
        expect(activities.toString(), isNot(contains(marker)));
        expect(public.toString(), isNot(contains(marker)));
        for (final request in requestsForB) {
          expect(request.messagesJson, isNot(contains(marker)));
        }
      }
      final bRequest = requestsForB.last.messagesJson;
      expect(bRequest, contains('public speech'));
      final privateTools = rowsForA
          .where((row) => row['toolCalls'] != null)
          .expand((row) => (row['toolCalls'] as List).cast<Map>())
          .toList();
      final privateTool = privateTools.first;
      expect(privateTools.last.toString(), contains(markers[2]));
      expect(privateTool['id'], markers[5]);
      expect(privateTool['runId'], activity['runId']);
      expect(privateTool.toString(), contains(markers[0]));
      expect(privateTool.toString(), contains(markers[1]));
      expect(privateTool.toString(), contains(markers[4]));
      expect(rowsForA.toString(), contains(markers[3]));

      await harness.restart();
      expect((await page())['groupActivities'], activities);
    },
  );

  test(
    'Explicit cancellation settles the original call after streaming stops',
    () async {
      final harness = await GroupCoreHarness.start();
      addTearDown(harness.stop);
      final group = await harness.createGroup();
      final groupId = group['result']['group']['id'] as String;
      final member = await harness.addMember(groupId, '甲');
      final memberId = member['result']['member']['id'] as String;

      harness.sidecar.stubToolDelay(
        'run_command',
        const Duration(milliseconds: 900),
      );
      harness.sidecar.queueToolCall(
        jsonEncode({
          'type': 'tool_use',
          'id': 'pending',
          'name': 'run_command',
          'input': {'command': 'fixture command'},
        }),
      );
      harness.sidecar.queueDone(inputTokens: 3, outputTokens: 2);
      final sent = await harness.ws.request('group.send', {
        'groupId': groupId,
        'speaker': memberId,
        'text': 'start',
      });

      Future<List> activity() async {
        final page = await harness.ws.request('message.query', {
          'sessionId': groupId,
          'pageSize': 50,
        });
        return page['result']['groupActivities'] as List;
      }

      final deadline = DateTime.now().add(const Duration(seconds: 3));
      while (harness.sidecar.lastRunCommandRequest == null) {
        expect(
          DateTime.now().isBefore(deadline),
          isTrue,
          reason: 'The command should be in flight before cancellation',
        );
        await Future<void>.delayed(const Duration(milliseconds: 5));
      }
      final start = (await activity()).single as Map;
      expect(start['status'], 'executing');
      expect(start['afterSeq'], sent['result']['triggerSeq']);
      final reconnected = await WsRpcClient.connect(harness.core.websocketUrl);
      addTearDown(reconnected.close);
      await harness.ws.request('agent.cancel', {'sessionId': groupId});
      expect((await harness.waitForChain(groupId))['status'], 'cancelled');
      expect(await activity(), [
        {...start, 'status': 'cancelled'},
      ]);
      final terminalEvents = reconnected.events
          .where((event) => event['type'] == 'group.activity')
          .map((event) => event['data']);
      expect(terminalEvents, [
        {...start, 'status': 'cancelled'},
      ]);
      await harness.restart();
      expect(await activity(), [
        {...start, 'status': 'cancelled'},
      ]);
    },
  );
  test(
    'Codex private detail anchors survive reverse completion around thinking',
    () async {
      final harness = await GroupCoreHarness.start();
      addTearDown(harness.stop);
      final group = await harness.createGroup();
      final groupId = group['result']['group']['id'] as String;
      final added = await harness.addMember(groupId, '甲');
      final memberId = added['result']['member']['id'] as String;
      final member = (await harness.core.groups.memberRepo.get(memberId))!;
      final callbacks = harness.core.callbacksForMember(member);
      callbacks.onStreamingChanged?.call(true);
      final writer = ExternalHistoryWriter(
        messageRepo: harness.core.messageRepo,
        sessionRepo: harness.core.sessionRepo,
        sessionId: groupId,
        memberId: memberId,
        groupActivityRunId: callbacks.groupActivityRunId?.call(),
      );
      final prompt = await harness.core.messageRepo.insert(
        sessionId: groupId,
        role: 'user',
        content: 'public prompt',
      );
      final translator = CodexEventTranslator();
      void start(String id) {
        final actions = translator.translate({
          'method': 'item/started',
          'params': {
            'item': {
              'id': id,
              'type': 'commandExecution',
              'command': 'fixture',
            },
          },
        });
        callbacks.emitTool(
          'tool.call',
          writer.recordToolStart(actions.single as ToolStartAction)!,
          null,
        );
      }

      Future<void> end(String id) async {
        final actions = translator.translate({
          'method': 'item/completed',
          'params': {
            'item': {
              'id': id,
              'type': 'commandExecution',
              'status': 'completed',
              'exitCode': 0,
            },
          },
        });
        callbacks.emitTool(
          'tool.result',
          (await writer.recordToolEnd(actions.single as ToolEndAction))!,
          null,
        );
      }

      start('first');
      await writer.recordThinking(const ThinkingAction('PRIVATE_MIDDLE'));
      start('second');
      await end('second');
      await end('first');
      await callbacks.onGroupActivityRunCompleted?.call(false);

      Future<Map> page() async {
        final response = await harness.ws.request('message.query', {
          'sessionId': groupId,
          'pageSize': 50,
        });
        return response['result'] as Map;
      }

      final contents = await page();
      final messages = (contents['messages'] as List).cast<Map>();
      final thinking = messages.singleWhere(
        (message) => message['thinking'] != null,
      );
      final calls = messages
          .where((message) => message['toolCalls'] != null)
          .expand((message) => (message['toolCalls'] as List).cast<Map>())
          .toList();
      expect(calls.map((call) => call['id']), ['second', 'first']);
      expect(calls.map((call) => call['startedAfterSeq']), [
        thinking['seq'],
        prompt.seq,
      ]);
      expect(
        calls.first['startOrder'],
        greaterThan(calls.last['startOrder'] as int),
      );
      final events = harness.ws.events
          .where((event) => event['type'] == 'tool.call')
          .map((event) => event['data'] as Map);
      expect(events.map((event) => event['startedAfterSeq']), [
        prompt.seq,
        thinking['seq'],
      ]);
      for (final summary in (contents['groupActivities'] as List).cast<Map>()) {
        expect(summary, isNot(contains('startedAfterSeq')));
        expect(summary['afterSeq'], prompt.seq);
      }
      await harness.restart();
      expect((await page())['messages'], messages);
    },
  );
}
