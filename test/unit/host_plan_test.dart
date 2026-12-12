import 'dart:convert';
import 'dart:io';

import 'package:alias_agent/core/host_execution.dart';
import 'package:alias_agent/models/message.dart';
import 'package:alias_agent/services/compaction/compaction_plan.dart';
import 'package:alias_agent/services/compaction/host_plan.dart';
import 'package:alias_agent/services/compaction/request_budget.dart';
import 'package:flutter_test/flutter_test.dart';

// The Rust unit test feeds the exact same request objects to decide().
final _fixture =
    jsonDecode(
          File(
            'rust/core-host/tests/fixtures/compaction_plan.json',
          ).readAsStringSync(),
        )
        as Map<String, dynamic>;

void _install(
  Map<String, dynamic> Function(String, Map<String, dynamic>) answer,
) {
  late HostExecution host;
  HostExecution.active = host = HostExecution('fixture', (frame) {
    if (frame['action'] != 'start') return;
    final payload = frame['payload'] as Map<String, dynamic>;
    final args = payload['arguments'] as Map<String, dynamic>;
    final result = answer(
      args['method'] as String,
      args['args'] as Map<String, dynamic>,
    );
    for (final (sequence, event) in [
      (1, {'kind': 'compactionResult', 'result': result}),
      (2, {'kind': 'complete'}),
    ]) {
      host.receive({
        'generation': host.generation,
        'run': frame['run'],
        'sequence': sequence,
        'event': event,
      });
    }
  });
  addTearDown(host.disconnect);
}

void main() {
  test(
    'image and tool render dimensions match the hosted budget fixture',
    () async {
      final image = {
        'type': 'image',
        'source': {
          'type': 'base64',
          'media_type': 'image/png',
          'data': 'AAAA' * 10000,
        },
      };
      final messages = <Map<String, dynamic>>[
        {
          'role': 'user',
          'content': [
            {'type': 'text', 'text': '🧭我的任务'},
            image,
          ],
        },
        {
          'role': 'assistant',
          'content': [
            {'type': 'thinking', 'thinking': '检查', 'signature': 'abc'},
            {
              'type': 'tool_use',
              'id': 'T',
              'name': 'read_image',
              'input': {'path': '图'},
            },
          ],
        },
        {
          'role': 'user',
          'content': [
            {
              'type': 'tool_result',
              'tool_use_id': 'T',
              'content': [
                image,
                {'type': 'text', 'text': '完成'},
              ],
            },
          ],
        },
      ];
      Future<RequestBudget> estimate() => RequestBudget.estimateAsync(
        contextWindow: 8193,
        thinkingMode: 'summary',
        systemPrompt: '执行🧭任务',
        toolsJson: '[{ "name": "read_image", "description": "读取🧭" }]',
        messages: messages,
        measuredSummaryAdjustment: -7,
      );
      final baseline = await estimate();
      final budget = _fixture['budget'];
      _install((method, args) {
        expect(method, 'plan.budget');
        expect(args, budget['args']);
        return budget['result'] as Map<String, dynamic>;
      });
      final hosted = await estimate();
      expect(hosted.diagnostic, baseline.diagnostic);
      expect(hosted.fits, baseline.fits);
    },
  );

  test(
    'host preserves projected indices, complete tool rows and closed identity',
    () async {
      final history = [
        for (final seq in [1, 3, 5, 7, 8, 9, 11, 13, 14, 15])
          Message(
            id: 'm$seq',
            seq: seq,
            sessionId: 's',
            role: seq == 8 ? 'assistant' : 'user',
            content: seq == 8 ? '' : '12345',
            toolCallsJson: seq == 8 ? '[]' : null,
            createdAt: seq,
          ),
      ];
      const closed = [
        ClosedSummary(
          level: 1,
          coveredMinSeq: 1,
          coveredMaxSeq: 3,
          tokenCost: 3,
        ),
      ];
      Future<CompactionPlan> build() => HostPlan.buildTree(
        history: history,
        maxContextTokens: 40,
        closed: closed,
        coverageFloorSeq: 3,
      );
      final baseline = await build();
      final bands = await HostPlan.bands(history, 40, null);
      final tree = _fixture['tree'];
      _install((method, args) {
        expect(args['history'], tree['args']['history']);
        switch (method) {
          case 'plan.tree':
            expect(args, tree['args']);
            return tree['result'] as Map<String, dynamic>;
          case 'plan.seam':
            return _fixture['seam'] as Map<String, dynamic>;
          case 'plan.bands':
            return _fixture['bands'] as Map<String, dynamic>;
          default:
            throw StateError(method);
        }
      });
      final inputs = await HostPlan.resolveFoldSeamInputs(
        history: history,
        maxContextTokens: 40,
        closed: closed,
        coverageFloorSeq: 3,
      );
      final hosted = await build();
      final projected = await HostPlan.bands(history, 40, null);
      expect(projected.threshold, bands.threshold);
      expect(projected.level1, bands.level1);
      expect(projected.level2, bands.level2);
      expect(inputs!.far, baseline.folded.skip(2));
      expect(inputs.k, 3);
      expect(hosted.shouldCompact, baseline.shouldCompact);
      expect(hosted.projectedTokens, baseline.projectedTokens);
      expect(hosted.segments.first.reuse, same(closed.single));
      expect(
        hosted.segments.map((s) => s.messages),
        baseline.segments.map((s) => s.messages),
      );
      expect(hosted.verbatim, baseline.verbatim);
    },
  );

  test('a malformed group cannot promote a verbatim fallback', () async {
    _install(
      (method, args) => {
        'group': {'start': 0, 'count': 1},
      },
    );
    await expectLater(
      HostPlan.l2Group([
        (
          segment: const CompactionSegment(
            messages: [],
            summary: true,
            verbatimAtLevel: true,
          ),
          tokens: 100,
          span: (oldest: 0, newest: 0),
          attempted: false,
        ),
      ], 10),
      throwsStateError,
    );
  });
}
