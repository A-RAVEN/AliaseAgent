// 外部 turn 的事件泵（change `add-external-harness-agent` 任务 5.3 / design D7）。
//
// 把 App Server 的通知流翻译成既有的 `AgentCallbacks` 事件与历史行：
//   - `turn/started` ⇒ `onStreamingChanged(true)`；`turn/completed` ⇒ 收尾后置 false；
//   - thinking ⇒ `onThinkingBlock` + 落库（群成员 private / 单聊缓冲）；
//   - toolStart / toolEnd ⇒ `onToolCall` / `onToolResult` + 落库；
//   - agent message delta ⇒ `onChunk`；completed agent message ⇒ 最终正文候选；
//   - `thread/tokenUsage/updated` ⇒ 累加 `AgentMetering`（缺失字段已由翻译器按 0 计）；
//   - `turn/completed` ⇒ 写最终消息（单聊；群聊由 runner 走 `group_react` 决定）、
//     `onAssistantMessage(message, true)` **只调用一次**、`onStreamingChanged(false)`；
//   - 失败 ⇒ 不写公开成功行，错误经 `ExternalTurnPumpResult.error` 交给 runner。
import 'dart:async';

import '../../models/message.dart';
import '../../models/tool_call_activity.dart';
import '../agent.dart';
import '../logging.dart';
import 'codex_event_translator.dart';
import 'external_history_writer.dart';

/// 一次外部 turn 的终态（runner 据此构造 `AgentRunResult`）。
class ExternalTurnPumpResult {
  const ExternalTurnPumpResult({
    required this.status,
    this.error,
    this.finalText,
    this.publicMessage,
  });

  /// `turn/completed` 的 `turn.status`：completed / interrupted / failed / inProgress。
  final String status;
  final String? error;
  final String? finalText;

  /// 本轮写出的公开消息（单聊由本泵写；群成员由 runner 在 `group_react` 判定后写）。
  final Message? publicMessage;

  bool get isCompleted => status == 'completed';
  bool get isInterrupted => status == 'interrupted';
}

/// 把泵的结果映射成既有 `AgentRunResult` 四态（runner 的唯一出口）。
AgentRunResult externalPumpResultToRunResult(
  ExternalTurnPumpResult result,
  AgentMetering metering,
) {
  final snapshot = AgentMeteringSnapshot.of(metering);
  switch (result.status) {
    case 'failed':
      return AgentRunResult.failed(
        error: result.error ?? '外部 turn 失败（无错误文本）',
        metering: snapshot,
      );
    case 'interrupted':
      return AgentRunResult.cancelled(metering: snapshot);
    default:
      return AgentRunResult.completed(
        finalText: result.finalText ?? '',
        metering: snapshot,
        publicMessage: result.publicMessage,
      );
  }
}

class ExternalTurnEventPump {
  ExternalTurnEventPump({
    required this.notifications,
    required this.translator,
    required this.writer,
    required this.callbacks,
    required this.metering,
    this.writeFinalMessage = true,
    this.emitStreamingChanges = true,
    this.thinkingIndex = 0,
  });

  final Stream<Map<String, dynamic>> notifications;
  final CodexEventTranslator translator;
  final ExternalHistoryWriter writer;
  final AgentCallbacks callbacks;
  final AgentMetering metering;

  /// true = 收到 completed 时自己写最终消息（单聊）；群成员由 runner 在
  /// `group_react` 判定后决定是否写公开行，因此传 false。
  final bool writeFinalMessage;

  /// false = 流式状态由 runner 统一管理（避免 true/false 各发两次）。
  final bool emitStreamingChanges;

  /// 思考块回调用的索引（外部事件没有 Anthropic 的 index；固定 0）。
  final int thinkingIndex;

  final Completer<ExternalTurnPumpResult> _finished =
      Completer<ExternalTurnPumpResult>();
  final Map<String, ToolCallActivity> _startedActivities =
      <String, ToolCallActivity>{};

  StreamSubscription<Map<String, dynamic>>? _subscription;
  Future<void> _tail = Future<void>.value();
  bool _streaming = false;
  String? _finalText;
  String? _lastError;

  /// 本轮终态（turn/completed 或进程错误之后完成）。
  Future<ExternalTurnPumpResult> get finished => _finished.future;

  void start() {
    _subscription = notifications.listen(
      (notification) {
        _tail = _tail.then((_) => _handle(notification)).catchError((Object e) {
          debugPrint('[AliasAgent] external 事件泵处理失败：$e');
        });
      },
      onError: (Object error) {
        _completeFailed('事件流错误：$error');
      },
    );
  }

  Future<void> dispose() async {
    await _subscription?.cancel();
    _subscription = null;
  }

  // ---------------------------------------------------------------------------
  // 内部
  // ---------------------------------------------------------------------------

  Future<void> _handle(Map<String, dynamic> notification) async {
    final method = notification['method'];
    if (method == 'turn/started' && !_streaming) {
      _streaming = true;
      if (emitStreamingChanges) callbacks.onStreamingChanged?.call(true);
    }
    final actions = translator.translate(notification);
    for (final action in actions) {
      switch (action) {
        case ThinkingAction():
          callbacks.onThinkingBlock?.call(thinkingIndex, action.text, null);
          await writer.recordThinking(action);
        case ToolStartAction():
          final activity = ToolCallActivity(
            id: action.id,
            toolName: action.toolName,
            input: action.input,
            status: ToolCallStatus.executing,
          );
          _startedActivities[action.id] = activity;
          callbacks.onToolCall?.call(activity);
        case ToolEndAction():
          final base = _startedActivities.remove(action.id) ??
              ToolCallActivity(
                id: action.id,
                toolName: action.toolName,
                input: const <String, dynamic>{},
              );
          final activity = base.copyWith(
            status:
                action.isError ? ToolCallStatus.error : ToolCallStatus.done,
            result: action.result,
          );
          metering.toolCalls++;
          callbacks.onToolResult?.call(activity);
          await writer.recordToolEnd(action);
        case TextDeltaAction():
          callbacks.onChunk?.call(action.delta);
        case FinalMessageAction():
          _finalText = action.text;
        case UsageAction():
          metering.inputTokens += action.inputTokens;
          metering.outputTokens += action.outputTokens;
          metering.requests++;
          writer.recordUsage(action);
          callbacks.onMeteringChanged?.call();
        case FailedAction():
          // 先记住错误；是否算整轮失败看 turn/completed 的 status。
          _lastError = action.message;
        case UnknownAction():
          await writer.recordUnknown(action);
      }
    }
    if (method == 'turn/completed') {
      await _finishTurn(notification);
    }
  }

  Future<void> _finishTurn(Map<String, dynamic> notification) async {
    final rawParams = notification['params'];
    final params =
        rawParams is Map ? Map<String, dynamic>.from(rawParams) : const <String, dynamic>{};
    final rawTurn = params['turn'];
    final turn =
        rawTurn is Map ? Map<String, dynamic>.from(rawTurn) : const <String, dynamic>{};
    final status = turn['status'] is String
        ? turn['status'] as String
        : 'completed';
    final turnId = turn['id'] is String ? turn['id'] as String : null;
    String? error;
    if (status == 'failed') {
      final rawError = turn['error'];
      final reason = rawError is Map && rawError['message'] is String
          ? rawError['message'] as String
          : (_lastError ?? 'turn 失败（无错误文本）');
      // design D7：错误文本含 turn id 与原因（可归因）。
      error = turnId == null ? 'turn 失败：$reason' : 'turn "$turnId" 失败：$reason';
    }

    Message? publicMessage;
    if (status == 'completed' &&
        writeFinalMessage &&
        _finalText != null &&
        _finalText!.trim().isNotEmpty) {
      publicMessage = await writer.writeFinal(_finalText!);
      callbacks.onAssistantMessage?.call(publicMessage, true);
    }
    if (_streaming) {
      _streaming = false;
      if (emitStreamingChanges) callbacks.onStreamingChanged?.call(false);
    }
    if (!_finished.isCompleted) {
      _finished.complete(ExternalTurnPumpResult(
        status: status,
        error: error,
        finalText: _finalText,
        publicMessage: publicMessage,
      ));
    }
  }

  void _completeFailed(String error) {
    if (_finished.isCompleted) return;
    if (_streaming) {
      _streaming = false;
      if (emitStreamingChanges) callbacks.onStreamingChanged?.call(false);
    }
    _finished.complete(ExternalTurnPumpResult(
      status: 'failed',
      error: error,
      finalText: _finalText,
    ));
  }
}
