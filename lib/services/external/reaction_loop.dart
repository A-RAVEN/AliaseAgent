// 外部成员每次尝试在 MCP 交卷与 turn 提醒之间共享纠正预算。
import '../agent.dart';
import '../group_prompts.dart';
import '../group_reaction.dart';
import '../group_router.dart';
import 'app_server_client.dart';
import 'codex_adapter.dart';
import 'codex_event_translator.dart';
import 'external_history_writer.dart';
import 'external_turn_events.dart';
import 'group_react_bridge.dart';
import 'group_route_bridge.dart';
import 'submission_attempt.dart';

/// 一次交卷轮的执行结果（组服务据此映射 `replied` / `passed` / `forced_*` / `failed`）。
class ExternalReactionLoopResult {
  const ExternalReactionLoopResult({
    required this.ok,
    required this.turns,
    required this.inputs,
    this.decision,
    this.routeDecision,
    this.error,
    this.cancelled = false,
    this.lastTurn,
  });

  /// true = 已收到合法交卷，或用户取消（[cancelled]）。
  final bool ok;

  /// 实际跑过的 turn 数（含提醒轮）。
  final int turns;

  /// 实际发送的每轮输入（第 2 个起必须恰为提醒句）。
  final List<String> inputs;

  /// 反应轮的决定（`group_react`）。
  final GroupReactDecision? decision;

  /// 群主合并轮的决定（`group_route`）。
  final GroupRouteParse? routeDecision;

  final String? error;
  final bool cancelled;
  final ExternalTurnPumpResult? lastTurn;
}

class ExternalReactionLoop {
  ExternalReactionLoop({
    required this.client,
    required this.adapter,
    required this.writer,
    required this.callbacks,
    required this.metering,
    this.bridge,
    this.routeBridge,
    this.rosterNames = const <String>[],
    this.selfName,
    this.thinkingIndex = 0,
    this.onTurnStarted,
    this.onTurnFinished,
    this.interruptTurn,
    this.isCancelled,
    CodexEventTranslator? translator,
  }) : translator = translator ?? CodexEventTranslator(),
       assert(
         bridge != null || routeBridge != null,
         '反应轮必须提供 group_react 或 group_route 交卷桥',
       );

  final AppServerConnection client;
  final CodexAdapter adapter;
  final ExternalHistoryWriter writer;
  final AgentCallbacks callbacks;
  final AgentMetering metering;

  /// 反应轮的交卷桥（与 [routeBridge] 二选一）。
  final GroupReactBridge? bridge;

  /// 群主合并轮的交卷桥（与 [bridge] 二选一）。
  final GroupRouteBridge? routeBridge;

  /// 群主合并轮的名册（只用于 turn 输入的情境头；校验用 bridge 自己那份）。
  final List<String> rosterNames;

  /// 群主自己的显示名（情境头里的身份锚）。
  final String? selfName;

  final int thinkingIndex;

  /// 每个 turn 真正开始后回调它的 turn id（取消路径要发 turn/interrupt）。
  final void Function(String turnId)? onTurnStarted;
  final void Function()? onTurnFinished;

  /// 用户是否已请求取消本轮（提醒轮之间也要立刻停下，任务 1.1）。
  final bool Function()? isCancelled;

  final Future<void> Function(String turnId)? interruptTurn;

  SubmissionAttempt get attempt =>
      bridge ?? (routeBridge! as SubmissionAttempt);

  final CodexEventTranslator translator;

  bool get _isRoute => routeBridge != null;

  bool get _latched => bridge?.latched ?? routeBridge!.latched;

  Future<ExternalReactionLoopResult> run({
    required String threadId,
    required String contextInput,
    required bool mustRespond,
    String? model,
    String? effort,
    String? cwd,
    bool resumeSubmission = false,
  }) async {
    attempt.isCancelled = isCancelled;
    try {
      final String discipline;
      final String reminder;
      if (_isRoute) {
        discipline = kGroupRouteInstruction;
        reminder = kGroupRouteReminder;
      } else {
        discipline = mustRespond
            ? kGroupMustRespondPrompt
            : kGroupReactionPrompt;
        reminder = kGroupReactReminder;
      }
      var input = _isRoute
          ? '$discipline\n\n${_rosterLine()}\n\n$contextInput'
          : '$discipline\n\n$contextInput';
      if (resumeSubmission) input = reminder;
      final inputs = <String>[];

      while (true) {
        if (isCancelled?.call() ?? false) {
          return ExternalReactionLoopResult(
            ok: true,
            cancelled: true,
            turns: inputs.length,
            inputs: inputs,
          );
        }
        inputs.add(input);
        final pump = ExternalTurnEventPump(
          notifications: client.notifications,
          translator: translator,
          writer: writer,
          callbacks: callbacks,
          metering: metering,
          // 群成员的公开行由调度方按交卷决定；事件泵不写最终行。
          writeFinalMessage: false,
          thinkingIndex: thinkingIndex,
          cancelRequested: isCancelled,
        );
        final usedAtStart = attempt.budget.used;
        late final String turnId;
        pump.start();
        try {
          turnId = await adapter.startTurn(
            threadId: threadId,
            text: input,
            model: model,
            effort: effort,
            cwd: cwd,
          );
          pump.bindTurn(turnId);
          onTurnStarted?.call(turnId);
        } catch (e) {
          await pump.dispose();
          return ExternalReactionLoopResult(
            ok: false,
            turns: inputs.length,
            inputs: inputs,
            error: '外部 turn 无法开始：$e',
            cancelled: isCancelled?.call() ?? false,
          );
        }
        var result = await Future.any<ExternalTurnPumpResult?>([
          pump.finished,
          attempt.exhausted.then((_) => null),
        ]);
        try {
          if (result == null) {
            final interrupt = interruptTurn;
            if (interrupt != null) {
              await interrupt(turnId);
            } else {
              await adapter.interruptTurn(threadId: threadId, turnId: turnId);
            }
            result = await pump.finished;
          }
        } finally {
          await pump.dispose();
          onTurnFinished?.call();
        }

        if (attempt.pauseReason != null && !(isCancelled?.call() ?? false)) {
          return ExternalReactionLoopResult(
            ok: false,
            turns: inputs.length,
            inputs: inputs,
            error: attempt.pauseReason,
            lastTurn: result,
          );
        }
        if (result.status == 'interrupted') {
          return ExternalReactionLoopResult(
            ok: true,
            cancelled: true,
            turns: inputs.length,
            inputs: inputs,
            lastTurn: result,
          );
        }
        // 用户取消导致进程被回收时，终态可能收到 failed / 流关闭：仍按取消收尾。
        if (isCancelled?.call() ?? false) {
          return ExternalReactionLoopResult(
            ok: true,
            cancelled: true,
            turns: inputs.length,
            inputs: inputs,
            lastTurn: result,
          );
        }
        if (result.status != 'completed') {
          return ExternalReactionLoopResult(
            ok: false,
            turns: inputs.length,
            inputs: inputs,
            error: result.error ?? '外部 turn 失败（status=${result.status}）',
            lastTurn: result,
          );
        }
        if (_latched) {
          return ExternalReactionLoopResult(
            ok: true,
            turns: inputs.length,
            inputs: inputs,
            decision: bridge?.decision,
            routeDecision: routeBridge?.decision,
            lastTurn: result,
          );
        }
        // A rejected submission already paid for this turn's correction.
        if (attempt.budget.used == usedAtStart &&
            !attempt.correct('本轮未调用交卷工具。')) {
          return ExternalReactionLoopResult(
            ok: false,
            turns: inputs.length,
            inputs: inputs,
            error: attempt.pauseReason,
            lastTurn: result,
          );
        }
        input = reminder;
      }
    } finally {
      attempt.closed = true;
    }
  }

  String _rosterLine() {
    final roster = rosterNames.isEmpty ? '（空）' : rosterNames.join('、');
    final self = selfName == null ? '' : '你是「$selfName」。';
    return '本群成员：$roster。$self';
  }
}
