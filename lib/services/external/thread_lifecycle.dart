// 外部 native thread 的生命周期（change `add-external-harness-agent` 任务 4.4 / design D9）。
//
// 规则：
//   - 没起过 thread（库里 NULL）⇒ `thread/start`（带当前人格）；
//   - 有 id ⇒ 先 `thread/resume`（重新供给当前 developerInstructions）；
//   - resume 失败（rollout 被删 / 损坏 / id 失效）⇒ **新 thread/start + bootstrap**
//     （调用方用 `ExternalTurnAssembler.forceBootstrap` 生成情境），写回新 id、水位重置；
//     日志点名旧 id 与失败原因。
//
// 不做自动重试/退避：每次恢复由一次用户轮触发；失败就如实失败，下一轮再试。
import '../logging.dart';
import 'app_server_client.dart';
import 'codex_adapter.dart';

/// 一次 thread 确保的结果。
class ExternalThreadResult {
  const ExternalThreadResult({
    required this.threadId,
    required this.recovered,
    this.previousThreadId,
    this.recoveryReason,
  });

  /// 本轮可用的 thread id（新开或 resume 成功）。
  final String threadId;

  /// true = 旧的 resume 失败，已新开 thread（调用方必须走 bootstrap）。
  final bool recovered;

  /// 恢复时被放弃的旧 thread id。
  final String? previousThreadId;

  /// 恢复原因（旧 id 的 resume 失败文本）。
  final String? recoveryReason;
}

/// 按"先 resume、失败再新开"的策略确保一个可用的 thread。
class ExternalThreadKeeper {
  const ExternalThreadKeeper({required this.adapter, required this.label});

  final CodexAdapter adapter;
  final String label;

  Future<ExternalThreadResult> ensureThread({
    required String? threadId,
    required String model,
    required String cwd,
    required String developerInstructions,
    bool preserveThread = false,
    Duration? timeout,
  }) async {
    if (threadId == null || threadId.isEmpty) {
      final created = await adapter.startThread(
        model: model,
        cwd: cwd,
        developerInstructions: developerInstructions,
        timeout: timeout,
      );
      return ExternalThreadResult(threadId: created, recovered: false);
    }
    final elapsed = Stopwatch()..start();
    try {
      final resumed = await adapter.resumeThread(
        threadId: threadId,
        model: model,
        cwd: cwd,
        developerInstructions: developerInstructions,
        timeout: timeout,
      );
      if (preserveThread && resumed != threadId) {
        throw StateError('thread/resume 返回了不同的会话');
      }
      return ExternalThreadResult(threadId: resumed, recovered: false);
    } catch (e) {
      if (preserveThread || e is AppServerTimeoutException) rethrow;
      final remaining = timeout == null ? null : timeout - elapsed.elapsed;
      if (remaining != null && remaining <= Duration.zero) {
        throw AppServerTimeoutException(method: 'thread/resume', timeout: timeout!);
      }
      debugPrint(
        '[AliasAgent] external($label) thread 恢复：旧 thread "$threadId" '
        '的 resume 失败（$e）—— 新开 thread + bootstrap；更早的 native 历史不可恢复',
      );
      final created = await adapter.startThread(
        model: model,
        cwd: cwd,
        developerInstructions: developerInstructions,
        timeout: remaining,
      );
      debugPrint('[AliasAgent] external($label) thread 已恢复为新 thread "$created"'
          '（旧 "$threadId" 被放弃）');
      return ExternalThreadResult(
        threadId: created,
        recovered: true,
        previousThreadId: threadId,
        recoveryReason: '$e',
      );
    }
  }
}
