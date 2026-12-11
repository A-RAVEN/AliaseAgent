import 'dart:convert';

import 'package:alias_agent/models/app_config.dart';
import 'package:alias_agent/models/provider_config.dart';
import 'package:alias_agent/services/compaction/model_summary_provider.dart';
import 'package:alias_agent/services/provider_resolver.dart';
import 'package:flutter_test/flutter_test.dart';

import 'group_harness.dart';
import 'helpers/fake_sidecar.dart';

void main() {
  test(
    'model-generated L1 summary persists and projects only typed self references',
    () async {
      final summarySidecar = FakeSidecar();
      final provider = ModelSummaryProvider(
        sidecar: summarySidecar,
        resolver: ProviderResolver(
          AppConfig(
            version: 1,
            providers: {
              'test-provider': const ProviderConfig(
                apiKey: 'k',
                baseUrl: 'http://127.0.0.1:9',
              ),
            },
            agentTypes: const {},
          ),
        ),
      );
      final harness = await GroupHarness.create(
        window: 10000,
        thresholdPercent: 5,
        waitPercent: 15,
        summaryProvider: provider,
      );
      addTearDown(harness.dispose);
      final member = await harness.addMember('甲');
      final other = await harness.addMember('乙');
      const quote = '用户原话「你[甲]负责乙的文件」。';
      await harness.support.messageRepo.insert(
        sessionId: harness.group.id,
        role: 'user',
        content: quote,
        visibility: 'public',
      );
      await harness.seedPrivateRow(memberId: other.id, marker: 'OTHER_PRIVATE');
      await harness.support.messageRepo.insert(
        sessionId: harness.group.id,
        role: 'assistant',
        content: '我只负责甲的文件。',
        author: member.id,
        visibility: 'public',
      );
      await harness.seedHistory(
        count: 80,
        authorOf: (i) => i.isEven ? null : member.id,
      );

      final result = jsonEncode([
        quote,
        {'self': '你'},
        '只负责甲的文件。',
      ]);
      for (var i = 0; i < 10; i++) {
        summarySidecar.queueChunk(i == 0 ? result : '["保留后续讨论。"]');
        summarySidecar.queueDone(
          stopReason: 'end_turn',
          inputTokens: 200,
          outputTokens: 35,
        );
      }
      harness.queueFinal('甲的回复');
      await harness.groups.send(
        groupId: harness.group.id,
        memberId: member.id,
        text: '继续吧',
      );
      expect((await harness.waitForChain()).status, 'completed');

      final firstFold = summarySidecar.sendRequests.first.messagesJson;
      expect(firstFold, contains(quote));
      expect(firstFold, contains('我只负责甲的文件。'));
      expect(
        summarySidecar.sendRequests
            .map((request) => request.messagesJson)
            .join(),
        isNot(contains('OTHER_PRIVATE')),
      );
      final nodes = await harness.summaryNodeRepo.queryBySession(
        harness.group.id,
        memberId: member.id,
      );
      final l1 = nodes.where(
        (node) => node.level == 1 && node.nodeType == 'summary',
      );
      expect(l1, isNotEmpty);
      final stored = l1.map((node) => node.summaryJson).join('\n');
      expect(
        stored,
        contains(
          '$quote'
          '你[甲]只负责甲的文件。',
        ),
      );
      expect(stored, contains('"perspective"'));
      expect(stored, isNot(contains('OTHER_PRIVATE')));

      final request = harness.support.sidecar.lastMessagesJson;
      expect(
        request,
        contains(
          '$quote'
          '你只负责甲的文件。',
        ),
      );
      expect(request, isNot(contains('你[甲]只负责甲的文件。')));
      expect(request, isNot(contains('OTHER_PRIVATE')));
    },
  );
}
