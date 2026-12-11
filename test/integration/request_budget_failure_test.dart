import 'package:alias_agent/models/app_config.dart';
import 'package:alias_agent/models/provider_config.dart';
import 'package:alias_agent/services/compaction/model_summary_provider.dart';
import 'package:alias_agent/services/provider_resolver.dart';
import 'package:flutter_test/flutter_test.dart';

import 'group_harness.dart';
import 'helpers/fake_sidecar.dart';

void main() {
  test(
    'provider summary failure leaves over-capacity raw history unaltered',
    () async {
      final summaryWire = FakeSidecar();
      final summary = ModelSummaryProvider(
        sidecar: summaryWire,
        resolver: ProviderResolver(
          const AppConfig(
            version: 1,
            providers: {
              'test-provider': ProviderConfig(apiKey: 'test', baseUrl: ''),
            },
          ),
        ),
      );
      final h = await GroupHarness.create(
        window: 5000,
        thresholdPercent: 2,
        waitPercent: 5,
        tools: [],
        summaryProvider: summary,
      );
      addTearDown(h.dispose);
      final m = await h.addMember('A');
      await h.seedHistory(
        count: 8,
        chars: 480,
        authorOf: (i) => i.isEven ? null : m.id,
      );
      final history = await h.support.messageRepo.queryBySession(h.group.id);
      final agent = await h.groups.ensureMemberAgent(m);
      for (var i = 0; i < history.length; i++) {
        summaryWire.queueDone(
          code: -1,
          error: 'provider refused summary',
          stopReason: 'end_turn',
        );
      }

      final result = await agent.send('continue once');
      expect(result.isFailed, isTrue);
      expect(result.error, contains('上下文容量不足'));
      final auxiliary = summaryWire.sendRequests;
      expect(auxiliary, hasLength(history.length));
      expect(
        auxiliary.map((r) => r.messagesJson).toSet(),
        hasLength(history.length),
      );
      expect(summaryWire.lastThinkingMode, 'summary');
      expect(h.support.sidecar.sendRequests, isEmpty);
      expect(await h.summaryNodeRepo.queryAllBySession(h.group.id), isEmpty);
      final rows = await h.support.messageRepo.queryBySession(h.group.id);
      expect(
        rows.take(history.length).map((m) => (m.seq, m.role, m.content)),
        history.map((m) => (m.seq, m.role, m.content)),
      );
      expect(rows.where((m) => m.content == 'continue once'), hasLength(1));
    },
  );
}
