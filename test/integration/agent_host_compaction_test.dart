import 'dart:async';

import 'package:alias_agent/core/host_execution.dart';
import 'package:flutter_test/flutter_test.dart';

import 'group_harness.dart';

enum _Outcome { confirmed, wrongReceipt, cancelled, stale, overflow }

/// A scripted worker pipe, with a deliberately tiny fold on a large context
/// window. Only the host requests this fold. The agent, projection, SQLite
/// writer, invalidation trigger and final wire serialization are real.
class _Pipe {
  _Pipe(this.outcome, this.cancel, this.invalidate) {
    HostExecution.active = host = HostExecution('test-generation', _write);
  }

  final _Outcome outcome;
  final void Function() cancel;
  final Future<void> Function() invalidate;
  late final HostExecution host;
  final plans = <bool>[];
  final recoveries = <Map<String, dynamic>>[];
  final permits = <Map<String, dynamic>>[];
  final receipts = <int>[];
  final unexpected = <String>[];

  void _write(Map<String, Object> frame) {
    final action = frame['action'];
    if (action == 'ack') return;
    final payload = frame['payload'] as Map<String, dynamic>;
    void event(int sequence, Map<String, dynamic> data) {
      host.receive({
        'generation': host.generation,
        'run': frame['run'],
        'sequence': sequence,
        'event': data,
      });
    }

    if (action == 'cancel') {
      event(2, {'kind': 'complete'});
      return;
    }
    if (action == 'published') {
      receipts.add(payload['nodeId'] as int);
      event(2, {
        'kind': 'compactionPublished',
        'permit': payload['permit'],
        'nodeId': outcome == _Outcome.wrongReceipt ? -1 : receipts.single,
      });
      event(3, {'kind': 'complete'});
      return;
    }
    final args = payload['arguments'] as Map<String, dynamic>;
    if (payload['operation'] == 'compaction.publish') {
      permits.add(args);
      if (outcome == _Outcome.cancelled) cancel();
      event(1, {'kind': 'compactionPermit', 'permit': 'test-permit'});
      return;
    }
    final method = args['method'] as String;
    final values = args['args'] as Map<String, dynamic>;
    void respond(Map<String, dynamic> result) {
      event(1, {'kind': 'compactionResult', 'result': result});
      event(2, {'kind': 'complete'});
    }

    switch (method) {
      case 'plan.tree':
        final generate = values['generate'] as bool;
        plans.add(generate);
        final end = (values['history'] as List).length;
        respond({
          'segments': [
            if (generate) {'start': 0, 'end': 2, 'summary': true},
            {'start': generate ? 2 : 0, 'end': end, 'summary': false},
          ],
          'projectedTokens': 100,
          'shouldCompact': generate,
          'choices': [],
        });
      case 'plan.budget':
        respond({
          'systemTokens': 100,
          'toolTokens': 100,
          'messageTokens': 100,
          'imageCount': 0,
          'imageTokens': 0,
          'reservedOutputTokens': 4096,
          'outputSource': 'explicitLimit',
          'inputTokens': 300,
          'excessTokens': 0,
          'fits': true,
        });
      case 'recovery':
        recoveries.add(values);
        void finish() =>
            respond({'needed': values['rejected'] != null, 'omitIndex': -1});
        if (outcome == _Outcome.stale && recoveries.length == 2) {
          unawaited(invalidate().then((_) => finish()));
        } else {
          finish();
        }
      case 'plan.wait':
        respond({'wait': true});
      case 'shorter':
        respond({'wins': true});
      case 'plan.bands':
        final n = (values['history'] as List).length;
        respond({
          'threshold': 1,
          'level1': List.filled(n, true),
          'level2': List.filled(n, false),
        });
      case 'plan.l2':
        respond({'group': null});
      default:
        unexpected.add(method);
        throw StateError('Unexpected host method $method');
    }
  }
}

void main() {
  for (final outcome in _Outcome.values) {
    test(
      'member request obeys hosted compaction and publication ${outcome.name}',
      () async {
        final h = await GroupHarness.create();
        addTearDown(h.dispose);
        final member = await h.addMember('甲');
        final other = await h.addMember('乙');
        final repo = h.support.messageRepo;
        final first = await repo.insert(
          sessionId: h.group.id,
          role: 'user',
          content: 'original-one ${'A' * 120}',
        );
        await h.seedPrivateRow(memberId: other.id, marker: 'private-secret');
        final last = await repo.insert(
          sessionId: h.group.id,
          role: 'user',
          content: 'original-two ${'B' * 120}',
        );
        final agent = await h.groups.ensureMemberAgent(member);
        final pipe = _Pipe(
          outcome,
          agent.cancel,
          () => repo.updateToolCalls(first.id, '[]'),
        );
        addTearDown(pipe.host.disconnect);
        h.support.summary.text = 'hosted-summary';
        const overflow = 'API returned HTTP 400 — context_length_exceeded';
        if (outcome == _Outcome.overflow) {
          h.support.sidecar.queueDone(code: -1, error: overflow);
        } else {
          h.queueFinal('ok');
        }
        final result = await agent.send('live-user');
        final sent = h.support.sidecar.sendRequests;
        final nodes = await h.summaryNodeRepo.queryBySession(
          h.group.id,
          memberId: member.id,
        );
        expect(pipe.unexpected, isEmpty);
        expect(pipe.plans, [false, true]);
        expect(pipe.permits.single['memberId'], member.id);
        expect(pipe.permits.single['seqs'], [first.seq, last.seq]);
        if (outcome == _Outcome.cancelled) {
          expect(result.isCancelled, isTrue);
          expect(nodes, isEmpty);
          expect(pipe.receipts, isEmpty);
          expect(sent, isEmpty);
          return;
        }
        if (outcome == _Outcome.stale) {
          expect(nodes, isEmpty);
          expect(pipe.receipts, hasLength(1));
          expect(result.error, contains('摘要已失效'));
          expect(sent, isEmpty);
          return;
        }
        expect(pipe.receipts, [nodes.single.id]);
        final body = sent.single.messagesJson;
        expect(body, contains('live-user'));
        expect(body, isNot(contains('private-secret')));
        final confirmed = outcome != _Outcome.wrongReceipt;
        expect(body.contains('hosted-summary'), confirmed);
        expect(body.contains('original-one'), !confirmed);
        expect(body.contains('original-two'), !confirmed);
        if (outcome == _Outcome.overflow) {
          expect(result.error, overflow);
          expect(pipe.recoveries.last['rejected'], 300);
          expect(pipe.recoveries.last['levels'], [1, 0]);
        } else {
          expect(result.isCompleted, isTrue, reason: result.error);
        }
      },
    );
  }
}
