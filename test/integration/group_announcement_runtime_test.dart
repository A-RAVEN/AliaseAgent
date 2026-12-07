import 'dart:convert';
import 'dart:io';

import 'package:alias_agent/services/database_service.dart';
import 'package:flutter_test/flutter_test.dart';

import 'helpers/external_group_harness.dart';

void main() {
  late ExternalGroupHarness harness;
  late String groupId;
  setUp(() async {
    harness = await ExternalGroupHarness.start();
    groupId =
        ((await rpc(harness, 'group.create', {
                  'commonNotes': 'notice-A',
                  'reactionsEnabled': false,
                }))['group']
                as Map)['id']
            as String;
  });
  tearDown(() => harness.stop());

  Future<String> add(String name, String template, {String? notes}) async =>
      ((await rpc(harness, 'group.member.add', {
                'groupId': groupId,
                'name': name,
                'templateName': template,
                'privateNotes': ?notes,
              }))['member']
              as Map)['id']
          as String;

  Future<void> update(String text) async {
    final result = await rpc(harness, 'group.update', {
      'groupId': groupId,
      'commonNotes': text,
    });
    expect(
      (result['group'] as Map)['commonNotes'],
      text.isEmpty ? isNull : text,
    );
  }

  Future<void> send(String id) async {
    await rpc(harness, 'group.send', {
      'groupId': groupId,
      'text': 'respond',
      'speaker': id,
    });
    await harness.waitForChain(groupId);
  }

  test(
    'update during a gateway request takes effect on the tool continuation; snapshots and other groups retain their own sources',
    () async {
      final id = await add('A', 'builtin', notes: 'notice-A');
      final sidecar = harness.sidecar;
      sidecar
        ..gateNextSend()
        ..queueToolCall(
          jsonEncode({
            'type': 'tool_use',
            'id': 'clock',
            'name': 'get_current_time',
            'input': {},
          }),
        )
        ..queueDone(stopReason: 'tool_use')
        ..queueChunk('done')
        ..queueDone();
      final pending = send(id);
      final timer = Stopwatch()..start();
      while (sidecar.awaitingGateCount == 0 &&
          timer.elapsed < const Duration(seconds: 8)) {
        await Future<void>.delayed(const Duration(milliseconds: 20));
      }
      try {
        expect(sidecar.awaitingGateCount, 1);
        await update('notice-B');
      } finally {
        sidecar.releaseGate();
      }
      await pending;
      final prompts = sidecar.sendRequests.map((r) => r.systemPrompt).toList();
      expect(prompts, hasLength(2));
      expect('notice-A'.allMatches(prompts.first), hasLength(2));
      expect(
        'notice-A'.allMatches(prompts.last),
        hasLength(1),
      ); // Private duplicate retained.
      expect('notice-B'.allMatches(prompts.last), hasLength(1));
      final original =
          (await rpc(harness, 'prompt.snapshot', {
                'sessionId': groupId,
                'memberId': id,
              }))['snapshot']
              as Map;
      expect(original['rendered'], isNot(contains('notice-B')));
      final lateMember = await add('B', 'builtin');
      sidecar
        ..queueChunk('done')
        ..queueDone();
      await send(lateMember);
      expect(sidecar.lastSystemPrompt, contains('notice-B'));
      final other =
          ((await rpc(harness, 'group.create', {
                'commonNotes': 'other',
              }))['group']
              as Map)['id'];
      await update('');
      await harness.restartCore();
      final groups = (await rpc(harness, 'group.list', {}))['groups'] as List;
      expect(
        groups.singleWhere((g) => g['id'] == groupId)['commonNotes'],
        isNull,
      );
      expect(
        groups.singleWhere((g) => g['id'] == other)['commonNotes'],
        'other',
      );
      await rpc(harness, 'group.update', {
        'groupId': groupId,
        'ownerMemberId': id,
        'reactionsEnabled': true,
        'maxRounds': 1,
      });
      final member = await harness.core.groups.requireMember(groupId, id);
      harness.sidecar
        ..queueGroupRouteFor(member.handle, members: [])
        ..queueDoneFor(member.handle);
      await rpc(harness, 'group.send', {'groupId': groupId, 'text': 'route'});
      final chain = await harness.waitForChain(groupId);
      expect((chain['routingDecisions'] as List).single['ownerMemberId'], id);
      expect(harness.sidecar.lastSystemPrompt, isNot(contains('notice-B')));
      expect(
        'notice-A'.allMatches(harness.sidecar.lastSystemPrompt!),
        hasLength(1),
      );
    },
  );

  test(
    'Codex refresh preserves native thread; failed reload never sends a turn or replaces thread; clear survives restart',
    () async {
      final id = await add('Codex', 'external', notes: 'private-C');
      List<Map> params(String method) => [
        for (final entry in harness.appServerRequests())
          if (entry['direction'] == 'in' &&
              entry['payload']['method'] == method)
            entry['payload']['params'] as Map,
      ];
      await send(id);
      final thread = params('turn/start').single['threadId'];
      String notice(Map turn) =>
          turn['additionalContext']['aliasagent_group_announcement']['value']
              as String;
      expect(notice(params('turn/start').single), contains('notice-A'));
      final persona = params('thread/start').single['developerInstructions'];
      expect(persona, contains('private-C'));
      expect(persona, isNot(contains('notice-')));
      await update('notice-B');
      final db = await DatabaseService.database;
      await db.execute(
        'ALTER TABLE prompt_common_notes RENAME TO unavailable_notes',
      );
      try {
        await send(id);
        expect(params('turn/start'), hasLength(1));
        final chain = await harness.waitForChain(groupId);
        expect(jsonEncode(chain), contains('Codex 无法以当前群公告开始'));
      } finally {
        await db.execute(
          'ALTER TABLE unavailable_notes RENAME TO prompt_common_notes',
        );
      }
      await send(id);
      final refreshed = params('turn/start').last;
      expect(refreshed['threadId'], thread);
      expect(notice(refreshed), isNot(contains('notice-A')));
      expect('notice-B'.allMatches(notice(refreshed)), hasLength(1));
      await update('');
      await harness.restartCore();
      await send(id);
      final restored = params('thread/resume').last;
      expect(restored['threadId'], thread);
      expect(restored['developerInstructions'], contains('private-C'));
      expect(restored['developerInstructions'], isNot(contains('notice-')));
      expect(notice(params('turn/start').last), contains('此前群公告的要求均已撤销'));
      expect(params('thread/start'), hasLength(1));
    },
    timeout: const Timeout(Duration(seconds: 90)),
  );

  test(
    'Codex owner reminder turn reloads an edit made during the first turn',
    () async {
      final id = await add('Chair', 'external', notes: 'private-chair');
      final wrapper = File('${harness.root.path}/codex.cmd');
      final original = wrapper.readAsStringSync();
      wrapper.writeAsStringSync(
        original.replaceFirst(
          'FAKE_CODEX_REACT_SCRIPT=valid',
          'FAKE_CODEX_REACT_SCRIPT=text;route-pass\r\nset FAKE_CODEX_DELAY_METHOD=turn/start\r\nset FAKE_CODEX_DELAY_MS=1500',
        ),
      );
      await rpc(harness, 'group.update', {
        'groupId': groupId,
        'ownerMemberId': id,
        'reactionsEnabled': true,
        'maxRounds': 1,
      });
      await rpc(harness, 'group.send', {'groupId': groupId, 'text': 'route'});
      final elapsed = Stopwatch()..start();
      while (harness.turnInputs().isEmpty &&
          elapsed.elapsed < const Duration(seconds: 16)) {
        await Future<void>.delayed(const Duration(milliseconds: 20));
      }
      expect(harness.turnInputs(), hasLength(1));
      await update('notice-B');
      final chain = await harness.waitForChain(groupId);
      expect((chain['routingDecisions'] as List).single['ownerMemberId'], id);
      final requests = harness
          .appServerRequests()
          .where((r) => r['direction'] == 'in')
          .map((r) => r['payload'] as Map)
          .toList();
      final first = requests.singleWhere(
        (r) => r['method'] == 'thread/start',
      )['params'];
      expect(first['developerInstructions'], contains('private-chair'));
      expect(first['developerInstructions'], isNot(contains('notice-A')));
      final starts = requests
          .where((r) => r['method'] == 'turn/start')
          .toList();
      expect(starts, hasLength(2));
      expect(
        starts.first['params']['threadId'],
        starts.last['params']['threadId'],
      );
      expect(
        jsonEncode(starts.first['params']['additionalContext']),
        contains('notice-A'),
      );
      expect(
        jsonEncode(starts.last['params']['additionalContext']),
        contains('notice-B'),
      );
      expect(
        jsonEncode(starts.last['params']['additionalContext']),
        isNot(contains('notice-A')),
      );
    },
    timeout: const Timeout(Duration(seconds: 90)),
  );

  test('failure to save a combined update rolls back both fields', () async {
    final db = await DatabaseService.database;
    await db.execute(
      "CREATE TRIGGER reject_note BEFORE INSERT ON prompt_common_notes BEGIN SELECT RAISE(ABORT, 'blocked'); END",
    );
    final response = await harness.ws.request('group.update', {
      'groupId': groupId,
      'commonNotes': 'denied',
      'reactionsEnabled': true,
    });
    expect(response['error'], isNotNull);
    final groups = (await rpc(harness, 'group.list', {}))['groups'] as List;
    expect(groups.single['commonNotes'], 'notice-A');
    expect(groups.single['reactionsEnabled'], false);
  });
}

Future<Map> rpc(
  ExternalGroupHarness harness,
  String method,
  Map<String, dynamic> params,
) async {
  final response = await harness.ws.request(method, params);
  expect(response['error'], isNull, reason: '$method: ${response['error']}');
  return response['result'] as Map;
}
