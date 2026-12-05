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
import '../session_repository.dart';
import '../workspace.dart';
import 'app_server_client.dart';
import 'codex_adapter.dart';
import 'codex_event_translator.dart';
import 'external_history_writer.dart';
import 'external_turn_events.dart';
import 'group_react_bridge.dart';
import 'group_route_bridge.dart';
import 'mcp_injection.dart';
import 'mcp_server.dart';
import 'process_manager.dart';
import 'reaction_loop.dart';
import 'thread_lifecycle.dart';
import 'turn_assembly.dart';
import 'turn_cancel.dart';

/// 外部 runner 的不可变运行配置（模板字段冻结在实例上，与内置同口径）。
class ExternalHarnessConfig {
  const ExternalHarnessConfig({
    required this.model,
    required this.systemPrompt,
    this.thinkingEffort,
  });

  final String model;
  final String systemPrompt;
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
    this.mcpInjection,
    this.bridgeRegistry,
    this.routeBridgeRegistry,
    this.toolBridge,
    this.mcpRounds,
    this.callbacks = const AgentCallbacks(),
    String? label,
  })  : _workspace = workspace,
        _label = label ?? handle;

  @override
  final String sessionId;

  @override
  final String handle;

  @override
  final String agentTypeName;

  @override
  final GroupMemberContext? member;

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
  AppServerConnection? _connection;
  String? _currentTurnId;
  Future<AgentRunResult>? _currentRound;
  Future<void>? _retireFuture;
  bool _streaming = false;
  bool _disposed = false;
  bool _retiring = false;
  bool _cancelRequested = false;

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
    _workspace ??= ConfigService.homeDir;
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
    // 取消可能早于第一个 turn 真正开始（用户手快 / 进程还在启动）：先记下来，
    // turn 一开始就立刻中断 —— 不能让「取消」静默丢掉。
    _cancelRequested = true;
    final threadId = _threadId;
    final turnId = _currentTurnId;
    final connection = _connection;
    if (threadId == null || turnId == null || connection == null) return;
    unawaited(_cancelRound(connection, threadId, turnId));
  }

  Future<void> _cancelRound(
      AppServerConnection connection, String threadId, String turnId) async {
    try {
      final adapter = CodexAdapter(client: connection, label: _label);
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
    _cancelRequested = false;
    _streaming = true;
    callbacks.onStreamingChanged?.call(true);
    final round = _runRound(
      text: text,
      writeUserMessage: writeUserMessage,
      reaction: reaction,
      mustRespond: mustRespond,
      groupRoute: groupRoute,
    );
    _currentRound = round;
    return round.whenComplete(() {
      _streaming = false;
      _currentRound = null;
      callbacks.onStreamingChanged?.call(false);
    });
  }

  Future<AgentRunResult> _runRound({
    required String text,
    required bool writeUserMessage,
    required bool reaction,
    required bool mustRespond,
    bool groupRoute = false,
  }) async {
    try {
      // 单聊：先把用户消息落库（与内置一致；群成员轮由 group service 负责）。
      if (writeUserMessage && member == null && text.trim().isNotEmpty) {
        final userMessage = await messageRepo.insert(
          sessionId: sessionId,
          role: 'user',
          content: text,
        );
        // 13.5：与内置一致（agent.dart 落库后发 onUserMessage）——不发这个事件，
        // 单聊界面看不到自己刚发的消息，要刷新才出现（真实 GUI 验收抓到）。
        callbacks.onUserMessage?.call(userMessage);
      }
      final trigger = text.trim().isNotEmpty
          ? text
          : await _lastPublicUserMessage(sessionId);
      final developerInstructions = _developerInstructions;

      var plan = await _plan(triggerMessage: trigger);

      final injection = mcpInjection;
      if (injection != null) await injection.prepare();
      final connection = await host.ensureStarted(
        workspace: _workspace ?? ConfigService.homeDir,
        extraArguments: injection?.extraArguments ?? const <String>[],
        environment: injection?.environment,
      );
      _connection = connection;
      final adapter = CodexAdapter(client: connection, label: _label);

      final thread = await ExternalThreadKeeper(
        adapter: adapter,
        label: _label,
      ).ensureThread(
        threadId: plan.threadId,
        model: config.model,
        cwd: _workspace ?? ConfigService.homeDir,
        developerInstructions: developerInstructions,
      );
      _threadId = thread.threadId;
      if (thread.recovered) {
        // 恢复：本轮必须发 bootstrap（不是增量），水位重置到 bootstrap 覆盖处。
        plan = await _plan(triggerMessage: trigger, forceBootstrap: true);
      }

      final writer = ExternalHistoryWriter(
        messageRepo: messageRepo,
        sessionRepo: sessionRepo,
        sessionId: sessionId,
        memberId: member?.memberId,
      );

      if (reaction && member != null) {
        if (groupRoute) {
          return await _runOwnerRound(
            adapter: adapter,
            connection: connection,
            writer: writer,
            plan: plan,
            mustRespond: mustRespond,
          );
        }
        return await _runReaction(
          adapter: adapter,
          connection: connection,
          writer: writer,
          plan: plan,
          mustRespond: mustRespond,
        );
      }
      return await _runNormalTurn(
        adapter: adapter,
        connection: connection,
        writer: writer,
        plan: plan,
        developerInstructions: developerInstructions,
      );
    } catch (e) {
      debugPrint('[AliasAgent] external($_label) 一轮失败：$e');
      return AgentRunResult.failed(
        error: '$e',
        metering: AgentMeteringSnapshot.of(metering),
      );
    }
  }

  Future<AgentRunResult> _runNormalTurn({
    required CodexAdapter adapter,
    required AppServerConnection connection,
    required ExternalHistoryWriter writer,
    required ExternalTurnPlan plan,
    required String developerInstructions,
  }) async {
    final pump = ExternalTurnEventPump(
      notifications: connection.notifications,
      translator: CodexEventTranslator(),
      writer: writer,
      callbacks: callbacks,
      metering: metering,
      // 单聊由泵写最终行；群成员的公开行在下面按轮类型决定。
      writeFinalMessage: member == null,
      emitStreamingChanges: false,
    );
    pump.start();
    try {
      _currentTurnId = await adapter.startTurn(
        threadId: _threadId!,
        text: plan.text,
        model: config.model,
        effort: config.thinkingEffort,
        cwd: _workspace,
      );
      if (_cancelRequested) {
        unawaited(_cancelRound(connection, _threadId!, _currentTurnId!));
      }
      final result = await pump.finished;
      if (result.status == 'interrupted') {
        return AgentRunResult.cancelled(
            metering: AgentMeteringSnapshot.of(metering));
      }
      if (result.status != 'completed') {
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

  Future<AgentRunResult> _runReaction({
    required CodexAdapter adapter,
    required AppServerConnection connection,
    required ExternalHistoryWriter writer,
    required ExternalTurnPlan plan,
    required bool mustRespond,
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
        member!.memberId, ExternalMcpRoundMode.reaction);
    try {
      final loop = ExternalReactionLoop(
        client: connection,
        adapter: adapter,
        writer: writer,
        callbacks: callbacks,
        metering: metering,
        bridge: bridge,
        onTurnStarted: (turnId) {
          _currentTurnId = turnId;
          if (_cancelRequested && _threadId != null) {
            unawaited(_cancelRound(connection, _threadId!, turnId));
          }
        },
      );
      final loopResult = await loop.run(
        threadId: _threadId!,
        contextInput: plan.text,
        mustRespond: mustRespond,
        model: config.model,
        effort: config.thinkingEffort,
        cwd: _workspace,
      );
      if (loopResult.cancelled) {
        return AgentRunResult.cancelled(
            metering: AgentMeteringSnapshot.of(metering));
      }
      if (!loopResult.ok) {
        return AgentRunResult.failed(
          error: loopResult.error ?? '外部反应轮失败',
          metering: AgentMeteringSnapshot.of(metering),
        );
      }
      final decision = loopResult.decision!;
      Message? publicMessage;
      if (!decision.isPass && (decision.message ?? '').trim().isNotEmpty) {
        publicMessage = await writer.writeFinal(decision.message!);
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
        member!.memberId, ExternalMcpRoundMode.ownerRoute);
    try {
      final loop = ExternalReactionLoop(
        client: connection,
        adapter: adapter,
        writer: writer,
        callbacks: callbacks,
        metering: metering,
        routeBridge: bridge,
        rosterNames: rosterNames,
        selfName: member!.displayName,
        onTurnStarted: (turnId) {
          _currentTurnId = turnId;
          if (_cancelRequested && _threadId != null) {
            unawaited(_cancelRound(connection, _threadId!, turnId));
          }
        },
      );
      final loopResult = await loop.run(
        threadId: _threadId!,
        contextInput: plan.text,
        mustRespond: mustRespond,
        model: config.model,
        effort: config.thinkingEffort,
        cwd: _workspace,
      );
      if (loopResult.cancelled) {
        return AgentRunResult.cancelled(
            metering: AgentMeteringSnapshot.of(metering));
      }
      if (!loopResult.ok) {
        return AgentRunResult.failed(
          error: loopResult.error ?? '外部群主合并轮失败',
          metering: AgentMeteringSnapshot.of(metering),
        );
      }
      final decision = loopResult.routeDecision!;
      Message? publicMessage;
      final silent = decision.pass || decision.message.trim().isEmpty;
      if (!silent) {
        publicMessage = await writer.writeFinal(decision.message);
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
    final parts = <String>[
      if (config.systemPrompt.trim().isNotEmpty) config.systemPrompt.trim(),
    ];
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
        workspace: _workspace ?? ConfigService.homeDir,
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
      workspace: _workspace ?? ConfigService.homeDir,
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
    final rows = await messageRepo.queryRawAfterSeq(sessionId, 0);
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
