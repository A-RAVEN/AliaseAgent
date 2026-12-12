// 外部 harness 的运行实例（change `add-external-harness-agent` 任务 7.2 / design D2、D3、
// D4、D9、D10）。
//
// 实现 `AgentRunner` 最小接口，但 MUST NOT：
//   - 创建/销毁 sidecar 上下文（`ensureContext` 只记录工作区）；
//   - 走 `ToolCatalog` 的工具循环、创建 `summary_nodes`、产出 `ContextBreakdown`；
//   - 参与层级压缩 / 占用环（`contextSnapshot` 恒 null、`compactionStatus` 恒 idle）。
//
// 一轮的编排：写用户消息（单聊）→ 装配 bootstrap/增量 → 懒启动进程 → 开/续 thread（人格走
// thread 级 developerInstructions）→ 跑 turn（反应轮经 MCP `group_react` 交卷循环）→
// 事件翻译/落库/回调 → **成功后才**推进水位；失败/取消不写公开行、不推进水位。
import 'dart:async';

import '../../models/compaction_status.dart';
import '../../models/group_member.dart';
import '../../models/message.dart';
import '../../models/provider_config.dart';
import '../agent.dart';
import '../agent_runner.dart';
import '../config_service.dart';
import '../context_snapshot.dart';
import '../group_member_context.dart';
import '../group_member_repository.dart';
import '../group_prompts.dart';
import '../logging.dart';
import '../message_repository.dart';
import '../send_receipt.dart';
import '../session_repository.dart';
import '../workspace.dart';
import 'app_server_client.dart';
import 'codex_adapter.dart';
import 'codex_model_discovery.dart';
import 'codex_event_translator.dart';
import 'external_history_writer.dart';
import 'external_turn_events.dart';
import 'group_react_bridge.dart';
import 'group_route_bridge.dart';
import 'mcp_injection.dart';
import 'mcp_server.dart';
import 'process_manager.dart';
import 'reaction_loop.dart';
import 'submission_attempt.dart';
import 'thread_lifecycle.dart';
import 'turn_assembly.dart';
import 'turn_cancel.dart';

/// 外部 runner 的不可变运行配置（模板字段冻结在实例上，与内置同口径）。
class ExternalHarnessConfig {
  const ExternalHarnessConfig({
    required this.model,
    required this.systemPrompt,
    this.thinkingEffort,
    this.preserveSystemPrompt = false,
    this.acceptsImages = false,
  });

  final String model;
  final String systemPrompt;
  final bool preserveSystemPrompt;
  final bool acceptsImages;
  final String? thinkingEffort;
}

/// 一个外部成员 / 单聊会话的运行实例。
class ExternalHarnessRunner implements AgentRunner {
  ExternalHarnessRunner({
    required this.sessionId,
    required this.handle,
    required this.agentTypeName,
    required this.config,
    required this.provider,
    required String workspace,
    required this.sessionRepo,
    required this.memberRepo,
    required this.messageRepo,
    required this.host,
    this.member,
    this.groupAnnouncement,
    this.mcpInjection,
    this.bridgeRegistry,
    this.routeBridgeRegistry,
    this.toolBridge,
    this.mcpRounds,
    this.callbacks = const AgentCallbacks(),
    bool allowRustSingleChat = false,
    String? label,
  })  : _workspace = workspace,
        _label = label ?? handle {
    final processHost = host;
    if (allowRustSingleChat && member == null && processHost is AppServerProcessManager) {
      processHost.preferRustForSingleChat();
    }
  }

  @override
  final String sessionId;

  @override
  final String handle;

  @override
  final String agentTypeName;

  @override
  final GroupMemberContext? member;

  final Future<String?> Function()? groupAnnouncement;

  final ExternalHarnessConfig config;
  final ProviderConfig provider;

  @override
  AgentCallbacks callbacks;

  @override
  final AgentMetering metering = AgentMetering();

  final SessionRepository sessionRepo;
  final GroupMemberRepository memberRepo;
  final MessageRepository messageRepo;
  final ExternalProcessHost host;

  /// 群成员进程的 MCP 注入（单聊也注入，只挂应用工具）。
  final ExternalMcpInjection? mcpInjection;

  /// 反应轮交卷桥（group service 提供；单聊为 null）。
  final GroupReactBridgeRegistry? bridgeRegistry;

  /// 群主合并轮交卷桥（任务 14.4；单聊为 null）。
  final GroupRouteBridgeRegistry? routeBridgeRegistry;

  /// 应用工具面（任务 14.1/14.2：与 runner 的工作区同源；单聊也注册）。
  final ExternalToolBridge? toolBridge;

  /// 当前轮类型（MCP 桥按轮校验交卷工具；单聊为 null）。
  final ExternalMcpRoundRegistry? mcpRounds;

  final String _label;

  late final ExternalTurnAssembler _assembler = ExternalTurnAssembler(
    messageRepo: messageRepo,
    sessionRepo: sessionRepo,
    memberRepo: memberRepo,
  );

  String? _workspace;
  String? _threadId;
  int _roundGeneration = 0;
  AppServerConnection? _connection;

  /// Ask the running harness about its selected (or default) model on demand.
  Future<bool> canReadImages() async {
    final client = _connection;
    if (client != null) {
      final cursors = <String>{};
      String? cursor;
      try {
        do {
          final page = await AppServerCodexModelListSource.fetchConnectedPage(
            client,
            cursor: cursor,
          );
          for (final entry in page.data) {
            final selected = config.model.isEmpty
                ? entry['isDefault'] == true
                : entry['id'] == config.model || entry['model'] == config.model;
            final modalities = entry['inputModalities'];
            if (selected && modalities is List) {
              return modalities.contains('image');
            }
          }
          cursor = page.nextCursor;
        } while (cursor != null && cursors.add(cursor));
      } catch (e) {
        debugPrint('[AliasAgent] Codex model/list 读取图片能力失败：$e');
      }
    }
    final cached = provider.models
        .where((m) => m.id == config.model)
        .firstOrNull;
    if (cached != null && cached.inputModalities.isNotEmpty) {
      return cached.inputModalities.contains('image');
    }
    return config.acceptsImages;
  }
  bool? _catalogOwner;
  String? _currentTurnId;
  Future<AgentRunResult>? _currentRound;
  Future<void>? _retireFuture;
  bool _streaming = false;
  bool _disposed = false;
  bool _retiring = false;
  bool _cancelRequested = false;

  /// 本轮取消信号：`turn/start` 等异步边界用它立刻结束等待（任务 1.1）。
  Completer<void>? _roundCancel;

  /// 本轮"还没有 turn id"时的进程回收：整个轮次**只发起一次**，结束前等待它。
  Future<void>? _preTurnTeardown;

  /// 本轮的 turn 中断：整个轮次只发起一次，结束前等待它（避免迟到的兜底 kill
  /// 落在下一轮的进程上）。
  Future<void>? _cancelFuture;

  /// `turn/start` 在途：此时取消由竞态决定"中断还是回收进程"，`cancel()` 不直接杀。
  bool _turnStarting = false;

  @override
  bool get isStreaming => _streaming;

  @override
  bool get isRetiring => _retiring;

  @override
  ContextSnapshot? get contextSnapshot => null;

  @override
  CompactionStatus get compactionStatus => CompactionStatus.idle;

  @override
  bool get acceptsImages => false;

  @override
  String get modelName => config.model;

  // ---------------------------------------------------------------------------
  // 生命周期
  // ---------------------------------------------------------------------------

  @override
  Future<bool> ensureContext({
    String? defaultWorkspace,
    bool validateWorkspace = true,
  }) async {
    if (_disposed) throw AgentDisposedException(sessionId);
    if (_retiring) throw AgentRetiredException(sessionId, agentTypeName);
    if (defaultWorkspace != null) {
      if (validateWorkspace) {
        final problem = workspaceProblem(defaultWorkspace);
        if (problem != null) {
          throw WorkspaceUnavailableException(
            path: defaultWorkspace,
            reason: '$problem（会话 "$sessionId" / 模板 "$agentTypeName"）',
            sessionId: sessionId,
          );
        }
      }
      _workspace = defaultWorkspace;
    }
    _workspace ??= ConfigService.workspaceDir;
    // 任务 14.2：工具执行专用 sidecar 上下文（工作区 = 当前工作区）。它只承载经桥
    // 转发的应用工具调用，不做消息投影 / 不建 LLM 上下文。
    await toolBridge?.ensureContext(_workspace!);
    return true;
  }

  @override
  Future<void> restore() async {
    // 外部 harness 的上下文在它自己的 native thread 里：不读本库全量历史。
  }

  @override
  Future<void> assembleMemberView() async {
    // 增量由 ExternalTurnAssembler 在每轮现算，不做成员视图快照。
  }

  @override
  Future<List<Message>> memberViewForRound() async => const <Message>[];

  @override
  Future<void> setWorkspace(String path) async {
    if (_disposed) throw AgentDisposedException(sessionId);
    if (_retiring) throw AgentRetiredException(sessionId, agentTypeName);
    if (_streaming) {
      throw StateError(
          'agent_busy: 会话 "$sessionId" 正在生成，不能切换工作路径（不排队、值未改动）');
    }
    final problem = workspaceProblem(path);
    if (problem != null) {
      throw WorkspaceUnavailableException(
        path: path,
        reason: problem,
        sessionId: sessionId,
      );
    }
    // 任务 14.2：工具执行上下文与 runner 的 `_workspace` 同源更新（两处同源，不许漂）。
    await toolBridge?.setWorkspace(path);
    _workspace = path;
  }

  @override
  Future<void> waitForRounds() async {
    final round = _currentRound;
    if (round == null) return;
    try {
      await round;
    } catch (_) {
      // 轮自己失败也算"结束"。
    }
  }

  @override
  void cancel() {
    if (_disposed || _retiring) return;
    // 空闲时按"取消"不许顺手杀掉已经预热的进程：只有本轮在跑才需要收尾。
    if (!_streaming) return;
    toolBridge?.executor.imageTool?.cancel();
    // 取消可能早于第一个 turn 真正开始（用户手快 / 进程还在启动）：先记下来，
    // 各异步边界看到它就直接收尾 —— 不能让「取消」静默丢掉。
    _cancelRequested = true;
    final signal = _roundCancel;
    if (signal != null && !signal.isCompleted) signal.complete();
    final threadId = _threadId;
    final turnId = _currentTurnId;
    final connection = _connection;
    if (threadId != null && turnId != null && connection != null) {
      unawaited(_ensureCancelRound(connection, threadId, turnId));
      return;
    }
    if (_turnStarting) {
      // `turn/start` 在途：竞态胜负未定时**不**直接杀进程。start 先赢就走正常
      // interrupt；取消先赢时由 `_startTurnOrCancel` 唯一负责回收并等待。
      return;
    }
    // 还没有开始 turn（进程启动 / 建 thread）：没有可中断的 turn，按现有进程收尾
    // 策略回收。整个轮次只发起一次，结束前等待（见 `_cancelledAfterReclaim`）。
    debugPrint('[AliasAgent] external($_label) 取消发生在 turn 开始前：回收进程');
    unawaited(_teardownBeforeTurn());
  }

  /// turn 尚未开始时的唯一回收动作（幂等）：本轮结束前必须 await 它。
  Future<void> _teardownBeforeTurn() =>
      _preTurnTeardown ??= host.forceKill(reason: '取消：turn 尚未开始');

  /// 本轮的 turn 中断（幂等）：同一轮只发一次，结束前必须 await 它。
  Future<void> _ensureCancelRound(
    AppServerConnection connection,
    String threadId,
    String turnId,
  ) =>
      _cancelFuture ??= _cancelRound(connection, threadId, turnId);

  /// 取消收尾：先等回收/中断真正结束，再交还 cancelled。
  ///
  /// 这样迟到的兜底 kill 不会落到下一轮的进程上，`isStreaming` 也不会早于回收完成。
  Future<AgentRunResult> _cancelledAfterReclaim() async {
    await _awaitReclamation();
    return _cancelledRun();
  }

  /// 等本轮的取消动作真正结束（幂等；没有取消过就是空操作）。
  Future<void> _awaitReclamation() async {
    final cancel = _cancelFuture;
    if (cancel != null) {
      try {
        await cancel;
      } catch (_) {}
    }
    final teardown = _preTurnTeardown;
    if (teardown != null) {
      try {
        await teardown;
      } catch (_) {}
    }
  }

  /// 取消发生在进程 spawn 之前：`ensureStarted` 之后才出现的进程属于本轮，
  /// 必须由本轮回收，不许留给下一轮复用。
  Future<void> _reclaimLateStart() async {
    await _cancelledGuarded(_teardownBeforeTurn);
    if (_cancelRequested && host.isRunning) {
      debugPrint('[AliasAgent] external($_label) 取消后迟到启动的进程：本轮回收');
      await _cancelledGuarded(
        () => host.forceKill(reason: '取消：turn 开始前迟到启动的进程'),
      );
    }
  }

  static Future<void> _cancelledGuarded(Future<void> Function() action) async {
    try {
      await action();
    } catch (_) {}
  }

  Future<void> _cancelRound(
      AppServerConnection connection, String threadId, String turnId) async {
    try {
      final adapter = CodexAdapter(
          client: connection,
          label: _label,
          groupAnnouncement: groupAnnouncement,
          memberName: member?.displayName,
        );
      final canceller = ExternalTurnCanceller(
        adapter: adapter,
        manager: host,
        label: _label,
        shutdownTimeout: Duration(milliseconds: provider.shutdownTimeoutMs),
      );
      await canceller.cancel(threadId: threadId, turnId: turnId);
    } catch (e) {
      debugPrint('[AliasAgent] external($_label) 取消失败：$e');
    }
  }

  @override
  Future<void> dispose() async {
    if (_disposed) return;
    // 销毁一个仍在跑的实例：先走取消收尾。否则 dispose 会等一个在途 turn（可能永远
    // 等不到），临时库/进程也会被拖到下一个用例（任务 1.1 的回收要求）。
    if (_streaming) cancel();
    _disposed = true;
    await waitForRounds();
    await host.dispose();
    _connection?.dispose();
    _connection = null;
    // 工具执行上下文与 MCP 令牌在 runner 销毁时一起回收（不留可冒用的令牌）。
    await toolBridge?.dispose();
  }

  @override
  Future<void> retire() {
    if (_retiring) return _retireFuture ?? Future<void>.value();
    _retiring = true;
    _retireFuture = waitForRounds();
    return _retireFuture!;
  }

  @override
  Future<void> waitForRetirement() =>
      _retireFuture ?? Future<void>.value();

  // ---------------------------------------------------------------------------
  // 执行
  // ---------------------------------------------------------------------------

  @override
  Future<AgentRunResult> send(
    String text, {
    List<String> attachments = const [],
    bool writeUserMessage = true,
    bool reaction = false,
    bool mustRespond = false,
    bool groupRoute = false,
    SendReceipt? receipt,
  }) => _beginSend(text, attachments: attachments,
      writeUserMessage: writeUserMessage, reaction: reaction,
      mustRespond: mustRespond, groupRoute: groupRoute, receipt: receipt);

  Future<AgentRunResult> _beginSend(
    String text, {
    List<String> attachments = const [],
    bool writeUserMessage = true,
    bool reaction = false,
    bool mustRespond = false,
    bool groupRoute = false,
    SendReceipt? receipt,
    ExternalTurnPlan? continuation,
  }) {
    // 合并轮是反应轮的一种形态（与内置同一参数校验）。
    if (groupRoute && !reaction) {
      throw ArgumentError('groupRoute: true 必须与 reaction: true 同时使用（合并轮=反应轮形态）');
    }
    if (_disposed) throw AgentDisposedException(sessionId);
    if (_retiring) throw AgentRetiredException(sessionId, agentTypeName);
    if (_streaming) {
      return Future.value(
          AgentRunResult.busy(metering: AgentMeteringSnapshot.of(metering)));
    }
    if (attachments.isNotEmpty) {
      debugPrint('[AliasAgent] external($_label) v1 不转发图片附件：'
          '${attachments.length} 张（界面按既有提示显示「图片未发送」）');
    }
    _roundGeneration++;
    _cancelRequested = false;
    _preTurnTeardown = null;
    _cancelFuture = null;
    _turnStarting = false;
    _streaming = true;
    callbacks.onStreamingChanged?.call(true);
    _roundCancel = Completer<void>();
    final round = _runRound(
      text: text,
      attachments: attachments,
      continuation: continuation,
      writeUserMessage: writeUserMessage,
      reaction: reaction,
      mustRespond: mustRespond,
      groupRoute: groupRoute,
      receipt: receipt,
    ).then((result) async {
      await callbacks.onGroupActivityRunCompleted
          ?.call(result.status == AgentRunStatus.cancelled);
      return result;
    });
    _currentRound = round;
    return round.whenComplete(() {
      toolBridge?.executor.imageTool?.endRound();
      _streaming = false;
      _currentRound = null;
      _roundCancel = null;
      callbacks.onStreamingChanged?.call(false);
    });
  }

  AgentRunResult _cancelledRun() => AgentRunResult.cancelled(
      metering: AgentMeteringSnapshot.of(metering));

  Future<AgentRunResult> _runRound({
    required String text,
    required List<String> attachments,
    ExternalTurnPlan? continuation,
    required bool writeUserMessage,
    required bool reaction,
    required bool mustRespond,
    bool groupRoute = false,
    SendReceipt? receipt,
  }) async {
    var synchronizingRole = false;
    _GroupRoleSyncFailure? bridgeFailure;
    try {
      if (_cancelRequested) return _cancelledAfterReclaim();
      // 单聊：先把用户消息落库（与内置一致；群成员轮由 group service 负责）。
      String? userMessageId;
      if (writeUserMessage && member == null &&
          (text.trim().isNotEmpty || attachments.isNotEmpty)) {
        final userMessage = await messageRepo.insert(
          sessionId: sessionId,
          role: 'user',
          content: text,
          attachments: attachments,
          displayPartsJson: attachments.isEmpty
              ? null
              : Message.imageInputDisplayMetadata(false),
          receipt: receipt,
        );
        userMessageId = userMessage.id;
        // 13.5：与内置一致（agent.dart 落库后发 onUserMessage）——不发这个事件，
        // 单聊界面看不到自己刚发的消息，要刷新才出现（真实 GUI 验收抓到）。
        callbacks.onUserMessage?.call(userMessage);
      } else {
        await receipt?.acceptWithoutMessage();
      }
      if (_cancelRequested) return _cancelledAfterReclaim();
      await toolBridge?.executor.imageTool?.beginRound(userMessageId);
      final trigger = attachments.isNotEmpty && writeUserMessage && member == null
          ? [
              if (text.trim().isNotEmpty) text,
              for (final path in attachments)
                '[图片未发送：当前模型不接收图片输入；图片路径：$path]',
            ].join('\n')
          : text.trim().isNotEmpty
              ? text
              : await _lastPublicUserMessage(sessionId);
      final developerInstructions = _developerInstructions;

      var plan = continuation ?? await _plan(triggerMessage: trigger);
      if (_cancelRequested) return _cancelledAfterReclaim();

      final injection = mcpInjection;
      final owner = member != null && injection != null
          ? (await sessionRepo.get(sessionId))?.ownerMemberId == member!.memberId
          : null;
      if (continuation != null && owner != null && _catalogOwner != owner) {
        throw StateError('成员身份已变更，本次已结束，可重新点名。');
      }
      final roleChanged = _catalogOwner != null && _catalogOwner != owner;
      synchronizingRole = roleChanged || owner == true || (reaction && owner != null);
      final startupBudget = Duration(
        milliseconds: provider.startupTimeoutMs.clamp(1, 1 << 31),
      );
      const catalogTimeout = Duration(seconds: 10);
      if (_cancelRequested) return _cancelledAfterReclaim();
      if (roleChanged && host.isRunning) {
        // A live Codex thread can keep its original MCP catalog. Reopen only
        // this member's process and resume the same thread before sending input.
        await host.forceKill(reason: '群主身份变更，刷新工具目录');
        if (_cancelRequested) return _cancelledAfterReclaim();
      }
      final budget = Stopwatch()..start();
      Duration timeLeft() => startupBudget - budget.elapsed;
      Duration remaining() {
        final left = timeLeft();
        if (left > Duration.zero) return left;
        throw AppServerTimeoutException(
          method: '准备群主工具',
          timeout: startupBudget,
        );
      }

      Duration catalogTimeLeft() {
        final left = remaining();
        return left < catalogTimeout ? left : catalogTimeout;
      }

      if (injection != null) await injection.prepare();
      if (_cancelRequested) return _cancelledAfterReclaim();
      final workspace = _workspace ?? ConfigService.workspaceDir;
      final extraArguments = injection?.extraArguments ?? const <String>[];
      final endpoint = injection?.serverUrl;
      late AppServerConnection connection;
      late CodexAdapter adapter;
      late ExternalThreadResult thread;
      for (var attempt = 0; ; attempt++) {
        final processHost = host;
        final existing = _connection;
        final failureBaseline = existing is AppServerClient && endpoint != null
            ? existing.memberMcpInitFailureCount(endpoint)
            : 0;
        final threadId = attempt == 0 ? plan.threadId : thread.threadId;
        connection = synchronizingRole && processHost is AppServerProcessManager
            ? await processHost.ensureStarted(
                workspace: workspace,
                extraArguments: extraArguments,
                environment: injection?.environment,
                startupBudget: remaining(),
              )
            : await processHost.ensureStarted(
                workspace: workspace,
                extraArguments: extraArguments,
                environment: injection?.environment,
              );
        if (_cancelRequested) {
          _connection = connection;
          await _reclaimLateStart();
          return _cancelledAfterReclaim();
        }
        final connectionChanged = !identical(existing, connection);
        _connection = connection;
        adapter = CodexAdapter(
          client: connection,
          label: _label,
          groupAnnouncement: groupAnnouncement,
          memberName: member?.displayName,
        );

        final previousRecovery = attempt > 0 && thread.recovered;
        thread = await ExternalThreadKeeper(
          adapter: adapter,
          label: _label,
        ).ensureThread(
          threadId: threadId,
          model: config.model,
          cwd: workspace,
          developerInstructions: developerInstructions,
          preserveThread: continuation != null || roleChanged || attempt > 0,
          timeout: synchronizingRole ? catalogTimeLeft() : null,
        );
        _threadId = thread.threadId;
        if (_cancelRequested) return _cancelledAfterReclaim();
        if (previousRecovery) {
          plan = await _plan(triggerMessage: trigger, forceBootstrap: true);
          if (_cancelRequested) return _cancelledAfterReclaim();
        }
        if (!synchronizingRole) break;

        final catalog = await Future.any<GroupRoleCatalogStatus?>([
          adapter.readGroupRoleCatalog(
            threadId: thread.threadId,
            serverName: ExternalMcpInjection.serverName,
            owner: owner!,
            timeout: catalogTimeLeft(),
            hasMemberInitFailure: () {
              final current = connection;
              return current is AppServerClient &&
                  endpoint != null &&
                  current.memberMcpInitFailureCount(endpoint) >
                      (connectionChanged ? 0 : failureBaseline);
            },
          ),
          _roundCancel!.future.then((_) => null),
        ]);
        if (_cancelRequested) return _cancelledAfterReclaim();
        if (catalog == GroupRoleCatalogStatus.ready) break;
        final failure = _catalogFailure(catalog!);
        if (catalog != GroupRoleCatalogStatus.bridgeUnavailable || attempt > 0) {
          if (catalog == GroupRoleCatalogStatus.timedOut && bridgeFailure != null) {
            throw bridgeFailure;
          }
          throw failure;
        }
        bridgeFailure = failure;

        // Codex can retain a failed MCP initialization on a live thread.
        // Reopen this member's process once, before submitting any model input.
        await host.forceKill(reason: '重新连接群主本地工具服务');
        if (_cancelRequested) return _cancelledAfterReclaim();
        if (timeLeft() <= Duration.zero) throw failure;
      }

      if (groupRoute && owner != null &&
          (await sessionRepo.get(sessionId))?.ownerMemberId != member!.memberId) {
        throw const _GroupRoleSyncFailure('群主身份已变更，请重新发送。');
      }
      _catalogOwner = owner;
      synchronizingRole = false;
      if (_cancelRequested) return _cancelledAfterReclaim();
      if (thread.recovered) {
        // 恢复：本轮必须发 bootstrap（不是增量），水位重置到 bootstrap 覆盖处。
        plan = await _plan(triggerMessage: trigger, forceBootstrap: true);
        if (_cancelRequested) return _cancelledAfterReclaim();
      }

      final writer = ExternalHistoryWriter(
        workspace: _workspace,
        messageRepo: messageRepo,
        sessionRepo: sessionRepo,
        groupActivityRunId: callbacks.groupActivityRunId?.call(),
        sessionId: sessionId,
        memberId: member?.memberId,
        userMessageId: userMessageId,
      );

      try {
        if (reaction && member != null) {
          if (groupRoute) {
            return await _runOwnerRound(
              adapter: adapter,
              connection: connection,
              writer: writer,
              plan: plan,
              mustRespond: mustRespond,
              resumeSubmission: continuation != null,
            );
          }
          return await _runReaction(
            adapter: adapter,
            connection: connection,
            writer: writer,
            plan: plan,
            mustRespond: mustRespond,
              resumeSubmission: continuation != null,
          );
        }
        return await _runNormalTurn(
          adapter: adapter,
          connection: connection,
          writer: writer,
          plan: plan,
        );
      } finally {
        if (_cancelRequested) {
          for (final activity in await writer.cancelPendingGroupTools()) {
            callbacks.emitTool('tool.result', activity, null);
          }
        }
      }
    } catch (e) {
      debugPrint('[AliasAgent] external($_label) 一轮失败：$e');
      if (_cancelRequested) return _cancelledAfterReclaim();
      if (synchronizingRole) {
        // The process might already have discovered the new role. Discard it
        // so a subsequent role change cannot reuse a partially updated catalog.
        await host.forceKill(reason: '群主工具同步失败');
        final stage = e is AppServerTimeoutException
            ? '等待 Codex 会话超时'
            : '无法启动或恢复 Codex 会话';
        return AgentRunResult.failed(
          error: e is _GroupRoleSyncFailure
              ? e.message
              : bridgeFailure?.message ?? '群主工具同步失败：$stage',
          metering: AgentMeteringSnapshot.of(metering),
        );
      }
      return AgentRunResult.failed(
        error: '$e',
        metering: AgentMeteringSnapshot.of(metering),
      );
    }
  }

  _GroupRoleSyncFailure _catalogFailure(GroupRoleCatalogStatus status) {
    final reason = switch (status) {
      GroupRoleCatalogStatus.bridgeUnavailable =>
        '无法连接本地工具服务。恢复连接后请在原群重新发送。若持续失败，请从托盘退出应用，再打开同一版本。',
      GroupRoleCatalogStatus.serverMissing =>
        '无法读取 Codex 工具目录，未发现 AliasAgent 工具服务。请重新发送。',
      GroupRoleCatalogStatus.serverError =>
        '无法读取 Codex 工具目录，AliasAgent 工具服务返回错误。请重新发送。',
      GroupRoleCatalogStatus.invalid =>
        '无法读取 Codex 工具目录，响应无效或不完整。请重新发送。',
      GroupRoleCatalogStatus.timedOut => '等待 Codex 工具目录超时。请重新发送。',
      GroupRoleCatalogStatus.unreadable => '无法读取 Codex 工具目录。请重新发送。',
      GroupRoleCatalogStatus.missingRoute =>
        'Codex 工具目录缺少 group_route。请重新发送以刷新目录。',
      GroupRoleCatalogStatus.missingReact =>
        'Codex 工具目录缺少 group_react。请在群设置中确认成员后重新发送。',
      GroupRoleCatalogStatus.staleOwnerPermissions =>
        'Codex 工具目录未更新为普通成员权限。请重新发送。',
      GroupRoleCatalogStatus.ready => throw StateError('工具目录已就绪'),
    };
    return _GroupRoleSyncFailure('群主工具同步失败：$reason');
  }

  Future<AgentRunResult> _runNormalTurn({
    required CodexAdapter adapter,
    required AppServerConnection connection,
    required ExternalHistoryWriter writer,
    required ExternalTurnPlan plan,
  }) async {
    if (_cancelRequested) return _cancelledAfterReclaim();
    final pump = ExternalTurnEventPump(
      notifications: connection.notifications,
      translator: CodexEventTranslator(),
      writer: writer,
      callbacks: callbacks,
      metering: metering,
      // 单聊由泵写最终行；群成员的公开行在下面按轮类型决定。
      writeFinalMessage: member == null,
      emitStreamingChanges: false,
      // 通知流关闭时按"用户已取消 / 进程异常"给出正确终态（任务 1.1）。
      cancelRequested: () => _cancelRequested,
    );
    pump.start();
    try {
      final turnId = await _startTurnOrCancel(adapter, plan);
      if (turnId == null) return _cancelledAfterReclaim();
      pump.bindTurn(turnId);
      _currentTurnId = turnId;
      if (_cancelRequested) {
        // 取消发生在 turn/start 在途且 start 先赢：走正常 interrupt。
        unawaited(_ensureCancelRound(connection, _threadId!, turnId));
      }
      final result = await pump.finished;
      if (result.status == 'interrupted') {
        return _cancelledAfterReclaim();
      }
      if (result.status != 'completed') {
        if (_cancelRequested) return _cancelledAfterReclaim();
        return AgentRunResult.failed(
          error: result.error ?? '外部 turn 失败（status=${result.status}）',
          metering: AgentMeteringSnapshot.of(metering),
        );
      }
      Message? publicMessage = result.publicMessage;
      if (member != null) {
        final finalText = result.finalText ?? '';
        if (finalText.trim().isNotEmpty) {
          publicMessage = await writer.writeFinal(finalText);
          callbacks.onAssistantMessage?.call(publicMessage, true);
        }
      }
      // 取消请求先到、turn 仍自然完成：也要等中断/回收真正结束再交还，
      // 否则迟到的兜底 kill 会落到下一轮。
      if (_cancelRequested) await _awaitReclamation();
      await _commit(plan.watermark, _threadId!);
      return AgentRunResult.completed(
        finalText: result.finalText ?? '',
        metering: AgentMeteringSnapshot.of(metering),
        publicMessage: publicMessage,
      );
    } finally {
      _currentTurnId = null;
      await pump.dispose();
    }
  }

  /// 开始本轮 turn；取消发生在 `turn/start` 在途时由**这一处**决定并等待回收。
  ///
  /// 竞态里只有"结算"没有副作用：start 先赢就返回 turn id（取消改走正常
  /// `turn/interrupt`），取消先赢就执行唯一一次进程回收并 await 它。绝不留下一个
  /// 迟到的 `forceKill` 去杀已经正常中断的进程或下一轮的进程。
  Future<String?> _startTurnOrCancel(
    CodexAdapter adapter,
    ExternalTurnPlan plan,
  ) async {
    final signal = _roundCancel;
    if (_cancelRequested || (signal?.isCompleted ?? false)) {
      // 取消早于 turn 开始：唯一回收点在 `_teardownBeforeTurn`，这里只负责等待。
      await _cancelledGuarded(_teardownBeforeTurn);
      return null;
    }
    _turnStarting = true;
    try {
      final start = adapter.startTurn(
        threadId: _threadId!,
        text: plan.text,
        model: config.model,
        effort: config.thinkingEffort,
        cwd: _workspace,
      );
      final outcome = Completer<Object?>();
      void settle(Object? winner) {
        if (!outcome.isCompleted) outcome.complete(winner);
      }

      start.then(
        (turnId) => settle(turnId),
        onError: (Object error, StackTrace stack) =>
            settle(_StartTurnFailed(error, stack)),
      );
      signal?.future.then((_) => settle(const _RoundCancelled()));
      final winner = await outcome.future;
      if (winner is _RoundCancelled) {
        debugPrint('[AliasAgent] external($_label) 取消发生在 turn/start 在途：回收进程');
        await _cancelledGuarded(_teardownBeforeTurn);
        return null;
      }
      if (winner is _StartTurnFailed) {
        Error.throwWithStackTrace(winner.error, winner.stack);
      }
      return winner as String;
    } finally {
      _turnStarting = false;
    }
  }

  AgentRunResult _protocolFailure(SubmissionAttempt attempt, ExternalTurnPlan plan,
      {required bool mustRespond, required bool groupRoute, required bool resumable}) {
    final generation = _roundGeneration;
    final threadId = _threadId!;
    final continuation = ExternalTurnPlan(threadId: threadId, isBootstrap: false,
        text: '', watermark: plan.watermark);
    return AgentRunResult.protocolExhausted(
      error: attempt.pauseReason!,
      correctionsUsed: attempt.budget.used,
      metering: AgentMeteringSnapshot.of(metering),
      resumeProtocolStep: !resumable ? null : () async {
        if (_disposed || _retiring || _roundGeneration != generation ||
            _streaming || _threadId != threadId) {
          return AgentRunResult.failed(error: '原工作记录已失效，本次已结束，可重新点名。',
              metering: AgentMeteringSnapshot.of(metering));
        }
        return _beginSend('', writeUserMessage: false, reaction: true,
            groupRoute: groupRoute, mustRespond: mustRespond, continuation: continuation);
      },
    );
  }

  Future<AgentRunResult> _runReaction({
    required CodexAdapter adapter,
    required AppServerConnection connection,
    required ExternalHistoryWriter writer,
    required ExternalTurnPlan plan,
    required bool mustRespond,
    required bool resumeSubmission,
  }) async {
    final registry = bridgeRegistry;
    if (registry == null) {
      throw StateError('反应轮需要 GroupReactBridgeRegistry（MCP 桥未接线）');
    }
    final bridge = GroupReactBridge(
      groupId: sessionId,
      memberId: member!.memberId,
    );
    registry.attach(bridge);
    mcpRounds?.setMember(
        member!.memberId, ExternalMcpRoundMode.reaction, onWrongMode: bridge.handle);
    try {
      final loop = ExternalReactionLoop(
        client: connection,
        adapter: adapter,
        writer: writer,
        callbacks: callbacks,
        metering: metering,
        bridge: bridge,
        onTurnFinished: () => _currentTurnId = null,
        interruptTurn: (id) => _ensureCancelRound(connection, _threadId!, id),
        isCancelled: () => _cancelRequested,
        onTurnStarted: (turnId) {
          _currentTurnId = turnId;
          if (_cancelRequested && _threadId != null) {
            unawaited(_ensureCancelRound(connection, _threadId!, turnId));
          }
        },
      );
      final loopResult = await loop.run(
        threadId: _threadId!,
        resumeSubmission: resumeSubmission,
        contextInput: plan.text,
        mustRespond: mustRespond,
        model: config.model,
        effort: config.thinkingEffort,
        cwd: _workspace,
      );
      if (loopResult.cancelled) {
        return _cancelledAfterReclaim();
      }
      if (!loopResult.ok) {
        if (_cancelRequested) return _cancelledAfterReclaim();
        if (bridge.pauseReason != null) {
          return _protocolFailure(bridge, plan, mustRespond: mustRespond,
              groupRoute: false, resumable: loopResult.lastTurn?.status != 'failed' && !connection.isClosed);
        }
        return AgentRunResult.failed(
          error: loopResult.error ?? '外部反应轮失败',
          metering: AgentMeteringSnapshot.of(metering),
        );
      }
      final decision = loopResult.decision!;
      Message? publicMessage;
      if (!decision.isPass && ((decision.message ?? '').trim().isNotEmpty || decision.attachmentIds.isNotEmpty)) {
        publicMessage = await writer.writeFinal(decision.message!, attachmentIds: decision.attachmentIds);
        callbacks.onAssistantMessage?.call(publicMessage, true);
      }
      await _commit(plan.watermark, _threadId!);
      return AgentRunResult.completed(
        finalText: decision.message ?? '',
        metering: AgentMeteringSnapshot.of(metering),
        publicMessage: publicMessage,
        reactionPassed: decision.isPass,
      );
    } finally {
      registry.detach(member!.memberId);
      mcpRounds?.setMember(member!.memberId, ExternalMcpRoundMode.idle);
      _currentTurnId = null;
    }
  }

  /// 群主合并轮（任务 14.4 / design D3）：turn 输入 = 路由纪律段 + 群名册 + 本轮增量；
  /// `group_route` 经 MCP 桥交卷。波次屏障 / 自我提名过滤 / 预算计次全在
  /// `group_service` 侧，这里只把结构化结果带回（`routeNames` / `reactionPassed`）。
  Future<AgentRunResult> _runOwnerRound({
    required CodexAdapter adapter,
    required AppServerConnection connection,
    required ExternalHistoryWriter writer,
    required ExternalTurnPlan plan,
    required bool mustRespond,
    required bool resumeSubmission,
  }) async {
    final registry = routeBridgeRegistry;
    if (registry == null) {
      throw StateError('群主合并轮需要 GroupRouteBridgeRegistry（MCP 桥未接线）');
    }
    final roster = await memberRepo.listByGroup(sessionId);
    final rosterNames = <String>[
      for (final item in roster)
        if (!item.isRemoved) item.name,
    ];
    final bridge = GroupRouteBridge(
      groupId: sessionId,
      memberId: member!.memberId,
      rosterNames: rosterNames,
    );
    registry.attach(bridge);
    mcpRounds?.setMember(
        member!.memberId, ExternalMcpRoundMode.ownerRoute, onWrongMode: bridge.handle);
    try {
      final loop = ExternalReactionLoop(
        client: connection,
        adapter: adapter,
        writer: writer,
        callbacks: callbacks,
        metering: metering,
        routeBridge: bridge,
        onTurnFinished: () => _currentTurnId = null,
        rosterNames: rosterNames,
        selfName: member!.displayName,
        interruptTurn: (id) => _ensureCancelRound(connection, _threadId!, id),
        isCancelled: () => _cancelRequested,
        onTurnStarted: (turnId) {
          _currentTurnId = turnId;
          if (_cancelRequested && _threadId != null) {
            unawaited(_ensureCancelRound(connection, _threadId!, turnId));
          }
        },
      );
      final loopResult = await loop.run(
        threadId: _threadId!,
        resumeSubmission: resumeSubmission,
        contextInput: plan.text,
        mustRespond: mustRespond,
        model: config.model,
        effort: config.thinkingEffort,
        cwd: _workspace,
      );
      if (loopResult.cancelled) {
        return _cancelledAfterReclaim();
      }
      if (!loopResult.ok) {
        if (_cancelRequested) return _cancelledAfterReclaim();
        if (bridge.pauseReason != null) {
          return _protocolFailure(bridge, plan, mustRespond: mustRespond,
              groupRoute: true, resumable: loopResult.lastTurn?.status != 'failed' && !connection.isClosed);
        }
        return AgentRunResult.failed(
          error: loopResult.error ?? '外部群主合并轮失败',
          metering: AgentMeteringSnapshot.of(metering),
        );
      }
      final decision = loopResult.routeDecision!;
      Message? publicMessage;
      final silent = decision.pass || (decision.message.trim().isEmpty && decision.attachmentIds.isEmpty);
      if (!silent) {
        publicMessage = await writer.writeFinal(decision.message, attachmentIds: decision.attachmentIds);
        callbacks.onAssistantMessage?.call(publicMessage, true);
      }
      await _commit(plan.watermark, _threadId!);
      return AgentRunResult.completed(
        finalText: silent ? '' : decision.message,
        metering: AgentMeteringSnapshot.of(metering),
        publicMessage: publicMessage,
        reactionPassed: decision.pass,
        routeNames: decision.names,
      );
    } finally {
      registry.detach(member!.memberId);
      mcpRounds?.setMember(member!.memberId, ExternalMcpRoundMode.idle);
      _currentTurnId = null;
    }
  }

  // ---------------------------------------------------------------------------
  // 内部
  // ---------------------------------------------------------------------------

  String get _developerInstructions {
    final applicationPrompt = config.preserveSystemPrompt
        ? config.systemPrompt
        : config.systemPrompt.trim();
    final parts = <String>[if (applicationPrompt.isNotEmpty) applicationPrompt];
    final groupMember = member;
    if (groupMember != null) {
      // 与内置同一套身份锚 / 角色纪律；模板名不进模型可见处。
      parts.add(kGroupMemberIdentityPrompt(groupMember.displayName));
      parts.add(kGroupMemberRolePrompt);
    }
    return parts.join('\n\n');
  }

  Future<ExternalTurnPlan> _plan({
    String? triggerMessage,
    bool forceBootstrap = false,
  }) async {
    final session = await sessionRepo.get(sessionId);
    if (session == null) {
      throw StateError('会话 "$sessionId" 不存在：无法装配外部 turn');
    }
    final groupMember = member;
    if (groupMember == null) {
      return _assembler.planForSingle(
        session: session,
        workspace: _workspace ?? ConfigService.workspaceDir,
        triggerMessage: triggerMessage,
        forceBootstrap: forceBootstrap,
      );
    }
    final roster = await memberRepo.listByGroup(sessionId);
    return _assembler.planForGroupMember(
      group: session,
      member: GroupMember(
        id: groupMember.memberId,
        groupSessionId: sessionId,
        name: groupMember.displayName,
        templateName: agentTypeName,
        createdAt: 0,
      ),
      roster: roster,
      workspace: _workspace ?? ConfigService.workspaceDir,
      triggerMessage: triggerMessage,
      forceBootstrap: forceBootstrap,
    );
  }

  Future<void> _commit(int? watermark, String threadId) async {
    final groupMember = member;
    if (groupMember == null) {
      await _assembler.commitSession(
        sessionId: sessionId,
        threadId: threadId,
        watermark: watermark,
      );
    } else {
      await _assembler.commitGroupMember(
        memberId: groupMember.memberId,
        threadId: threadId,
        watermark: watermark,
      );
    }
  }

  Future<String?> _lastPublicUserMessage(String sessionId) async {
    final limit = member == null ? null : Zone.current[#aliasGroupVisibilitySeq] as int?;
    final rows = limit == null
        ? await messageRepo.queryRawAfterSeq(sessionId, 0)
        : await messageRepo.queryRawInRange(sessionId, 1, limit);
    String? last;
    for (final row in rows) {
      if (row['role'] != 'user') continue;
      if (row['author'] != null) continue;
      if (row['visibility'] != Message.visibilityPublic) continue;
      last = row['content'] as String?;
    }
    return last;
  }
}

class _GroupRoleSyncFailure implements Exception {
  const _GroupRoleSyncFailure(this.message);

  final String message;

  @override
  String toString() => message;
}

/// `turn/start` 竞态里"取消先赢"的哨兵（不是错误，不写失败行）。
class _RoundCancelled {
  const _RoundCancelled();
}

/// `turn/start` 竞态里 start 失败：保留原始错误与栈，交给 `_runRound` 的 catch 归一。
class _StartTurnFailed {
  const _StartTurnFailed(this.error, this.stack);

  final Object error;
  final StackTrace stack;
}
