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
    this.cancelRequested,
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

  /// 用户是否已请求取消本轮：通知流关闭时据此把终态判成 interrupted（不是 failed）。
  final bool Function()? cancelRequested;

  final Completer<ExternalTurnPumpResult> _finished =
      Completer<ExternalTurnPumpResult>();

  StreamSubscription<Map<String, dynamic>>? _subscription;
  Future<void> _tail = Future<void>.value();
  bool _streaming = false;
  String? _finalText;
  bool _explicitFinal = false;
  final _completedText = <String, (String, String?)>{};
  final _thinkingIndexes = <String, int>{};
  String? _lastError;

  /// 本轮 turn id（任务 1.1）：绑定后只处理这一轮的通知，旧轮迟到事件一律忽略。
  String? _boundTurnId;

  /// 本轮终态（turn/completed、进程错误或通知流关闭之后完成）。
  Future<ExternalTurnPumpResult> get finished => _finished.future;

  /// 绑定本轮 turn id（`turn/start` 的响应）。绑定后不属于本轮的通知被忽略，
  /// 旧轮迟到的 `turn/completed` 不能结束新一轮。
  void bindTurn(String turnId) {
    _boundTurnId = turnId;
  }

  void start() {
    _subscription = notifications.listen(
      (notification) {
        _tail = _tail.then((_) => _handle(notification)).catchError((Object e) {
          debugPrint('[AliasAgent] external 事件泵处理失败：$e');
        });
      },
      onError: (Object error) {
        // 终态也必须排在已到达的通知之后：先到的 turn/completed/落库不能因为
        // 流错误被抢先判死。
        _tail = _tail.then((_) {
          _completeFailed('事件流错误：$error');
        });
      },
      // 进程退出 / 连接关闭：没有 turn/completed 也必须解除等待（任务 1.1），
      // 但同样要等排队中的通知先处理完（否则最终正文/行会被"流关闭"抢先丢掉）。
      onDone: () {
        _tail = _tail.then((_) {
          _completeStreamClosed();
        });
      },
    );
  }

  Future<void> dispose() async {
    await _subscription?.cancel();
    _subscription = null;
    // 释放时还没终态：给等待方一个可归因的结束，绝不留一个永远不完成的 Future。
    if (!_finished.isCompleted) {
      _finished.complete(const ExternalTurnPumpResult(
        status: 'failed',
        error: '外部事件泵已释放（未收到 turn/completed）',
      ));
    }
  }

  // ---------------------------------------------------------------------------
  // 内部
  // ---------------------------------------------------------------------------

  Future<void> _handle(Map<String, dynamic> notification) async {
    if (_finished.isCompleted) return; // 终态之后到达的事件不再落库/回调
    if (!_acceptsTurn(notification)) return;
    final method = notification['method'];
    if (method == 'turn/started' && !_streaming) {
      _streaming = true;
      if (emitStreamingChanges) callbacks.onStreamingChanged?.call(true);
    }
    final actions = translator.translate(notification);
    for (final action in actions) {
      switch (action) {
        case ThinkingAction():
          final display = writer.display;
          final index = display == null
              ? thinkingIndex
              : _thinkingIndexes.putIfAbsent(
                  action.itemId,
                  () => thinkingIndex + _thinkingIndexes.length,
                );
          final part = display?.thinking(action.itemId, index, action.text);
          callbacks.emitThinkingBlock(index, action.text, null, part);
          await writer.recordThinking(action, displayPart: part);
        case ToolStartAction():
          // 开始参数必须进历史（任务 1.2）：只发回调不落库正是参数丢失的根因。
          final started = writer.recordToolStart(action);
          if (started != null) {
            callbacks.emitTool(
              'tool.call',
              started,
              writer.display?.tool(started.id),
            );
          }
        case ToolEndAction():
          // 由历史写入器给出**同一条**活动：实时回调与 SQLite 回读完全一致。
          final activity = await writer.recordToolEnd(action);
          if (activity != null) {
            metering.toolCalls++;
            callbacks.emitTool(
              'tool.result',
              activity,
              writer.display?.tool(activity.id),
            );
          }
        case TextDeltaAction():
          if (writer.display != null &&
              action.itemId.isNotEmpty &&
              _completedText.containsKey(action.itemId)) {
            continue;
          }
          callbacks.emitChunk(
            action.delta,
            writer.display?.appendText(action.itemId, action.delta),
          );
        case FinalMessageAction():
          _completeText(action);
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
          final notice = await writer.recordUnknown(action);
          if (writer.display != null && callbacks.onDisplayPart != null) {
            callbacks.onAssistantMessage?.call(notice, false);
          }
      }
    }
    if (method == 'turn/completed') {
      await _finishTurn(notification);
    }
  }

  void _completeText(FinalMessageAction action) {
    final display = writer.display;
    if (display == null) {
      _finalText = action.text;
      return;
    }
    final completion = (action.text, action.phase);
    if (action.itemId.isNotEmpty &&
        _completedText[action.itemId] == completion) {
      return;
    }
    _completedText[action.itemId] = completion;
    if (action.phase == 'final_answer' ||
        (!_explicitFinal && action.phase != 'commentary')) {
      _finalText = action.text;
      _explicitFinal = action.phase == 'final_answer';
    }
    final before = {
      for (final part in display.partsForText(action.itemId))
        part['id']: part['text'] as String,
    };
    display.completeText(action.itemId, action.text);
    for (final part in display.partsForText(action.itemId)) {
      final previous = before[part['id']] ?? '';
      final text = part['text'] as String;
      if (previous == text) continue;
      final delta = text.startsWith(previous)
          ? text.substring(previous.length)
          : '';
      callbacks.onDisplayPart?.call('assistant.chunk', {'text': delta}, part);
    }
  }

  /// 这条通知是否属于本轮。未绑定 turn id 时放行，并让本轮的 `turn/started`
  /// 自动绑定；绑定后只接受同一 turn 的通知。
  bool _acceptsTurn(Map<String, dynamic> notification) {
    final method = notification['method'];
    final incoming = _turnIdOf(notification);
    final bound = _boundTurnId;
    if (bound == null) {
      if (method == 'turn/started' && incoming != null) {
        _boundTurnId = incoming;
      }
      return true;
    }
    if (incoming == null) return true; // 不带 turn 上下文的状态/usage 通知
    if (incoming == bound) return true;
    debugPrint('[AliasAgent] external 事件泵忽略非本轮通知：'
        'method=$method turn=$incoming（本轮 $bound）');
    return false;
  }

  static String? _turnIdOf(Map<String, dynamic> notification) {
    final rawParams = notification['params'];
    if (rawParams is! Map) return null;
    final turn = rawParams['turn'];
    if (turn is Map && turn['id'] is String) return turn['id'] as String;
    final turnId = rawParams['turnId'];
    return turnId is String ? turnId : null;
  }

  Future<void> _finishTurn(Map<String, dynamic> notification) async {
    if (_finished.isCompleted) return; // 重复的 turn/completed 只收尾一次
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
    if (status == 'completed' && writeFinalMessage) {
      if (_finalText != null && _finalText!.trim().isNotEmpty) {
        publicMessage = await writer.writeFinal(_finalText!);
        callbacks.onAssistantMessage?.call(publicMessage, true);
      } else {
        final remainder = await writer.writeDisplayRemainder();
        if (remainder != null) {
          callbacks.onAssistantMessage?.call(remainder, false);
        }
      }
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

  /// 通知流正常关闭（进程退出 / 连接断开）却没有 `turn/completed`：
  /// 必须结束本轮，否则整轮 Future 永远不完成（用户取消后仍显示"正在生成"）。
  ///
  /// 用户已请求取消 ⇒ interrupted（界面显示已停止）；否则 failed（可归因的进程中断）。
  void _completeStreamClosed() {
    if (_finished.isCompleted) return;
    final cancelled = cancelRequested?.call() ?? false;
    if (_streaming) {
      _streaming = false;
      if (emitStreamingChanges) callbacks.onStreamingChanged?.call(false);
    }
    debugPrint('[AliasAgent] external 通知流已关闭但未收到 turn/completed'
        '（cancelled=$cancelled）：按${cancelled ? "已取消" : "失败"}收尾');
    _finished.complete(ExternalTurnPumpResult(
      status: cancelled ? 'interrupted' : 'failed',
      error: cancelled
          ? '用户已取消；外部通知流在 turn/completed 之前关闭'
          : '外部通知流已关闭（进程退出或连接中断），未收到 turn/completed',
      finalText: _finalText,
    ));
  }
}
