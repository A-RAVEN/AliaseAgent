import 'dart:async';
import 'dart:convert';
import 'package:sqflite_common/sqflite.dart';

import 'package:flutter/foundation.dart' show debugPrint;
import 'package:flutter_test/flutter_test.dart';
import 'package:alias_agent/models/agent_type_config.dart';
import 'package:alias_agent/models/app_config.dart';
import 'package:alias_agent/models/group_member.dart';
import 'package:alias_agent/models/message.dart';
import 'package:alias_agent/models/provider_config.dart';
import 'package:alias_agent/models/summary_node.dart';
import 'package:alias_agent/services/compaction/model_summary_provider.dart';
import 'package:alias_agent/services/compaction/summary_provider.dart';
import 'package:alias_agent/services/compaction/summary_perspective.dart';
import 'package:alias_agent/services/compaction/summary_reference.dart';
import 'package:alias_agent/services/database_service.dart';
import 'package:alias_agent/services/group_view_projection.dart';
import 'package:alias_agent/services/provider_resolver.dart';

import 'group_harness.dart';
import 'helpers/fake_sidecar.dart';

// Use the actual summary request builder and completion handler, with a
// deterministic transport. The primary model uses the harness's separate sidecar.
class _SummaryWire implements SummaryProvider {
  final sidecar = FakeSidecar();
  late final model = ModelSummaryProvider(
    sidecar: sidecar,
    resolver: ProviderResolver(
      const AppConfig(
        version: 1,
        providers: {
          'test-provider': ProviderConfig(apiKey: 'fixture', baseUrl: ''),
        },
      ),
    ),
  );
  final batches = <List<int>>[];
  final merges = <String>[];
  String l1Reason = 'end_turn';
  String l2Reason = 'end_turn';
  bool preserveMiddle = false;
  Completer<SummaryResult>? holdNext;
  final enteredGate = Completer<void>();
  int rejectedCode = 0;

  @override
  Future<SummaryResult> summarize({
    required List<Message> folded,
    required AgentTypeConfig config,
    List<SummaryReference> reference = const [],
    String? sessionId,
    String? systemPromptSuffix,
  }) {
    final seqs = folded.map((m) => m.seq!).toList();
    batches.add(seqs);
    final gate = holdNext;
    if (gate != null) {
      holdNext = null;
      enteredGate.complete();
      return gate.future;
    }
    final preserve = preserveMiddle && seqs.any((s) => s == 3 || s == 4);
    final updated = folded.any((m) => m.content.contains('PUBLIC-REV2'));
    final text = l1Reason == 'end_turn'
        ? 'leaf[${seqs.first}-${seqs.last}]${updated ? "PUBLIC-REV2" : ""}'
        : 'REJECTED-LEAF';
    sidecar
      ..queueChunk(text)
      ..queueDone(
        code: l1Reason == "end_turn" ? 0 : rejectedCode,
        stopReason: l1Reason == 'unexpected_eof' ? 'end_turn' : l1Reason,
        outputTokens: preserve ? 8000 : 2,
      );
    return model.summarize(
      folded: folded,
      config: config,
      reference: reference,
      sessionId: sessionId,
      systemPromptSuffix: systemPromptSuffix,
    );
  }

  @override
  Future<SummaryResult> summarizeText({
    required String text,
    required AgentTypeConfig config,
    String? sessionId,
  }) {
    merges.add(text);
    sidecar
      ..queueChunk(l2Reason == 'end_turn' ? 'rollup($text)' : 'REJECTED-PARENT')
      ..queueDone(
        code: l2Reason == "end_turn" ? 0 : rejectedCode,
        stopReason: l2Reason == 'unexpected_eof' ? 'end_turn' : l2Reason,
        outputTokens: 4,
      );
    return model.summarizeText(
      text: text,
      config: config,
      sessionId: sessionId,
    );
  }
}

Future<void> _seed(GroupHarness h, {GroupMember? privateMiddle}) async {
  for (var i = 1; i <= 23; i++) {
    if (privateMiddle != null && (i == 3 || i == 4)) {
      await h.seedPrivateRow(memberId: privateMiddle.id, marker: 'secret-$i');
    } else {
      await h.support.messageRepo.insert(
        sessionId: h.group.id,
        role: 'user',
        content: 'msg[$i]${"a" * 244}',
      );
    }
  }
}

String _json(String value, {SummaryPerspective? perspective}) => jsonEncode({
  'role': 'user',
  if (perspective != null) 'perspective': perspective.toJson(),
  'content': [
    {'type': 'text', 'text': value},
  ],
});

Future<void> _node(
  GroupHarness h,
  GroupMember member,
  int lo,
  int hi,
  String label, {
  bool trusted = true,
  bool typed = false,
  int level = 1,
  int cost = 4,
}) async {
  final repo = h.summaryNodeRepo;
  if (!trusted) {
    await repo.materialize(
      sessionId: h.group.id,
      memberId: member.id,
      level: level,
      startSeq: lo,
      endSeq: hi,
      coveredMinSeq: lo,
      coveredMaxSeq: hi,
      nodeType: 'summary',
      summaryJson: _json(label),
      tokenCost: cost,
    );
    return;
  }
  final raw = await h.support.messageRepo.queryBySession(h.group.id);
  final view = GroupViewProjection.project(
    raw: raw,
    memberId: member.id,
    displayNames: {member.id: member.name},
  );
  await repo.publish(
    sessionId: h.group.id,
    memberId: member.id,
    level: level,
    sources: view.messages.where((m) => m.seq! >= lo && m.seq! <= hi).toList(),
    summaryJson: _json(label, perspective: typed ? SummaryPerspective.fromParts(
        memberId: member.id, name: member.name, parts: [label]) : null),
    summaryPromptVersion: typed ? 2 : 1,
    tokenCost: cost,
    model: 'test-model',
    isCurrent: () => true,
  );
}

Future<List<SummaryNode>> _nodes(GroupHarness h, GroupMember m) =>
    h.summaryNodeRepo.queryBySession(h.group.id, memberId: m.id);

Future<String> _send(GroupHarness h, GroupMember member) async {
  h.queueFinal('ack');
  await h.groups.send(
    groupId: h.group.id,
    memberId: member.id,
    text: 'continue',
  );
  final chain = await h.waitForChain();
  expect(
    chain.status,
    'completed',
    reason: '${chain.steps.map((s) => s.status)}',
  );
  return h.support.sidecar.lastMessagesJson!;
}

Future<void> _reopen(GroupHarness h) async {
  await h.agents.disposeAll();
  await DatabaseService.close();
  await DatabaseService.openAt(h.support.databaseDir);
}

void main() {
  group('foreground and recovery', _foregroundTests);

  test(
    'a late successful response from a preempted idle fold cannot publish',
    () async {
      final wire = _SummaryWire();
      final h = await GroupHarness.create(
        window: 12500,
        thresholdPercent: 2,
        waitPercent: 12,
        tools: [],
        summaryProvider: wire,
        backgroundFoldEnabled: true,
      );
      addTearDown(h.dispose);
      final a = await h.addMember('A');
      // T=250, W=1500: the foreground request can run immediately, while
      // the idle fold has work to do. Hold the summary across the next send.
      await h.seedHistory(count: 8, chars: 244);
      final gate = Completer<SummaryResult>();
      wire.holdNext = gate;
      try {
        await _send(h, a);
        await wire.enteredGate.future.timeout(const Duration(seconds: 10));
        final before = await h.summaryNodeRepo.treeVersion(h.group.id);
        expect(await _send(h, a), isNot(contains('LATE-RESPONSE')));
        gate.complete(SummaryResult(text: 'LATE-RESPONSE', tokens: 1));
        await _reopen(h);
        expect(await h.summaryNodeRepo.treeVersion(h.group.id), before);
        expect(await _nodes(h, a), isEmpty);
        expect(await _send(h, a), isNot(contains('LATE-RESPONSE')));
      } finally {
        if (!gate.isCompleted) {
          gate.complete(SummaryResult(text: 'released', tokens: 1));
        }
      }
    },
  );
}

void _foregroundTests() {
  late GroupHarness h;
  late GroupMember a;
  late _SummaryWire wire;
  setUp(() async {
    wire = _SummaryWire();
    h = await GroupHarness.create(
      window: 12500,
      thresholdPercent: 2,
      waitPercent: 6,
      tools: [],
      summaryProvider: wire,
    );
    a = await h.addMember('A');
  });
  tearDown(() => h.dispose());

  test('visible raw gap survives two sends and SQLite reopen', () async {
    wire.preserveMiddle = true;
    await _seed(h);
    await _node(h, a, 1, 2, 'left', cost: 140);
    await _node(h, a, 5, 6, 'right', cost: 140);
    for (var turn = 1; turn <= 3; turn++) {
      if (turn == 3) await _reopen(h);
      final request = await _send(h, a);
      for (final marker in ['msg[3]', 'msg[4]']) {
        expect(
          marker.allMatches(request).length,
          1,
          reason: 'turn=$turn $marker',
        );
      }
      debugPrint(
        '[integrity] turn=$turn raw3=${"msg[3]".allMatches(request).length} raw4=${"msg[4]".allMatches(request).length}',
      );
      expect(request.indexOf('msg[3]'), lessThan(request.indexOf('msg[4]')));
      expect(
        (await _nodes(h, a)).where(
          (n) => n.level == 2 && n.coveredMinSeq <= 2 && n.coveredMaxSeq >= 5,
        ),
        isEmpty,
      );
    }
  });

  test(
    'another member’s private rows do not separate two eligible leaves',
    () async {
      final b = await h.addMember('B');
      await _seed(h, privateMiddle: b);
      await _node(h, a, 1, 2, 'left', cost: 140, typed: true);
      await _node(h, a, 5, 6, 'right', cost: 140, typed: true);
      final request = await _send(h, a);
      expect(
        wire.merges.any((s) => s.contains('left') && s.contains('right')),
        isTrue,
      );
      expect(request, isNot(contains('secret-')));
      expect(
        (await _nodes(h, a)).where(
          (n) => n.level == 2 && n.coveredMinSeq == 1 && n.coveredMaxSeq == 6,
        ),
        hasLength(1),
      );
      expect(await _send(h, a), contains('rollup(left'));
    },
  );

  test('only verified references reach the actual L1 request', () async {
    await _seed(h);
    await _node(h, a, 1, 2, 'TRUSTED-REFERENCE');
    await _node(h, a, 3, 4, 'LEGACY-REFERENCE', trusted: false);
    await _send(h, a);
    final requests = wire.sidecar.sendRequests
        .map((r) => r.messagesJson)
        .toList();
    expect(requests.any((s) => s.contains('TRUSTED-REFERENCE')), isTrue);
    expect(requests.join(), isNot(contains('LEGACY-REFERENCE')));
  });

  test(
    'earlier unverified range is rebuilt while the verified suffix is reused',
    () async {
      await _seed(h);
      await _node(h, a, 1, 4, 'OLD-LEAF', trusted: false);
      await _node(h, a, 1, 6, 'OLD-PARENT', trusted: false, level: 2);
      await _node(h, a, 5, 6, 'TRUSTED-SUFFIX');
      await _reopen(h);
      final id = (await _nodes(h, a)).single.id;
      final request = await _send(h, a);
      final front = wire.batches.expand((s) => s).where((s) => s <= 4).toList();
      debugPrint('[integrity] rebuilt seqs=$front existing suffix id=$id');
      expect(front, orderedEquals([1, 2, 3, 4]));
      expect(wire.batches.expand((s) => s), isNot(contains(anyOf(5, 6))));
      expect(request, isNot(contains('OLD-')));
      await _reopen(h);
      final next = await _send(h, a);
      expect((await _nodes(h, a)).map((n) => n.id), contains(id));
      expect(next.indexOf('leaf[1-'), greaterThanOrEqualTo(0));
      expect(next.indexOf('leaf[1-'), lessThan(next.indexOf('TRUSTED-SUFFIX')));
      expect('TRUSTED-SUFFIX'.allMatches(next).length, 1);
    },
  );

  test(
    'A rebuilding public history cannot validate B’s stale summary',
    () async {
      final b = await h.addMember('B');
      await _seed(h);
      for (final member in [a, b]) {
        await _node(h, member, 1, 4, 'OBSOLETE-${member.id}');
        expect(await _send(h, member), contains('OBSOLETE-${member.id}'));
      }
      final db = await DatabaseService.database;
      await db.update(
        'messages',
        {'content': 'PUBLIC-REV2${"x" * 320}'},
        where: 'session_id=? AND seq=1',
        whereArgs: [h.group.id],
      );
      // Make the foreground fold eligible even after the earlier turns have
      // cached the original prefix. A keeps its live view across the mutation.
      await h.seedHistory(count: 20, chars: 244);
      expect(await _send(h, a), contains('PUBLIC-REV2'));
      final aIds = (await _nodes(
        h,
        a,
      )).where((n) => n.coveredMinSeq == 1).map((n) => n.id).toList();
      expect(aIds, isNotEmpty);
      await _reopen(h);
      wire.sidecar.sendRequests.clear();
      wire.merges.clear();
      final bRequest = await _send(h, b);
      expect(bRequest, contains('PUBLIC-REV2'));
      expect(bRequest, isNot(contains('OBSOLETE-')));
      expect(
        wire.sidecar.sendRequests.map((r) => r.messagesJson).join(),
        isNot(contains('OBSOLETE-')),
      );
      expect(wire.merges.join(), isNot(contains('OBSOLETE-')));
      expect((await _nodes(h, a)).map((n) => n.id), containsAll(aIds));
    },
  );

  test(
    'v19 upgrade resumes partial rebuilding from original scoped rows',
    () async {
      final b = await h.addMember('B');
      await _seed(h);
      final original = await DatabaseService.database;
      await original.update(
        'messages',
        {
          'attachments': jsonEncode(['fixture-picture.png']),
        },
        where: 'session_id=? AND seq=4',
        whereArgs: [h.group.id],
      );
      final sourceRows = await original.query('messages', orderBy: 'seq');
      // Construct the actual v19 table shapes. Both agents and the SQLite
      // connection are closed before opening this database through _onUpgrade.
      for (final trigger in [
        'invalidate_summary_on_edit',
        'invalidate_summary_on_INSERT',
        'invalidate_summary_on_DELETE',
        'invalidate_summary_on_rename',
        'invalidate_summary_dependents',
        'invalidate_deleted_summary_dependents',
      ]) {
        await original.execute('DROP TRIGGER $trigger');
      }
      await original.execute('DROP TABLE summary_dependencies');
      await original.execute(
        'ALTER TABLE summary_nodes DROP COLUMN source_proof',
      );
      await original.setVersion(19);
      expect(await original.getVersion(), 19);
      expect(
        (await original.rawQuery(
          'PRAGMA table_info(summary_nodes)',
        )).map((r) => r['name']),
        isNot(contains('source_proof')),
      );
      for (final member in [a, b]) {
        for (final span in [(1, 2, 1), (5, 6, 1), (1, 6, 2)]) {
          await original.insert('summary_nodes', {
            'session_id': h.group.id,
            'member_id': member.id,
            'level': span.$3,
            'start_seq': span.$1,
            'end_seq': span.$2,
            'covered_min_seq': span.$1,
            'covered_max_seq': span.$2,
            'summary_json': _json('PRE-V20-${member.id}'),
            'node_type': 'summary',
            'token_cost': 6,
          });
        }
      }
      await _reopen(h);
      final upgraded = await DatabaseService.database;
      expect(await upgraded.getVersion(), 20);
      expect(
        await upgraded.query('messages', orderBy: 'seq'),
        equals(sourceRows),
      );
      expect(await _nodes(h, a), isEmpty);
      expect(await _nodes(h, b), isEmpty);
      // Permit one publication and interrupt the remaining writes. The
      // connection-local trigger vanishes when the process reopens the DB.
      await upgraded.execute(
        "CREATE TEMP TRIGGER stop_rebuild BEFORE INSERT ON summary_nodes WHEN EXISTS (SELECT 1 FROM summary_nodes WHERE source_proof IS NOT NULL) BEGIN SELECT RAISE(ABORT,'interrupted rebuild'); END",
      );
      final partial = await _send(h, a);
      expect(partial, contains('leaf[1-4]'));
      expect(partial, contains('msg[5]'));
      expect(partial, isNot(contains('PRE-V20-')));
      final accepted = (await _nodes(h, a)).single;
      await _reopen(h);
      final restored = await _send(h, a);
      expect(restored, isNot(contains('PRE-V20-')));
      final completed = await _nodes(h, a);
      expect(completed.map((n) => n.id), contains(accepted.id));
      expect(completed.length, greaterThan(1));
      expect(await _nodes(h, b), isEmpty);
      final db = await DatabaseService.database;
      expect(
        await db.query('messages', where: 'seq<=23', orderBy: 'seq'),
        equals(sourceRows),
      );
      expect(
        wire.sidecar.sendRequests.map((r) => r.messagesJson).join(),
        isNot(contains('PRE-V20-')),
      );
    },
  );

  test(
    'patching a private tool result only invalidates the author’s view',
    () async {
      final b = await h.addMember('B');
      await _seed(h, privateMiddle: a);
      await _node(h, a, 1, 6, 'AUTHOR-PRIVATE');
      await _node(h, b, 1, 6, 'PUBLIC-ONLY');
      final bId = (await _nodes(h, b)).single.id;
      final row = (await h.support.messageRepo.queryBySession(
        h.group.id,
      )).singleWhere((m) => m.seq == 3);
      final calls = jsonDecode(row.toolCallsJson!) as List;
      calls.first['result'] = 'PRIVATE-PATCH';
      await h.support.messageRepo.updateToolCalls(row.id, jsonEncode(calls));
      expect(await _nodes(h, a), isEmpty);
      expect((await _nodes(h, b)).single.id, bId);
      await _reopen(h);
      final sent = await _send(h, b);
      expect(sent, contains('PUBLIC-ONLY'));
      expect(sent, isNot(contains('PRIVATE-PATCH')));
      expect(
        wire.batches.expand((batch) => batch).where((s) => s <= 6),
        isEmpty,
      );
      expect((await _nodes(h, b)).map((n) => n.id), contains(bId));
    },
  );

  test('L1 SQLite insert failure preserves raw history across reopen', () async {
    await _seed(h);
    final db = await DatabaseService.database;
    await db.execute(
      "CREATE TRIGGER reject_summary BEFORE INSERT ON summary_nodes BEGIN SELECT RAISE(ABORT, 'injected summary write failure'); END",
    );
    for (var turn = 0; turn < 2; turn++) {
      if (turn == 1) await _reopen(h);
      final sent = await _send(h, a);
      expect(sent, contains('msg[1]'));
      expect(sent, isNot(contains('leaf[')));
      expect(await _nodes(h, a), isEmpty);
    }
    expect(wire.batches, isNotEmpty);
  });

  test(
    'a session with only unverified nodes sends no reference header',
    () async {
      await _seed(h);
      await _node(h, a, 1, 2, 'LEGACY-ONLY', trusted: false);
      await _send(h, a);
      expect(wire.sidecar.sendRequests, isNotEmpty);
      final sent = wire.sidecar.sendRequests.first.messagesJson;
      expect(sent, isNot(contains(kReferenceContextHeader)));
      expect(sent, isNot(contains('LEGACY-ONLY')));
    },
  );

  for (final stop in ['max_tokens', 'unexpected_eof']) {
    for (final level in [1, 2]) {
      test(
        '$stop L$level output never enters a send or reopened node',
        () async {
          await _seed(h);
          wire.rejectedCode = stop == 'unexpected_eof' ? -1 : 0;
          if (level == 2) {
            await _node(h, a, 1, 2, 'LEFT-VALID', cost: 140, typed: true);
            await _node(h, a, 3, 4, 'RIGHT-VALID', cost: 140, typed: true);
            wire.l2Reason = stop;
          } else {
            wire.l1Reason = stop;
          }
          for (var turn = 0; turn < 2; turn++) {
            if (turn == 1) await _reopen(h);
            final out = await _send(h, a);
            expect(out, isNot(contains('REJECTED-')));
            expect(out, contains(level == 1 ? 'msg[1]' : 'LEFT-VALID'));
            expect(
              (await _nodes(
                h,
                a,
              )).any((n) => n.summaryJson!.contains('REJECTED-')),
              isFalse,
            );
          }
          expect(level == 1 ? wire.batches : wire.merges, isNotEmpty);
        },
      );
    }
  }
}
