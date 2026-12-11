import 'package:alias_agent/models/message.dart';
import 'package:alias_agent/models/summary_node.dart';
import 'package:alias_agent/services/summary_node_repository.dart';

/// Adapts the in-memory repositories' existing span storage to fold publication.
/// Legacy rows and transactional source validation are tested against SQLite.
mixin InMemorySummaryPublication implements SummaryNodeRepository {
  @override
  Future<List<SummaryNode>> unverifiedBySession(String sessionId,
          {String? memberId}) async =>
      const [];

  @override
  Future<SummaryNode> publish({
    required String sessionId,
    String? memberId,
    required int level,
    required List<Message> sources,
    required String summaryJson,
    required int tokenCost,
    required String model,
    required bool Function() isCurrent,
    List<int> dependencyIds = const [],
    int summaryPromptVersion = 1,
  }) {
    if (!isCurrent()) throw StateError('fold preempted');
    return materialize(
        sessionId: sessionId, memberId: memberId, level: level,
        startSeq: sources.first.seq!, endSeq: sources.last.seq!,
        coveredMinSeq: sources.first.seq!, coveredMaxSeq: sources.last.seq!,
        nodeType: 'summary', summaryJson: summaryJson, tokenCost: tokenCost,
        summaryPromptVersion: summaryPromptVersion, model: model);
  }
}
