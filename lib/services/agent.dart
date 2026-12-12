// Agent 实现 AgentRunner 的 23 个成员：字段/方法在抽取接口前就存在（不属于本次新写），
// 统一在本文件关掉 annotate_overrides，避免给每个既有成员补一行 @override 噪声。
// ignore_for_file: annotate_overrides

import 'dart:async';
import 'dart:convert';

import '../core/model_stall_watch.dart';
import '../core/host_execution.dart';
import '../models/agent_type_config.dart';
import '../models/compaction_status.dart';
import '../models/context_breakdown.dart';
import '../models/display_turn.dart';
import '../models/instance_overrides.dart';
import '../models/message.dart';
import '../models/model_catalog_entry.dart';
import '../models/provider_config.dart' as provider_model;
import '../models/resolved_agent_config.dart';
import '../models/summary_node.dart';
import '../models/tool_call_activity.dart';
import 'agent_config_resolver.dart';
import 'agent_runner.dart';
import 'api_message_builder.dart';
import 'app_tool_executor.dart';
import 'image_generation_tool.dart';
import 'prompt_library_tools.dart';
import 'compaction/compaction_plan.dart';
import 'compaction/guard_anchors.dart';
import 'compaction/request_budget.dart';
import 'compaction/model_summary_provider.dart';
import 'compaction/seam_selector.dart';
import 'compaction/summary_provider.dart';
import 'compaction/summary_perspective.dart';
import 'compaction/summary_reference.dart';
import 'config_service.dart';
import 'context_estimator.dart';
import 'context_snapshot.dart';
import 'group_member_context.dart';
import 'group_prompts.dart';
import 'group_reaction.dart';
import 'group_protocol_budget.dart';
import 'generated_image_store.dart';
import 'local_image_delivery.dart';
import 'group_router.dart';
import 'group_view_loader.dart';
import 'logging.dart';
import 'mcp/mcp_manager.dart';
import 'message_repository.dart';
import 'send_receipt.dart';
import 'session_repository.dart';
import 'sidecar_bridge.dart';
import 'skills/skill_catalog_service.dart';
import 'subagent_runner.dart';
import 'summary_node_repository.dart';
import 'tool_catalog.dart';
import 'tool_group_planner.dart';
import 'tool_result_text.dart';
import 'workspace.dart';
import 'workspace_write_lock.dart';

/// 界面订阅 Agent 事件的通道。
///
/// Agent 是执行与写库的**所有者**；界面只接收这里的事件去更新自己那份展示状态。
/// 事件不带"当前会话"判断 —— 那份判断属于界面，Agent 不读界面当前选中了谁。
class AgentCallbacks {
  final void Function(String type, Map<String, dynamic> data,
      Map<String, dynamic> part)? onDisplayPart;
  final void Function(String text)? onChunk;
  final void Function(ToolCallActivity activity)? onToolCall;
  final void Function(int index, String delta)? onThinkingDelta;
  final void Function(int index, String thinking, String? signature)?
      onThinkingBlock;
  final void Function(ToolCallActivity activity)? onToolResult;
  final void Function(Message message, bool isFinal)? onAssistantMessage;
  final void Function(Message message)? onUserMessage;
  final void Function(bool streaming)? onStreamingChanged;
  final String? Function()? groupActivityRunId;
  final Future<void> Function(bool cancelled)? onGroupActivityRunCompleted;

  /// 一次模型请求结束（一次工具轮 / 最终轮）：界面据此把流式文本与"正在思考"
  /// 标记收尾，但**整轮还没结束**（工具轮后还会再发一次请求）。
  final void Function()? onTurnCompleted;

  final void Function(ContextSnapshot snapshot)? onSnapshot;
  final void Function()? onCompactionStatusChanged;
  final void Function(String title)? onTitleChanged;
  final void Function()? onMeteringChanged;

  const AgentCallbacks({
    this.onDisplayPart,
    this.onChunk,
    this.onToolCall,
    this.onThinkingDelta,
    this.onThinkingBlock,
    this.onToolResult,
    this.onAssistantMessage,
    this.onUserMessage,
    this.onStreamingChanged,
    this.groupActivityRunId,
    this.onGroupActivityRunCompleted,
    this.onTurnCompleted,
    this.onSnapshot,
    this.onCompactionStatusChanged,
    this.onTitleChanged,
    this.onMeteringChanged,
  });

  void emitChunk(String delta, Map<String, dynamic>? part) {
    if (part != null && onDisplayPart != null) {
      onDisplayPart!('assistant.chunk', {'text': delta}, part);
    } else {
      onChunk?.call(delta);
    }
  }

  void emitTool(String type, ToolCallActivity activity, Map<String, dynamic>? part) {
    if (part != null && onDisplayPart != null) {
      onDisplayPart!(type, activity.toJson(), part);
    } else {
      (type == 'tool.call' ? onToolCall : onToolResult)?.call(activity);
    }
  }

  void emitThinkingDelta(int index, String delta, Map<String, dynamic>? part) {
    if (part != null && onDisplayPart != null) {
      onDisplayPart!('thinking.delta', {'index': index, 'delta': delta}, part);
    } else {
      onThinkingDelta?.call(index, delta);
    }
  }

  void emitThinkingBlock(int index, String text, String? signature, Map<String, dynamic>? part) {
    if (part != null && onDisplayPart != null) {
      onDisplayPart!('thinking.block', {'index': index, 'thinking': text, 'signature': signature}, part);
    } else {
      onThinkingBlock?.call(index, text, signature);
    }
  }
}

/// 一个 Agent 实例的计量（这一轮 / 累计）。
class AgentMetering {
  int inputTokens = 0;
  int outputTokens = 0;
  int requests = 0;
  int toolCalls = 0;

  int get totalTokens => inputTokens + outputTokens;

  Map<String, dynamic> toJson() => {
        'input_tokens': inputTokens,
        'output_tokens': outputTokens,
        'total_tokens': totalTokens,
        'requests': requests,
        'tool_calls': toolCalls,
      };
}

/// 一次 [Agent.send] 的结果类别。现有界面可以忽略返回值；子 Agent 运行器必须
/// 据此区分成功、失败、取消与"实例正忙"，不得把失败当成空成功。
enum AgentRunStatus {
  /// 模型循环自然结束。[AgentRunResult.finalText] 是**没有工具调用的最终模型轮**
  /// 的文本，可能是空串（完成但没有最终文本）。
  completed,

  /// 模型返回错误、超过工具轮上限或发生未预期异常。
  failed,

  /// 本实例的整轮被取消（父取消、切换会话、销毁等）。
  cancelled,

  /// 实例正忙：本次调用没有开始，也没有产生任何消息。
  busy,
}

/// 本实例计量在某一刻的不可变快照。结果里带一份，调用方读到的是发送结束那一刻
/// 的值，不会被之后的请求改写。
class AgentMeteringSnapshot {
  const AgentMeteringSnapshot({
    required this.inputTokens,
    required this.outputTokens,
    required this.requests,
    required this.toolCalls,
  });

  factory AgentMeteringSnapshot.of(AgentMetering metering) =>
      AgentMeteringSnapshot(
        inputTokens: metering.inputTokens,
        outputTokens: metering.outputTokens,
        requests: metering.requests,
        toolCalls: metering.toolCalls,
      );

  final int inputTokens;
  final int outputTokens;
  final int requests;
  final int toolCalls;

  int get totalTokens => inputTokens + outputTokens;

  Map<String, dynamic> toJson() => {
        'input_tokens': inputTokens,
        'output_tokens': outputTokens,
        'total_tokens': totalTokens,
        'requests': requests,
        'tool_calls': toolCalls,
      };
}

/// [Agent.send] 的不可变结构化结果：四类状态 + 最终文本 + 错误 + 计量快照。
///
/// change `group-reactive-mode` 任务 2.1 / design D5 增两个字段；R.10 起
/// [reactionPassed] 来自**结构化** `group_react.pass`，不再看正文：
///   - [publicMessage]：本轮**写入的公开消息**（`pass=true` / 空 message / 失败 /
///     取消时为 null）。组服务据此推进触发 `seq`，不需要额外查询"最新公开行"；
///   - [reactionPassed]：本轮 `group_react.pass == true`（结构化沉默）。
class AgentRunResult {
  const AgentRunResult._({
    required this.status,
    required this.metering,
    this.finalText,
    this.error,
    this.correctionsUsed,
    this.resumeProtocolStep,
    this.publicMessage,
    this.reactionPassed = false,
    this.routeNames,
  });

  /// 整轮自然结束；[finalText] 只来自没有工具调用的最终模型轮。
  const AgentRunResult.completed({
    required String finalText,
    required AgentMeteringSnapshot metering,
    Message? publicMessage,
    bool reactionPassed = false,
    List<String>? routeNames,
  }) : this._(
          status: AgentRunStatus.completed,
          metering: metering,
          finalText: finalText,
          publicMessage: publicMessage,
          reactionPassed: reactionPassed,
          routeNames: routeNames,
        );

  /// 失败并带可归因错误文本。
  const AgentRunResult.failed({
    required String error,
    required AgentMeteringSnapshot metering,
  }) : this._(
          status: AgentRunStatus.failed,
          metering: metering,
          error: error,
        );

  /// The model exhausted its structured submission budget for this step.
  const AgentRunResult.protocolExhausted({
    required String error,
    required AgentMeteringSnapshot metering,
    required int correctionsUsed,
    Future<AgentRunResult> Function()? resumeProtocolStep,
  }) : this._(
          status: AgentRunStatus.failed,
          metering: metering,
          error: error,
          correctionsUsed: correctionsUsed,
          resumeProtocolStep: resumeProtocolStep,
        );

  /// 整轮被取消（不携带成功结论）。
  const AgentRunResult.cancelled({
    required AgentMeteringSnapshot metering,
  }) : this._(status: AgentRunStatus.cancelled, metering: metering);

  /// 实例正忙：这次调用没有开始。
  const AgentRunResult.busy({
    required AgentMeteringSnapshot metering,
  }) : this._(status: AgentRunStatus.busy, metering: metering);

  final AgentRunStatus status;
  final AgentMeteringSnapshot metering;
  final String? finalText;
  final String? error;
  final int? correctionsUsed;
  final Future<AgentRunResult> Function()? resumeProtocolStep;
  bool get isProtocolExhausted => correctionsUsed != null;
  bool get canRetryCorrection => resumeProtocolStep != null;

  /// 本轮写入的公开消息（反应轮 PASS / 空输出 / 失败 / 取消时为 null）。
  ///
  /// 只描述**这一轮**：普通轮里它也是本轮的最终公开 assistant 行，不含用户消息。
  final Message? publicMessage;

  /// 本轮是否命中**结构化**沉默（`reaction` 轮的 `group_react.pass == true`）。
  ///
  /// 普通轮（含关闭态纯 speaker）恒为 false：它们不注入 `group_react`、不做这套判定，
  /// `[PASS]` 在这些轮里只是普通正文。
  final bool reactionPassed;

  /// **路由轮**的结论（change `persistent-group-owner` D2）：选中的成员**显示名**，
  /// 有序 = 起跑优先级；`[]` = 群主判断无人需要回应（合法）。
  ///
  /// 只有 `routing: true` 的成功轮非空（其它轮恒为 null，别用空表冒充"没有路由"）。
  final List<String>? routeNames;

  bool get isCompleted => status == AgentRunStatus.completed;
  bool get isFailed => status == AgentRunStatus.failed;
  bool get isCancelled => status == AgentRunStatus.cancelled;
  bool get isBusy => status == AgentRunStatus.busy;

  @override
  String toString() => 'AgentRunResult(${status.name}, '
      'finalText=${finalText == null ? 'null' : '"$finalText"'}, '
      'error=$error, metering=${metering.toJson()})';
}
/// 异常：实例已销毁还被要求发送。
class AgentDisposedException implements Exception {
  final String sessionId;
  const AgentDisposedException(this.sessionId);

  @override
  String toString() => 'Agent($sessionId) 已销毁：拒绝新的调用。';
}

/// 异常：实例已退役（切换模板时被替换下来），不再接受新的调用。
///
/// 退役与销毁不同：退役**不**取消在途请求、**不**释放上下文。它只是拒绝新调用，
/// 让当前整轮与后台压缩写库自然结束，同 Session 的句柄、工作区、工具输出溢出文件
/// 与序号继续留给新实例使用。
class AgentRetiredException implements Exception {
  final String sessionId;
  final String agentTypeName;
  const AgentRetiredException(this.sessionId, this.agentTypeName);

  @override
  String toString() => 'Agent($sessionId, 模板 "$agentTypeName") 已退役：'
      '不再接受新的调用（在途整轮仍会自然结束）。';
}

typedef _FoldEntry = ({
  CompactionSegment seg, String text, int tokens, int? nodeId,
  SummaryPerspective? perspective, bool structuredCost,
});

/// 一个真正执行模型—工具循环的 Agent 实例。
///
/// 它持有：上下文句柄、创建时冻结的 [ResolvedAgentConfig]、私有 provider 执行依赖、
/// 独立消息历史、请求 / 取消状态、计量与销毁状态。模型调用、工具执行、摘要调用以及
/// 这些调用产生的数据库写入都在这里完成；`ChatScreen` 只保留会话列表与展示职责。
///
/// **并发约定**：同一实例同一时刻只允许一轮（与原来"正在发送时忽略新发送"一致）。
/// 不同实例之间没有共享的可变列表或请求队列：消息历史各一份，句柄各自一个。
class Agent implements AgentRunner {
  /// **DB 作用域**：消息、摘要、会话行都按它归属。组会话里它是组 id。
  final String sessionId;

  /// **实例句柄**：sidecar 上下文键 + `AgentRegistry` 键 + 取消目标（design D3）。
  ///
  /// 单会话实例 `handle == sessionId`（行为与变更前一致）；成员实例是成员专属句柄
  /// `<groupId>::<memberId>`。两者不能兼任：拿组 id 当句柄会让 N 个成员共用一个
  /// sidecar 上下文、互相 cancel / 互相 disposeContext。
  final String handle;

  /// 成员上下文（单会话为 null）。压缩作用域、组角色纪律、事件身份都由它派生。
  final GroupMemberContext? member;

  /// 成员视图的增量装配器（单会话为 null ⇒ 走原来的全量 `restore()`）。
  final GroupViewLoader? viewLoader;

  /// **每轮现读**的群成员名单提供者（成员实例专用；change `group-member-identity`）。
  ///
  /// 返回当前未移除成员的显示名（加入顺序）。每次 `_callModel` 装配系统提示词时调用，
  /// 所以成员增减下一轮就生效，不做实例级缓存。单会话为 null。
  final Future<List<String>> Function()? groupRosterProvider;
  final Future<String> Function()? groupSystemPrompt;

  /// 实例级覆盖层（单会话来自 `sessions.overrides_json`，成员来自成员行）。
  ///
  /// 工具子集与提示词追加已在创建时叠进 [config]（创建/恢复时生效）；[overrides]
  /// 保留在这里是为了**思考强度的逐轮热更新**（下一消息生效）。
  final AgentInstanceOverrides? overrides;

  /// 每轮重读覆盖层的解析器（思考强度热更新：改档位不必重建实例）。
  final Future<AgentInstanceOverrides?> Function()? overridesLookup;

  /// 会话引用的模板名（`Session.agentType`），错误消息要带它。
  final String agentTypeName;

  /// 创建时冻结的生效配置；运行中只读它，不回头读模板注册表。
  final ResolvedAgentConfig config;

  /// 创建时冻结的模板副本（摘要提供者接口仍按模板取模型等字段）。
  final AgentTypeConfig template;
  final String? imageConfigPath;

  /// 每轮装配重解析思考档用的**模板查找器**（change `model-truth-from-gateway` D7）。
  ///
  /// 按 [agentTypeName] 读注册表的**当前**引用，所以模板保存后下一轮装配就吃到新值；
  /// 由 `AgentFactory.create` 注入。null = 退回创建时的冻结快照（直接构造 [Agent] 的
  /// 既有测试路径，不改变它们的语义）。
  final AgentTypeConfig? Function(String templateName)? templateLookup;

  /// 每轮装配重解析思考档用的**目录查找器**（按 provider 名读当前 Provider 配置，
  /// 其中带 `models`/`discovered_at`）。null = 没有目录可查（⇒ 只按显式档解析）。
  final provider_model.ProviderConfig? Function(String providerName)?
      providerLookup;

  final SessionRepository sessionRepo;
  final MessageRepository messageRepo;
  final SummaryNodeRepository summaryNodeRepo;
  final ISidecar sidecar;
  final SummaryProvider summaryProvider;
  final SeamSelector? seamSelector;
  final GuardAnchors guard;
  final bool backgroundFoldEnabled;

  /// `summary_nodes` 存储是否可用（注入的仓库永远可用；生产仓库要数据库已打开）。
  final bool summaryStoreOpen;

  /// 顶层配置项 `tool.parallel_max`：单个只读并发段一次最多同时启动的成员数。
  ///
  /// 0 = 不设上限（design D6）。它不是模板字段，所以单独从 `AppConfig` 传进来，
  /// 不进 [ResolvedAgentConfig]。
  final int toolParallelMax;

  AgentCallbacks callbacks;

  /// provider 密钥与地址**只作为本实例的执行依赖**保存在这个私有字段里；
  /// 它不进入 [ResolvedAgentConfig] 的可序列化快照、不写日志、不显示在界面。
  final provider_model.ProviderConfig _provider;

  final List<Message> _history = [];

  /// 一次性子运行服务（add-spawn-subagent-tool）。为 null 时 `spawn_subagent`
  /// 调用显式失败，不假装执行。
  final SubagentRunner? subagentRunner;

  /// 累计计量（输入 / 输出 token、请求数、工具调用数）。
  final AgentMetering metering = AgentMetering();

  /// 正在跑的整轮 Future（模型循环、工具、写库、后台压缩写库）。
  final Set<Future<void>> _rounds = {};

  ContextSnapshot? _contextSnapshot;

  CompactionStatus _compactionStatus = CompactionStatus.idle;
  Object? _compactionOwner;

  bool _streaming = false;
  bool _sendInFlight = false;
  bool _disposed = false;
  bool _restored = false;
  bool _workspaceInitialized = false;

  /// 退役状态：**独立于** [_disposed]。退役中只拒绝新调用，不设 `_disposed`、
  /// 不推进 [_cancelledEpoch]、不调用 `cancelRequest` —— 在途整轮据此继续跑完。
  bool _retiring = false;
  Future<void>? _retireFuture;

  int _requestEpoch = 0;
  int _cancelledEpoch = -1;
  HostGatewayTurn? _hostGateway;
  final bool allowRustSingleChat;
  Completer<void>? _toolCancellation;

  Timer? _foldIdleTimer;
  bool _foldInFlight = false;
  int _foldGen = 0;

  Agent({
    required this.sessionId,
    String? handle,
    this.member,
    this.allowRustSingleChat = false,
    this.viewLoader,
    this.groupRosterProvider,
    this.groupSystemPrompt,
    this.overrides,
    this.overridesLookup,
    required this.agentTypeName,
    required this.config,
    required this.template,
    this.imageConfigPath,
    this.templateLookup,
    this.providerLookup,
    required provider_model.ProviderConfig provider,
    required this.sessionRepo,
    required this.messageRepo,
    required this.summaryNodeRepo,
    required this.sidecar,
    required this.summaryProvider,
    required this.seamSelector,
    required this.guard,
    required this.backgroundFoldEnabled,
    required this.summaryStoreOpen,
    this.toolParallelMax = 0,
    this.subagentRunner,
    this.callbacks = const AgentCallbacks(),
  })  : handle = handle ?? sessionId,
        _provider = provider;

  // ---------------------------------------------------------------------------
  // 只读状态出口
  // ---------------------------------------------------------------------------

  List<Message> get messageHistory => List<Message>.unmodifiable(_history);

  bool get isStreaming => _streaming;

  bool get isDisposed => _disposed;

  /// 是否已进入退役（旧 Agent 对象正在让位给新实例）。
  bool get isRetiring => _retiring;

  ContextSnapshot? get contextSnapshot => _contextSnapshot;

  CompactionStatus get compactionStatus => _compactionStatus;

  bool get isFolding => _foldInFlight;

  bool get workspaceInitialized => _workspaceInitialized;

  /// 当前工具目录里本实例真正会发送的工具定义。
  ///
  /// `load_skill` 在这里**无条件追加**（change `add-skill-mechanism` design D4/D9）：
  /// 它不进 `ToolCatalog.kBaseToolNames`、不进模板勾选清单、不改任何用户配置，
  /// 但每轮装配都随请求交付 —— 「技能对所有 Agent 模板全量生效、无逐模板开关」
  /// （`TODO.md:162`）就是靠这一处实现。模板清单里手写了 `load_skill` 时
  /// `resolve` 已经返回它，此时不再追加（保证数组里恰出现一次）。
  ///
  /// **MCP 工具**（change `add-mcp-client` design D4）走同一条「全局追加」先例：
  /// 它们在 `load_skill` 之后追加、按 `(server, raw)` 排序、**不进** `ToolCatalog`、
  /// 不进模板清单；每次装配现读 `McpManager`，所以发现完成的**下一轮**才有
  /// （启动不阻塞门禁，见 `startup-tool-readiness`）。
  List<Map<String, dynamic>> get toolDefinitions {
    final resolved = ToolCatalog.instance
        .resolve(config.tools, context: '模板 "$agentTypeName"');
    final definitions = <Map<String, dynamic>>[...resolved];
    if (!definitions.any((definition) => definition['name'] == kLoadSkillToolName)) {
      definitions.add(kLoadSkillToolDefinition);
    }
    definitions.addAll(McpManager.instance.toolDefinitions);
    return definitions;
  }

  /// 这个实例能不能接收图片输入（来自它自己的生效配置，不读注册表）。
  bool get acceptsImages => config.acceptsImages;

  /// 当前生效模型名（AgentRunner.modelName；路由/计量日志用）。
  @override
  String get modelName => config.model;

  // ---------------------------------------------------------------------------
  // 生命周期
  // ---------------------------------------------------------------------------

  /// 确保该会话的上下文存在；只有 `created == true` 时才设置缺省工作区。
  ///
  /// [defaultWorkspace] 缺省是应用主目录；一次性子运行创建时传入父上下文实际
  /// 保存的工作区，避免把"父子工作区相同"建立在主目录这个默认值上。
  ///
  /// change `custom-workspace` D4 / design D11：带 [defaultWorkspace] 时**先校验**
  /// （绝对路径 / 存在 / 是目录），不合法直接抛 [WorkspaceUnavailableException] ——
  /// 校验发生在调 sidecar **之前**，所以失败不会留下空工作区上下文（allow-all）。
  /// 桥层对「校验后目录被删」的竞态另有一道处置（`SidecarBridge.ensureContext`）。
  ///
  /// [validateWorkspace] = false 只用于**继承值**（一次性子运行继承父上下文实际保存的
  /// 工作区）：那是 sidecar 里的运行期值、不是用户这次输入，父上下文建立时已校验过；
  /// 真实 sidecar 的 `set_workspace` 仍会拒绝不存在 / 非目录路径（桥按 D11 处置），
  /// 不因跳过这一道而变成 allow-all。
  Future<bool> ensureContext(
      {String? defaultWorkspace, bool validateWorkspace = true}) async {
    if (_disposed) throw AgentDisposedException(sessionId);
    if (_retiring) throw AgentRetiredException(sessionId, agentTypeName);
    if (defaultWorkspace != null && validateWorkspace) {
      final problem = workspaceProblem(defaultWorkspace);
      if (problem != null) {
        throw WorkspaceUnavailableException(
          path: defaultWorkspace,
          // 带会话与模板名：同一个失效路径可能出现在多个会话里，错误要能定位到对象。
          reason: '$problem（会话 "$sessionId" / 模板 "$agentTypeName"）',
          sessionId: sessionId,
        );
      }
    }
    final created = await sidecar.ensureContext(handle,
        defaultWorkspace: defaultWorkspace ?? ConfigService.workspaceDir);
    if (created) _workspaceInitialized = true;
    return created;
  }

  /// 原地切换该实例上下文的工作路径（change `custom-workspace` design D6 / D7）。
  ///
  /// 拒绝三种状态：已销毁 / 退役中 / **正在生成**（`isStreaming`）—— 生成中换根会让
  /// 同一轮里的工具边界跳变，调用方（RPC）也会先判 busy；这里再兜一层。
  ///
  /// 顺序钉死：**先校验，再让 sidecar 生效**。校验不合法或 sidecar 拒绝时抛
  /// [WorkspaceUnavailableException]，**不改任何状态**（上下文工作区保持原值）。
  /// 成功后才把 [_workspaceInitialized] 置真。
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
    final error = sidecar.setWorkspace(handle, path);
    if (error != null && error.isNotEmpty) {
      throw WorkspaceUnavailableException(
        path: path,
        reason: 'sidecar 拒绝了该工作路径：$error',
        sessionId: sessionId,
      );
    }
    _workspaceInitialized = true;
  }

  /// 恢复/装配该实例的视图序列。
  ///
  /// - 单会话：保持变更前的行为（全量 `queryBySession` 载入常驻）。
  /// - 组成员：**增量装配**（只读高水位之后的行），绝不走全量查询（design D9 /
  ///   任务 4.2 的"全量查询即抛错"红靶就是守这一条）。
  Future<void> restore() async {
    if (_disposed) throw AgentDisposedException(sessionId);
    if (_retiring) throw AgentRetiredException(sessionId, agentTypeName);
    final groupMember = member;
    if (groupMember != null) {
      await assembleMemberView();
      _restored = true;
      return;
    }
    final messages = await messageRepo.queryBySession(sessionId);
    _history
      ..clear()
      ..addAll(messages);
    _restored = true;
  }

  /// 摘要/压缩的成员作用域：单会话为 null（按 `IS NULL` 匹配），成员为成员 id。
  String? get _memberScope => member?.memberId;

  /// 成员显示名的解析器（含已移除成员；每次装配现解析 ⇒ 改名不改归属）。
  ///
  /// 由 `AgentFactory` / 组服务注入（它们能读 `group_members`）；直接构造 Agent 的
  /// 测试不注入时至少知道自己的显示名。
  Future<Map<String, String>> Function()? displayNamesResolver;

  /// 成员视图的摘要覆盖情况（作用域内摘要覆盖到的最大 seq + 覆盖区间）。
  Future<({int through, List<({int min, int max})> spans})>
      _memberCoveredSpans() async {
    final groupMember = member;
    if (groupMember == null || !summaryStoreOpen) {
      return (through: 0, spans: const <({int min, int max})>[]);
    }
    try {
      final nodes = await summaryNodeRepo.queryBySession(sessionId,
          memberId: groupMember.memberId);
      if (nodes.isEmpty) {
        return (through: 0, spans: const <({int min, int max})>[]);
      }
      var through = 0;
      final spans = <({int min, int max})>[];
      for (final node in nodes) {
        if (node.coveredMaxSeq > through) through = node.coveredMaxSeq;
        spans.add((min: node.coveredMinSeq, max: node.coveredMaxSeq));
      }
      return (through: through, spans: spans);
    } catch (e) {
      debugPrint('[AliasAgent] 成员摘要覆盖范围读取失败：$e');
      return (through: 0, spans: const <({int min, int max})>[]);
    }
  }

  /// 增量装配成员视图（只读高水位之后的行；被摘要覆盖的区间非常驻）。
  Future<void> assembleMemberView() async {
    final groupMember = member;
    final loader = viewLoader;
    if (groupMember == null || loader == null) return;
    final names = await (displayNamesResolver?.call() ??
        Future<Map<String, String>>.value(
            <String, String>{groupMember.memberId: groupMember.displayName}));
    final covered = await _memberCoveredSpans();
    await loader.assemble(
      memberId: groupMember.memberId,
      displayNames: names,
      coveredThrough: covered.through,
    );
    _history
      ..clear()
      ..addAll(loader.residentView(groupMember.memberId));
  }

  /// 这次请求用的完整视图（公开入口：组服务的两个前置门要读它）。
  Future<List<Message>> memberViewForRound() => _memberViewForRound();

  /// 这次请求用的完整视图 = 驻留视图 + 按需读回的、被该成员摘要覆盖的区间。
  Future<List<Message>> _memberViewForRound() async {
    final groupMember = member;
    final loader = viewLoader;
    if (groupMember == null || loader == null) {
      return List<Message>.from(_history);
    }
    final names = await (displayNamesResolver?.call() ??
        Future<Map<String, String>>.value(
            <String, String>{groupMember.memberId: groupMember.displayName}));
    final covered = await _memberCoveredSpans();
    final stale = summaryStoreOpen
        ? await summaryNodeRepo.unverifiedBySession(sessionId, memberId: groupMember.memberId)
        : const <SummaryNode>[];
    return loader.fullViewForCompaction(
      memberId: groupMember.memberId,
      displayNames: names,
      coveredSpans: [
        ...covered.spans,
        for (final n in stale) (min: n.coveredMinSeq, max: n.coveredMaxSeq),
      ],
    );
  }

  void _registerRound(Future<void> round) {
    _rounds.add(round);
    round.then((_) {}, onError: (_) {}).whenComplete(() => _rounds.remove(round));
  }

  /// 等待本实例所有整轮 Future（含后台压缩写库）结束。
  Future<void> waitForRounds() async {
    while (_rounds.isNotEmpty) {
      final snapshot = List<Future<void>>.from(_rounds);
      try {
        await Future.wait(snapshot, eagerError: false);
      } catch (_) {
        // 单轮失败不影响销毁；循环重新快照剩余的 Future。
      }
    }
  }

  /// 停止新调用并取消在途请求；**不**释放上下文（[dispose] 才做）。
  ///
  /// 先取消本实例正在运行的活动子 Agent，再取消自己的请求：父不留下仍在跑的子树。
  void cancel() {
    _cancelHostedWork();
    subagentRunner?.cancelChildrenOf(sessionId);
    _toolExecutor.imageTool?.cancel();
    _cancelledEpoch = _requestEpoch;
    _foldGen++;
    _foldIdleTimer?.cancel();
    _foldIdleTimer = null;
    sidecar.cancelRequest(handle);
    if (_streaming) _endStreaming();
  }

  /// 销毁：先停新调用、等整轮 Future 与后台压缩写库，再 `disposeContext`
  /// 排空桥内队列与 C++ 在途调用，最后标记释放。
  Future<void> dispose() async {
    if (_disposed) return;
    _cancelHostedWork();
    _disposed = true;
    // 父销毁先取消活动子 Agent，再等子整轮与清理随父整轮一起结清。
    subagentRunner?.cancelChildrenOf(sessionId);
    _foldGen++;
    _foldIdleTimer?.cancel();
    _foldIdleTimer = null;
    _cancelledEpoch = _requestEpoch;
    _toolExecutor.imageTool?.cancel();
    try {
      sidecar.cancelRequest(handle);
    } catch (_) {}
    await waitForRounds();
    await sidecar.disposeContext(handle);
  }

  /// 退役：把实例让位给同一 Session 的新 Agent 对象。
  ///
  /// 只做三件事：① 设退役状态，拒绝**新的** [send] / [ensureContext] / [restore]；
  /// ② 取消**尚未开始**的后台空闲折叠计时器（它还没开始，不取消的话会在旧对象
  /// 退役后凭空跑一轮压缩）；③ 等本实例所有在途整轮与后台压缩写库**自然结束**。
  ///
  /// 明确**不**做：不调用 `cancelRequest`、不调用 `disposeContext`、不设
  /// [_disposed]、不推进 [_cancelledEpoch]。所以在途模型请求、工具、消息写库与
  /// 后台压缩写库都按原来的路径跑完；同一 Session 的上下文句柄、工作区、浏览器
  /// 上下文、工具输出溢出目录与序号全部保留给新实例。
  Future<void> retire() {
    final running = _retireFuture;
    if (running != null) return running;
    final future = _retire();
    _retireFuture = future;
    return future;
  }

  Future<void> _retire() async {
    if (_disposed) return;
    _retiring = true;
    _foldIdleTimer?.cancel();
    _foldIdleTimer = null;
    await waitForRounds();
  }

  /// 等待在途的退役动作结束（没有退役时立即返回）。
  Future<void> waitForRetirement() => _retireFuture ?? Future<void>.value();

  // ---------------------------------------------------------------------------
  // 发送
  // ---------------------------------------------------------------------------

  /// 发送一条用户消息并跑完整轮（模型循环 → 工具 → 写库 → 可选的空闲后台压缩）。
  ///
  /// 返回不可变 [AgentRunResult]：界面可以忽略它（消息、流式事件与错误展示照旧），
  /// 子 Agent 运行器据此区分成功、失败、取消与实例正忙。
  /// [writeUserMessage] 为 false 时**不写**用户消息行（群聊里"不带文本的点名"用：
  /// 那不写空用户行，直接基于现有原文发言）。
  ///
  /// [reaction] / [mustRespond]：**反应轮标志**（change `group-reactive-mode` D5）。
  ///   - `reaction: true` 只用于 ① 开启态 speaker 的强制轮；② 两态下 `@mention` 的
  ///     强制轮；③ 开启态的自愿反应轮。**关闭态纯 speaker（无 @）不置该标志**，
  ///     走普通轮（逐字不变：不追加提示词、不做 PASS 判定）；
  ///   - `mustRespond` 蕴含 `reaction`：追加 [kGroupMustRespondPrompt]（必应），
  ///     否则追加 [kGroupReactionPrompt]（授权沉默）；
  ///   - 命中哨兵（`trim` 后恰为 `[PASS]`）或 `trim` 为空时**不写公开行**，
  ///     私有工具行照常落库；[AgentRunResult.publicMessage] / `reactionPassed`
  ///     把这件事带回调用方（组服务据此记 `passed` / `forced_pass` / `empty` /
  ///     `forced_empty`）。
  ///
  /// [groupRoute]：**群主合并轮**（change `persistent-group-owner` D1 / D3）。
  /// 必须与 `reaction: true` 同时使用：本轮是群主作为普通成员的一轮反应，但终态控制
  /// 工具换成 `group_route`（三必填 `pass` / `message` / `members`）——
  ///   - 工具面 = 该成员生效工具 + `group_route`（**不注入** `group_react`）；
  ///   - `pass` / `message` 语义与 `group_react` 完全一致（沉默 / 公开 message）；
  ///   - `members` 由 [AgentRunResult.routeNames] 带回（有序显示名；自点名过滤留给调度方）；
  ///   - 非法调用 ⇒ 该次调用收 `is_error` tool_result（极简一行）；纯文本轮追加
  ///     「请以 group_route 收尾。」；空响应走模型错误收尾；
  ///     工具轮先执行（先干活再交卷）；**绝不解析正文**；不写私有决策行。
  Future<AgentRunResult> send(String text,
      {List<String> attachments = const [],
      bool writeUserMessage = true,
      bool reaction = false,
      bool mustRespond = false,
      bool groupRoute = false,
      SendReceipt? receipt}) async {
    if (_disposed) throw AgentDisposedException(sessionId);
    if (_retiring) throw AgentRetiredException(sessionId, agentTypeName);
    if (groupRoute && !reaction) {
      // 合并轮是反应轮的一种形态：没有 reaction 就没有反应语义与预算口径。
      throw ArgumentError('groupRoute: true 必须与 reaction: true 同时使用（合并轮=反应轮形态）');
    }
    return _runWhenIdle(() async {
      if (!_restored) await restore();
      return _sendMessageRound(
        text: text,
        attachments: attachments,
        writeUserMessage: writeUserMessage,
        reaction: reaction,
        mustRespond: mustRespond,
        groupRoute: groupRoute,
        receipt: receipt,
      );
    });
  }

  Future<AgentRunResult> _runWhenIdle(
      Future<AgentRunResult> Function() run) async {
    if (_streaming || _sendInFlight) {
      // 实例正忙：这次调用没有开始，也没有产生任何消息。
      return AgentRunResult.busy(metering: _meteringSnapshot());
    }
    // 用户这一轮优先：抢占任何已排期或正在跑的后台压缩（原 `_sendMessage` 的
    // preempt 路径）。bump 代次让折叠里的 isAborted 立刻成立，取消只打本实例
    // 自己的句柄，排期中的空闲定时器也清掉。
    if (_foldInFlight || _foldIdleTimer != null) {
      _foldGen++;
      sidecar.cancelRequest(handle);
      _foldIdleTimer?.cancel();
      _foldIdleTimer = null;
    }
    _sendInFlight = true;
    final host = HostExecution.active;
    if (allowRustSingleChat && member == null && host != null) {
      _hostGateway = HostGatewayTurn(host, toolParallelMax);
    }
    _toolCancellation = Completer<void>();
    final round = () async {
      try {
        final result = await run();
        await callbacks.onGroupActivityRunCompleted
            ?.call(result.status == AgentRunStatus.cancelled);
        return result;
      } finally {
        try {
          await _hostGateway?.close();
        } finally {
          _hostGateway = null;
          _toolCancellation = null;
          _sendInFlight = false;
        }
      }
    }();
    _registerRound(round);
    return await round;
  }

  void _cancelHostedWork() {
    final signal = _toolCancellation;
    if (signal != null && !signal.isCompleted) signal.complete();
    _hostGateway?.cancel();
  }

  Future<AgentRunResult> _sendMessageRound({
    required String text,
    required List<String> attachments,
    bool writeUserMessage = true,
    bool reaction = false,
    bool mustRespond = false,
    bool groupRoute = false,
    SendReceipt? receipt,
  }) async {
    final epoch = ++_requestEpoch;
    DisplayTurn? display;
    String? imageRequestId;
    if (writeUserMessage) {
      // 用户消息：author 一律为空（用户没有成员作者）、公开可见。组会话里也**只写一次**
      // —— 由这一轮写入，不重复写（spec「不带用户消息的点名」的另一面）。
      final userMsg = await messageRepo.insert(
        receipt: receipt,
        sessionId: sessionId,
        role: 'user',
        content: text,
        attachments: attachments,
        displayPartsJson: attachments.isEmpty
            ? null
            : Message.imageInputDisplayMetadata(acceptsImages),
        author: null,
        visibility: Message.visibilityPublic,
      );
      await sessionRepo.touch(sessionId);
      // 成员视图以装配器为唯一来源：用户消息落库后立刻增量装配进来（不手工 add，
      // 否则 next assembly 会把它读第二遍）。
      if (member != null) {
        await assembleMemberView();
      } else {
        _history.add(userMsg);
      }
      imageRequestId = userMsg.id;
      if (member == null) display = DisplayTurn(userMsg.id);
      callbacks.onUserMessage?.call(userMsg);

      final titleUpdated = await sessionRepo.updateTitleIfDefault(sessionId, text);
      if (titleUpdated) {
        final session = await sessionRepo.get(sessionId);
        callbacks.onTitleChanged?.call(session?.title ?? 'New Chat');
      }
    }
    _setStreaming(true);
    await _toolExecutor.imageTool?.beginRound(imageRequestId);

    // 成员请求的输入是**该成员的视图**（驻留视图 + 按需读回的覆盖区间）；
    // 单会话保持变更前的行为（`_history` 全量常驻）。
    final snapshotMessages = member == null
        ? List<Message>.from(_history)
        : await _memberViewForRound();
    try {
      return await _callModel(
        messages: snapshotMessages,
        display: display,
        epoch: epoch,
        reaction: reaction,
        mustRespond: mustRespond,
        groupRoute: groupRoute,
      );
    } catch (e, st) {
      // 未预期异常（例如写库失败）不许把流式标记永远留在 true，也不许当成空成功；
      // 这里不额外写一条错误消息（界面路径原本也不写，避免同一错误重复写库）。
      debugPrint('[AliasAgent] _callModel error: $e\n$st');
      if (!_isActive(epoch)) return _cancelledRun();
      _endStreaming();
      return AgentRunResult.failed(
        error: '未预期异常：$e',
        metering: _meteringSnapshot(),
      );
    }
  }

  /// 当前群成员名单（每轮现读；单会话或没有 provider 时返回 null）。
  Future<String?> _groupRosterSection() async {
    final provider = groupRosterProvider;
    final self = member;
    if (provider == null || self == null) return null;
    final names = await provider();
    if (names.isEmpty) return null;
    return '本群成员：${names.join('、')}。你是「${self.displayName}」。';
  }

  /// 当前群成员**显示名**列表（群主合并轮的名单源；与系统提示词名单段同源、每轮现读）。
  ///
  /// 读不到时返回空表并留一行日志：合并轮校验会因此把任何名字判非法 ⇒ 纠正重试 ⇒
  /// 可见降级全员（不静默放行一个没校验过的选择）。
  Future<List<String>> _groupRosterNames() async {
    final provider = groupRosterProvider;
    if (provider == null) return const [];
    try {
      return await provider();
    } catch (error) {
      debugPrint('[AliasAgent] 群主轮读取成员名单失败：$error');
      return const [];
    }
  }

  /// 本轮的工作区段（change `custom-workspace` design D5）。
  ///
  /// 每轮读**一次** `get_workspace`：`ok && 非空` ⇒ 正常段（含该轮实际路径）；
  /// 读失败 / 空串 ⇒ 不可用段 + 一行日志（不省略整段、不伪造目录），该轮继续完成。
  /// 组的分界：成员轮在装配前已由 `GroupService` 对齐到组工作区；组工作区读不到时
  /// 由那一步以 `workspace_unavailable` 拒绝，不进入这里的不可用分支。
  Future<String> _roundWorkspaceSection() async {
    final WorkspaceQueryResult read;
    try {
      read = sidecar.getWorkspace(handle);
    } catch (error) {
      final reason = 'get_workspace 抛错：$error';
      debugPrint('[AliasAgent] 工作区不可用（句柄 $handle）：$reason');
      return workspaceUnavailablePromptSection(reason);
    }
    if (!read.ok) {
      final reason = 'get_workspace 失败（${read.code}）：${read.error}';
      debugPrint('[AliasAgent] 工作区不可用（句柄 $handle）：$reason');
      return workspaceUnavailablePromptSection(reason);
    }
    final path = (read.workspace ?? '').trim();
    if (path.isEmpty) {
      const reason = 'get_workspace 返回 ok 但工作区为空串';
      debugPrint('[AliasAgent] 工作区不可用（句柄 $handle）：$reason');
      return workspaceUnavailablePromptSection(reason);
    }
    return workspacePromptSection(path);
  }

  bool _ownsGeneratedImage(String id) => member != null && GeneratedImageStore.current.owns(sessionId, member!.memberId, id);

  Future<ImageDelivery> _publicImages(String text, List<String> ids) async {
    final author = member?.memberId;
    if (!text.contains('](') || !_canShareLocalImages) {
      return (text: text, ids: ids);
    }
    return importLinkedImages(text, sessionId, author,
        workspace: workspaceWriteLockKey, attachmentIds: ids);
  }

  bool get _canShareLocalImages =>
      config.tools.any(const {'read_image', 'read_file', 'run_command'}.contains);

  /// 反应轮的结构化收尾（R.10 / design D5）：读 `group_react` 的 `pass` / `message`，
  /// 决定是否写公开行。**绝不回退到 `[PASS]` 文本匹配**，也不为 `group_react` 写 tool 行。
  Future<AgentRunResult> _finishStructuredReaction({
    required List<Map<String, dynamic>> reactCalls,
    required int epoch,
    required int inputTokens,
    required int outputTokens,
    required String? thinkingJsonStr,
    required List<Map<String, dynamic>> allTurnToolCalls,
  }) async {
    final decision = parseGroupReactDecision(reactCalls, owns: _ownsGeneratedImage);
    if (decision.isFailed) {
      if (!_isActive(epoch)) {
        _endStreaming();
        return _cancelledRun();
      }
      // 缺调用 / 参数非法：不写公开行、不写公开 Error 行；步骤由上层记 failed。
      _endStreaming();
      return AgentRunResult.failed(
        error: decision.error ?? kInvalidGroupReactError,
        metering: _meteringSnapshot(),
      );
    }
    // `pass=true` 时 message 被忽略（连「我这回合不发言」这类元话术一起吞掉），
    // 只用它作为 finalText 供调用方观察；时间线看不到。
    final message = decision.message ?? '';
    final blank = decision.isSpeak && message.trim().isEmpty && decision.attachmentIds.isEmpty;
    Message? publicMessage;
    if (decision.isSpeak && !blank) {
      final toolCallsJson = allTurnToolCalls.isNotEmpty
          ? jsonEncode(allTurnToolCalls)
          : null;
      final isGroupMember = member != null;
      final delivery = await _publicImages(message, decision.attachmentIds);
      if (!_isActive(epoch)) return _cancelledRun();
      final assistantMsg = await messageRepo.insert(
        sessionId: sessionId,
        role: 'assistant',
        content: delivery.text,
        attachmentIds: delivery.ids,
        toolCallsJson: isGroupMember ? null : toolCallsJson,
        thinkingJson: isGroupMember ? null : thinkingJsonStr,
        tokenCount: inputTokens,
        outputTokenCount: outputTokens,
        author: member?.memberId,
        visibility: Message.visibilityPublic,
      );
      await sessionRepo.touch(sessionId);
      if (isGroupMember) {
        await assembleMemberView();
      } else {
        _history.add(assistantMsg);
      }
      callbacks.onAssistantMessage?.call(assistantMsg, true);
      publicMessage = assistantMsg;
    }
    if (!_isActive(epoch)) return _cancelledRun();
    _endStreaming();
    _maybeScheduleBackgroundFold();
    return AgentRunResult.completed(
      finalText: message,
      metering: _meteringSnapshot(),
      publicMessage: publicMessage,
      reactionPassed: decision.isPass,
    );
  }

  /// 群主合并轮的结构化收尾（change `persistent-group-owner` D1 / D2 / D7）。
  ///
  /// `pass=true` 或 `message` 为空 ⇒ 群主本轮不产生公开行（沉默 / 空）；
  /// 否则写一条**公开** assistant 行（内容 = `message`；组成员的公开行只存正文，
  /// tool_calls / thinking 为 NULL）。`members` 由 `routeNames` 带回，**自点名过滤
  /// 与归因由调度方做**。MUST NOT 再写私有决策行。
  Future<AgentRunResult> _finishOwnerRound({
    required GroupRouteParse decision,
    required int epoch,
    required int inputTokens,
    required int outputTokens,
  }) async {
    final names = List<String>.unmodifiable(decision.names);
    final message = decision.message;
    final silent = decision.pass || (message.trim().isEmpty && decision.attachmentIds.isEmpty);
    Message? publicMessage;
    if (!silent) {
      final isGroupMember = member != null;
      final delivery = await _publicImages(message, decision.attachmentIds);
      if (!_isActive(epoch)) return _cancelledRun();
      final assistantMsg = await messageRepo.insert(
        sessionId: sessionId,
        role: 'assistant',
        content: delivery.text,
        attachmentIds: delivery.ids,
        // 公开回复只携带交卷正文和已分享的图片。
        toolCallsJson: null,
        thinkingJson: null,
        tokenCount: inputTokens,
        outputTokenCount: outputTokens,
        author: member?.memberId,
        visibility: Message.visibilityPublic,
      );
      await sessionRepo.touch(sessionId);
      if (isGroupMember) {
        await assembleMemberView();
      } else {
        _history.add(assistantMsg);
      }
      callbacks.onAssistantMessage?.call(assistantMsg, true);
      publicMessage = assistantMsg;
    }
    if (!_isActive(epoch)) return _cancelledRun();
    _endStreaming();
    _maybeScheduleBackgroundFold();
    return AgentRunResult.completed(
      finalText: silent ? '' : message,
      metering: _meteringSnapshot(),
      publicMessage: publicMessage,
      reactionPassed: decision.pass,
      routeNames: names,
    );
  }

  /// 危险区守卫 v2（change `persistent-group-owner` D8）。
  ///
  /// 思考模式下，**最后一条 user 消息之后的整段 assistant 连续段**里每一条
  /// assistant 都必须带 thinking 块（实证：P1 `[纯文本, THINK]`⇒400 / P2 `[THINK, THINK]`
  /// ⇒200 / P3 `[THINK, 纯文本]`⇒400 / P4 `[纯文本]`⇒400）。对本段内每一条无 thinking 的
  /// assistant 行**改写为 user 角色注记**（内容原样保留、DB 不动、逐行日志）——
  /// 不丢弃（丢弃会让模型看不到自己刚说的话）。尾段之外的历史与带 thinking 的行不动。
  /// 极端：请求里没有任何 user 消息 ⇒ 原样发送并留日志（发空 / 全 assistant 更非法）。
  List<Map<String, dynamic>> _guardPoisonedAssistantTail({
    required List<Map<String, dynamic>> apiMessages,
    required List<Message> sourceMessages,
    required bool thinkingEnabled,
  }) {
    if (!thinkingEnabled || apiMessages.isEmpty) return apiMessages;
    if (!apiMessages.any((message) => message['role'] == 'user')) {
      debugPrint('[AliasAgent] 危险区守卫：请求没有任何 user 消息（极端形态），原样发送');
      return apiMessages;
    }
    var lastUserIndex = -1;
    for (var i = 0; i < apiMessages.length; i++) {
      if (apiMessages[i]['role'] == 'user') lastUserIndex = i;
    }
    if (lastUserIndex >= apiMessages.length - 1) return apiMessages;
    var changed = false;
    final out = <Map<String, dynamic>>[];
    out.addAll(apiMessages.sublist(0, lastUserIndex + 1));
    for (var i = lastUserIndex + 1; i < apiMessages.length; i++) {
      final message = apiMessages[i];
      if (message['role'] != 'assistant') {
        out.add(message);
        continue;
      }
      final content = message['content'];
      final blocks = content is List ? content : const <dynamic>[];
      final hasThinking = blocks.any(
          (block) => block is Map && block['type'] == 'thinking');
      if (hasThinking) {
        out.add(message);
        continue;
      }
      final text = content is List
          ? blocks
              .whereType<Map>()
              .map((block) => '${block['text'] ?? ''}')
              .join()
          : '$content';
      final seq = i < sourceMessages.length ? sourceMessages[i].seq : null;
      debugPrint('[AliasAgent] 危险区守卫：尾段第 ${i - lastUserIndex} 条 assistant 无 thinking，'
          '改写为 user 注记（DB 不动）——seq=${seq ?? "(未知)"}，正文=$text');
      out.add({
        'role': 'user',
        'content': '（系统注：这是你刚才的公开发言，原样保留）\n$text',
      });
      changed = true;
    }
    return changed ? out : apiMessages;
  }

  bool _isActive(int epoch) => !_disposed && _cancelledEpoch < epoch;

  /// 本实例当前的计量快照（结果里用不可变副本，不带可变引用出去）。
  AgentMeteringSnapshot _meteringSnapshot() =>
      AgentMeteringSnapshot.of(metering);

  AgentRunResult _cancelledRun() =>
      AgentRunResult.cancelled(metering: _meteringSnapshot());

  AgentRunResult _failedRun(String error) =>
      AgentRunResult.failed(error: error, metering: _meteringSnapshot());

  void _setStreaming(bool value) {
    if (_streaming == value) return;
    _streaming = value;
    callbacks.onStreamingChanged?.call(value);
  }

  /// 本轮装配的思考模式与强度（D7 的解析点；推导规则与创建时同一处：D6）。
  ///
  /// 显式档取**当前模板**的 `thinking_effort`（用户刚保存的那个值），目录取**当前**
  /// Provider 配置里该模型条目的 `reasoningEfforts`。模型本身仍用创建时冻结的
  /// [ResolvedAgentConfig.model]（D7 明确模型不热更新）—— 拿"未来模型"的档位去驱动
  /// "当前模型"的请求会造成第二个口径。
  /// 本实例当前生效的覆盖层：每轮现读（思考强度热更新），读不到时退回创建时快照。
  Future<AgentInstanceOverrides?> _currentOverrides() async {
    final lookup = overridesLookup;
    if (lookup != null) {
      try {
        final fresh = await lookup();
        if (fresh != null) return fresh;
      } catch (e) {
        debugPrint('[AliasAgent] 覆盖层重读失败，沿用创建时快照：$e');
      }
    }
    return overrides;
  }

  Future<({String mode, String effort})> _resolveRoundThinking() async {
    final lookupTemplate = templateLookup;
    final lookupProvider = providerLookup;
    if (lookupTemplate == null && lookupProvider == null) {
      // 没有注入查找器（直接构造 Agent 的测试路径）：用创建时解析出的冻结快照。
      return (mode: config.thinkingMode, effort: config.thinkingEffort);
    }
    final current = lookupTemplate?.call(agentTypeName) ?? template;
    ModelCatalogEntry? entry;
    for (final candidate
        in lookupProvider?.call(config.providerName)?.models ??
            const <ModelCatalogEntry>[]) {
      if (candidate.id == config.model) {
        entry = candidate;
        break;
      }
    }
    // 覆盖层的思考强度覆盖模板：字段出现即由它决定（显式空串 / 非白名单 ⇒ disabled，
    // 不回落模板推导）；字段缺席才按模板 + 目录推导。逐轮生效 = 既有热更新口径
    // （下一消息起作用，工具与提示词不动）。
    final override = await _currentOverrides();
    final overrideEffort = override?.hasThinkingEffort == true
        ? (override!.thinkingEffort ?? '')
        : null;
    return AgentConfigResolver.resolveThinking(
      explicitEffort: overrideEffort ?? current.thinkingEffort,
      entry: entry,
    );
  }

  // ---------------------------------------------------------------------------
  // 模型调用与工具循环（原 `lib/main.dart` 的 `_callModel`）
  // ---------------------------------------------------------------------------

  Future<List<ProjectionPiece>> _requestTimeline(
      List<Message> history, int epoch, {required bool generate}) async {
    final loaded = await _loadClosedSegments(history);
    final chooser = generate
        ? await _prepareSeamChooser(history, loaded.projected,
            coverageFloorSeq: loaded.coveredThrough,
            isAborted: () => !_isActive(epoch) || _retiring)
        : null;
    final tree = CompactionEngine.buildTree(
      history: history,
      maxContextTokens: config.maxContextTokens,
      closed: loaded.projected,
      coverageFloorSeq: loaded.coveredThrough,
      rebuildSeqs: loaded.rebuildSeqs,
      seamChooser: chooser,
      thresholdPercent: config.compactionThresholdPercent,
    );
    final plan = generate ? tree : CompactionEngine.projectionWithoutNewSummaries(tree);
    if (plan.shouldCompact) {
      try {
        final resolved = await _resolveSummaries(plan, history: history,
            generate: generate, isAborted: () => !_isActive(epoch) || _retiring);
        return resolved.timeline;
      } catch (error) {
        if (!_isActive(epoch)) rethrow;
        debugPrint('[AliasAgent] summary projection unavailable; checking verbatim budget: $error');
      }
    }
    return [ProjectionPiece(segment: CompactionSegment(messages: history, summary: false))];
  }

  static bool _isProviderContextOverflow(String error) {
    // An ordinary 400, exhausted output or a transport failure is not evidence
    // that reducing this input can fix the request.
    if (error.startsWith('Connection error:')) return false;
    final http = RegExp(r'^API returned HTTP (\d{3}) — (.*)$', dotAll: true)
        .firstMatch(error);
    if (http != null && !const {'400', '413', '422'}.contains(http.group(1))) {
      return false;
    }
    final reason = (http?.group(2) ?? error).trim();
    return RegExp(
      r'^(?:context_length_exceeded|prompt_too_long)(?:$|:)'
      r'|^(?:the |your )?prompt is too long\b|^context window exceeded\b'
      r"|^(?:this model's |the )?maximum context length is \d+"
      r'|^(?:input|prompt|request)(?: length)? exceeds (?:the )?(?:maximum )?context (?:length|window)\b'
      r'|^输入上下文(?:长度)?超(?:出|过)(?:模型)?(?:窗口|上限)|^上下文长度超限',
      caseSensitive: false,
    ).hasMatch(reason);
  }

  // Apply the same retrievable text preview as history replay. Never alter the
  // persisted result, image blocks, protocol reminders or subagent conclusions.
  static List<Map<String, dynamic>> _elideLiveToolResults(List<Map<String, dynamic>> tail) {
    final uses = <String, Map>{};
    return [
      for (final message in tail)
        if (message['content'] case final List blocks)
          {...message, 'content': [
            for (final block in blocks)
              _elideLiveBlock(block, uses),
          ]}
        else message,
    ];
  }

  static dynamic _elideLiveBlock(dynamic block, Map<String, Map> uses) {
    if (block is! Map) return block;
    if (block['type'] == 'tool_use' && block['id'] is String) {
      uses[block['id'] as String] = block;
    }
    if (block['type'] != 'tool_result') return block;
    final call = uses[block['tool_use_id']];
    if (call == null || call['name'] == 'spawn_subagent' ||
        block['is_error'] == true) {
      return block;
    }
    final input = call['input'];
    final path = input is Map ? input['path'] ?? input['url'] ?? '' : '';
    String preview(String body) =>
        elideOversizedToolResult(name: '${call['name']}', path: '$path', body: body);
    final content = block['content'];
    if (content is String) return {...block, 'content': preview(content)};
    if (content is! List) return block;
    return {...block, 'content': [
      for (final part in content)
        if (part is Map && part['type'] == 'text' && part['text'] is String)
          {...part, 'text': preview(part['text'] as String)}
        else part,
    ]};
  }

  Future<AgentRunResult> _callModel({
    required DisplayTurn? display,
    required List<Message> messages,
    required int epoch,
    bool reaction = false,
    bool mustRespond = false,
    bool groupRoute = false,
    ({
      List<Map<String, dynamic>> tail,
      List<ProjectionPiece> timeline,
      List<Map<String, dynamic>> toolCalls,
      int toolTurn,
    })? resumed,
  }) async {
    final baseUrl = _provider.baseUrl.isNotEmpty
        ? _provider.baseUrl
        : 'https://api.anthropic.com';

    // 每轮请求装配的开头先增量刷新一次技能目录（change
    // `refresh-skill-catalog-each-turn` design D2）：本方法里的 `toolDefinitions`
    // 组装与下面循环里的 `promptSection` 读取都在这一处之后，所以"一轮装配刷新一次"
    // 就落在这里 —— 同一轮的多次模型请求（工具轮）共用这一份快照（一轮内视图一致），
    // 磁盘上的技能改动到**下一轮装配**才反映。
    // **不许**放进工具派发（`_dispatchToolCall`）：那会让同一轮里前后两次请求看到
    // 不同的目录，破坏"一轮内一致"。
    await SkillCatalogService.instance.scan();

    // D7：思考模式与强度在**每轮装配**这里按最新模板 + 最新目录重解析一次，并写进
    // 本轮局部变量。本轮内所有模型请求（含工具轮）共用这一份 —— 所以保存发生在
    // 某轮工具循环进行中时，该轮已发出的请求与后续请求都还是旧档，改动从**下一轮
    // 装配**（下一条消息）起生效。窗口/工具/模型/系统提示词仍读冻结的 [config]。
    final roundThinking = await _resolveRoundThinking();

    // change `custom-workspace` design D5：**一轮开始时读一次**该实例上下文当前的工作区，
    // 并把段文本冻在本轮局部变量里 —— 同一轮的所有模型请求（含工具轮）共用它，所以在途
    // 轮不会中途换根；用户切换后**下一轮**装配才读到新值。
    final workspaceSection = await _roundWorkspaceSection();

    // 实际发送的工具定义 = 本实例生效配置 ∩ 工具目录；未知名字在这里显式失败（
    // 创建路径已经校验过一次，这里保持同一判据，避免绕过目录）。
    //
    // 反应轮额外注入**终态控制工具**（change `group-reactive-mode` R.10 / design D5）：
    // 普通成员轮 = `group_react`；群主合并轮 = `group_route`（三必填；判断与发言同体）。
    // 两者都不进工具目录、不写 tool 行，模型循环拦截并结束本轮；普通轮逐字不变。
    final effectiveToolDefinitions = reaction
        ? <Map<String, dynamic>>[
            ...toolDefinitions,
            groupRoute ? kGroupRouteToolDefinition : kGroupReactToolDefinition,
          ]
        : toolDefinitions;
    final toolsJson = jsonEncode(effectiveToolDefinitions);

    final maxContextTokens = config.maxContextTokens;
    // Only this prefix may be rebuilt from the frozen member-visible history.
    // The live tail owns all events produced after it, including unsaved corrections.
    var projectionTimeline = resumed?.timeline ??
        await _requestTimeline(messages, epoch, generate: false);
    var prefix = _buildCompactionProjection(projectionTimeline);
    final tail = resumed?.tail ?? <Map<String, dynamic>>[];
    final allTurnToolCalls = resumed?.toolCalls ?? <Map<String, dynamic>>[];
    var foldAttempted = false;
    ({int inputTokens, String reason, String system, String messages})? providerRejection;

    Future<AgentRunResult> failRequest(String reason) async {
      if (!_isActive(epoch)) return _cancelledRun();
      _endStreaming();
      if (!groupRoute) await _storeError(reason);
      return _failedRun(reason);
    }

    /// 群主轮不合规/失败时的**响应形态现场**（change `persistent-group-owner` 11.1/11.2）。
    ///
    /// 用户群实测：负载下模型拿工具干活、正文收尾却不调用 `group_route`，只看到
    /// `missing_group_route` 无法归因。这里记：收尾类型（正文/工具/空）、正文前 200 字符、
    /// 本轮已发生的工具调用名单、`group_route` 次数与可归因错误。**脱敏**：不含 system
    /// prompt、不含 API key，只截模型输出与本轮工具名。
    void logRouteResponseShape({
      required String error,
      required String turnText,
      required List<Map<String, dynamic>> turnToolCalls,
      required List<Map<String, dynamic>> allTurnToolCalls,
      required List<Map<String, dynamic>> routeCalls,
    }) {
      final preview = turnText.replaceAll(RegExp(r'\s+'), ' ').trim();
      final clipped =
          preview.length <= 200 ? preview : '${preview.substring(0, 200)}…';
      final toolNames = <String>[
        for (final call in [...allTurnToolCalls, ...turnToolCalls])
          '${call['toolName'] ?? call['name'] ?? '?'}',
      ];
      final ending = turnToolCalls.isNotEmpty
          ? '工具'
          : (preview.isEmpty ? '空' : '正文');
      debugPrint('[AliasAgent] 群主轮响应形态：收尾=$ending；'
          '正文前200=「$clipped」；工具=[${toolNames.join(',')}]；'
          'group_route 调用=${routeCalls.length} 次；错误=$error');
    }
    var turn = resumed?.toolTurn ?? 0;
    final budget = GroupProtocolBudget();
    AgentRunResult? correctOrPause(String reason) {
      if (!_isActive(epoch)) return _cancelledRun();
      if (budget.tryCorrect()) return null;
      _endStreaming();
      return AgentRunResult.protocolExhausted(
        error: reason,
        correctionsUsed: budget.used,
        metering: _meteringSnapshot(),
        resumeProtocolStep: () async {
          // A new turn or cancellation retires this attempt's continuation.
          if (_requestEpoch != epoch || !_isActive(epoch) || _retiring) {
            return _failedRun('原步骤已结束，可重新点名');
          }
          return _runWhenIdle(() async {
            final nextEpoch = ++_requestEpoch;
            _setStreaming(true);
            try {
              await _toolExecutor.imageTool?.beginRound(null);
              return await _callModel(
                display: display,
                messages: messages,
                epoch: nextEpoch,
                reaction: reaction,
                mustRespond: mustRespond,
                groupRoute: groupRoute,
                resumed: (
                  tail: tail,
                  timeline: projectionTimeline,
                  toolCalls: allTurnToolCalls,
                  toolTurn: turn,
                ),
              );
            } catch (error) {
              if (!_isActive(nextEpoch)) return _cancelledRun();
              _endStreaming();
              return _failedRun('恢复群步骤失败：$error');
            }
          });
        },
      );
    }
    while (true) {
      if (!_isActive(epoch)) return _cancelledRun();
      final firstPart = display?.length ?? 0;
      var turnText = '';
      final turnToolCalls = <Map<String, dynamic>>[];
      // 终态控制工具（被拦截，不进工具执行器、不写 tool 行）：
      // 普通成员轮是 `group_react`，群主合并轮是 `group_route`。
      final submissionCalls = <Map<String, dynamic>>[];
      final turnThinkingBlocks = <Map<String, dynamic>>[];
      int? doneCode;
      String? doneError;
      String? doneStopReason;
      var receivedStreamContent = false;
      var lastInputTokens = 0;
      var lastOutputTokens = 0;

      final thinkingMode = roundThinking.mode;
      final thinkingEffort = roundThinking.effort;
      // 系统提示词：模板提示 + 每轮动态段（`guard.inject()`）+ 工作区段 + 技能段 + 日期
      // （工作区段见 change `custom-workspace` D5：插在 guard 之后、技能段之前，只追加）。
      // 技能段紧随 `guard.inject()` 之后（change `add-skill-mechanism` design D4），
      // **不受模板工具清单影响**：每个模板都收到它。段内分两种形态（返工 5.1，
      // design D6）：有生效技能 = "Available skills" 标题 + 清单 + 创建简则；没有生效
      // 技能 = **只有创建简则**（不再整段消失，也不留空悬的标题/清单行）。技能段的
      // token 由下面这整段估算覆盖，因此自动计入 `fixedOverheadTokens`。
      final skillSection = SkillCatalogService.instance.promptSection;
      // 群成员名单**每轮现读**（change `group-member-identity`）：不缓存，成员增减
      // 下一轮系统提示词就更新；已移除成员不进名单（历史归属仍保留）。
      final rosterSection = await _groupRosterSection();
      final systemPromptBuffer = StringBuffer()
        ..write(await groupSystemPrompt?.call() ?? config.systemPrompt);
      if (rosterSection != null) {
        systemPromptBuffer
          ..write('\n\n')
          ..write(rosterSection);
      }
      systemPromptBuffer
        ..write('\n')
        ..write(guard.inject())
        // change `custom-workspace` D5：工作区段插在 `guard.inject()` 之后、技能段之前。
        // 只追加，不替换 `config.systemPrompt`（模板提示词 / 组角色说明 / 反应提示都在）。
        ..write('\n')
        ..write(workspaceSection);
      if (skillSection.isNotEmpty) {
        // 现在的 `promptSection` 恒非空（空集合也返回简则），这里保留判断是防御性写法：
        // 段真为空时仍不留空行。
        systemPromptBuffer
          ..write('\n')
          ..write(skillSection);
      }
      systemPromptBuffer
        ..write('\nCurrent date: ')
        ..write(DateTime.now().toIso8601String().substring(0, 10))
        ..write('. For precise time-sensitive queries, use the get_current_time tool.');
      // 反应轮的纪律**追加在系统提示词末尾**（change `group-reactive-mode` D6）：
      // - 必应轮（开启态 speaker / 两态 @mention）⇒ `kGroupMustRespondPrompt`；
      // - 自愿反应轮（开启态）⇒ `kGroupReactionPrompt`（强烈授权沉默）。
      // 两段都**不是**替换 `kGroupMemberRolePrompt`（那一段在实例创建时已叠进
      // `config.systemPrompt`），所以反应轮同时看得到角色说明与当轮纪律。
      // 普通轮（单会话 / 关闭态纯 speaker）不追加任何一段，行为逐字不变。
      if (reaction) {
        systemPromptBuffer
          ..write('\n\n')
          ..write(mustRespond ? kGroupMustRespondPrompt : kGroupReactionPrompt);
      }
      // 群主合并轮的纪律段（判断与发言同体 + 安排下一波）：追加在反应段之后。
      if (groupRoute) {
        systemPromptBuffer
          ..write('\n\n')
          ..write(kGroupRouteInstruction);
      }
      final systemPrompt = systemPromptBuffer.toString();

      // Keep the last legal candidate intact while comparing recovery options.
      // Each estimate describes the exact guarded blocks the gateway would receive.
      ({
        RequestBudget budget,
        List<Map<String, dynamic>> messages,
        List<Map<String, dynamic>> tail,
        List<Map<String, dynamic>> prefix,
        List<ProjectionPiece> timeline,
      }) assemble(List<ProjectionPiece> timeline, List<Map<String, dynamic>> head,
          List<Map<String, dynamic>> liveTail) {
        final guarded = _guardPoisonedAssistantTail(
          apiMessages: [...head, ...liveTail],
          sourceMessages: messages,
          thinkingEnabled: thinkingMode != 'disabled',
        );
        final request = RequestBudget.estimate(
          contextWindow: maxContextTokens,
          thinkingMode: thinkingMode,
          systemPrompt: systemPrompt,
          toolsJson: toolsJson,
          messages: guarded,
          measuredSummaryAdjustment: timeline.fold<int>(0, (total, piece) {
            final summary = piece.summary;
            if (summary == null) return total;
            return total + summary.requestTokenAdjustment;
          }),
        );
        return (budget: request, messages: guarded, tail: liveTail,
            prefix: head, timeline: timeline);
      }

      final initial = assemble(projectionTimeline, prefix, tail);
      var candidate = initial;
      final rejection = providerRejection;
      bool needsRecovery(RequestBudget request) => !request.fits ||
          (rejection != null && request.inputTokens >= rejection.inputTokens);
      final fixedOverheadTokens = initial.budget.systemTokens + initial.budget.toolTokens;
      if (fixedOverheadTokens + initial.budget.reservedOutputTokens <= maxContextTokens) {
        if (!foldAttempted && (needsRecovery(initial.budget) || CompactionEngine.exceedsWaitBound(
            projectedTokens: initial.budget.inputTokens, maxContextTokens: maxContextTokens,
            waitPercent: config.compactionWaitThresholdPercent))) {
          foldAttempted = true;
          final folded = await _requestTimeline(messages, epoch, generate: true);
          projectionTimeline = folded;
          prefix = _buildCompactionProjection(folded);
          candidate = assemble(folded, prefix, tail);
        }
        if (needsRecovery(candidate.budget) && tail.isNotEmpty) {
          final preview = assemble(candidate.timeline, candidate.prefix, _elideLiveToolResults(tail));
          if (preview.budget.inputTokens < candidate.budget.inputTokens) candidate = preview;
        }
        while (needsRecovery(candidate.budget)) {
          final oldest = candidate.timeline.indexWhere((piece) =>
              piece.summary != null && piece.segment.level == 2);
          if (oldest < 0) break;
          final kept = List.of(candidate.timeline)..removeAt(oldest);
          candidate = assemble(kept, _buildCompactionProjection(kept), candidate.tail);
        }
        if (needsRecovery(candidate.budget) && !needsRecovery(initial.budget)) {
          candidate = initial;
          projectionTimeline = initial.timeline;
          prefix = initial.prefix;
        }
      }
      final request = candidate.budget;
      final guardedMessages = candidate.messages;
      if (!_isActive(epoch)) return _cancelledRun();
      debugPrint('[AliasAgent] request budget model=${config.model} '
          'toolTurn=$turn ${request.diagnostic}');
      if (needsRecovery(request)) {
        return failRequest(rejection?.reason ?? '上下文容量不足：'
            '输入 ${request.inputTokens}（系统与工具定义 $fixedOverheadTokens），'
            '输出预留 ${request.reservedOutputTokens}，窗口 $maxContextTokens，'
            '超出 ${request.excessTokens} token。');
      }
      final messagesJson = jsonEncode(guardedMessages);
      if (rejection != null && rejection.system == systemPrompt &&
          rejection.messages == messagesJson) {
        return failRequest(rejection.reason);
      }
      final breakdown = ContextBreakdown.fromTimeline(
        timeline: candidate.timeline,
        windowTokens: maxContextTokens,
        fixedOverheadTokens: fixedOverheadTokens,
        trailingRawMessages: candidate.tail,
      );
      final snapshot = ContextSnapshot(
        sessionId: sessionId,
        systemPrompt: systemPrompt,
        messages: (jsonDecode(messagesJson) as List<dynamic>)
            .cast<Map<String, dynamic>>(),
        toolsJson: toolsJson,
        model: config.model,
        thinkingMode: thinkingMode,
        thinkingEffort: thinkingEffort,
        capturedAt: DateTime.now(),
        windowTokens: maxContextTokens,
        agentType: agentTypeName,
        breakdown: breakdown,
      );
      _contextSnapshot = snapshot;
      callbacks.onSnapshot?.call(snapshot);

      metering.requests++;
      callbacks.onMeteringChanged?.call();

      // 模型流停滞归因（change `core-health-watchdog` D6 / 任务 4.1）：给这次在途请求
      // 登记 last-byte 计时。**只归因、不中止**（中止语义另案）；每个回调都算「有数据」。
      final stallTicket = ModelStallWatch.instance.begin(
        provider: config.providerName,
        model: config.model,
        purpose: reaction ? kModelStallPurposeReaction : kModelStallPurposeMain,
      );
      try {
        final sendModel = _hostGateway?.sendMessage ?? sidecar.sendMessage;
        await sendModel(
          handle: handle,
          apiKey: _provider.apiKey,
          baseUrl: baseUrl,
          model: config.model,
          systemPrompt: systemPrompt,
          messagesJson: messagesJson,
          toolsJson: toolsJson,
          thinkingMode: thinkingMode,
          thinkingEffort: thinkingEffort,
          onChunk: (text) {
            receivedStreamContent = true;
            stallTicket.noteBytes(text.length);
            turnText += text;
            if (_isActive(epoch)) {
              callbacks.emitChunk(text, display?.appendText('request:$turn', text));
            }
          },
          onToolCall: (json) {
            receivedStreamContent = true;
            stallTicket.noteBytes(json.length);
            try {
              final tc = jsonDecode(json) as Map<String, dynamic>;
              final name = tc['name'];
              if (name is! String || name.trim().isEmpty) {
                throw const FormatException('tool call has no name');
              }
              if (tc['id'] != null && tc['id'] is! String) {
                throw const FormatException('tool call id must be a string');
              }
              if (tc['input'] != null && tc['input'] is! Map<String, dynamic>) {
                throw const FormatException('tool call input must be an object');
              }
              tc['id'] ??= 'tool_${turn}_${turnToolCalls.length + submissionCalls.length}';
              // Both protocol names are reserved in a group step. A call for
              // the other role must never reach the application tool executor.
              if (reaction && (name == kGroupRouteToolName || name == kGroupReactToolName)) {
                submissionCalls.add(tc);
                return;
              }
              final runId = callbacks.groupActivityRunId?.call();
              if (runId != null) tc['runId'] = runId;
              turnToolCalls.add(tc);
              metering.toolCalls++;
              callbacks.onMeteringChanged?.call();
              if (_isActive(epoch)) {
                final activity = ToolCallActivity(
                  id: tc['id'] as String,
                  toolName: (tc['name'] as String?) ?? 'unknown',
                  input: (tc['input'] as Map<String, dynamic>?) ?? {},
                );
                callbacks.emitTool('tool.call', activity, display?.tool(activity.id));
              }
            } catch (_) {
              debugPrint('[AliasAgent] Invalid model tool call');
            }
          },
          onThinking: (json) {
            receivedStreamContent = true;
            stallTicket.noteBytes(json.length);
            try {
              final th = jsonDecode(json) as Map<String, dynamic>;
              final type = th['type'] as String?;
              final idx = (th['index'] as num?)?.toInt() ?? 0;
              if (type == 'thinking_delta') {
                final delta = (th['delta'] as String?) ?? '';
                if (_isActive(epoch)) {
                  callbacks.emitThinkingDelta(idx, delta,
                      display?.thinking('$turn:$idx', idx, delta, append: true));
                }
              } else if (type == 'thinking') {
                turnThinkingBlocks.add(_thinkingBlockWithoutIndex(th));
                if (_isActive(epoch)) {
                  final text = (th['thinking'] as String?) ?? '';
                  callbacks.emitThinkingBlock(idx, text, th['signature'] as String?,
                      display?.thinking('$turn:$idx', idx, text));
                }
              } else {
                debugPrint('[AliasAgent] onThinking: unknown event type: $type');
              }
            } catch (_) {
              debugPrint('[AliasAgent] Invalid model thinking event');
            }
          },
          onDone: (code, error, stopReason, int? inputTokens, int? outputTokens) {
            stallTicket.end();
            doneCode = code;
            doneError = error;
            doneStopReason = stopReason;
            lastInputTokens = inputTokens ?? 0;
            lastOutputTokens = outputTokens ?? 0;
          },
        );
      } catch (_) {
        if (_hostGateway == null) rethrow;
        if (!_isActive(epoch)) return _cancelledRun();
        return failRequest('模型执行中断');
      } finally {
        // 抛异常 / 提前返回也要摘掉：在途表里不许留一个永远「停滞」的幽灵。
        stallTicket.end();
      }

      // An HTTP success alone does not prove that the stream delivered a
      // response. An empty reaction cannot satisfy the structured group
      // protocol and must not enter its correction loop.
      final hasOutput = turnText.trim().isNotEmpty ||
          turnToolCalls.isNotEmpty ||
          submissionCalls.isNotEmpty;
      final emptyOrdinaryTurn =
          !reaction && !groupRoute && doneStopReason == 'end_turn';
      if (doneCode == 0 && !hasOutput && !emptyOrdinaryTurn) {
        doneError = '模型响应没有可识别的正文或工具调用';
      } else if (doneCode == null) {
        doneError = '模型响应流没有正常结束';
      }

      if (doneCode != 0 || doneError != null) {
        if (!_isActive(epoch) || doneError == 'cancelled') return _cancelledRun();
        final error = doneError ?? 'Unknown error';
        if (rejection == null && !receivedStreamContent &&
            _isProviderContextOverflow(error)) {
          providerRejection = (inputTokens: request.inputTokens, reason: error,
              system: systemPrompt, messages: messagesJson);
          continue;
        }
        final reason = rejection == null ? error : '${rejection.reason}；缩小请求后：$error';
        return failRequest(reason);
      }
      providerRejection = null;

      if (!_isActive(epoch)) {
        _endStreaming();
        return _cancelledRun();
      }

      // 这一次模型请求结束了（工具轮后面还会再发一次）：让界面把这一轮的流式
      // 文本与"正在思考"收尾，但整轮的流式标记保持不变（与旧路径同一时序）。
      callbacks.onTurnCompleted?.call();

      final thinkingJsonStr = turnThinkingBlocks.isNotEmpty
          ? jsonEncode(turnThinkingBlocks)
          : null;

      metering.inputTokens += lastInputTokens;
      metering.outputTokens += lastOutputTokens;
      callbacks.onMeteringChanged?.call();

      // **群主合并轮终态**（12 交卷普通工具化）：结论只来自 `group_route` 参数。
      // 非法调用 ⇒ 该次调用收 `is_error` tool_result（极简一行），不追加纠正提示词、
      // 同一个响应批次与纯文本漏交卷共享逻辑步骤的纠正预算。
      //
      // **先干活再交卷**（11.7）：模型可以先调用普通工具（read_file 等），此时本轮
      // 还没有 group_route —— 这是工具轮，不是 missing；必须先执行工具、把 tool_result
      // 回投，下一轮再要求它用 group_route 收尾。
      String? submissionError;
      final rejectedBlocks = <Map<String, dynamic>>[];
      final rejectedResults = <Map<String, dynamic>>[];
      if (submissionCalls.isNotEmpty) {
        final expected = groupRoute ? kGroupRouteToolName : kGroupReactToolName;
        final wrongTool = submissionCalls.any((tc) => tc['name'] != expected);
        final roleError = '本轮必须使用 $expected 交卷';
        late final String reminder;
        if (groupRoute) {
          final roster = await _groupRosterNames();
          if (!_isActive(epoch)) return _cancelledRun();
          final parsed = wrongTool ? GroupRouteParse.invalid(roleError)
              : parseGroupRouteCalls(submissionCalls, roster, owns: _ownsGeneratedImage);
          if (parsed.isOk) {
            return _finishOwnerRound(decision: parsed, epoch: epoch,
                inputTokens: lastInputTokens, outputTokens: lastOutputTokens);
          }
          submissionError = parsed.error!;
          reminder = groupRouteErrorResult(submissionError, roster);
          logRouteResponseShape(error: submissionError, turnText: turnText,
              turnToolCalls: turnToolCalls, allTurnToolCalls: allTurnToolCalls,
              routeCalls: submissionCalls);
        } else {
          final decision = wrongTool ? GroupReactDecision.failure(roleError)
              : parseGroupReactDecision(submissionCalls, owns: _ownsGeneratedImage);
          if (!decision.isFailed) {
            return _finishStructuredReaction(reactCalls: submissionCalls, epoch: epoch,
                inputTokens: lastInputTokens, outputTokens: lastOutputTokens,
                thinkingJsonStr: thinkingJsonStr, allTurnToolCalls: allTurnToolCalls);
          }
          submissionError = decision.error ?? kInvalidGroupReactError;
          reminder = groupReactErrorResult(submissionError);
        }
        for (final call in submissionCalls) {
          final id = call['id'] as String;
          final name = call['name'] as String;
          final input = (call['input'] as Map<String, dynamic>?) ?? {};
          rejectedBlocks.add({'type': call['type'] ?? 'tool_use', 'id': id,
              'name': name, 'input': input});
          rejectedResults.add({'type': 'tool_result', 'tool_use_id': id,
              'is_error': true, 'content': reminder});
          if (callbacks.groupActivityRunId != null) {
            callbacks.emitTool('tool.result', ToolCallActivity(id: id,
                toolName: name, input: input, status: ToolCallStatus.error,
                result: reminder), null);
          }
        }
        if (turnToolCalls.isEmpty) {
          tail.add({'role': 'assistant', 'content': rejectedBlocks});
          tail.add({'role': 'user', 'content': rejectedResults});
          final paused = correctOrPause(submissionError);
          if (paused != null) return paused;
          continue;
        }
        // Complete ordinary tools in this response once and return all results
        // in the same batch before charging the single protocol correction.
      }

      // 没有工具调用 ⇒ 反应/合并轮追加不落库的交卷提醒；
      // 普通轮才落最终回复。
      if (turnToolCalls.isEmpty) {
        if (reaction) {
          tail.add({
            'role': 'user',
            'content': groupRoute ? kGroupRouteReminder : kGroupReactReminder,
          });
          final paused = correctOrPause(
              groupRoute ? 'missing_group_route' : 'missing_group_react');
          if (paused != null) return paused;
          continue;
        }
        // 普通轮（单会话 / 关闭态纯 speaker / 非反应轮）保持既有 `isNotEmpty` 判定
        // **逐字不变**：`[PASS]` 是普通正文，纯空白照旧按旧行为处理。
        final writePublic = turnText.isNotEmpty;
        Message? publicMessage;
        if (writePublic) {
          final toolCallsJson = allTurnToolCalls.isNotEmpty
              ? jsonEncode(allTurnToolCalls)
              : null;
          // 组成员的**最终公开行只存正文**（design D1）：tool_calls 与 thinking_json
          // 都是 NULL、无附件 —— 私有证据只落 private 行，隐私不靠"映射时记得过滤"。
          // 单会话保持变更前的行为（该会话不存在跨成员投影）。
          final isGroupMember = member != null;
          final parts = display?.partsSince(firstPart) ?? const <Map<String, dynamic>>[];
          final hasLinks = turnText.contains('](') || parts.any((part) =>
              part['kind'] == 'text' && part['text'].toString().contains(']('));
          final delivery = _canShareLocalImages && hasLinks
              ? await prepareImageMessage(turnText, sessionId, member?.memberId, parts,
                  workspace: workspaceWriteLockKey)
              : (text: turnText, ids: const <String>[], parts: parts);
          final assistantMsg = await messageRepo.insert(
            sessionId: sessionId,
            role: 'assistant',
            content: delivery.text,
            attachmentIds: delivery.ids,
            displayPartsJson: display == null ? null : jsonEncode(delivery.parts),
            toolCallsJson: isGroupMember ? null : toolCallsJson,
            thinkingJson: isGroupMember ? null : thinkingJsonStr,
            tokenCount: lastInputTokens,
            outputTokenCount: lastOutputTokens,
            author: member?.memberId,
            visibility: Message.visibilityPublic,
          );
          await sessionRepo.touch(sessionId);
          if (isGroupMember) {
            await assembleMemberView();
          } else {
            _history.add(assistantMsg);
          }
          callbacks.onAssistantMessage?.call(assistantMsg, true);
          publicMessage = assistantMsg;
        }
        if (!_isActive(epoch)) return _cancelledRun();
        _endStreaming();
        _maybeScheduleBackgroundFold();
        return AgentRunResult.completed(
          finalText: turnText,
          metering: _meteringSnapshot(),
          publicMessage: publicMessage,
        );
      }

      // 有工具调用 ⇒ 先把中间 assistant 消息落库（工具调用记录在工具执行后补写）。
      if (!_isActive(epoch)) return _cancelledRun();
      allTurnToolCalls.addAll(turnToolCalls);
      final turnJson = jsonEncode(turnToolCalls);
      // 工具轮的中间行对组成员是**私有证据**（author = 成员 id、
      // visibility = private-to-author）：thinking 与工具调用只存在这里。
      final intermediateMsg = await messageRepo.insert(
        sessionId: sessionId,
        role: 'assistant',
        content: turnText,
        displayPartsJson: display == null ? null : jsonEncode(display.partsSince(firstPart)),
        toolCallsJson: turnJson,
        thinkingJson: thinkingJsonStr,
        tokenCount: lastInputTokens,
        outputTokenCount: lastOutputTokens,
        author: member?.memberId,
        visibility: member == null
            ? Message.visibilityPublic
            : Message.visibilityPrivateToAuthor,
      );
      await sessionRepo.touch(sessionId);
      if (member != null) {
        await assembleMemberView();
      } else {
        _history.add(intermediateMsg);
      }
      callbacks.onAssistantMessage?.call(intermediateMsg, false);

      final assistantBlocks = <Map<String, dynamic>>[];
      assistantBlocks.addAll(turnThinkingBlocks);
      if (turnText.isNotEmpty) {
        assistantBlocks.add({'type': 'text', 'text': turnText});
      }
      for (final tc in turnToolCalls) {
        assistantBlocks.add({
          'type': tc['type'] ?? 'tool_use',
          'id': tc['id'] ?? '',
          'name': tc['name'] ?? '',
          'input': tc['input'] ?? <String, dynamic>{},
        });
      }
      assistantBlocks.addAll(rejectedBlocks);
      tail.add({'role': 'assistant', 'content': assistantBlocks});

      final toolResults = <Map<String, dynamic>>[];
      // 执行分组（design D1/D6）：连续的只读调用合并成一个并发段，写类 / 有状态 /
      // 未知名字各自单独成段；配置项 `tool.parallel_max` 决定单个并发段一次最多
      // 同时启动几个成员（0 = 不设上限）。
      final hostGateway = _hostGateway;
      final localGroups = hostGateway == null
          ? planToolGroups(
              [for (final tc in turnToolCalls) (tc['name'] as String?) ?? ''],
              maxParallel: toolParallelMax,
            ).iterator
          : null;
      const hostToolFailure = '工具执行连接中断';
      var toolsCancelled = false;
      var toolDispatchFailed = false;
      while (true) {
        if (!_isActive(epoch)) {
          toolsCancelled = true;
          break;
        }
        final ToolGroupPlan? group;
        try {
          group = hostGateway != null
              ? await hostGateway.nextToolGroup(turnToolCalls)
              : localGroups!.moveNext() ? localGroups.current : null;
        } catch (_) {
          toolDispatchFailed = _isActive(epoch);
          toolsCancelled = !toolDispatchFailed;
          break;
        }
        if (!_isActive(epoch)) {
          toolsCancelled = true;
          break;
        }
        if (group == null) break;
        if (!group.concurrent) {
          // 逐个段（段长恒为 1）：完全走原来的执行路径，时序与并行化之前一致。
          final tc = turnToolCalls[group.start];
          final result = await _executeTool(tc);
          if (!_isActive(epoch)) {
            if ((tc['name'] == 'write_file' || tc['name'] == 'edit_file') &&
                result['cancelled'] != true) {
              _deliverToolResult(tc, result, toolResults, turnToolCalls, display);
            }
            toolsCancelled = true;
            break;
          }
          _deliverToolResult(tc, result, toolResults, turnToolCalls, display);
        } else {
          final members = turnToolCalls.sublist(group.start, group.end);
          // 并发启动、按段内原始顺序收集：`Future.wait` 的结果顺序就是启动顺序，
          // 与谁先执行完无关（design D3）。
          final results = await Future.wait([
            for (final tc in members) _executeToolConcurrently(tc),
          ]);
          if (!_isActive(epoch)) {
            // 已启动的成员都已自然结束（Future.wait 收齐）：结果全部丢弃。
            toolsCancelled = true;
            break;
          }
          for (var i = 0; i < members.length; i++) {
            _deliverToolResult(members[i], results[i], toolResults, turnToolCalls, display);
          }
        }
        if (hostGateway != null) {
          if (!_isActive(epoch)) {
            toolsCancelled = true;
            break;
          }
          try {
            hostGateway.confirmToolGroup(group, turnToolCalls);
          } catch (_) {
            toolDispatchFailed = true;
            break;
          }
        }
      }
      if (toolsCancelled) {
        // 取消：本轮不追加 tool_result（不会进入模型请求）。**所有**还没有结果的
        // 调用（跑完被丢弃的、以及后面还没轮到就取消的）都要在卡片与 toolCallsJson
        // 里留下同一条取消说明 —— 否则历史重放会把它读成"工具返回了空"（D4）。
        for (final tc in turnToolCalls) {
          if (tc['result'] == null) _markToolCancelled(tc, display);
        }
      }

      // 工具轮写库：整轮写库归属本实例，不读界面当前会话 id。
      // 取消路径同样要写：卡片与 toolCallsJson 的取消说明必须落库（D4）。
      if (toolDispatchFailed) {
        for (final tc in turnToolCalls) {
          if (tc['result'] != null) continue;
          _deliverToolResult(
            tc, const {'ok': false, 'error': hostToolFailure},
            toolResults, turnToolCalls, display,
          );
        }
      }
      final enrichedJson = jsonEncode(turnToolCalls);
      await messageRepo.updateToolCalls(intermediateMsg.id, enrichedJson);
      _replaceHistoryMessage(intermediateMsg.id, enrichedJson);
      // 取消的那一轮到此为止：不把 tool_result 交给模型，也不发下一轮请求。
      if (toolsCancelled || !_isActive(epoch)) return _cancelledRun();
      if (toolDispatchFailed) return failRequest(hostToolFailure);
      if (hostGateway != null) {
        try {
          await hostGateway.toolsPersisted(budgetRemaining: turn < 50);
        } catch (_) {
          if (!_isActive(epoch)) return _cancelledRun();
          return failRequest(hostToolFailure);
        }
      }

      toolResults.addAll(rejectedResults);
      tail.add({'role': 'user', 'content': toolResults});

      turnText = '';
      turnToolCalls.clear();
      turnThinkingBlocks.clear();
      if (turn >= 50) {
        debugPrint('[AliasAgent] Max tool turns (50) exceeded — aborting');
        if (_isActive(epoch)) {
          _endStreaming();
          _maybeScheduleBackgroundFold();
        }
        await sessionRepo.touch(sessionId);
        // 上限已到却没有最终结论：这是失败，不是"完成但文本为空"。
        return _failedRun('超过最大工具轮次（50），本轮没有最终结论');
      }
      turn++;
      if (submissionError != null) {
        final paused = correctOrPause(submissionError);
        if (paused != null) return paused;
      }
    }
  }

  void _replaceHistoryMessage(String id, String toolCallsJson) {
    final index = _history.indexWhere((m) => m.id == id);
    if (index < 0) return;
    _history[index] = _history[index].copyWith(toolCallsJson: toolCallsJson);
  }

  /// Strip the internal `index` key from a thinking block before persisting
  /// or replaying it to the API.
  static Map<String, dynamic> _thinkingBlockWithoutIndex(
      Map<String, dynamic> th) {
    if (!th.containsKey('index')) return th;
    final cleaned = Map<String, dynamic>.from(th)..remove('index');
    return cleaned;
  }

  // ---------------------------------------------------------------------------
  // 压缩状态
  // ---------------------------------------------------------------------------

  void _setCompactionStatus(CompactionStatus status, {Object? owner}) {
    if (_disposed) return;
    if (owner != null) _compactionOwner = owner;
    _compactionStatus = status;
    callbacks.onCompactionStatusChanged?.call();
  }

  void _clearCompactionStatus({Object? owner}) {
    if (_disposed) return;
    if (owner != null &&
        _compactionOwner != null &&
        !identical(_compactionOwner, owner)) {
      return;
    }
    _compactionOwner = null;
    _compactionStatus = CompactionStatus.idle;
    callbacks.onCompactionStatusChanged?.call();
  }

  // ---------------------------------------------------------------------------
  // 后台空闲压缩
  // ---------------------------------------------------------------------------

  void _maybeScheduleBackgroundFold() {
    if (!backgroundFoldEnabled) return;
    if (_retiring || _disposed) return;
    if (_streaming || _foldInFlight) return;
    if (config.maxContextTokens <= 0) return;
    _foldIdleTimer?.cancel();
    _foldIdleTimer = Timer(const Duration(seconds: 2), () {
      _foldIdleTimer = null;
      if (!_disposed && !_retiring && !_streaming && !_foldInFlight) {
        _registerRound(_runBackgroundFold());
      }
    });
  }

  Future<void> _runBackgroundFold() async {
    if (_foldInFlight || _disposed || _retiring) return;
    _foldInFlight = true;
    final myGen = _foldGen;
    try {
      final messages = member == null
          ? await messageRepo.queryBySession(sessionId)
          : await _memberViewForRound();
      if (messages.isEmpty) return;
      final loaded = await _loadClosedSegments(messages);
      final topClosedMax =
          loaded.coveredThrough < 0 ? 0 : loaded.coveredThrough;
      final seamChooser = await _prepareSeamChooser(
          messages, loaded.projected,
          coverageFloorSeq: loaded.coveredThrough,
          isAborted: () => _foldGen != myGen,
          background: true);
      final plan = CompactionEngine.buildTree(
        history: messages,
        maxContextTokens: config.maxContextTokens,
        closed: loaded.projected,
        coverageFloorSeq: loaded.coveredThrough,
        rebuildSeqs: loaded.rebuildSeqs,
        seamChooser: seamChooser,
        thresholdPercent: config.compactionThresholdPercent,
      );
      if (!plan.shouldCompact) {
        debugPrint('[AliasAgent] background fold: nothing to fold — the '
            'accumulated content has not passed the threshold yet '
            '(top closed seq=$topClosedMax) -> no-op');
        return;
      }
      final resolved = await _resolveSummaries(
        plan,
        history: messages,
        isAborted: () => _foldGen != myGen,
        background: true,
      );
      debugPrint('[AliasAgent] background fold: folded '
          '${resolved.summaries.length} summary segment(s) for session $sessionId, '
          'top closed seq=$topClosedMax');
    } catch (e) {
      debugPrint('[AliasAgent] background fold aborted for session $sessionId: $e');
    } finally {
      _foldInFlight = false;
    }
  }

  Future<({List<ClosedSummary> projected, int coveredThrough,
      Set<int> rebuildSeqs})>
      _loadClosedSegments(List<Message> history) async {
    const empty = (projected: <ClosedSummary>[], coveredThrough: -1,
        rebuildSeqs: <int>{});
    if (!summaryStoreOpen) return empty;
    try {
      final nodes = await summaryNodeRepo.queryBySession(sessionId,
          memberId: _memberScope);
      final candidates = nodes
          .where((n) =>
              n.level >= 1 && n.summaryJson != null && n.coveredMinSeq > 0)
          .toList();
      if (candidates.isEmpty) {
        return empty;
      }
      final coveredThrough =
          candidates.map((n) => n.coveredMaxSeq).reduce((a, b) => a > b ? a : b);
      final t = CompactionEngine.thresholdTokens(
          config.maxContextTokens, config.compactionThresholdPercent);
      final distances = CompactionEngine.distancesFromNewest(history);
      final sorted = List.of(candidates)
        ..sort((a, b) {
          final c = a.coveredMinSeq - b.coveredMinSeq;
          if (c != 0) return c;
          final d = b.coveredMaxSeq - a.coveredMaxSeq;
          if (d != 0) return d;
          return b.level - a.level;
        });
      final stale = await summaryNodeRepo.unverifiedBySession(sessionId, memberId: _memberScope);
      final rebuildSeqs = <int>{};
      final projectedSeqs = <int>{};
      int coveredByLevel2Through = -1;
      final picked = <ClosedSummary>[];
      var lastMax = 0;
      for (final n in sorted) {
        if (n.coveredMinSeq <= lastMax) continue;
        final span = CompactionEngine.spanIndices(
            history, n.coveredMinSeq, n.coveredMaxSeq);
        final farEnough = span != null &&
            CompactionEngine.substitutesSpan(
              distanceAtOldest: distances[span.oldest],
              distanceAtNewest: distances[span.newest],
              level: n.level,
              t: t,
            );
        if (span == null) continue;
        if (n.level == 2) coveredByLevel2Through = n.coveredMaxSeq;
        if (!farEnough && n.level >= 2) continue;
        for (var i = span.oldest; i <= span.newest; i++) {
          if (history[i].seq case final int seq) projectedSeqs.add(seq);
        }
        picked.add(ClosedSummary(
          level: n.level,
          coveredMinSeq: n.coveredMinSeq,
          coveredMaxSeq: n.coveredMaxSeq,
          tokenCost: n.tokenCost ?? 0,
          coveredByLevel2: n.coveredMaxSeq <= coveredByLevel2Through,
        ));
        lastMax = n.coveredMaxSeq;
      }
      // Only stale spans inside the previously closed prefix need separate
      // repair. The normal tail planner already visits everything after it.
      for (final node in stale) {
        if (node.coveredMinSeq > coveredThrough) continue;
        final span = CompactionEngine.spanIndices(history,
            node.coveredMinSeq, node.coveredMaxSeq);
        if (span == null) continue;
        for (var i = span.oldest; i <= span.newest; i++) {
          if (history[i].seq case final int seq when !projectedSeqs.contains(seq)) {
            rebuildSeqs.add(seq);
          }
        }
      }
      return (projected: picked, coveredThrough: coveredThrough,
          rebuildSeqs: rebuildSeqs);
    } catch (e) {
      debugPrint('[AliasAgent] closed segments load failed: $e');
      return empty;
    }
  }

  Future<L1SeamChooser?> _prepareSeamChooser(
      List<Message> history, List<ClosedSummary> closed,
      {int? coverageFloorSeq,
      bool Function()? isAborted,
      bool background = false}) async {
    if (seamSelector == null) return null;
    final seamInputs = CompactionEngine.resolveFoldSeamInputs(
        history: history,
        maxContextTokens: config.maxContextTokens,
        closed: closed,
        coverageFloorSeq: coverageFloorSeq,
        thresholdPercent: config.compactionThresholdPercent);
    if (seamInputs == null) return null;
    final seamSel = seamSelector!;
    if (isAborted?.call() ?? false) {
      throw const _BackgroundFoldCancelled(
          'background fold aborted before seam selection');
    }
    final seamOwner = Object();
    final coldSeam =
        seamSel.memoizedSeams(far: seamInputs.far, k: seamInputs.k) == null;
    if (coldSeam) {
      _setCompactionStatus(CompactionStatus.seam(background: background),
          owner: seamOwner);
    }
    try {
      await seamSel.ensureWithinWindow(
          contextWindow: config.maxContextTokens,
          far: seamInputs.far, k: seamInputs.k, config: template,
          sessionId: handle);
      return (far, k) => seamSel.memoizedSeams(far: far, k: k) ?? const [];
    } catch (e) {
      debugPrint('[AliasAgent] seam selection failed, using arithmetic skeleton: $e');
      return null;
    } finally {
      if (coldSeam) _clearCompactionStatus(owner: seamOwner);
    }
  }

  _FoldEntry _rawFoldEntry(List<Message> messages) => (
        seg: CompactionSegment(messages: messages, summary: true, verbatimAtLevel: true),
        text: '',
        tokens: CompactionEngine.rawTokens(messages),
        nodeId: null,
        perspective: null,
        structuredCost: false,
      );

  _FoldEntry _storedFoldEntry(CompactionSegment segment, SummaryNode node) {
    final json = node.summaryJson!;
    final body = _storedSummaryBody(json);
    final text = body.text;
    final memberId = _memberScope;
    final perspective = memberId == null || memberId != node.memberId
        ? null : SummaryPerspective.restore(text, memberId, body.metadata);
    return (seg: segment, text: text, nodeId: node.id, perspective: perspective,
        structuredCost: memberId != null && (body.metadata != null || node.summaryPromptVersion == 2),
        tokens: restoredSummaryTokenCost(summaryJson: json, text: text,
            storedTokens: node.tokenCost, level: node.level));
  }

  Future<_FoldEntry> _publishSummary(CompactionSegment segment, String text, int tokens,
      bool Function()? isAborted, List<int> dependencyIds, {SummaryPerspective? perspective}) async {
    if (isAborted?.call() ?? false) {
      throw const _BackgroundFoldCancelled('fold preempted before publication');
    }
    if (!summaryStoreOpen || segment.messages.any((m) => m.seq == null)) {
      return (seg: segment, text: text, tokens: tokens, nodeId: null,
          perspective: perspective, structuredCost: perspective != null);
    }
    final node = await summaryNodeRepo.publish(
      sessionId: sessionId, memberId: _memberScope, level: segment.level,
      sources: segment.messages, tokenCost: tokens, model: config.model,
      dependencyIds: dependencyIds,
      summaryPromptVersion: perspective == null ? 1 : 2,
      isCurrent: () => !(isAborted?.call() ?? false),
      summaryJson: jsonEncode({
        'role': 'user',
        kSummaryTokenCostIncludesLocalNote: true,
        if (perspective != null) 'perspective': perspective.toJson(),
        'content': [
          {'type': 'text', 'text': text},
        ],
      }),
    );
    return _storedFoldEntry(segment, node);
  }

  Future<({List<ProjectionPiece> timeline, List<SummaryResult> summaries})>
      _resolveSummaries(CompactionPlan plan,
          {required List<Message> history,
          bool Function()? isAborted,
          bool background = false,
          bool generate = true}) async {
    final statusOwner = Object();
    try {
      return await _resolveSummariesInner(plan,
          history: history,
          isAborted: isAborted,
          background: background,
          generate: generate,
          statusOwner: statusOwner);
    } finally {
      _clearCompactionStatus(owner: statusOwner);
    }
  }

  Future<({List<ProjectionPiece> timeline, List<SummaryResult> summaries})>
      _resolveSummariesInner(CompactionPlan plan,
          {required List<Message> history,
          bool Function()? isAborted,
          bool background = false,
          bool generate = true,
          Object? statusOwner}) async {
    final dbOpen = summaryStoreOpen;
    final memberId = _memberScope;
    final names = generate && memberId != null ? await displayNamesResolver?.call() : null;
    final snapshotName = names?[memberId] ?? member?.displayName;
    final entries = <_FoldEntry>[];
    final summarySegTotal = plan.segments
        .where((s) => s.summary && s.messages.isNotEmpty && !s.isClosed)
        .length;
    var summarySegNo = 0;
    final referenceCandidates = generate ? await _loadReferenceCandidates(dbOpen) : const <SummaryReference>[];
    for (final seg in plan.segments) {
      if (isAborted?.call() ?? false) {
        throw const _BackgroundFoldCancelled('fold preempted between segments');
      }
      if (!seg.summary || seg.messages.isEmpty) continue;
      final lo = seg.messages.first.seq;
      final hi = seg.messages.last.seq;
      final raw = _rawFoldEntry(seg.messages);
      try {
        SummaryNode? node;
        if (dbOpen && lo != null && hi != null) {
          node = await summaryNodeRepo.findCovering(
              sessionId, lo, hi, level: seg.level, memberId: _memberScope);
        }
        if (node != null && node.summaryJson != null) {
          final cached = _storedFoldEntry(seg, node);
          if (cached.text.isNotEmpty) {
            entries.add(cached);
            continue;
          }
        }
        // A planned cache hit can go stale while the foreground is preparing
        // its request. Preserve this segment until the next fold can rebuild it.
        if (!generate || seg.isClosed) {
          entries.add(raw);
          continue;
        }
        _setCompactionStatus(CompactionStatus.level1(
            segment: ++summarySegNo, total: summarySegTotal, background: background),
            owner: statusOwner);
        final references = await _referencesForBatch(referenceCandidates, lo ?? 0);
        final summary = await summaryProvider.summarizeWithinWindow(
            contextWindow: config.maxContextTokens,
            isAborted: isAborted,
            folded: seg.messages, config: template, sessionId: handle,
            perspectiveMemberId: memberId, perspectiveName: snapshotName,
            systemPromptSuffix: member == null ? null : kGroupSummaryPromptSuffix,
            reference: references);
        if (CompactionEngine.summarySideWins(raw.tokens, summary.tokens)) {
          entries.add(await _publishSummary(seg, summary.text, summary.tokens, isAborted,
              [for (final ref in summary.usedReferences ?? references) ref.nodeId!],
              perspective: summary.perspective));
        } else {
          entries.add(raw);
        }
      } on _BackgroundFoldCancelled {
        rethrow;
      } catch (error) {
        debugPrint('[AliasAgent] L1 seq $lo..$hi: keeping original messages: $error');
        entries.add(raw);
      }
    }

    final T = CompactionEngine.thresholdTokens(
        config.maxContextTokens, config.compactionThresholdPercent);
    final distances = CompactionEngine.distancesFromNewest(history);
    final posOf = {for (var i = 0; i < history.length; i++) history[i]: i};
    final spanCache =
        Map<CompactionSegment, ({int oldest, int newest})?>.identity();
    ({int oldest, int newest})? spanOf(CompactionSegment seg) =>
        spanCache.putIfAbsent(seg, () {
          if (seg.messages.isEmpty) return null;
          final oldest = posOf[seg.messages.first] ?? -1;
          final newest = posOf[seg.messages.last] ?? -1;
          if (oldest < 0 || newest < 0) return null;
          return (oldest: oldest, newest: newest);
        });

    bool sentAsSummary(_FoldEntry e) {
      final span = spanOf(e.seg);
      if (span == null) return false;
      return CompactionEngine.substitutesSpan(
        distanceAtOldest: distances[span.oldest],
        distanceAtNewest: distances[span.newest],
        level: e.seg.level,
        t: T,
      );
    }

    var table = List.of(entries);
    final attempted = <CompactionSegment>{};
    bool eligible(_FoldEntry entry) =>
        entry.seg.rollable && !attempted.contains(entry.seg);
    Future<bool> stillPublished(_FoldEntry entry) async {
      if (entry.nodeId == null) return true;
      final messages = entry.seg.messages;
      final current = await summaryNodeRepo.findCovering(sessionId,
          messages.first.seq!, messages.last.seq!, level: entry.seg.level,
          memberId: _memberScope);
      return current?.id == entry.nodeId;
    }
    var rollUpNo = 0;
    while (generate && table.isNotEmpty) {
      if (isAborted?.call() ?? false) {
        throw const _BackgroundFoldCancelled(
            'background fold aborted during coarsen');
      }
      var candStart = -1;
      var candCount = 0;
      var candGroup = <_FoldEntry>[];
      var i = 0;
      while (i < table.length) {
        if (!eligible(table[i])) {
          i++;
          continue;
        }
        final runStart = i++;
        while (i < table.length && eligible(table[i])) {
          final prev = spanOf(table[i - 1].seg);
          final next = spanOf(table[i].seg);
          if (prev == null || next == null || prev.newest + 1 != next.oldest) break;
          i++;
        }
        final tokens = [for (var k = runStart; k < i; k++) table[k].tokens];
        final count = CompactionEngine.l2GroupCount(tokens, T);
        if (count > 0) {
          candStart = runStart;
          candCount = count;
          candGroup = table.sublist(runStart, runStart + count);
          break;
        }
      }
      if (candStart < 0) break;
      var changed = false;
      for (var k = 0; k < candCount; k++) {
        final child = candGroup[k];
        if (!await stillPublished(child)) {
          table[candStart + k] = _rawFoldEntry(child.seg.messages);
          changed = true;
        }
      }
      if (changed) {
        continue;
      }
      final groupSum = candGroup.fold(0, (m, e) => m + e.tokens);
      rollUpNo++;
      _setCompactionStatus(
          CompactionStatus.level2(segment: rollUpNo, background: background),
          owner: statusOwner);
      final mergedMsgs = candGroup.expand((e) => e.seg.messages).toList();
      final l2seg = CompactionSegment(messages: mergedMsgs, summary: true, level: 2);
      final _FoldEntry l2Entry;
      try {
        // A legacy child's scope proves visibility, not the speaker of a pronoun.
        // Preserve such children verbatim; a later model must not reassign them.
        final canRewrite = memberId == null || candGroup.every((e) => e.perspective != null);
        SummaryResult? result;
        if (canRewrite) {
          result = await summaryProvider.summarizeTextBatches(
              contextWindow: config.maxContextTokens, isAborted: isAborted,
              parts: [for (final child in candGroup)
                if (memberId == null) child.text else jsonEncode({
                  'text': child.text, 'parts': child.perspective!.typedParts,
                })],
              perspectiveMemberId: memberId, perspectiveName: snapshotName,
              config: template, sessionId: handle);
        }
        final dependencies = [for (final child in candGroup) if (child.nodeId case final int id) id];
        if (result != null && CompactionEngine.summarySideWins(groupSum, result.tokens)) {
          l2Entry = await _publishSummary(l2seg, result.text, result.tokens,
              isAborted, dependencies, perspective: result.perspective);
        } else {
          final joined = memberId == null ? null : SummaryPerspective.concatenate(memberId,
              [for (final e in candGroup) (text: e.text, perspective: e.perspective)]);
          l2Entry = await _publishSummary(l2seg,
              joined?.text ?? candGroup.map((e) => e.text).join('\n\n'),
              groupSum + candGroup.length - 1, isAborted, dependencies, perspective: joined);
        }
      } on _BackgroundFoldCancelled {
        rethrow;
      } catch (error) {
        debugPrint('[AliasAgent] L2: keeping verified children: $error');
        attempted.addAll(candGroup.map((e) => e.seg));
        continue;
      }
      if (sentAsSummary(l2Entry)) {
        table = [
          ...table.sublist(0, candStart),
          l2Entry,
          ...table.sublist(candStart + candCount),
        ];
      } else {
        for (final e in candGroup) {
          attempted.add(e.seg);
        }
      }
    }

    final pieces = <({int at, ProjectionPiece piece})>[];
    final finalSummaries = <SummaryResult>[];
    int startPos(List<Message> msgs) =>
        msgs.isEmpty ? -1 : (posOf[msgs.first] ?? -1);

    // Model calls yield between segments. Select the final projection against
    // one fresh set of published IDs, including the children of a rejected L2.
    final liveIds = <int>{};
    if (table.any((entry) => entry.nodeId != null)) {
      final nodes = await summaryNodeRepo.queryBySession(sessionId, memberId: _memberScope);
      liveIds.addAll(nodes.map((node) => node.id));
    }
    for (final entry in table) {
      final e = entry.nodeId != null && !liveIds.contains(entry.nodeId)
          ? _rawFoldEntry(entry.seg.messages)
          : entry;
      if (e.seg.messages.isEmpty) continue;
      final at = startPos(e.seg.messages);
      if (!e.seg.verbatimAtLevel && sentAsSummary(e)) {
        final actionText = e.perspective?.actionText ?? e.text;
        final summary = SummaryResult(text: actionText,
            tokens: e.structuredCost ? ContextEstimator.estimateTokens(actionText) : e.tokens);
        finalSummaries.add(summary);
        pieces.add((
          at: at,
          piece: ProjectionPiece(segment: e.seg, summary: summary),
        ));
      } else {
        pieces.add((
          at: at,
          piece: ProjectionPiece(
              segment:
                  CompactionSegment(messages: e.seg.messages, summary: false)),
        ));
      }
    }
    for (final seg in plan.segments) {
      if (seg.summary || seg.messages.isEmpty) continue;
      pieces.add((at: startPos(seg.messages), piece: ProjectionPiece(segment: seg)));
    }
    pieces.sort((a, b) => a.at - b.at);

    final orderedTimeline = <ProjectionPiece>[];
    for (final p in pieces) {
      final piece = p.piece;
      if (piece.summary == null &&
          orderedTimeline.isNotEmpty &&
          orderedTimeline.last.summary == null) {
        orderedTimeline[orderedTimeline.length - 1] = ProjectionPiece(
            segment: CompactionSegment(
                messages: [
                  ...orderedTimeline.last.segment.messages,
                  ...piece.segment.messages,
                ],
                summary: false));
        continue;
      }
      orderedTimeline.add(piece);
    }

    return (timeline: orderedTimeline, summaries: finalSummaries);
  }

  Future<List<SummaryReference>> _referencesForBatch(
      List<SummaryReference> candidates, int oldest) async {
    // A previous model call may have yielded long enough for an edit or a
    // rebuild. Recheck the selected IDs before placing their text on the wire.
    while (candidates.isNotEmpty) {
      final selected = selectSummaryReferences(persisted: candidates, batchOldestSeq: oldest);
      final stale = <SummaryReference>[];
      for (final ref in selected) {
        final node = await summaryNodeRepo.findCovering(sessionId,
            ref.coveredMinSeq, ref.coveredMaxSeq, level: ref.level, memberId: _memberScope);
        if (node?.id != ref.nodeId) stale.add(ref);
      }
      if (stale.isEmpty) return selected;
      candidates.removeWhere(stale.contains);
    }
    return const [];
  }

  Future<List<SummaryReference>> _loadReferenceCandidates(bool dbOpen) async {
    if (!dbOpen) return const [];
    try {
      // 参考上下文是**第二条泄漏通道**（design D19）：候选只取本人作用域的摘要。
      final nodes = await summaryNodeRepo.queryBySession(sessionId,
          memberId: _memberScope);
      // 双层作用域：查询已按成员过滤，这里再用纯函数过一遍（数据库作用域写错时
      // 仍拦得住 —— 参考块是成员模型的输入，与视图同一隐私边界）。
      return memberScopedReferences(
        [
          for (final n in nodes)
            if (n.summaryJson != null && n.summaryJson!.isNotEmpty)
              (
                memberId: n.memberId,
                reference: SummaryReference(
                  nodeId: n.id,
                  level: n.level,
                  coveredMinSeq: n.coveredMinSeq,
                  coveredMaxSeq: n.coveredMaxSeq,
                  text: _storedSummaryBody(n.summaryJson!).text,
                ),
              ),
        ],
        memberId: _memberScope,
      );
    } catch (e) {
      debugPrint('[AliasAgent] reference candidates unavailable: $e');
      return const [];
    }
  }

  static ({String text, Object? metadata}) _storedSummaryBody(String summaryJson) {
    try {
      final doc = jsonDecode(summaryJson) as Map<String, dynamic>;
      final content = doc['content'] as List<dynamic>;
      for (final block in content) {
        final m = block as Map<String, dynamic>;
        if (m['type'] == 'text') {
          return (text: (m['text'] as String?) ?? '', metadata: doc['perspective']);
        }
      }
    } catch (_) {}
    return (text: '', metadata: null);
  }

  List<Map<String, dynamic>> _buildCompactionProjection(
      List<ProjectionPiece> timeline) {
    final out = <Map<String, dynamic>>[];
    var pendingBlocks = <Map<String, dynamic>>[];
    for (final piece in timeline) {
      final summary = piece.summary;
      if (summary != null) {
        pendingBlocks.add({
          'type': 'text',
          'text': buildSummaryContent(
              result: summary,
              foldedCount: piece.segment.messages.length,
              level: piece.segment.level),
        });
        continue;
      }
      final raw = _buildApiMessages(piece.segment.messages);
      if (raw.isEmpty) continue;
      if (pendingBlocks.isNotEmpty) {
        if (raw.first['role'] == 'user') {
          (raw.first['content'] as List<Map<String, dynamic>>)
              .insertAll(0, pendingBlocks);
        } else {
          out.add({'role': 'user', 'content': pendingBlocks});
        }
        pendingBlocks = <Map<String, dynamic>>[];
      }
      out.addAll(raw);
    }
    if (pendingBlocks.isNotEmpty) {
      out.add({'role': 'user', 'content': pendingBlocks});
    }
    return out;
  }

  // 工具图片路径 / 工具结果内容 / thinking 块清洗 / 请求体装配都搬到了
  // `api_message_builder.dart`：成员视图与单会话必须共用**同一份** replay 实现
  // （agent-group-chat design D2/D9）。这里保留同名入口只做委托，行为逐字不变。
  static String? _toolImagePath(Map<String, dynamic> source) =>
      toolImagePath(source);

  Object _toolResultContent({required String text, String? imagePath}) =>
      toolResultContent(
        text: text,
        imagePath: imagePath,
        acceptsImages: config.acceptsImages,
        model: config.model,
      );

  List<Map<String, dynamic>> _buildApiMessages(List<Message> messages) =>
      buildApiMessages(
        messages,
        acceptsImages: config.acceptsImages,
        model: config.model,
      );

  // ---------------------------------------------------------------------------
  // 工具执行
  // ---------------------------------------------------------------------------

  /// 按段内原始顺序交付一条工具结果（design D3）：
  /// ① 界面回调（按 id 原位更新卡片）；② 请求体 `tool_result`；③ `toolCallsJson` 富化。
  void _deliverToolResult(
    Map<String, dynamic> tc,
    Map<String, dynamic> result,
    List<Map<String, dynamic>> toolResults,
    List<Map<String, dynamic>> turnToolCalls,
    DisplayTurn? display,
  ) {
    final resultContent = result['ok'] == true
        ? (result['content'] as String? ?? '')
        : (result['error'] as String? ?? 'Tool failed');

    final toolId = (tc['id'] as String?) ?? '';
    final toolName2 = (tc['name'] as String?) ?? '';
    final isSearchTool = toolName2 == 'web_search' || toolName2 == 'web_fetch';
    final activity = ToolCallActivity(
      id: toolId,
      toolName: toolName2,
      input: (tc['input'] as Map<String, dynamic>?) ?? {},
      status: result['ok'] == true ? ToolCallStatus.done : ToolCallStatus.error,
      result: resultContent,
      resultPreview: resultContent.length > 300
          ? '${resultContent.substring(0, 300)}...'
          : resultContent,
      resultSections: isSearchTool ? _buildResultSections(toolName2, result) : null,
      hunks: parseEditHunks(result['hunks']),
      hunksOmitted: result['hunks_omitted'] as String?,
      imagePath: _toolImagePath(result),
      // 子运行元数据（只有 spawn_subagent 会带；不含密钥，也不进入父模型内容）。
      childSessionId: result['child_session_id'] as String?,
      childAgentType: result['agent_type'] as String?,
      childModel: result['model'] as String?,
      childMetering: result['metering'] is Map
          ? Map<String, dynamic>.from(result['metering'] as Map)
          : null,
    );
    callbacks.emitTool('tool.result', activity, display?.tool(activity.id));

    toolResults.add({
      'type': 'tool_result',
      'tool_use_id': tc['id'] ?? '',
      'content': toolName2 == 'read_image' && result['readImageBlock'] != null
          ? [{'type': 'text', 'text': resultContent}, result['readImageBlock']]
          : _toolResultContent(
              text: resultContent,
              imagePath: _toolImagePath(result),
            ),
    });

    // 工具结果只写进这一轮的 toolCallsJson（DB）与请求体。
    for (var i = 0; i < turnToolCalls.length; i++) {
      if (turnToolCalls[i]['id'] == toolId) {
        turnToolCalls[i].addAll(activity.toJson());
        break;
      }
    }
  }

  /// 本轮被取消、结果不取回：把卡片置为终态并写入同一句取消说明（design D4）。
  ///
  /// 这里**不**检查 `_isActive`：取消收尾的目的正是把还停在"执行中"的卡片清掉，
  /// 让界面与历史都看得出"这个工具没有结果、原因是取消"，而不是一片空文本。
  void _markToolCancelled(Map<String, dynamic> tc, DisplayTurn? display) {
    // 两个说法都来自 delta spec：Requirement 要求写「本轮被取消，该工具结果未取回」，
    // 场景要求带「因取消未取回结果」的说明 —— 一句话里两段都在。
    const note = '因取消未取回结果（本轮被取消，该工具结果未取回）。';
    final activity = ToolCallActivity(
      id: (tc['id'] as String?) ?? '',
      toolName: (tc['name'] as String?) ?? '',
      input: (tc['input'] as Map<String, dynamic>?) ?? {},
      status: ToolCallStatus.error,
      cancelled: true,
      result: note,
      resultPreview: note,
    );
    callbacks.emitTool('tool.result', activity, display?.tool(activity.id));
    tc.addAll(activity.toJson());
  }

  /// 逐个段 / 段长 1 的执行入口：与并行化之前完全同一条路径。
  Future<Map<String, dynamic>> _executeTool(
      Map<String, dynamic> toolCall) async {
    return _toolExecutor.execute(
      (toolCall['name'] as String?) ?? '',
      (toolCall['input'] as Map<String, dynamic>?) ?? {},
      callId: toolCall['id'] as String?,
      onWorker: false,
      cancellation: _toolCancellation?.future,
    );
  }

  /// 并发段里单个成员的执行：任何异常都转成带工具名与原因的 ok:false（design D5），
  /// 不影响同段其它成员。
  Future<Map<String, dynamic>> _executeToolConcurrently(
      Map<String, dynamic> toolCall) async {
    final name = (toolCall['name'] as String?) ?? '';
    try {
      return await _toolExecutor.execute(
        name,
        (toolCall['input'] as Map<String, dynamic>?) ?? {},
        onWorker: true,
      );
    } catch (e) {
      // 不许用不含原因的通用文案顶替：工具名 + 异常原文都要在。
      return <String, dynamic>{'ok': false, 'error': '$name: $e'};
    }
  }

  /// 应用工具执行器（change 任务 14.1：与外部 MCP 桥共用同一入口）。
  late final AppToolExecutor _toolExecutor = AppToolExecutor(
    imageScope: config.tools.contains('read_image') ? (sessionId, member?.memberId) : null,
    imageTool: config.tools.contains('generate_image')
        ? ImageGenerationTool.forAgent(sessionId, member?.memberId, template, messageRepo,configPath:imageConfigPath)
        : null,
    promptContext: PromptToolContext(sessionId, member?.memberId, config.tools),
    sidecar: sidecar,
    handle: handle,
    commandTimeoutMs: config.commandTimeoutMs,
    commandMaxTimeoutMs: config.commandMaxTimeoutMs,
    spillPreviewChars: config.spillPreviewChars,
    acceptsImages: config.acceptsImages,
    model: config.model,
    workspaceWriteLockKey: () => workspaceWriteLockKey,
    spawnSubagent: subagentRunner == null
        ? null
        : (input) => subagentRunner!.run(parent: this, input: input),
  );

  /// 本实例**文件写工具**的写锁键（change `group-parallel-reactions` D6 / 任务 3.1）。
  ///
  /// 锁键 = 该实例上下文当前保存的**规范化工作区路径**：组成员共享组工作区自然同键；
  /// 经 `spawn_subagent` 派生的子 Agent 继承父工作区（同一条绝对路径），同键覆盖、
  /// 不逃逸。读不到工作区（`unknown_context` / 空串 / 抛错）时返回 null：此时不取锁
  /// （写工具本身会因越界失败），但也不假装有锁。
  String? get workspaceWriteLockKey {
    try {
      final read = sidecar.getWorkspace(handle);
      if (!read.ok) return null;
      final path = (read.workspace ?? '').trim();
      if (path.isEmpty) return null;
      return normalizeWorkspaceLockKey(path);
    } catch (_) {
      return null;
    }
  }

  List<ResultSection> _buildResultSections(
      String toolName, Map<String, dynamic> result) {    if (result['ok'] != true) return [];
    if (toolName == 'web_search') {
      final results = result['results'] as Map<String, dynamic>?;
      if (results == null || results.isEmpty) return [];
      final sections = <ResultSection>[];
      for (final ns in results.keys) {
        final nsData = results[ns] as Map<String, dynamic>?;
        if (nsData == null) continue;
        if (nsData.containsKey('error')) {
          sections.add(ResultSection(
            label: ns.toString(),
            error: (nsData['error'] as String?) ?? 'Unknown error',
          ));
        } else {
          final items = <ResultItem>[];
          final rawItems = nsData['results'] as List<dynamic>?;
          if (rawItems != null) {
            for (final item in rawItems) {
              final m = item as Map<String, dynamic>?;
              if (m != null) {
                items.add(ResultItem(
                  title: m['title'] as String?,
                  url: m['url'] as String?,
                  content: m['content'] as String?,
                ));
              }
            }
          }
          sections.add(ResultSection(label: ns.toString(), items: items));
        }
      }
      return sections;
    } else if (toolName == 'web_fetch') {
      // 卡片拿到的就是发给模型的那一份字符串（`_postProcessToolResult` 已拼好：
      // 标题 / 网址 / C++ 形状后的正文 / 引用行），不另取未形状化的全文、也不另切。
      // 结果行的 200 字符折叠摘要是 `tool_call_card.dart` 的 `_buildItem` 按这份
      // 字符串的开头做的，不构成第二份正文。
      final content = (result['content'] as String?) ?? '';
      if (content.isEmpty) return [];
      final pageTitle = (result['title'] as String?) ?? '';
      final pageUrl = (result['url'] as String?) ?? '';
      final displayTitle = pageTitle.isNotEmpty
          ? pageTitle
          : (pageUrl.isNotEmpty ? pageUrl : 'Fetched page');
      return [
        ResultSection(
          label: 'Fetched page',
          items: [
            ResultItem(
              title: displayTitle,
              url: pageUrl.isNotEmpty ? pageUrl : null,
              content: content,
            ),
          ],
        ),
      ];
    }
    return [];
  }

  /// 清掉流式展示状态并取消在途请求（与原来的 `_endStreaming` 等价）。
  void _endStreaming() {
    if (_disposed) return;
    _toolExecutor.imageTool?.endRound();
    sidecar.cancelRequest(handle);
    _setStreaming(false);
  }

  Future<void> _storeError(String message) async {
    final errorMsg = await messageRepo.insert(
      sessionId: sessionId,
      role: 'assistant',
      content: 'Error: $message',
      author: member?.memberId,
      visibility: Message.visibilityPublic,
    );
    await sessionRepo.touch(sessionId);
    if (member != null) {
      await assembleMemberView();
    } else {
      _history.add(errorMsg);
    }
    callbacks.onAssistantMessage?.call(errorMsg, true);
  }
}

/// 后台压缩被抢占时使用的内部异常（与原 `lib/main.dart` 的同名类同义）。
class _BackgroundFoldCancelled implements Exception {
  final String reason;
  const _BackgroundFoldCancelled(this.reason);

  @override
  String toString() => reason;
}
