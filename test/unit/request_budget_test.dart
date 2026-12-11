import 'dart:convert';

import 'package:alias_agent/services/compaction/compaction_plan.dart';
import 'package:alias_agent/services/compaction/request_budget.dart';
import 'package:alias_agent/services/context_estimator.dart';
import 'package:flutter_test/flutter_test.dart';

RequestBudget budget({
  int window = 8192,
  String mode = 'disabled',
  String system = '',
  String tools = '[]',
  List<Map<String, dynamic>> messages = const [],
  int? effectiveDefault,
  int summaryAdjustment = 0,
}) => RequestBudget.estimate(
  contextWindow: window,
  thinkingMode: mode,
  systemPrompt: system,
  toolsJson: tools,
  messages: messages,
  effectiveDefaultMaxTokens: effectiveDefault,
  measuredSummaryAdjustment: summaryAdjustment,
);

void main() {
  test('hard boundary includes output reserve and allows equality', () {
    final equality = budget(system: '字' * (4094 * 4));
    expect(equality.inputTokens, 4096);
    expect(equality.fits, isTrue);
    final over = budget(system: '字' * (4094 * 4 + 1));
    expect(over.inputTokens, 4097);
    expect(over.excessTokens, 1);
    expect(
      over.inputTokens,
      lessThanOrEqualTo(CompactionEngine.waitBoundTokens(8192, 75)),
    );
    expect(budget(window: 2000).reservedOutputTokens, greaterThan(2000));
    expect(CompactionEngine.waitBoundTokens(8193, 75), 6144);
  });

  test('output reservation follows mode and verified defaults', () {
    expect(budget().reservedOutputTokens, 4096);
    expect(budget(mode: 'adaptive', window: 50000).reservedOutputTokens, 16000);
    final verified = budget(mode: 'summary', effectiveDefault: 1536);
    expect(verified.reservedOutputTokens, 1536);
    expect(verified.outputSource, RequestOutputSource.effectiveDefault);
    final unknown = budget(mode: 'summary', window: 8193);
    expect(unknown.reservedOutputTokens, 410);
    expect(unknown.outputSource, RequestOutputSource.estimatedDefault);
  });

  test('system, tools, summary wrappers and thinking are charged', () {
    const summary = '已撤销原决定。';
    const system = '只执行最新的决定。';
    const tools = '[{ "name": "read_image", "description": "Read a picture" }]';
    final messages = [
      {
        'role': 'assistant',
        'content': [
          {'type': 'text', 'text': '<summary>$summary</summary>'},
          {'type': 'thinking', 'thinking': '检查旧决定', 'signature': 'sig'},
        ],
      },
    ];
    final adjusted = budget(
      system: system,
      tools: tools,
      messages: messages,
      summaryAdjustment: 42 - ContextEstimator.estimateTokens(summary),
    );
    expect(adjusted.systemTokens, ContextEstimator.estimateTokens(system));
    expect(adjusted.toolTokens, greaterThan(budget().toolTokens));
    expect(adjusted.messageTokens, greaterThan(42));
    expect(jsonEncode(adjusted.diagnostic), isNot(contains(summary)));
    expect(jsonEncode(adjusted.diagnostic), isNot(contains('read_image')));
  });

  for (final nested in [false, true]) {
    test('image data is charged once (nested: $nested)', () {
      RequestBudget withBlock(Map<String, dynamic> block) => budget(
        messages: [
          {
            'role': 'user',
            'content': [
              if (nested)
                {
                  'type': 'tool_result',
                  'tool_use_id': 'read-image-1',
                  'content': [block],
                }
              else
                block,
            ],
          },
        ],
      );
      Map<String, dynamic> image(String data) => {
        'type': 'image',
        'source': {'type': 'base64', 'media_type': 'image/png', 'data': data},
      };
      final small = withBlock(image('AAAA'));
      final large = withBlock(image('AAAA' * 10000));
      expect(small.imageCount, 1);
      expect(small.imageTokens, ContextEstimator.kImageTokens);
      expect(large.inputTokens, small.inputTokens);
      final degraded = withBlock({'type': 'text', 'text': '图片已降级'});
      final text = withBlock({'type': 'text', 'text': 'AAAA' * 10000});
      expect(degraded.imageCount, 0);
      expect(text.imageCount, 0);
      expect(text.messageTokens, greaterThan(degraded.messageTokens));
    });
  }
}
