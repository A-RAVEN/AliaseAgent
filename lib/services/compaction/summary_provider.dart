import 'dart:convert';

import '../../models/agent_type_config.dart';
import '../../models/message.dart';
import '../context_estimator.dart';
import 'summary_reference.dart';
import 'summary_perspective.dart';

/// Result of a summarization request.
class SummaryResult {
  /// The compressed summary content. Plain text only — no synthesized
  /// thinking/tool_use/tool_result content blocks (spec: compressed output is
  /// plain text). A leading marker is prepended by the caller so the provider
  /// stays free of presentation concerns.
  final String text;

  /// Proxy token cost the provider reports (for budget accounting).
  final int tokens;

  /// The summarization call's measured INPUT token count (from the same
  /// `/v1/messages` usage block that supplies [tokens]). Observation only: it
  /// never decides whether a summary is valid — that is still [tokens] (the
  /// measured output size).
  final int inputTokens;

  /// References actually sent by a provider that supports reference recovery.
  final List<SummaryReference>? usedReferences;

  final SummaryPerspective? perspective;

  /// Replace the body estimate while retaining the projection's message and
  /// summary-marker costs.
  int get requestTokenAdjustment =>
      perspective == null ? tokens - ContextEstimator.estimateTokens(text) : 0;

  const SummaryResult({
    required this.text,
    required this.tokens,
    this.inputTokens = 0,
    this.usedReferences,
    this.perspective,
  });
}

/// Set on newly published summaries whose token cost includes local additions.
const kSummaryTokenCostIncludesLocalNote = 'token_cost_includes_local_note';

const _imageNotePrefix = '\n\n（本段另有 ';
const _imageNoteSuffix = ' 张图片，已随原文压缩省略；'
    '原始记录仍在本地数据库，可用「真实上下文」查看）';

String summaryImageOmissionNote(int imageCount) => imageCount == 0
    ? ''
    : '$_imageNotePrefix$imageCount$_imageNoteSuffix';

final _imageOmissionNote = RegExp(
  RegExp.escape(_imageNotePrefix) +
      r'[1-9]\d*' +
      RegExp.escape(_imageNoteSuffix) +
      r'$',
);

/// Recover the body cost of a stored summary. Legacy L1 rows with usage stored
/// the model's output count alone. Legacy rows without usage stored the estimate
/// of the complete body, which already accounts for the note.
int restoredSummaryTokenCost({
  required String summaryJson,
  required String text,
  required int? storedTokens,
  required int level,
}) {
  final estimated = ContextEstimator.estimateTokens(text);
  if (storedTokens == null || storedTokens <= 0) return estimated;
  if (level != 1 || storedTokens == estimated) return storedTokens;
  final note = _imageOmissionNote.firstMatch(text)?.group(0);
  if (note == null) return storedTokens;
  final document = jsonDecode(summaryJson);
  if (document is Map &&
      document[kSummaryTokenCostIncludesLocalNote] == true) {
    return storedTokens;
  }
  return storedTokens + ContextEstimator.estimateTokens(note);
}

/// The execution side of the decision/execution split: buildTree decides WHICH
/// messages fold; a SummaryProvider fills the content of the chosen leaf.
///
/// The real implementation ([ModelSummaryProvider]) routes through the model
/// gateway on the summary profile (thinking disabled; the request carries NO
/// max_tokens, so the output length is the model/endpoint default).
/// Tests inject a [FakeSummaryProvider] so the fold plan (which is already
/// deterministic) can be asserted without a live model.
abstract class SummaryProvider {
  /// Produce a summary over [folded] (oldest → newest). The summary is plain
  /// role:user text; the caller prepends the "earlier context" marker.
  ///
  /// [reference] is the optional reference context (at most two already-persisted
  /// summaries that end before this batch). When it is empty the request is exactly
  /// what it has always been; when it is non-empty the reference and the text to be
  /// summarized travel as separate messages with their own headers.
  Future<SummaryResult> summarize({
    required List<Message> folded,
    required AgentTypeConfig config,
    List<SummaryReference> reference = const [],
    /// 被压缩会话的上下文句柄（change add-context-handles）：摘要请求必须落在
    /// **这个会话自己的**上下文上，不能读全局的"当前会话"。
    String? sessionId,

    /// 追加到摘要系统文本后面的纪律（change `agent-group-chat` 4.7：组成员的摘要
    /// 必须保留「Y 说」归属）。null = 不追加（单会话行为不变）。
    String? systemPromptSuffix,
  });

  /// Produce a 2-pass "summary of summaries": summarize the already-produced
  /// [text] (the joined level-1 summary texts) into a coarser level-2 summary.
  Future<SummaryResult> summarizeText({
    required String text,
    required AgentTypeConfig config,
    String? sessionId,
  });
}

/// Marker prepended to a level-1 summary message so it is clearly non-user
/// speech.
const String kSummaryMarker = '## 更早上下文(压缩xN,非用户发言)';

/// Marker prepended to a level-2 "summary of summaries" message.
const String kLevel2SummaryMarker = '## 更早上下文(压缩xN,层级2,非用户发言)';

/// Build the role:user plain-text summary message content from a provider
/// result + the number of folded messages. [level] (1 or 2) selects the marker.
String buildSummaryContent({
  required SummaryResult result,
  required int foldedCount,
  int level = 1,
}) {
  final marker = level >= 2 ? kLevel2SummaryMarker : kSummaryMarker;
  return '$marker\n\n${result.text}';
}
