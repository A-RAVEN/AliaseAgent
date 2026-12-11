import 'dart:convert';

import 'package:alias_agent/models/agent_type_config.dart';
import 'package:alias_agent/models/message.dart';
import 'package:alias_agent/services/compaction/compaction_plan.dart';
import 'package:alias_agent/services/compaction/model_summary_provider.dart';
import 'package:alias_agent/services/compaction/request_budget.dart';
import 'package:alias_agent/services/compaction/summary_provider.dart';
import 'package:alias_agent/services/compaction/summary_perspective.dart';
import 'package:alias_agent/services/compaction/summary_reference.dart';
import 'package:alias_agent/services/context_estimator.dart';
import 'package:alias_agent/services/group_view_projection.dart';
import 'package:alias_agent/services/tool_result_text.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter_test/flutter_test.dart';

import 'group_harness.dart';

typedef _WireRequest = ({
  String handle,
  String systemPrompt,
  String messagesJson,
  String toolsJson,
});

const _window = 10000;
const _l2Marker = 'existing L2 proof';
const _l2Cost = 45;
const _l1Text = 'rolled-up copy';
const _bodyLength = 8001;
const _path = 'evidence.txt';

RequestBudget _budget(
  _WireRequest request, {
  List<Map<String, dynamic>>? messages,
  int summaryAdjustment = 0,
}) => RequestBudget.estimate(
  contextWindow: _window,
  thinkingMode: 'disabled',
  systemPrompt: request.systemPrompt,
  toolsJson: request.toolsJson,
  messages: messages ?? _messages(request),
  measuredSummaryAdjustment: summaryAdjustment,
);

List<Map<String, dynamic>> _messages(_WireRequest request) =>
    (jsonDecode(request.messagesJson) as List).cast<Map<String, dynamic>>();

List<Map<String, dynamic>> _withoutL2(_WireRequest request) => [
  for (final message in _messages(request))
    if (message['content'] case final List blocks)
      if (blocks.any(
        (block) => !(block['text'] as String? ?? '').contains(_l2Marker),
      ))
        {
          ...message,
          'content': [
            for (final block in blocks)
              if (!(block['text'] as String? ?? '').contains(_l2Marker)) block,
          ],
        }
      else
        ...<Map<String, dynamic>>[]
    else
      message,
];

String _resultBody(_WireRequest request) {
  final blocks = _messages(request).expand((m) => m['content'] as List);
  final result = blocks.singleWhere((b) => b['tool_use_id'] == 'only-read');
  return result['content'] as String;
}

class _NearSizeSummary extends FakeSummaryProvider {
  int folds = 0;
  late String memberId;

  @override
  Future<SummaryResult> summarize({
    required List<Message> folded,
    required AgentTypeConfig config,
    List<SummaryReference> reference = const [],
    String? sessionId,
    String? systemPromptSuffix,
  }) async {
    folds++;
    final tokens = CompactionEngine.rawTokens(folded) - 1;
    // Make the projected text itself near the raw size. Structured generation
    // usage decides the fold, while dispatch accounts for the rendered text.
    final text = '$_l1Text ${folded.first.seq}'.padRight(tokens * 4, 'O');
    final perspective = SummaryPerspective.fromParts(
      memberId: memberId, name: 'A', parts: [text],
    );
    return SummaryResult(text: text, tokens: tokens, perspective: perspective);
  }

  @override
  Future<SummaryResult> summarizeText({
    required String text,
    required AgentTypeConfig config,
    String? sessionId,
  }) async => throw StateError('roll-up unavailable in this fixture');
}

Future<_WireRequest> _toolRound({
  required int padding,
  required bool expectL2,
  bool restoreL2 = false,
}) async {
  final h = await GroupHarness.create(
    window: _window,
    thresholdPercent: 2,
    waitPercent: 99,
    tools: ['read_file'],
    summaryProvider: FakeSummaryProvider(text: 'F' * 20000),
  );
  try {
    final member = await h.addMember('A');
    await h.seedHistory(count: 13, chars: 240);
    final history = await h.support.messageRepo.queryBySession(h.group.id);
    final view = GroupViewProjection.project(
      raw: history,
      memberId: member.id,
      displayNames: {member.id: member.name},
    );
    await h.summaryNodeRepo.publish(
      sessionId: h.group.id,
      memberId: member.id,
      level: 2,
      sources: view.messages.take(2).toList(),
      summaryJson: jsonEncode({
        'role': 'user',
        'content': [
          {'type': 'text', 'text': _l2Marker},
        ],
      }),
      tokenCost: _l2Cost,
      model: 'test-model',
      isCurrent: () => true,
    );
    await h.groups.updateGroupSettings(h.group.id, commonNotes: 'P' * padding);
    final agent = await h.groups.ensureMemberAgent(member);
    final wire = h.support.sidecar;
    wire.stubReadFile(jsonEncode({'ok': true, 'content': 'R' * _bodyLength}));
    void queueRead(String id) {
      wire.queueToolCall(
        jsonEncode({
          'type': 'tool_use',
          'id': id,
          'name': 'read_file',
          'input': {'path': _path},
        }),
      );
      wire.queueDone(stopReason: 'tool_use');
    }

    queueRead('only-read');
    if (restoreL2) {
      queueRead('next-read');
      wire.gateNextSend();
      wire.gateNextSend();
    }
    h.queueFinal('ok');
    final send = agent.send('read once');
    if (restoreL2) {
      Future<void> waitForRequest(int count) async {
        final deadline = DateTime.now().add(const Duration(seconds: 5));
        while (wire.sendRequests.length < count ||
            wire.awaitingGateCount == 0) {
          if (DateTime.now().isAfter(deadline)) {
            fail('Timed out waiting for tool turn $count');
          }
          await Future<void>.delayed(const Duration(milliseconds: 5));
        }
      }

      try {
        await waitForRequest(1);
        wire.releaseGate();
        await waitForRequest(2);
        // The omitted L2 now fits: the group step is unchanged, while the
        // fixed prompt shrinks and the next tool returns only a short result.
        await h.groups.updateGroupSettings(h.group.id, commonNotes: 'P' * 4);
        wire.stubReadFile(
          jsonEncode({'ok': true, 'content': 'next small result'}),
        );
      } finally {
        wire.releaseGate();
      }
    }
    final result = await send;
    expect(result.isCompleted, isTrue, reason: result.error);
    expect(wire.countOf('read_file'), restoreL2 ? 2 : 1);
    expect(wire.sendRequests, hasLength(restoreL2 ? 3 : 2));
    expect(wire.sendRequests.first.messagesJson, contains(_l2Marker));
    final sent = wire.sendRequests[1];
    expect(sent.messagesJson.contains(_l2Marker), expectL2);
    if (restoreL2) {
      final next = wire.sendRequests[2];
      expect(_l2Marker.allMatches(next.messagesJson), hasLength(1));
      expect(next.messagesJson, contains('next small result'));
      expect(_resultBody(next), _resultBody(sent));
      final budget = _budget(
        next,
        summaryAdjustment: _l2Cost - ContextEstimator.estimateTokens(_l2Marker),
      );
      expect(budget.fits, isTrue);
      debugPrint(
        '[candidate regression] later continuation with L2 I=${budget.inputTokens}',
      );
    }
    return sent;
  } finally {
    await h.dispose();
  }
}

void main() {
  test(
    'a growing 8001-character tool preview cannot mask a fitting L2 omission',
    () async {
      final baseline = await _toolRound(padding: 4, expectL2: true);
      final body = _resultBody(baseline);
      expect(body.length, _bodyLength);
      final preview = elideOversizedToolResult(
        name: 'read_file',
        path: _path,
        body: body,
      );
      expect(preview.length, greaterThan(body.length));

      final withoutL2 = _withoutL2(baseline);
      final fitsWithoutL2 = _budget(baseline, messages: withoutL2);
      final padding =
          (_window -
              fitsWithoutL2.inputTokens -
              fitsWithoutL2.reservedOutputTokens) *
          4;
      expect(padding, greaterThan(0));
      final sent = await _toolRound(
        padding: 4 + padding,
        expectL2: false,
        restoreL2: true,
      );
      expect(_resultBody(sent), body);
      final exact = _budget(sent);
      expect(exact.inputTokens + exact.reservedOutputTokens, _window);
      final previewBody = sent.messagesJson.replaceFirst(
        jsonEncode(body),
        jsonEncode(preview),
      );
      expect(previewBody, isNot(sent.messagesJson));
      final previewBudget = _budget(
        sent,
        messages: (jsonDecode(previewBody) as List)
            .cast<Map<String, dynamic>>(),
      );
      final withL2 = _budget(
        sent,
        messages: _messages(baseline),
        summaryAdjustment: _l2Cost - ContextEstimator.estimateTokens(_l2Marker),
      );
      expect(previewBudget.fits, isFalse);
      expect(withL2.fits, isFalse);
      debugPrint(
        '[candidate regression] L2 retained I=${withL2.inputTokens}, '
        'preview without L2 I=${previewBudget.inputTokens}, '
        'original result without L2 I=${exact.inputTokens}',
      );
    },
  );

  test(
    'an optional soft-wait fold cannot replace the fitting original candidate',
    () async {
      Future<({_WireRequest request, int adjustment})> send({
        required int padding,
        required int waitPercent,
        required bool expectFold,
      }) async {
        final summary = _NearSizeSummary();
        final h = await GroupHarness.create(
          window: _window,
          thresholdPercent: 1,
          waitPercent: waitPercent,
          tools: [],
          summaryProvider: summary,
        );
        try {
          final member = await h.addMember('A');
          summary.memberId = member.id;
          await h.support.messageRepo.insert(
            sessionId: h.group.id,
            role: 'user',
            content: 'old source ${'O' * 440}',
          );
          await h.seedHistory(
            count: 2,
            chars: 240,
            authorOf: (i) => i == 0 ? member.id : null,
          );
          await h.groups.updateGroupSettings(
            h.group.id,
            commonNotes: 'P' * padding,
          );
          final agent = await h.groups.ensureMemberAgent(member);
          h.queueFinal('ok');
          final result = await agent.send('continue');
          expect(result.isCompleted, isTrue, reason: result.error);
          expect(summary.folds > 0, expectFold);
          final nodes = await h.summaryNodeRepo.queryAllBySession(h.group.id);
          final request = h.support.sidecar.sendRequests.single;
          if (expectFold) {
            expect(nodes, isNotEmpty);
            expect(nodes.every((node) => node.level == 1), isTrue);
          }
          var adjustment = 0;
          for (final node in nodes) {
            final stored =
                jsonDecode(node.summaryJson!) as Map<String, dynamic>;
            final text =
                ((stored['content'] as List).single as Map)['text'] as String;
            if (request.messagesJson.contains(text)) {
              adjustment +=
                  node.tokenCost! - ContextEstimator.estimateTokens(text);
            }
          }
          return (request: request, adjustment: adjustment);
        } finally {
          await h.dispose();
        }
      }

      final baseline = await send(
        padding: 4,
        waitPercent: 99,
        expectFold: false,
      );
      final budget = _budget(baseline.request);
      final padding =
          (_window - budget.inputTokens - budget.reservedOutputTokens) * 4;
      const probeSlack = 64;
      final foldedProbe = await send(
        padding: 4 + padding - probeSlack * 4,
        waitPercent: 50,
        expectFold: true,
      );
      expect(foldedProbe.request.messagesJson, contains(_l1Text));

      final sent = await send(
        padding: 4 + padding,
        waitPercent: 50,
        expectFold: true,
      );
      expect(sent.request.messagesJson, baseline.request.messagesJson);
      final dispatched = _budget(sent.request);
      final folded = _budget(
        sent.request,
        messages: _messages(foldedProbe.request),
        summaryAdjustment: foldedProbe.adjustment,
      );
      expect(folded.fits, isFalse);
      debugPrint(
        '[candidate regression] original I=${dispatched.inputTokens}, '
        'folded I=${folded.inputTokens}',
      );
      expect(dispatched.inputTokens, greaterThan(5000));
      expect(dispatched.inputTokens + dispatched.reservedOutputTokens, _window);
    },
  );
}
