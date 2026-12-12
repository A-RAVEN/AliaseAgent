import '../models/agent_type_config.dart';
import '../models/app_config.dart';
import '../models/provider_config.dart';
import '../models/resolved_agent_config.dart';
import '../models/group_member.dart';
import '../models/instance_overrides.dart';
import '../models/session.dart';
import 'agent.dart';
import 'agent_runner.dart';
import 'agent_config_resolver.dart';
import 'agent_registry.dart';
import 'agent_type_registry.dart';
import 'app_tool_executor.dart';
import 'image_generation_tool.dart';
import 'prompt_library_tools.dart';
import 'compaction/guard_anchors.dart';
import 'compaction/model_summary_provider.dart';
import 'compaction/seam_selector.dart';
import 'config_service.dart';
import 'compaction/summary_provider.dart';
import 'external/external_runner.dart';
import 'external/group_react_bridge.dart';
import 'external/group_route_bridge.dart';
import 'external/mcp_injection.dart';
import 'external/mcp_server.dart';
import 'external/process_manager.dart';
import 'group_member_context.dart';
import 'group_member_repository.dart';
import 'group_prompts.dart';
import 'group_view_loader.dart';
import 'logging.dart';
import 'message_repository.dart';
import 'provider_resolver.dart';
import 'database_service.dart';
import 'scenario_prompt_service.dart';
import 'session_repository.dart';
import 'sidecar_bridge.dart';
import 'subagent_runner.dart';
import 'summary_node_repository.dart';
import 'tool_catalog.dart';
import 'workspace_write_lock.dart';

/// `AgentFactory.ensure` 发现已注册实例的模板名与 Session 保存的 `agent_type`
/// 不一致。
///
/// 这不是"顺手换成新模板"就能解决的：只有显式切换路径（先退役旧对象、再持久化、
/// 再创建新实例）才允许替换运行实例。工厂这里**显式失败**，绝不返回旧实例。
class AgentTemplateMismatchException implements Exception {
  final String sessionId;
  final String actualTemplate;
  final String expectedTemplate;

  const AgentTemplateMismatchException(
    this.sessionId, {
    required this.actualTemplate,
    required this.expectedTemplate,
  });

  @override
  String toString() =>
      '会话 "$sessionId" 的运行实例模板是 "$actualTemplate"，而 Session 现在保存的 '
      'agent_type 是 "$expectedTemplate"：拒绝复用旧实例，也不会静默替换。'
      '切换模板必须走 AgentSessionController.switchTemplate。';
}

/// `AgentFactory.ensure` 发现实例正在退役（已被同一 Session 的新实例替换中）。
class AgentRetiringException implements Exception {
  final String sessionId;
  final String actualTemplate;
  final String expectedTemplate;

  const AgentRetiringException(
    this.sessionId, {
    required this.actualTemplate,
    required this.expectedTemplate,
  });

  @override
  String toString() =>
      '会话 "$sessionId" 的实例（模板 "$actualTemplate"）正在退役'
      '（目标模板 "$expectedTemplate"）：拒绝复用旧实例。';
}

/// 一个候选模板解析出来的公共部分（HTTP 与外部两种分流共用模板字段）。
sealed class ResolvedCandidate {
  const ResolvedCandidate({required this.template});

  final AgentTypeConfig template;
}

/// HTTP provider 候选：创建实例所需的全部依赖。
///
/// 预检（[AgentFactory.validateCandidate]）与真正创建（[AgentFactory.create]）都
/// 从这一个入口取值，所以两边的规则不会各写一套。
class AgentCandidate extends ResolvedCandidate {
  final ResolvedAgentConfig resolved;
  final ProviderConfig provider;

  /// 创建实例时可复用的 provider 引用表（摘要提供者与分段选择器要用它）。
  final ProviderResolver providers;

  const AgentCandidate({
    required super.template,
    required this.resolved,
    required this.provider,
    required this.providers,
  });
}

/// Codex provider 候选（change `add-external-harness-agent` 任务 7.3 / D10）。
///
/// 外部路径不要求 api_key/base_url、不校验上下文窗口；模板 `tools` 与内置同语义，
/// 照常做 `ToolCatalog` 名校验（2026-12-05 用户裁定：勾选的工具经桥真实暴露）。
class ExternalCandidate extends ResolvedCandidate {
  final ProviderConfig provider;
  final ProviderResolver providers;

  const ExternalCandidate({
    required super.template,
    required this.provider,
    required this.providers,
  });
}

/// 一次性子运行的创建参数（add-spawn-subagent-tool）。
///
/// 普通 `create` 不带它；带上时按子 Agent 的规则创建：上下文用父上下文实际工作区
/// 初始化、系统提示词附加子角色说明、生效工具清单排除指定名字（第一版排除
/// `spawn_subagent`，使子 Agent 不能继续嵌套）。父实例与模板都不被改写。
class ChildRunOptions {
  const ChildRunOptions({
    required this.workspace,
    required this.systemPromptSuffix,
    this.excludedTools = const {'spawn_subagent'},
  });

  /// 父上下文在调用时实际保存的工作区（可以是不带路径的空串）。
  final String workspace;

  /// 附加到子配置系统提示词后面的角色说明。
  final String systemPromptSuffix;

  /// 只从子配置的工具清单里排除的名字。
  final Set<String> excludedTools;
}

/// 统一创建 / 恢复 Agent 实例的工厂。
///
/// 职责：按 `Session.agentType` 找到模板 → 解析不可变生效配置 → 校验工具名与窗口 →
/// 确保上下文 → 恢复消息历史 → 按句柄登记到 [AgentRegistry]。它**不**持有运行实例
/// 的配置真相：实例一旦创建，就只使用自己那份 `ResolvedAgentConfig`。
class AgentFactory {
  /// 模板注册表（只装 `AgentTypeConfig`）。
  final AgentTypeRegistry templates;
  final String? configPath;

  /// provider 引用表（provider 只在创建时解析一次，密钥交给实例当私有依赖）。
  final ProviderResolver? Function() providerResolver;

  /// 当前配置（`spill.preview_chars` / `tool.parallel_max` 等顶层值）。
  ///
  /// **可变**：change `web-management-ui` D1 要求运行中的核心在配置写盘后进程内同步
  /// （等价物 = Flutter `main.dart._applyProviderConfig`）。已创建的实例仍用自己冻结
  /// 的那份生效配置（只读这个字段的地方是"此后创建实例"的路径）。
  AppConfig config;

  final ISidecar sidecar;
  final SessionRepository sessionRepo;
  final MessageRepository messageRepo;
  final SummaryNodeRepository summaryNodeRepo;
  final AgentRegistry registry;

  /// 注入的摘要提供者（测试用）。为 null 时生产路径用真实模型提供者。
  final SummaryProvider? summaryProvider;

  /// 注入的分段选择器（测试用）。
  final SeamSelector? seamSelector;

  /// 注入的 guard；为 null 时每个实例按自己模板的不可压缩要求新建一份。
  final GuardAnchors? guard;

  final bool backgroundFoldEnabled;

  /// `summary_nodes` 存储是否可用：注入仓库的用例恒为真；生产仓库要数据库已打开，
  /// 所以在创建实例时才求值（这里传一个函数，而不是 initState 那一刻的布尔值）。
  final bool Function() summaryStoreOpen;

  /// 一次性子运行服务；为 null 时 `spawn_subagent` 工具调用显式失败（不假装执行）。
  final SubagentRunner? subagentRunner;

  /// change dd-external-harness-agent 任务 7.3：外部 runner 的协作对象。
  /// memberRepo 供逐成员增量装配读名册；mcpTokens / groupReactBridges /
  /// mcpBaseUrlProvider 供群成员进程注入 MCP 配置；externalHostFactory 只给测试
  /// 注入进程内假宿主（生产 = 每成员一个 AppServerProcessManager）。
  final GroupMemberRepository? memberRepo;
  final ExternalMcpTokenRegistry? mcpTokens;
  final GroupReactBridgeRegistry? groupReactBridges;
  final GroupRouteBridgeRegistry? groupRouteBridges;
  final ExternalMcpToolRegistry? mcpToolBridges;
  final ExternalMcpRoundRegistry? mcpRounds;
  final String? Function()? mcpBaseUrlProvider;
  final ExternalProcessHost Function(String label, ProviderConfig provider)?
      externalHostFactory;

  AgentFactory({
    required this.templates,
    this.configPath,
    required this.providerResolver,
    required this.config,
    required this.sidecar,
    required this.sessionRepo,
    required this.messageRepo,
    required this.summaryNodeRepo,
    required this.registry,
    this.summaryProvider,
    this.seamSelector,
    this.guard,
    this.backgroundFoldEnabled = true,
    this.summaryStoreOpen = _neverOpen,
    this.subagentRunner,
    this.memberRepo,
    this.mcpTokens,
    this.groupReactBridges,
    this.groupRouteBridges,
    this.mcpToolBridges,
    this.mcpRounds,
    this.mcpBaseUrlProvider,
    this.externalHostFactory,
  });

  static bool _neverOpen() => false;

  /// 解析候选模板：模板存在、provider 已定义；随后按 provider 的 kind 分流。
  ///
  /// - HTTP provider（kind 缺席/空）：窗口为正整数、工具名都在目录里（既有规则逐字不变）；
  /// - Codex provider：外部路径，不要求 api_key/base_url、不校验窗口；模板 `tools`
  ///   与内置同语义，照常校验 `ToolCatalog` 名字（2026-12-05 用户裁定）。
  ///
  /// 任何一项失败都抛出**可区分**错误（带模板名 / provider 名 / 未知工具名），并且
  /// **不产生任何副作用**：不 ensureContext、不写库、不登记实例。
  ///
  /// [overrides] 是成员/会话的覆盖层：**创建/恢复时**叠上去（工具子集求交、提示词
  /// 追加、初始思考档），与模板的非推理字段同一口径（`kAgentTemplateEffectiveNote`）。
  /// 单会话与群成员走**同一条**解析路径（`agent-instance-overrides` 的硬要求）。
  ResolvedCandidate resolveCandidate(String templateName,
      {AgentInstanceOverrides? overrides}) {
    final template = templates.lookup(templateName);
    if (template == null) {
      throw MissingAgentTemplateException(templateName);
    }
    final providers = providerResolver();
    if (providers == null) {
      // 没有任何 provider 引用表：模板引用的 provider 一律视为未定义。
      throw MissingAgentProviderException(template.name, template.provider);
    }
    final provider = providers.resolve(template.provider);
    if (provider == null) {
      // provider 仍必须存在/已定义（既有不变量对两种 kind 都成立）。
      throw MissingAgentProviderException(template.name, template.provider);
    }
    final kindError = provider.kindValidationError;
    if (kindError != null) {
      throw AgentConfigException(
          template.name, 'provider "${template.provider}"：$kindError');
    }
    if (provider.isCodex) {
      // 外部路径：只校验模型非空、kind 合法与工具名（与内置同语义）。
      // 附件不支持由 runner 的 acceptsImages=false + 界面提示承担。
      validateExternalCandidate(provider, template);
      return ExternalCandidate(
        template: template,
        provider: provider,
        providers: providers,
      );
    }

    final resolver = AgentConfigResolver(providers);
    var resolved = resolver.resolve(
      template: template,
      spillPreviewChars: config.spillPreviewChars,
    );
    if (overrides != null && !overrides.isEmpty) {
      // 保存路径已校验过；这里再求交一次（模板漂移只收紧 + 留一行说明）。
      resolved = overrides.applyTo(resolved);
    }
    final httpProvider = resolver.resolveProvider(resolved);
    // 未知工具名在创建时显式失败并列出名字（不静默少给）。
    ToolCatalog.instance.resolve(resolved.tools,
        context: '模板 "${template.name}"');
    return AgentCandidate(
      template: template,
      resolved: resolved,
      provider: httpProvider,
      providers: providers,
    );
  }

  /// 模板引用的 provider 是不是外部 harness（Codex）型；模板/ provider 缺失返回 false。
  ///
  /// 切模板时要据此决定清空外部线程状态（change 任务 7.5）：切到/切离 Codex provider
  /// 都算「换了执行形态」，旧 thread 不再被引用。
  bool templateUsesExternalProvider(String templateName) {
    final template = templates.lookup(templateName);
    if (template == null) return false;
    final provider = providerResolver()?.resolve(template.provider);
    return provider?.isCodex ?? false;
  }

  /// 外部候选的预检（design D1/D10）：provider kind 合法、模型非空、工具名在目录里。
  ///
  /// v1 只有 Codex 一个适配器；kind 的合法性已在调用方按 `kindValidationError` 校验。
  void validateExternalCandidate(
      ProviderConfig provider, AgentTypeConfig template) {
    if (!provider.isCodex) {
      throw AgentConfigException(
        template.name,
        'provider "${template.provider}" 的 kind "${provider.kind}" 没有可用适配器'
        '（当前支持 codex）',
      );
    }
    if (template.model.trim().isEmpty && !identical(provider, localCodexRuntime)) {
      throw AgentConfigException(template.name, '模型不能为空');
    }
    // 2026-12-05 用户裁定：模板 tools 与内置同语义（勾选的工具经 MCP 桥真实暴露）。
    // 未知名字在创建时显式失败并列出名字（不静默少给）。
    ToolCatalog.instance.resolve(template.tools,
        context: '模板 "${template.name}"');
    debugPrint('[AliasAgent] 模板 "${template.name}" 引用 Codex provider '
        '"${template.provider}"：tools 经 MCP 桥暴露；input_modalities / '
        'max_context_tokens / 压缩参数对 Codex provider 不适用（原样保留，不参与执行）');
  }

  /// 候选预检：与 [create] 共用 [resolveCandidate] 的同一套规则，只解析不创建。
  ///
  /// 切换模板时先调它；失败时旧实例、数据库与界面选择都不动。
  void validateCandidate(String templateName) => resolveCandidate(templateName);

  /// 按会话的 `agentType` 创建实例；模板缺失 / provider 缺失 / 窗口非法 / 工具未知
  /// 都抛出**可区分**错误，绝不静默改用 `general` 或按 0 继续发送。
  ///
  /// 传了 [child] 时按一次性子运行的规则创建：上下文用父上下文的工作区初始化，
  /// 系统提示词附加子角色说明，工具清单在**实例配置副本**里排除指定工具。父模板、
  /// 父实例与共享目录都不被改写。
  Future<AgentRunner> create(
    Session session, {
    AgentCallbacks callbacks = const AgentCallbacks(),
    ChildRunOptions? child,
  }) async {
    final snapshot = DatabaseService.isOpen
        ? await const ScenarioPromptService().readSnapshot(session.id)
        : null;
    final prompt = snapshot?['rendered'] as String?;
    final sessionOverrides = session.overrides;
    final candidate = resolveCandidate(
      session.agentType,
      overrides: sessionOverrides,
    );
    if (candidate is ExternalCandidate) {
      return _createExternal(
        candidate,
        session: session,
        snapshotPrompt: prompt,
        workspace: child?.workspace ?? session.workspace,
        overrides: sessionOverrides,
        callbacks: callbacks,
        child: child,
      );
    }
    final httpCandidate = candidate as AgentCandidate;
    final template = httpCandidate.template;
    var resolved = httpCandidate.resolved;
    if (prompt != null) resolved = resolved.copyWith(systemPrompt: prompt);
    if (child != null) {
      resolved = resolved.copyWith(
        systemPrompt: '${resolved.systemPrompt}\n\n${child.systemPromptSuffix}'
            .trim(),
        tools: List<String>.unmodifiable([
          for (final name in resolved.tools)
            if (!child.excludedTools.contains(name)) name,
        ]),
      );
    }

    final guardForAgent = guard ?? _guardFrom(template);
    final injectedSummary = summaryProvider != null;
    final summary = summaryProvider ??
        ModelSummaryProvider(
            sidecar: sidecar, resolver: httpCandidate.providers);
    final seams = seamSelector ??
        (!injectedSummary
            ? ModelSeamSelector(
                sidecar: sidecar, resolver: httpCandidate.providers)
            : null);

    final agent = Agent(
      sessionId: session.id,
      allowRustSingleChat: child == null,
      handle: session.id,
      overrides: sessionOverrides,
      // 单会话的覆盖层来自会话行：每轮现读（思考强度热更新）。
      overridesLookup: () async => (await sessionRepo.get(session.id))?.overrides,
      agentTypeName: template.name,
      config: resolved,
      imageConfigPath: configPath,
      template: template,
      // D7：注入两个**当前引用**查找器 —— 模板按名字读注册表、目录按 provider 名读
      // ProviderResolver。Agent 每轮装配各查一次，因此模板保存后下一轮生效；
      // 窗口/工具/模型/系统提示词仍只用 [resolved] 里冻结的那份。
      templateLookup: templates.lookup,
      providerLookup: (name) => providerResolver()?.resolve(name),
      provider: candidate.provider,
      sessionRepo: sessionRepo,
      messageRepo: messageRepo,
      summaryNodeRepo: summaryNodeRepo,
      sidecar: sidecar,
      summaryProvider: summary,
      seamSelector: seams,
      guard: guardForAgent,
      backgroundFoldEnabled: backgroundFoldEnabled,
      summaryStoreOpen: summaryStoreOpen(),
      toolParallelMax: config.toolParallelMax,
      callbacks: callbacks,
      subagentRunner: subagentRunner,
    );
    // change `custom-workspace` design D3：单聊恢复时把**持久化工作区**作为上下文缺省；
    // 一次性子运行仍优先父上下文实际工作区（`child.workspace`）。`null` ⇒ 不传，由
    // `Agent.ensureContext` 沿用 `ConfigService.workspaceDir`（缺省口径不变）。
    // 子运行的值是**继承来的运行期值**（父上下文建立时已校验），不再按用户输入校验：
    // 真实 sidecar 的 set_workspace 仍会拒绝失效路径（桥按 D11 处置），不会 allow-all。
    await agent.ensureContext(
      defaultWorkspace: child?.workspace ?? session.workspace,
      validateWorkspace: child == null,
    );
    await agent.restore();
    registry.register(agent);
    return agent;
  }

  /// 创建外部 harness 实例（单聊 / 群成员 / 子运行共用）。
  Future<AgentRunner> _createExternal(
    ExternalCandidate candidate, {
    required Session session,
    String? snapshotPrompt,
    GroupMember? member,
    required String? workspace,
    AgentInstanceOverrides? overrides,
    AgentCallbacks callbacks = const AgentCallbacks(),
    ChildRunOptions? child,
  }) async {
    final template = candidate.template;
    final isMember = member != null;
    final label = isMember
        ? GroupMember.memberHandle(session.id, member.id)
        : session.id;

    // 令牌 / 注入：群成员与单聊都注入桥（任务 14.3）；单聊只有应用工具、无交卷工具。
    ExternalMcpInjection? injection;
    final tokens = mcpTokens;
    final baseUrl = mcpBaseUrlProvider?.call();
    if (tokens != null && baseUrl != null) {
      final String token;
      final String codexHomeDir;
      if (isMember) {
        // 成员重建（改模板 / 覆盖层）时换新令牌：旧令牌立即失效。
        tokens.revokeMember(member.id);
        token = tokens.issue(groupId: session.id, memberId: member.id);
        codexHomeDir = externalCodexHomeDirFor(member.id);
      } else {
        tokens.revokeSession(session.id);
        token = tokens.issueForSession(sessionId: session.id);
        codexHomeDir = externalCodexHomeDirFor('session-${session.id}');
      }
      injection = ExternalMcpInjection(
        serverUrl: '$baseUrl/mcp/$token',
        imageToolTimeout: (overrides?.effectiveTools(template.tools) ?? template.tools).contains('generate_image') ? Duration(milliseconds:template.commandMaxTimeoutMs) : null,
        codexHomeDir: codexHomeDir,
        onDispose: () async => tokens.revoke(token),
      );
    } else {
      debugPrint('[AliasAgent] 外部实例 "$label" 没有 MCP 注入上下文'
          '（tokens/baseUrl 未接线）：本轮收不到应用工具 / 交卷工具');
    }

    final host = externalHostFactory?.call(label, candidate.provider) ??
        AppServerProcessManager(
          label: label,
          providerName: template.provider,
          provider: candidate.provider,
        );

    // 档位不套本产品五档白名单：有显式覆盖就用原值（空串 = 关闭），否则用模板值。
    final overrideEffort = overrides?.hasThinkingEffort == true
        ? (overrides!.thinkingEffort ?? '')
        : null;
    final promptParts = <String>[
      if (snapshotPrompt != null)
        snapshotPrompt
      else if (template.systemPrompt.trim().isNotEmpty)
        template.systemPrompt.trim(),
    ];
    final append = overrides?.systemPromptAppend?.trim() ?? '';
    if (snapshotPrompt == null && append.isNotEmpty) promptParts.add(append);
    if (child != null) promptParts.add(child.systemPromptSuffix);

    // 生效工具 = 模板勾选 ∩ 成员/会话覆盖层子集（与内置同语义）；一次性子运行
    // 再排除 `spawn_subagent`（不允许下一层）。
    final effectiveTools =
        overrides?.effectiveTools(template.tools) ?? template.tools;
    final toolNames = List<String>.unmodifiable([
      for (final name in effectiveTools)
        if (!(child?.excludedTools.contains(name) ?? false)) name,
    ]);

    final identity = isMember
        ? ExternalMcpIdentity(
            sessionId: session.id,
            groupId: session.id,
            memberId: member.id,
          )
        : ExternalMcpIdentity(sessionId: session.id);

    late final ExternalHarnessRunner runner;
    final executor = AppToolExecutor(
      imageTool: toolNames.contains('generate_image')
          ? ImageGenerationTool.forAgent(session.id, member?.id, template, messageRepo, configPath:configPath)
          : null,
      promptContext: PromptToolContext(session.id, member?.id, toolNames),
      sidecar: sidecar,
      handle: label,
      commandTimeoutMs: template.commandTimeoutMs,
      commandMaxTimeoutMs: template.commandMaxTimeoutMs,
      spillPreviewChars: config.spillPreviewChars,
      imageScope: toolNames.contains('read_image') ? (session.id, member?.id) : null,
      resolveImageCapability: () => runner.canReadImages(),
      acceptsImages: template.inputModalities.contains('image'),
      model: template.model,
      workspaceWriteLockKey: () {
        try {
          final read = sidecar.getWorkspace(label);
          if (!read.ok) return null;
          final path = (read.workspace ?? '').trim();
          if (path.isEmpty) return null;
          return normalizeWorkspaceLockKey(path);
        } catch (_) {
          return null;
        }
      },
      spawnSubagent: subagentRunner == null
          ? null
          : (input) => subagentRunner!.run(parent: runner, input: input),
    );
    final toolBridge = ExternalToolBridge(
      identity: identity,
      sidecar: sidecar,
      handle: label,
      toolNames: toolNames,
      executor: executor,
      onDispose: injection == null ? null : () => injection!.dispose(),
    );
    mcpToolBridges?.register(toolBridge);

    runner = ExternalHarnessRunner(
      sessionId: session.id,
      allowRustSingleChat: !isMember && child == null,
      handle: label,
      agentTypeName: template.name,
      config: ExternalHarnessConfig(
        acceptsImages: template.inputModalities.contains('image'),
        model: template.model,
        systemPrompt: promptParts.join('\n\n'),
        preserveSystemPrompt: snapshotPrompt != null,
        thinkingEffort: overrideEffort != null
            ? (overrideEffort.isEmpty ? null : overrideEffort)
            : template.thinkingEffort,
      ),
      provider: candidate.provider,
      workspace: workspace ?? ConfigService.workspaceDir,
      groupAnnouncement: isMember && DatabaseService.isOpen
          ? () => const ScenarioPromptService().readCommonNotes(session.id)
          : null,
      member: isMember ? GroupMemberContext.fromMember(member) : null,
      sessionRepo: sessionRepo,
      memberRepo: memberRepo ?? GroupMemberRepository(),
      messageRepo: messageRepo,
      host: host,
      mcpInjection: injection,
      bridgeRegistry: groupReactBridges,
      routeBridgeRegistry: groupRouteBridges,
      toolBridge: toolBridge,
      mcpRounds: mcpRounds,
      callbacks: callbacks,
    );
    await runner.ensureContext(defaultWorkspace: workspace);
    registry.register(runner);
    return runner;
  }

  /// 创建一个**组成员实例**（change `agent-group-chat` / design D3、D7）。
  ///
  /// 与单会话实例的三处差别：
  ///   ① `handle` 是成员专属句柄（`<groupId>::<memberId>`），`sessionId` 仍是组会话 id
  ///      —— 消息写进组会话、摘要按它存，sidecar 上下文按 handle 隔离；
  ///   ② 上下文工作区 = **组上下文已保存的工作区**（`group.create` 建立，成员继承，
  ///      不给成员单独的私有工作区）；
  ///   ③ 历史 = 该成员的**投影视图**（增量装配），不走全量 `restore()`。
  /// 系统提示词追加组角色说明 + **成员自我身份锚**（`kGroupMemberRolePrompt` /
  /// `kGroupMemberIdentityPrompt(member.name)`，复用 `systemPromptSuffix` seam 的同一
  /// 做法：只改实例配置副本，不改模板）。身份锚必须用成员自己的显示名参数化——
  /// 否则「丙讲个笑话」这类裸名点名会因成员不知道自己叫什么而错位（R.12）。
  Future<AgentRunner> createMember({
    required Session group,
    required GroupMember member,
    required String workspace,
    required GroupViewLoader viewLoader,
    Future<Map<String, String>> Function()? displayNamesResolver,
    Future<List<String>> Function()? groupRosterProvider,
    Future<AgentInstanceOverrides?> Function()? overridesLookup,
    AgentCallbacks callbacks = const AgentCallbacks(),
  }) async {
    final snapshot = DatabaseService.isOpen
        ? await const ScenarioPromptService().readSnapshot(group.id, memberId: member.id)
        : null;
    final overrides = member.overrides;
    final append = overrides?.systemPromptAppend;
    final candidate = resolveCandidate(
      member.templateName,
      overrides: overrides,
    );
    if (candidate is ExternalCandidate) {
      return _createExternal(
        candidate,
        session: group,
        // Codex records the thread persona in native history. The editable
        // announcement travels at turn/start, separately from that persona.
        snapshotPrompt: snapshot == null
            ? null
            : ScenarioPromptService.renderGroupPrompt(
                snapshot,
                '',
                null,
                append: append,
              ),
        member: member,
        workspace: workspace,
        overrides: overrides,
        callbacks: callbacks,
      );
    }
    final httpCandidate = candidate as AgentCandidate;
    final template = httpCandidate.template;
    var resolved = httpCandidate.resolved;
    final fallbackPrompt = resolved.systemPrompt.trim();
    const library = ScenarioPromptService();
    Future<String> currentPrompt() => library.groupPrompt(
      group.id,
      snapshot,
      fallbackPrompt,
      append: append,
    );
    final applicationPrompt =
        snapshot == null ? fallbackPrompt : await currentPrompt();
    resolved = resolved.copyWith(
      systemPrompt: [
        if (applicationPrompt.isNotEmpty) applicationPrompt,
        kGroupMemberIdentityPrompt(member.name),
        kGroupMemberRolePrompt,
      ].join('\n\n'),
    );

    final guardForAgent = guard ?? _guardFrom(template);
    final injectedSummary = summaryProvider != null;
    final summary =
        summaryProvider ??
        ModelSummaryProvider(
          sidecar: sidecar,
          resolver: httpCandidate.providers,
        );
    final seams =
        seamSelector ??
        (!injectedSummary
            ? ModelSeamSelector(
                sidecar: sidecar,
                resolver: httpCandidate.providers,
              )
            : null);

    final context = GroupMemberContext.fromMember(member);
    final agent = Agent(
      sessionId: group.id,
      handle: context.handle,
      member: context,
      viewLoader: viewLoader,
      groupRosterProvider: groupRosterProvider,
      groupSystemPrompt: DatabaseService.isOpen ? () async => [
        await currentPrompt(),
        kGroupMemberIdentityPrompt(member.name),
        kGroupMemberRolePrompt,
      ].where((part) => part.isNotEmpty).join('\n\n') : null,
      overrides: overrides,
      overridesLookup: overridesLookup,
      agentTypeName: template.name,
      config: resolved,
      imageConfigPath: configPath,
      template: template,
      templateLookup: templates.lookup,
      providerLookup: (name) => providerResolver()?.resolve(name),
      provider: httpCandidate.provider,
      sessionRepo: sessionRepo,
      messageRepo: messageRepo,
      summaryNodeRepo: summaryNodeRepo,
      sidecar: sidecar,
      summaryProvider: summary,
      seamSelector: seams,
      guard: guardForAgent,
      backgroundFoldEnabled: backgroundFoldEnabled,
      summaryStoreOpen: summaryStoreOpen(),
      toolParallelMax: config.toolParallelMax,
      callbacks: callbacks,
      subagentRunner: subagentRunner,
    )..displayNamesResolver = displayNamesResolver;
    await agent.ensureContext(defaultWorkspace: workspace);
    await agent.assembleMemberView();
    registry.register(agent);
    return agent;
  }

  /// 取该会话的运行实例；已有则复用，没有才创建。
  ///
  /// 复用前必须核对两件事，否则显式失败（不静默返回旧实例）：
  /// ① 实例的模板名与 Session 保存的 `agent_type` 一致；② 实例没有在退役。
  /// 正常切换走 `AgentSessionController.switchTemplate`，它先退役旧对象再创建新实例。
  Future<AgentRunner> ensure(Session session,
      {AgentCallbacks callbacks = const AgentCallbacks()}) async {
    final existing = registry.lookup(session.id);
    if (existing != null) {
      if (existing.isRetiring) {
        throw AgentRetiringException(
          session.id,
          actualTemplate: existing.agentTypeName,
          expectedTemplate: session.agentType,
        );
      }
      if (existing.agentTypeName != session.agentType) {
        throw AgentTemplateMismatchException(
          session.id,
          actualTemplate: existing.agentTypeName,
          expectedTemplate: session.agentType,
        );
      }
      await existing.ensureContext();
      return existing;
    }
    return create(session, callbacks: callbacks);
  }

  GuardAnchors _guardFrom(AgentTypeConfig template) {
    final g = GuardAnchors();
    if (template.standingRequirements.isNotEmpty) {
      g.setStandingRequirements(template.standingRequirements);
    }
    return g;
  }
}
