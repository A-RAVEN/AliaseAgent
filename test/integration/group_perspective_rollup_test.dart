import 'dart:convert';

import 'package:alias_agent/models/app_config.dart';
import 'package:alias_agent/models/provider_config.dart';
import 'package:alias_agent/services/compaction/model_summary_provider.dart';
import 'package:alias_agent/services/compaction/summary_perspective.dart';
import 'package:alias_agent/services/compaction/summary_provider.dart';
import 'package:alias_agent/services/context_estimator.dart';
import 'package:alias_agent/services/provider_resolver.dart';
import 'package:flutter_test/flutter_test.dart';

import 'group_harness.dart';
import 'helpers/fake_sidecar.dart';

void main() {
  for (final mode in ['rewrite', 'equal-cost', 'legacy', 'damaged']) {
    test(
      'group L2 $mode survives rename, storage and tool continuation',
      () async {
        final summarizer = FakeSidecar();
        const fixture = ['完成了计划。用户原话：你[小林]。'];
        final result = jsonEncode([
          {'self': '你'},
          ...fixture,
        ]);
        for (var i = 0; i < 80; i++) {
          summarizer
            ..queueChunk(result)
            ..queueDone(
              stopReason: 'end_turn',
              outputTokens: mode == 'equal-cost' ? 600 : 30,
            );
        }
        final h = await GroupHarness.create(
          window: 10000,
          waitPercent: 5,
          thresholdPercent: 5,
          summaryProvider: ModelSummaryProvider(
            sidecar: summarizer,
            resolver: ProviderResolver(
              const AppConfig(
                version: 1,
                providers: {
                  'test-provider': ProviderConfig(
                    apiKey: 'fixture',
                    baseUrl: '',
                  ),
                },
              ),
            ),
          ),
        );
        addTearDown(h.dispose);
        final member = await h.addMember('小林');
        await h.seedHistory(
          count: 80,
          authorOf: (i) => i.isEven ? null : member.id,
        );
        final group = h.group.id;
        final rows = await h.support.messageRepo.queryBySession(group);
        const oldBody = '用户写道：你[小林]保留原样。';
        final docs = <String>[];
        for (var i = 0; i < 2; i++) {
          final p = SummaryPerspective.fromParts(
            memberId: member.id,
            name: '小林',
            parts: [
              {'self': '你'},
              '认领第$i 项。用户原话：你[小林]。',
            ],
          );
          final opaque = i == 0 && (mode == 'legacy' || mode == 'damaged');
          final document = jsonEncode({
            'role': 'user',
            'content': [
              {'type': 'text', 'text': opaque ? oldBody : p.text},
            ],
            if (!opaque || mode == 'damaged') 'perspective': p.toJson(),
          });
          docs.add(document);
          await h.summaryNodeRepo.publish(
            sessionId: group,
            memberId: member.id,
            level: 1,
            sources: rows.sublist(i * 10, (i + 1) * 10),
            summaryJson: document,
            tokenCost: 300,
            model: 'fixture',
            isCurrent: () => true,
          );
        }
        await h.groups.updateMember(
          groupId: group,
          memberId: member.id,
          name: '小岚',
        );
        h.queueToolTurn(
          toolName: 'read_file',
          id: 'inspect',
          input: {'path': 'notes.md'},
        );
        h.queueFinal('已核查');
        await h.groups.send(groupId: group, memberId: member.id, text: '继续核查');
        expect((await h.waitForChain()).status, 'completed');
        final nodes = await h.summaryNodeRepo.queryBySession(
          group,
          memberId: member.id,
        );
        final merged = nodes.singleWhere(
          (n) => n.level == 2 && n.coveredMinSeq == rows.first.seq,
        );
        expect(merged.summaryPromptVersion, 2);
        final doc = jsonDecode(merged.summaryJson!);
        final canonical = doc['content'][0]['text'] as String;
        final perspective = SummaryPerspective.restore(
          canonical,
          member.id,
          doc['perspective'],
        )!;
        if (mode == 'rewrite') {
          expect(canonical, '你[小岚]${fixture.single}');
        } else {
          expect(canonical, contains('你[小林]认领第1 项'));
          expect(perspective.actionText, contains('你认领第1 项'));
          if (mode == 'legacy' || mode == 'damaged') {
            expect(perspective.actionText, startsWith('$oldBody\n\n'));
          }
        }
        expect(perspective.actionText, contains('用户原话：你[小林]。'));
        final sent = h.support.sidecar.sendRequests;
        expect(sent, hasLength(2));
        final snapshot = h.agents.lookup(sent.last.handle)!.contextSnapshot!;
        expect(jsonEncode(snapshot.messages), sent.last.messagesJson);
        final l2Bodies = [
          for (final message in snapshot.messages)
            if (message['content'] is List)
              for (final b in message['content'])
                if (b['type'] == 'text' &&
                    (b['text'] as String).startsWith(
                      '$kLevel2SummaryMarker\n\n',
                    ))
                  (b['text'] as String).substring(
                    kLevel2SummaryMarker.length + 2,
                  ),
        ];
        expect(
          snapshot.breakdown!.level2Tokens,
          l2Bodies.fold<int>(
            0,
            (total, body) => total + ContextEstimator.estimateTokens(body),
          ),
        );
        for (final request in sent) {
          final messages = jsonDecode(request.messagesJson) as List;
          final blocks = [
            for (final m in messages)
              if (m['content'] is List)
                for (final b in m['content'])
                  if (b['type'] == 'text') b['text'],
          ];
          expect(
            blocks,
            contains('$kLevel2SummaryMarker\n\n${perspective.actionText}'),
          );
        }
        expect(
          nodes.where((n) => n.level == 1).map((n) => n.summaryJson),
          containsAll(docs),
        );
      },
    );
  }
}
