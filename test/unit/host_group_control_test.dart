import 'dart:async';

import 'package:alias_agent/core/host_execution.dart';
import 'package:alias_agent/core/host_group_control.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  late List<Map<String, Object>> frames;
  late HostExecution host;
  late HostGroupControl group;
  late int sequence;

  void event(Map<String, dynamic> event) {
    host.receive({
      'generation': 'core1',
      'run': '1',
      'sequence': ++sequence,
      'event': event,
    });
  }

  setUp(() {
    frames = [];
    sequence = 0;
    HostExecution.active = host = HostExecution('core1', frames.add);
    group = HostGroupControl.open('group1', 'epoch1')!;
  });
  tearDown(() => host.disconnect());

  test(
    'closed pipe during abort preserves the original error for queued callers',
    () async {
      host.disconnect();
      HostExecution.active = host = HostExecution('core1', (frame) {
        if (frame['action'] == 'cancel') throw StateError('closed pipe');
        frames.add(frame);
      });
      group = HostGroupControl.open('g', 'epoch')!;
      final a = expectLater(
        group.call('next', {}),
        throwsA(
          isA<StateError>().having(
            (e) => e.message,
            'message',
            'invalid_group_host_reply',
          ),
        ),
      );
      final b = expectLater(group.call('next', {}), throwsStateError);
      event({'kind': 'groupReply', 'id': 8, 'result': {}});
      await Future.wait([a, b]);
    },
  );

  test('ordered group calls drain before a graceful finish', () async {
    expect(frames.single['payload'], {
      'operation': 'group.chain',
      'arguments': {'groupId': 'group1', 'chainEpoch': 'epoch1'},
    });
    final first = group.call('admit', {});
    final second = group.call('next', {});
    final closing = group.close();
    expect(frames.map((f) => f['action']), ['start', 'group']);
    event({
      'kind': 'groupReply',
      'id': 1,
      'result': {'accepted': true},
    });
    expect(await first, {'accepted': true});
    expect(frames.where((f) => f['action'] == 'group').length, 2);
    event({
      'kind': 'groupReply',
      'id': 2,
      'result': {'done': true},
    });
    expect(await second, {'done': true});
    expect(frames.any((f) => f['action'] == 'finish'), true);
    event({'kind': 'complete'});
    await closing;
  });

  test(
    'an unrelated reply fails both waiters and cancels only this run',
    () async {
      final a = expectLater(group.call('next', {}), throwsStateError);
      final b = expectLater(group.call('next', {}), throwsStateError);
      event({'kind': 'groupReply', 'id': 5, 'result': {}});
      await Future.wait([a, b]);
      expect(frames.where((f) => f['action'] == 'cancel').length, 1);
      await expectLater(group.close(), throwsStateError);
    },
  );
  test(
    'parking drains the acknowledgement and requires a clean terminal event',
    () async {
      final parked = group.park();
      expect((frames.last['payload'] as Map)['method'], 'park');
      event({
        'kind': 'groupReply',
        'id': 1,
        'result': {'parked': true},
      });
      event({'kind': 'error', 'code': 'worker_disconnected'});
      await expectLater(parked, throwsStateError);
      final attached = HostGroupControl.open('group1', 'epoch1', resume: true)!;
      expect((frames.last['payload'] as Map)['arguments'], {
        'groupId': 'group1',
        'chainEpoch': 'epoch1',
        'resume': true,
      });
      attached.cancelTransport();
    },
  );
}
