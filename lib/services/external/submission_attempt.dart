import 'dart:async';

import '../group_protocol_budget.dart';
import 'mcp_server.dart';

/// Shared by the MCP handler and the reminder loop for one member attempt.
mixin SubmissionAttempt {
  final budget = GroupProtocolBudget();
  final _replies = <Object, ExternalToolCallResult>{};
  final _exhausted = Completer<void>();
  bool Function()? isCancelled;
  bool closed = false;
  String? pauseReason;
  Future<void> get exhausted => _exhausted.future;

  bool correct(String reason) {
    if (budget.tryCorrect()) return true;
    pauseReason = reason;
    closed = true;
    if (!_exhausted.isCompleted) _exhausted.complete();
    return false;
  }

  ExternalToolCallResult submit(
    ExternalGroupReactCall call, {
    required bool latched,
    required ExternalToolCallResult Function() parse,
  }) {
    if (closed || (isCancelled?.call() ?? false)) {
      return const ExternalToolCallResult(text: '本次交卷已结束。', isError: true);
    }
    final id = call.requestId;
    final previous = _replies[id];
    if (previous != null) return previous;
    if (latched) {
      return ExternalToolCallResult(
        text: call.protocolError ?? '本轮已交卷，后续调用被忽略。',
        isError: true,
      );
    }
    final rejection = call.protocolError;
    var result = rejection == null
        ? parse()
        : ExternalToolCallResult(text: rejection, isError: true);
    if (result.isError && !correct(result.text)) {
      result = const ExternalToolCallResult(
        text: '已用完本次自动纠正机会。',
        isError: true,
      );
    }
    if (id != null) _replies[id] = result;
    return result;
  }
}
