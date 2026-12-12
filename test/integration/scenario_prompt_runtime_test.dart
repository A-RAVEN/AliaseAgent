import 'dart:convert';

import 'package:alias_agent/services/external/mcp_server.dart';
import 'package:alias_agent/services/group_router.dart';
import 'package:alias_agent/services/database_service.dart';
import 'package:flutter_test/flutter_test.dart';

import 'helpers/external_group_harness.dart';

void main() {
  late ExternalGroupHarness harness;

  setUp(() async {
    harness = await ExternalGroupHarness.start();
  });

  tearDown(() => harness.stop());

  Future<Map<String, dynamic>> rpc(
    String method, [
    Map<String, dynamic> params = const {},
  ]) async {
    final response = await harness.ws.request(method, params);
    expect(response['error'], isNull, reason: '$method: ${response['error']}');
    return Map<String, dynamic>.from(response['result'] as Map);
  }

  test(
    'gateway requests and Codex start and resume use the selected snapshot',
    () async {
      final scene =
          (await rpc('scene.create', {'name': 'Campaign'}))['scene'] as Map;
      final sceneId = scene['id'] as String;
      for (final template in ['builtin', 'external']) {
        await rpc('template.patch', {
          'name': template,
          'changes': {
            'tools': ['prompt_lookup'],
          },
        });
      }
      final fragment =
          (await rpc('prompt.save', {
                'sceneId': sceneId,
                'kind': 'fragment',
                'name': 'Rules',
                'summary': 'Table rules',
                'body': 'Rules revision 1',
              }))['item']
              as Map;
      final composition = {
        'sceneId': sceneId,
        'fragments': [
          {'id': fragment['id'], 'revision': 1},
        ],
      };
      final group =
          (await rpc('group.create', {
                'reactionsEnabled': false,
                'commonNotes': 'Campaign common',
              }))['group']
              as Map;
      final groupId = group['id'] as String;

      Future<({String id, String rendered})> bind(
        String name,
        String template,
        String base,
        String secret,
      ) async {
        final preview = await rpc('prompt.preview', {
          'groupId': groupId,
          'systemPrompt': base,
          'promptComposition': composition,
          'privateNotes': secret,
          'systemPromptAppend': 'Instance append',
        });
        final member =
            (await rpc('group.member.add', {
                  'groupId': groupId,
                  'name': name,
                  'templateName': template,
                  'promptComposition': composition,
                  'privateNotes': secret,
                  'overrides': {'systemPromptAppend': 'Instance append'},
                }))['member']
                as Map;
        return (
          id: member['id'] as String,
          rendered: preview['rendered'] as String,
        );
      }

      final gateway = await bind(
        'Gateway',
        'builtin',
        '你是内置成员。',
        'Gateway private',
      );
      final codex = await bind('Codex', 'external', '你是外部成员。', 'Codex private');

      Future<void> send(String memberId, String text) async {
        await rpc('group.send', {
          'groupId': groupId,
          'speaker': memberId,
          'text': text,
        });
        await harness.waitForChain(groupId);
      }

      List<String> instructions(String method) => [
        for (final event in harness.appServerRequests())
          if (event['direction'] == 'in' &&
              (event['payload'] as Map)['method'] == method)
            ((event['payload'] as Map)['params']
                    as Map)['developerInstructions']
                as String,
      ];

      void expectCodexNotice() {
        final turn =
            harness.appServerRequests().lastWhere(
                  (event) =>
                      event['direction'] == 'in' &&
                      event['payload']['method'] == 'turn/start',
                )['payload']['params']
                as Map;
        final context =
            turn['additionalContext']['aliasagent_group_announcement'] as Map;
        expect(context['kind'], 'application');
        expect(
          'Campaign common'.allMatches(context['value'] as String),
          hasLength(1),
        );
      }

      final gatewayInstructions = gateway.rendered.replaceFirst(
        'Campaign common',
        '当前群公告：\nCampaign common',
      );

      void expectSnapshot(String prompt, String rendered, String otherSecret) {
        expect(prompt, startsWith(rendered));
        expect(
          RegExp(RegExp.escape(rendered)).allMatches(prompt),
          hasLength(1),
        );
        expect(prompt, isNot(contains(otherSecret)));
        expect(prompt, isNot(contains('Rules revision 2')));
      }

      harness.sidecar
        ..queueToolCall(
          jsonEncode({
            'type': 'tool_use',
            'id': 'own_snapshot',
            'name': 'prompt_lookup',
            'input': {'action': 'preview'},
          }),
        )
        ..queueDone(stopReason: 'tool_use')
        ..queueChunk('Gateway reply')
        ..queueDone();
      await send(gateway.id, 'First gateway turn');
      final toolMessages =
          jsonDecode(harness.sidecar.lastMessagesJson!) as List;
      final toolResult = toolMessages
          .expand((message) {
            final blocks = message['content'];
            return blocks is List ? blocks.whereType<Map>() : <Map>[];
          })
          .singleWhere((block) => block['tool_use_id'] == 'own_snapshot');
      expect(jsonEncode(toolResult), contains('Gateway private'));
      expect(jsonEncode(toolResult), isNot(contains('Codex private')));
      expectSnapshot(
        harness.sidecar.lastSystemPrompt!,
        gatewayInstructions,
        'Codex private',
      );
      await send(codex.id, 'First Codex turn');
      final codexTools = harness.core.externalMcpServer!.appTools!.lookup(
        ExternalMcpIdentity(
          sessionId: groupId,
          groupId: groupId,
          memberId: codex.id,
        ),
      )!;
      final ownSnapshot = await codexTools.call('prompt_lookup', {
        'action': 'preview',
      });
      expect(ownSnapshot.isError, false, reason: ownSnapshot.text);
      expect(ownSnapshot.text, contains('Codex private'));
      expect(ownSnapshot.text, isNot(contains('Gateway private')));
      expectCodexNotice();
      expectSnapshot(
        instructions('thread/start').single,
        codex.rendered.replaceFirst('Campaign common\n\n', ''),
        'Gateway private',
      );

      await rpc('prompt.save', {
        'sceneId': sceneId,
        'kind': 'fragment',
        'id': fragment['id'],
        'baseRevision': 1,
        'name': 'Rules',
        'summary': 'Table rules',
        'body': 'Rules revision 2',
      });
      await rpc('template.patch', {
        'name': 'builtin',
        'changes': {'systemPrompt': 'New base'},
      });
      await rpc('template.patch', {
        'name': 'external',
        'changes': {'systemPrompt': 'New external base'},
      });

      await harness.restartCore();
      harness.sidecar
        ..queueChunk('Restored gateway reply')
        ..queueDone();
      await send(gateway.id, 'Restored gateway turn');
      expectSnapshot(
        harness.sidecar.lastSystemPrompt!,
        gatewayInstructions,
        'Codex private',
      );
      await send(codex.id, 'Restored Codex turn');
      expectCodexNotice();
      expectSnapshot(
        instructions('thread/resume').single,
        codex.rendered.replaceFirst('Campaign common\n\n', ''),
        'Gateway private',
      );

      final updated = await rpc('group.member.update', {
        'groupId': groupId,
        'memberId': gateway.id,
        'name': 'Promoted Gateway',
      });
      expect(updated['promptSnapshotRetained'], isTrue);
      await rpc('group.update', {
        'groupId': groupId,
        'ownerMemberId': gateway.id,
        'reactionsEnabled': true,
        'maxRounds': 1,
      });
      final owner = await harness.core.groups.requireMember(
        groupId,
        gateway.id,
      );
      harness.sidecar
        ..queueGroupRouteFor(owner.handle, members: [])
        ..queueDoneFor(owner.handle);
      await rpc('group.send', {
        'groupId': groupId,
        'text': 'Run the promoted owner',
      });
      final chain = await harness.waitForChain(groupId);
      expect(
        (chain['routingDecisions'] as List).single['ownerMemberId'],
        gateway.id,
      );
      final ownerPrompt = harness.sidecar.lastSystemPrompt!;
      expectSnapshot(ownerPrompt, gatewayInstructions, 'Codex private');
      expect(ownerPrompt, contains('你是「Promoted Gateway」。'));
      expect(ownerPrompt, contains(kGroupRouteInstruction));
    },
  );

  test(
    'member append edits preserve the snapshot through Codex start and resume',
    () async {
      final scene =
          (await rpc('scene.create', {'name': 'Member overrides'}))['scene']
              as Map;
      Future<Map> material(String kind, String body) async =>
          (await rpc('prompt.save', {
                'sceneId': scene['id'],
                'kind': kind,
                'name': body,
                'summary': body,
                'body': body,
              }))['item']
              as Map;
      final role = await material('role', 'Pinned role');
      final fragment = await material('fragment', 'Pinned fragment');
      final composition = {
        'sceneId': scene['id'],
        'role': {'id': role['id'], 'revision': 1},
        'fragments': [
          {'id': fragment['id'], 'revision': 1},
        ],
      };
      final groupId = await harness.createGroup(reactionsEnabled: false);
      // Add the legacy member before setting any common notes or composition.
      final legacy = await harness.addMember(
        groupId,
        'Legacy',
        templateName: 'builtin',
      );
      await rpc('group.update', {
        'groupId': groupId,
        'commonNotes': 'Original notice',
      });
      Future<String> add(String template) async =>
          ((await rpc('group.member.add', {
                    'groupId': groupId,
                    'name': template,
                    'templateName': template,
                    'promptComposition': composition,
                    'privateNotes': 'Pinned private note',
                    'overrides': {'systemPromptAppend': 'Initial append'},
                  }))['member']
                  as Map)['id']
              as String;
      final builtin = await add('builtin');
      final external = await add('external');

      Future<void> send(String memberId, String text) async {
        await rpc('group.send', {
          'groupId': groupId,
          'speaker': memberId,
          'text': text,
        });
        await harness.waitForChain(groupId);
      }

      Future<String> gateway(String memberId, String text) async {
        harness.sidecar
          ..queueChunk('Gateway test reply')
          ..queueDone();
        await send(memberId, text);
        return harness.sidecar.lastSystemPrompt!;
      }

      List<Map> appParams(String method) => [
        for (final event in harness.appServerRequests())
          if (event['direction'] == 'in' &&
              (event['payload'] as Map)['method'] == method)
            (event['payload'] as Map)['params'] as Map,
      ];

      void expectPrompt(String prompt, List<String> ordered) {
        var last = -1;
        for (final segment in ordered) {
          expect(segment.allMatches(prompt), hasLength(1));
          final index = prompt.indexOf(segment);
          expect(index, greaterThan(last));
          last = index;
        }
      }

      Future<Map?> snapshot(String id) async =>
          (await rpc('prompt.snapshot', {
                'sessionId': groupId,
                'memberId': id,
              }))['snapshot']
              as Map?;

      Future<void> append(String id, String value) async {
        final result = await rpc('group.member.update', {
          'groupId': groupId,
          'memberId': id,
          'overrides': {'systemPromptAppend': value},
        });
        expect(
          (result['member'] as Map)['overrides']['systemPromptAppend'],
          value,
        );
      }

      final originalBuiltin = await snapshot(builtin);
      final originalExternal = await snapshot(external);
      expect(await snapshot(legacy), isNull);
      expectPrompt(await gateway(builtin, 'Initial gateway message'), [
        'Pinned role',
        'Pinned fragment',
        'Original notice',
        'Pinned private note',
        'Initial append',
      ]);
      await send(external, 'Initial external message');
      expectPrompt(
        appParams('thread/start').single['developerInstructions'] as String,
        [
          'Pinned role',
          'Pinned fragment',
          'Pinned private note',
          'Initial append',
        ],
      );
      final original = await harness.core.groups.requireMember(
        groupId,
        external,
      );
      expect(original.externalThreadId, isNotNull);
      expect(original.externalLastSeq, isNotNull);

      await rpc('group.update', {
        'groupId': groupId,
        'commonNotes': 'Current notice',
      });
      await append(builtin, 'Current append');
      await append(external, 'Current append');
      await append(legacy, 'Legacy append');
      final edited = await harness.core.groups.requireMember(groupId, external);
      expect(edited.externalThreadId, isNull);
      expect(edited.externalLastSeq, isNull);
      final next = await gateway(builtin, 'Next gateway message');
      expectPrompt(next, [
        'Pinned role',
        'Pinned fragment',
        'Current notice',
        'Pinned private note',
        'Current append',
      ]);
      expect(next, isNot(contains('Initial append')));
      expect(next, isNot(contains('Original notice')));
      expectPrompt(await gateway(legacy, 'Legacy gateway message'), [
        'Legacy append',
      ]);
      await send(external, 'Next external message');
      final started = appParams('thread/start');
      expect(started, hasLength(2));
      final currentInstructions =
          started.last['developerInstructions'] as String;
      expectPrompt(currentInstructions, [
        'Pinned role',
        'Pinned fragment',
        'Pinned private note',
        'Current append',
      ]);
      expect(currentInstructions, isNot(contains('Initial append')));
      final notice = appParams('turn/start').last['additionalContext'] as Map;
      expect(
        (notice['aliasagent_group_announcement'] as Map)['value'],
        contains('Current notice'),
      );
      final rebuilt = await harness.core.groups.requireMember(
        groupId,
        external,
      );
      expect(rebuilt.externalThreadId, isNotNull);
      await harness.restartCore();
      await send(external, 'Resume rebuilt external member');
      final resumed = appParams('thread/resume').last;
      expect(resumed['threadId'], rebuilt.externalThreadId);
      expect(resumed['developerInstructions'], currentInstructions);
      expect(appParams('thread/start'), hasLength(2));

      await append(builtin, '');
      await append(external, '');
      await harness.restartCore();
      final cleared = await gateway(builtin, 'Restored gateway message');
      expectPrompt(cleared, [
        'Pinned role',
        'Pinned fragment',
        'Current notice',
        'Pinned private note',
      ]);
      expect(cleared, isNot(contains('Initial append')));
      expect(cleared, isNot(contains('Current append')));
      await send(external, 'Restored external message');
      final clearedStarts = appParams('thread/start');
      expect(clearedStarts, hasLength(3));
      final clearedInstructions =
          clearedStarts.last['developerInstructions'] as String;
      expectPrompt(clearedInstructions, [
        'Pinned role',
        'Pinned fragment',
        'Pinned private note',
      ]);
      expect(clearedInstructions, isNot(contains('Initial append')));
      expect(clearedInstructions, isNot(contains('Current append')));
      expect(await snapshot(builtin), originalBuiltin);
      expect(await snapshot(external), originalExternal);
    },
  );

  test(
    'template changes preserve version order and reject missing revisions',
    () async {
      final scene =
          (await rpc('scene.create', {'name': 'Study'}))['scene'] as Map;
      final sceneId = scene['id'] as String;
      Future<Map> material(String kind, String name, String body) async =>
          (await rpc('prompt.save', {
                'sceneId': sceneId,
                'kind': kind,
                'name': name,
                'summary': name,
                'body': body,
                if (kind == 'role') 'capabilities': ['read_file'],
              }))['item']
              as Map;
      final role = await material('role', 'Host', 'Role text');
      final first = await material('fragment', 'First', 'First text');
      final second = await material('fragment', 'Second', 'Second text');
      final composition = {
        'sceneId': sceneId,
        'role': {'id': role['id'], 'revision': 1},
        'fragments': [
          {'id': second['id'], 'revision': 1},
          {'id': first['id'], 'revision': 1},
        ],
      };
      final original = await rpc('template.list');
      final templates = (original['templates'] as List).cast<Map>();
      expect(
        templates.firstWhere((row) => row['name'] == 'builtin'),
        isNot(contains('promptComposition')),
      );
      final derived =
          (await rpc('template.derive', {
                'name': 'composed',
                'source': 'builtin',
                'changes': {'promptComposition': composition},
              }))['template']
              as Map;
      expect(derived['promptComposition'], composition);

      final patched =
          (await rpc('template.patch', {
                'name': 'composed',
                'changes': {'systemPrompt': 'Base text'},
              }))['template']
              as Map;
      expect(patched['promptComposition'], composition);
      final copy =
          (await rpc('template.derive', {
                'name': 'composed-copy',
                'source': 'composed',
                'changes': <String, dynamic>{},
              }))['template']
              as Map;
      expect(copy['promptComposition'], composition);
      final preview = await rpc('prompt.preview', {
        'promptComposition': composition,
        'systemPrompt': patched['system_prompt'],
        'tools': patched['tools'],
      });
      expect(
        preview['rendered'],
        'Base text\n\nRole text\n\nSecond text\n\nFirst text',
      );
      expect(preview['missingCapabilities'], ['read_file']);

      final unavailable = {
        ...composition,
        'role': {'id': role['id'], 'revision': 999},
      };
      final patchFailure = await harness.ws.request('template.patch', {
        'name': 'composed',
        'changes': {'promptComposition': unavailable},
      });
      expect(patchFailure['error'], isNotNull);
      final createFailure = await harness.ws.request('session.create', {
        'agentType': 'composed',
        'promptComposition': unavailable,
      });
      expect(createFailure['error'], isNotNull);
      expect(await harness.core.sessionRepo.list(), isEmpty);
      expect(harness.sidecar.lastSystemPrompt, isNull);

      final inherited =
          (await rpc('session.create', {'agentType': 'composed'}))['session']
              as Map;
      final snapshot =
          (await rpc('prompt.snapshot', {
                'sessionId': inherited['id'],
              }))['snapshot']
              as Map;
      expect(snapshot['rendered'], preview['rendered']);

      final switched = await rpc('session.switchTemplate', {
        'sessionId': inherited['id'],
        'templateName': 'builtin',
      });
      expect(switched['agentType'], 'builtin');
      expect(switched['promptSnapshotRetained'], isTrue);
      final afterSwitch =
          (await rpc('prompt.snapshot', {
                'sessionId': inherited['id'],
              }))['snapshot']
              as Map;
      expect(afterSwitch['rendered'], preview['rendered']);
      final cleared =
          (await rpc('template.patch', {
                'name': 'composed',
                'changes': {'promptComposition': null},
              }))['template']
              as Map;
      expect(cleared, isNot(contains('promptComposition')));
    },
  );

  test('snapshot write failure rolls back creation and allows retry', () async {
    final db = await DatabaseService.database;
    await db.execute("""
      CREATE TRIGGER reject_snapshot BEFORE INSERT ON prompt_snapshots
      BEGIN
        SELECT RAISE(ABORT, 'snapshot failure');
      END
    """);
    final failed = await harness.ws.request('session.create', {
      'agentType': 'builtin',
      'title': 'Atomic session',
      'privateNotes': 'Private',
    });
    expect(failed['error'], isNotNull);
    expect(await harness.core.sessionRepo.list(), isEmpty);
    expect(harness.sidecar.lastSystemPrompt, isNull);

    final group = (await rpc('group.create'))['group'] as Map;
    final memberParams = {
      'groupId': group['id'],
      'name': 'Retry member',
      'templateName': 'builtin',
      'privateNotes': 'Member private',
    };
    final failedMember = await harness.ws.request(
      'group.member.add',
      memberParams,
    );
    expect(failedMember['error'], isNotNull);
    expect(
      await harness.core.groups.memberRepo.listByGroup(group['id'] as String),
      isEmpty,
    );
    expect(harness.sidecar.lastSystemPrompt, isNull);

    await db.execute('DROP TRIGGER reject_snapshot');
    final retried =
        (await rpc('group.member.add', memberParams))['member'] as Map;
    expect(retried['name'], 'Retry member');
    final result = await rpc('session.create', {
      'agentType': 'builtin',
      'title': 'Atomic session',
      'privateNotes': 'Private',
    });
    final session = result['session'] as Map;
    final saved =
        (await rpc('prompt.snapshot', {'sessionId': session['id']}))['snapshot']
            as Map;
    expect(saved['rendered'], contains('Private'));
  });
}
