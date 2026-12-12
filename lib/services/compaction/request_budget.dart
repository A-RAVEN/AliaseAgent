import 'dart:convert';
import 'dart:math' as math;

import '../../core/host_compaction.dart';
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
    required this.inputTokens,
    required this.excessTokens,
    required this.fits,
  });

  final int contextWindow;
  final int systemTokens;
  final int toolTokens;
  final int messageTokens;
  final int imageCount;
  final int imageTokens;
  final int reservedOutputTokens;
  final RequestOutputSource outputSource;

  final int inputTokens;
  final int excessTokens;
  final bool fits;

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

  /// Production requests use the generation-bound host. The bridge sends
  /// rendered dimensions only, never base64 data or model credentials.
  static Future<RequestBudget> estimateAsync({
    required int contextWindow,
    required String thinkingMode,
    required String systemPrompt,
    required String toolsJson,
    required List<Map<String, dynamic>> messages,
    int? effectiveDefaultMaxTokens,
    int measuredSummaryAdjustment = 0,
    int imageTokensPerImage = ContextEstimator.kImageTokens,
  }) async {
    if (!HostCompaction.active) {
      return estimate(
        contextWindow: contextWindow,
        thinkingMode: thinkingMode,
        systemPrompt: systemPrompt,
        toolsJson: toolsJson,
        messages: messages,
        effectiveDefaultMaxTokens: effectiveDefaultMaxTokens,
        measuredSummaryAdjustment: measuredSummaryAdjustment,
        imageTokensPerImage: imageTokensPerImage,
      );
    }
    final rendered = ContextEstimator.renderApiMessages(messages);
    final result = await HostCompaction.call('plan.budget', {
      'contextWindow': contextWindow,
      'thinkingMode': thinkingMode,
      'systemUnits': systemPrompt.length,
      'toolUnits': toolsJson.isEmpty
          ? 0
          : jsonEncode(jsonDecode(toolsJson)).length,
      'messageUnits': rendered.json.length,
      'imageCount': rendered.imageCount,
      'imageTokensPerImage': imageTokensPerImage,
      'effectiveDefaultMaxTokens': effectiveDefaultMaxTokens,
      'measuredSummaryAdjustment': measuredSummaryAdjustment,
    });
    return RequestBudget._(
      contextWindow: contextWindow,
      systemTokens: result['systemTokens'] as int,
      toolTokens: result['toolTokens'] as int,
      messageTokens: result['messageTokens'] as int,
      imageCount: result['imageCount'] as int,
      imageTokens: result['imageTokens'] as int,
      reservedOutputTokens: result['reservedOutputTokens'] as int,
      outputSource: RequestOutputSource.values.byName(
        result['outputSource'] as String,
      ),
      inputTokens: result['inputTokens'] as int,
      excessTokens: result['excessTokens'] as int,
      fits: result['fits'] as bool,
    );
  }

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
    final system = systemPrompt.isEmpty
        ? 0
        : ContextEstimator.estimateTokens(systemPrompt);
    final tools = toolsJson.isEmpty
        ? 0
        : ContextEstimator.estimateTokens(jsonEncode(jsonDecode(toolsJson)));
    final text = math.max(
      1,
      messageCost.textTokens + measuredSummaryAdjustment,
    );
    final images = messageCost.imageCount * imageTokensPerImage;
    final input = system + tools + text + images;
    final excess = math.max(0, input + reserve - contextWindow);
    return RequestBudget._(
      contextWindow: contextWindow,
      systemTokens: system,
      toolTokens: tools,
      messageTokens: text,
      imageCount: messageCost.imageCount,
      imageTokens: images,
      reservedOutputTokens: reserve,
      outputSource: outputSource,
      inputTokens: input,
      excessTokens: excess,
      fits: excess == 0,
    );
  }
}
