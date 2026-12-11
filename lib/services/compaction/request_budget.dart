import 'dart:convert';
import 'dart:math' as math;

import '../context_estimator.dart';

enum RequestOutputSource { explicitLimit, effectiveDefault, estimatedDefault }

/// Budget for the fully assembled model input, in the native gateway's
/// Anthropic messages format.
class RequestBudget {
  const RequestBudget._({
    required this.contextWindow,
    required this.systemTokens,
    required this.toolTokens,
    required this.messageTokens,
    required this.imageCount,
    required this.imageTokens,
    required this.reservedOutputTokens,
    required this.outputSource,
  });

  final int contextWindow;
  final int systemTokens;
  final int toolTokens;
  final int messageTokens;
  final int imageCount;
  final int imageTokens;
  final int reservedOutputTokens;
  final RequestOutputSource outputSource;

  int get inputTokens =>
      systemTokens + toolTokens + messageTokens + imageTokens;
  int get excessTokens =>
      math.max(0, inputTokens + reservedOutputTokens - contextWindow);
  bool get fits => excessTokens == 0;

  Map<String, Object> get diagnostic => {
    'contextWindow': contextWindow,
    'inputTokens': inputTokens,
    'systemTokens': systemTokens,
    'toolTokens': toolTokens,
    'messageTokens': messageTokens,
    'imageCount': imageCount,
    'imageTokens': imageTokens,
    'reservedOutputTokens': reservedOutputTokens,
    'outputSource': outputSource.name,
    'excessTokens': excessTokens,
  };

  /// [effectiveDefaultMaxTokens] is a verified default for this summary
  /// request. A catalog maximum is a capability, so callers leave it unset.
  ///
  /// [measuredSummaryAdjustment] replaces the estimated body cost of verified
  /// projected summaries with their measured costs while retaining wrappers.
  static RequestBudget estimate({
    required int contextWindow,
    required String thinkingMode,
    required String systemPrompt,
    required String toolsJson,
    required List<Map<String, dynamic>> messages,
    int? effectiveDefaultMaxTokens,
    int measuredSummaryAdjustment = 0,
    int imageTokensPerImage = ContextEstimator.kImageTokens,
  }) {
    // Match ModelGateway::send_message's mode selection. The native HTTP
    // contract test guards these limits against changes to serialization.
    final (reserve, outputSource) = switch (thinkingMode) {
      'adaptive' => (16000, RequestOutputSource.explicitLimit),
      'summary' when (effectiveDefaultMaxTokens ?? 0) > 0 => (
        effectiveDefaultMaxTokens!,
        RequestOutputSource.effectiveDefault,
      ),
      'summary' => (
        (contextWindow + 19) ~/ 20,
        RequestOutputSource.estimatedDefault,
      ),
      _ => (4096, RequestOutputSource.explicitLimit),
    };

    final messageCost = ContextEstimator.measureApiMessages(messages);
    return RequestBudget._(
      contextWindow: contextWindow,
      systemTokens: systemPrompt.isEmpty
          ? 0
          : ContextEstimator.estimateTokens(systemPrompt),
      toolTokens: toolsJson.isEmpty
          ? 0
          : ContextEstimator.estimateTokens(jsonEncode(jsonDecode(toolsJson))),
      messageTokens: math.max(
        1,
        messageCost.textTokens + measuredSummaryAdjustment,
      ),
      imageCount: messageCost.imageCount,
      imageTokens: messageCost.imageCount * imageTokensPerImage,
      reservedOutputTokens: reserve,
      outputSource: outputSource,
    );
  }
}
