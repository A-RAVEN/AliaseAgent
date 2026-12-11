import 'dart:convert';

import 'package:alias_agent/services/compaction/request_budget.dart';
import 'package:alias_agent/services/group_reaction.dart';
import 'package:flutter_test/flutter_test.dart';

import 'group_harness.dart';

RequestBudget measure(
  String system,
  String tools,
  String messages,
  int window,
) => RequestBudget.estimate(
  contextWindow: window,
  thinkingMode: 'disabled',
  systemPrompt: system,
  toolsJson: tools,
  messages: (jsonDecode(messages) as List).cast<Map<String, dynamic>>(),
);

void main() {
  for (final sample in [
    (2000, 0, false),
    (8192, 0, true),
    (8192, 20000, false),
  ]) {
    final (window, padding, fits) = sample;
    test(
      'dispatch from assembled candidate C=$window system padding=$padding',
      () async {
        final h = await GroupHarness.create(window: window);
        addTearDown(h.dispose);
        final m = await h.addMember('A');
        await h.groups.updateGroupSettings(
          h.group.id,
          commonNotes: 'X' * padding,
        );
        final a = await h.groups.ensureMemberAgent(m);
        h.queueFinal('ok');
        final result = await a.send('fixed');
        final sent = h.support.sidecar.sendRequests;
        expect(result.isCompleted, fits);
        expect(sent.length, fits ? 1 : 0);
        if (fits) {
          final r = sent.single;
          final budget = measure(
            r.systemPrompt,
            r.toolsJson,
            r.messagesJson,
            window,
          );
          expect(budget.inputTokens, lessThanOrEqualTo(4096));
          expect(budget.reservedOutputTokens, 4096);
        } else {
          expect(result.error, contains('输出预留 4096'));
          expect(result.error, contains('窗口 $window'));
          expect(result.error, contains('超出'));
        }
      },
    );
  }

  for (final recoverable in [true, false]) {
    test(
      'paused group step retains disjoint history and live tail, recoverable=$recoverable',
      () async {
        const window = 16000;
        final h = await GroupHarness.create(window: window);
        addTearDown(h.dispose);
        final m = await h.addMember('A');
        final other = await h.addMember('B');
        await h.seedPrivateRow(
          memberId: other.id,
          marker: 'other-secret-marker',
        );
        final agent = await h.groups.ensureMemberAgent(m);
        final wire = h.support.sidecar;
        wire.stubReadFile(jsonEncode({'ok': true, 'content': 'E' * 18000}));
        void tool(String name, String id, Map<String, dynamic> args) =>
            wire.queueToolCall(
              jsonEncode({
                'type': 'tool_use',
                'id': id,
                'name': name,
                'input': args,
              }),
            );
        tool('write_file', 'write-once', {
          'path': 'report.txt',
          'content': 'ok',
        });
        tool('read_file', 'read-once', {'path': 'evidence.txt'});
        tool('list_dir', 'list-once', {'path': '.'});
        wire.queueDone(stopReason: 'tool_use');
        h.queueFinal('missing submission');
        for (var i = 0; i < 4; i++) {
          tool('group_react', 'invalid-$i', {'pass': 'bad', 'message': ''});
          wire.queueDone(stopReason: 'tool_use');
        }
        final paused = await agent.send('user-once', reaction: true);
        expect(paused.canRetryCorrection, isTrue, reason: paused.error);
        final before = wire.sendRequests.length;
        final previous = wire.sendRequests.last;
        expect(previous.messagesJson, contains('E' * 18000));
        final previousBudget = measure(
          previous.systemPrompt,
          previous.toolsJson,
          previous.messagesJson,
          window,
        );
        // Add enough fixed input to exceed the old budget. The smaller change
        // fits once the existing tool preview replaces the full result.
        final spare =
            window -
            previousBudget.inputTokens -
            previousBudget.reservedOutputTokens;
        await h.groups.updateGroupSettings(
          h.group.id,
          commonNotes: 'X' * (recoverable ? (spare + 500) * 4 : window * 4),
        );
        h.queuePass();
        final result = await paused.resumeProtocolStep!();
        expect(result.isFailed, !recoverable, reason: result.error);
        expect(wire.sendRequests.length, before + (recoverable ? 1 : 0));
        expect(result.canRetryCorrection, isFalse);
        expect(wire.countOf('write_file'), 1);
        expect(wire.countOf('read_file'), 1);
        expect(wire.countOf('list_dir'), 1);
        final rows = await h.support.messageRepo.queryBySession(h.group.id);
        expect(rows.where((row) => row.content == 'user-once'), hasLength(1));
        expect(
          rows.where((row) => row.toolCallsJson?.contains('E' * 18000) == true),
          hasLength(1),
        );
        if (!recoverable) {
          expect(result.error, contains('上下文容量不足'));
          return;
        }
        final body = wire.sendRequests.last.messagesJson;
        expect(body, isNot(contains('other-secret-marker')));
        expect(body, contains('tool_result body elided'));
        expect('user-once'.allMatches(body), hasLength(1));
        final msgs = jsonDecode(body) as List;
        expect(
          msgs.where((m) => m['content'] == kGroupReactReminder),
          hasLength(1),
        );
        final blocks = [
          for (final m in msgs)
            if (m['content'] is List) ...m['content'] as List,
        ];
        final ids = [
          'write-once',
          'read-once',
          'list-once',
          for (var i = 0; i < 4; i++) 'invalid-$i',
        ];
        expect(
          blocks.where((b) => b['type'] == 'tool_use').map((b) => b['id']),
          ids,
        );
        expect(
          blocks
              .where((b) => b['type'] == 'tool_result')
              .map((b) => b['tool_use_id']),
          ids,
        );
        for (final id in ids) {
          expect(
            blocks.indexWhere((b) => b['id'] == id),
            lessThan(blocks.indexWhere((b) => b['tool_use_id'] == id)),
          );
        }
      },
    );
  }

  for (final error in [
    'API returned HTTP 400 — context_length_exceeded',
    'API returned HTTP 400 — Unknown tool name: context_length_exceeded',
    'API returned HTTP 400 — invalid messages',
    'API returned HTTP 401 — unauthorized',
    'API returned HTTP 429 — quota exhausted',
    'connection lost mid-stream',
  ]) {
    test('provider response retains attribution: $error', () async {
      final h = await GroupHarness.create(window: 32000);
      addTearDown(h.dispose);
      final m = await h.addMember('A');
      final a = await h.groups.ensureMemberAgent(m);
      final wire = h.support.sidecar;
      wire.stubReadFile(jsonEncode({'ok': true, 'content': 'F' * 16000}));
      wire.queueToolCall(
        '{"type":"tool_use","id":"only-read","name":"read_file","input":{"path":"file.txt"}}',
      );
      wire.queueDone(stopReason: 'tool_use');
      wire.queueDone(code: -1, error: error);
      h.queueFinal('ok');
      final result = await a.send('read once');
      final retry = error == 'API returned HTTP 400 — context_length_exceeded';
      expect(wire.sendRequests, hasLength(retry ? 3 : 2));
      expect(wire.countOf('read_file'), 1);
      expect(result.isCompleted, retry);
      if (retry) {
        final original = wire.sendRequests[1];
        final smaller = wire.sendRequests[2];
        expect(
          measure(
            smaller.systemPrompt,
            smaller.toolsJson,
            smaller.messagesJson,
            32000,
          ).inputTokens,
          lessThan(
            measure(
              original.systemPrompt,
              original.toolsJson,
              original.messagesJson,
              32000,
            ).inputTokens,
          ),
        );
      } else {
        expect(result.error, error);
      }
    });
  }

  test(
    'an output limit keeps the provider completion and sends no capacity retry',
    () async {
      final h = await GroupHarness.create();
      addTearDown(h.dispose);
      final member = await h.addMember('A');
      final a = await h.groups.ensureMemberAgent(member);
      h.support.sidecar
        ..queueChunk('partial answer')
        ..queueDone(stopReason: 'max_tokens');
      final result = await a.send('hi');
      expect(result.finalText, 'partial answer');
      expect(h.support.sidecar.sendRequests, hasLength(1));
    },
  );

  test(
    'provider overflow without a smaller candidate retains the original failure',
    () async {
      final h = await GroupHarness.create();
      addTearDown(h.dispose);
      final member = await h.addMember('A');
      final a = await h.groups.ensureMemberAgent(member);
      const reason = 'API returned HTTP 400 — prompt is too long';
      h.support.sidecar.queueDone(code: -1, error: reason);
      expect((await a.send('hi')).error, reason);
      expect(h.support.sidecar.sendRequests, hasLength(1));
    },
  );
}
