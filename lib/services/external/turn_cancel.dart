// 外部 turn 的取消（change `add-external-harness-agent` 任务 4.5 / design D9）。
//
// 首选 App Server 的中断 RPC（`turn/interrupt`），并在 `shutdown_timeout_ms` 内等该
// turn 以 `turn/completed` 的 `interrupted` 状态收尾；中断 RPC 无响应 / 报错 / 超时
// ⇒ 兜底杀进程树（`AppServerProcessManager.forceKill`）。取消**不写公开行**（写库在
// runner 的失败/取消路径处禁止）；返回结果由 runner 映射成 `AgentRunResult.cancelled`。
import 'dart:async';

import '../logging.dart';
import 'app_server_client.dart';
import 'codex_adapter.dart';
import 'process_manager.dart';

/// 取消的两种结局：中断 RPC 成功收尾 / 超时兜底杀进程。
enum ExternalCancelKind { interrupted, killed }

class ExternalCancelResult {
  const ExternalCancelResult({required this.kind});

  final ExternalCancelKind kind;

  bool get processKilled => kind == ExternalCancelKind.killed;
}

/// 在途外部 turn 的取消器。
class ExternalTurnCanceller {
  const ExternalTurnCanceller({
    required this.adapter,
    required this.manager,
    required this.label,
    required this.shutdownTimeout,
  });

  final CodexAdapter adapter;
  final ExternalProcessHost manager;
  final String label;

  /// 等 `interrupted` 收尾的上界（= provider 的 `shutdown_timeout_ms`，不另造数）。
  final Duration shutdownTimeout;

  Future<ExternalCancelResult> cancel({
    required String threadId,
    required String turnId,
  }) async {
    final client = adapter.client;
    // true = 收到了本轮 interrupted；false = 流先关了，再等也等不到。
    final settled = Completer<bool>();
    final subscription = client.notifications.listen((notification) {
      if (notification['method'] != 'turn/completed') return;
      final params = notification['params'];
      if (params is! Map) return;
      final turn = params['turn'];
      if (turn is Map &&
          turn['id'] == turnId &&
          turn['status'] == 'interrupted' &&
          !settled.isCompleted) {
        settled.complete(true);
      }
    }, onDone: () {
      // 进程退出 / 通知流关闭：不要白等满 shutdown_timeout_ms（任务 1.1）。
      if (!settled.isCompleted) settled.complete(false);
    });
    try {
      try {
        // 中断 RPC 自己也带上界：服务端不回包时必须能走到兜底杀进程。
        await adapter.interruptTurn(
          threadId: threadId,
          turnId: turnId,
          timeout: shutdownTimeout,
        );
        final interrupted = await settled.future.timeout(
          shutdownTimeout,
          onTimeout: () => false,
        );
        if (interrupted) {
          debugPrint('[AliasAgent] external($label) 取消完成：turn $turnId 已中断');
          return const ExternalCancelResult(kind: ExternalCancelKind.interrupted);
        }
        if (!client.isClosed) {
          debugPrint('[AliasAgent] external($label) 取消超时：中断后 '
              '${shutdownTimeout.inMilliseconds}ms 内没有 interrupted 收尾，兜底杀进程');
        } else {
          debugPrint('[AliasAgent] external($label) 取消：通知流已关闭（进程退出），'
              '无需再等 interrupted 收尾');
        }
      } on AppServerTimeoutException catch (e) {
        debugPrint('[AliasAgent] external($label) 取消超时（$e），兜底杀进程');
      } catch (e) {
        debugPrint('[AliasAgent] external($label) 中断 RPC 失败（$e），兜底杀进程');
      }
      await manager.forceKill(reason: '取消超时/中断失败');
      return const ExternalCancelResult(kind: ExternalCancelKind.killed);
    } finally {
      await subscription.cancel();
    }
  }
}
