import 'dart:async';

import 'package:alias_agent/core/host_compaction.dart';
import 'package:alias_agent/core/host_execution.dart';
import 'package:alias_agent/models/summary_node.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  late HostExecution host;
  late List<Map<String, Object>> frames;
  late bool current;
  late int writes;
  setUp(() {
    current = true;
    writes = 0;
    frames = [];
    HostExecution.active = host = HostExecution('epoch', frames.add);
  });
  tearDown(() => host.disconnect());
  void event(
    int sequence,
    String kind, [
    Map<String, dynamic> extra = const {},
  ]) {
    host.receive({
      'generation': 'epoch',
      'run': '1',
      'sequence': sequence,
      'event': {'kind': kind, ...extra},
    });
  }

  Future<SummaryNode> publish({bool rollback = false, String member = 'm'}) =>
      HostCompaction.publish<SummaryNode>(
        sessionId: 'g',
        memberId: 'm',
        level: 2,
        seqs: [1, 3],
        dependencyIds: [1, 2],
        tokens: 10,
        text: 'private text',
        isCurrent: () => current,
        nodeId: (n) => n.id,
        commit: () async {
          writes++;
          if (rollback) throw StateError('rollback');
          return SummaryNode(
            id: 9,
            sessionId: 'g',
            memberId: member,
            level: 2,
            startSeq: 1,
            endSeq: 3,
            coveredMinSeq: 1,
            coveredMaxSeq: 3,
            nodeType: 'summary',
            summaryJson: '{}',
          );
        },
      );

  test('publication waits for terminal and exact committed ID', () async {
    final pending = publish();
    expect(frames.single.toString(), isNot(contains('private text')));
    expect(writes, 0);
    event(1, 'compactionPermit', {'permit': 'p'});
    await Future<void>.delayed(Duration.zero);
    expect(writes, 1);
    expect(
      frames.where((f) => f['action'] == 'published').single['payload'],
      containsPair('nodeId', 9),
    );
    event(2, 'compactionPublished', {'permit': 'p', 'nodeId': 9});
    event(3, 'complete');
    expect((await pending).id, 9);
  });

  for (final mode in [
    'stale',
    'rollback',
    'foreign',
    'wrong-id',
    'no-receipt',
  ]) {
    test('does not advance after $mode', () async {
      final result = expectLater(
        publish(
          rollback: mode == 'rollback',
          member: mode == 'foreign' ? 'other' : 'm',
        ),
        throwsStateError,
      );
      current = mode != 'stale';
      event(1, 'compactionPermit', {'permit': 'p'});
      await Future<void>.delayed(Duration.zero);
      if (mode == 'wrong-id') {
        event(2, 'compactionPublished', {'permit': 'p', 'nodeId': 10});
      } else if (mode == 'no-receipt') {
        event(2, 'complete');
      } else {
        expect(frames.any((f) => f['action'] == 'published'), isFalse);
      }
      await result;
      expect(writes, mode == 'stale' ? 0 : 1);
    });
  }

  test(
    'production disconnect never selects the standalone comparator',
    () async {
      HostCompaction.requireHost();
      host.disconnect();
      await expectLater(HostCompaction.summaryWins(20, 10), throwsStateError);
    },
  );
}
