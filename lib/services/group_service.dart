// 组服务：组/成员生命周期、调度、共享工作区与"本次运行内最近一次真实发出"的快照
// （change `agent-group-chat` §5 / design D5、D7、D10）。
//
// 关键口径：
//   - `group.create` 先建组上下文（`ensureContext(groupId, workspace ?? 默认工作区)`）；
//   - 成员创建经 `sidecar.getWorkspace(groupId)` **继承**组工作区（走生产路径，不靠手工
//     setWorkspace）；
//   - 调度是「用户点名一个 + **每组一个吸收式执行器**」：`group.send` **永不**因执行器
//     在跑而拒绝；新请求写用户消息后入队，由执行器在轮边界吸收（同一时刻至多一条链在
//     写原文，但这是内部调度细节）；
//   - 两个前置门：不带文本且视图为空 / 不带文本且最后可见项是本人 assistant；
//   - `group.view` 只返回本次运行内最近一次**真实发出**的快照（重启后为空是既定语义）。
import 'dart:async';

import 'package:path/path.dart' as p;
import 'package:uuid/uuid.dart';

import '../core/host_group_control.dart';
import '../core/host_execution.dart';
import 'context_snapshot.dart';
import 'database_service.dart';
import '../models/agent_type_config.dart';
import '../models/group_member.dart';
import '../models/instance_overrides.dart';
import '../models/message.dart';
import '../models/session.dart';
import 'agent.dart';
import 'agent_runner.dart';
import 'agent_factory.dart';
import 'agent_registry.dart';
import 'agent_type_registry.dart';
import 'config_service.dart';
import 'group_member_repository.dart';
import 'group_reaction.dart';
import 'group_router.dart';
import 'group_view_loader.dart';
import 'logging.dart';
import 'message_repository.dart';
import 'send_receipt.dart';
import 'group_task_store.dart';
import 'scenario_prompt_service.dart';
import 'session_repository.dart';
import 'sidecar_bridge.dart';
import 'summary_node_repository.dart';
import 'tool_catalog.dart';
import 'workspace.dart';

/// 外部成员的 `group.view` 占位说明（界面直接显示这一句；不得显示成「本次运行内
/// 没发过言」，也不得用历史拼一份假快照）。
///
/// change `add-external-harness-agent` 任务 8.4。
const String kExternalMemberViewNote =
    '上下文由 Codex 原生 thread 管理：本视图不显示占用环；thread 丢失后更早的 '
    'native 历史不可恢复。';
const _emptyGroupMetering = AgentMeteringSnapshot(
    inputTokens: 0, outputTokens: 0, requests: 0, toolCalls: 0);

/// 可归因的组服务错误（RPC 层直接转成 JSON-RPC 错误）。
class GroupException implements Exception {
  const GroupException(this.code, this.message);

  /// `group_not_found` / `member_not_found` / `member_removed` / `no_speaker` /
  /// `empty_view` / `prefill` / `busy` / `workspace_unavailable` / `not_running`。
  final String code;
  final String message;

  @override
  String toString() => message;
}

/// 反应链的一个 step（RPC 契约的一部分，change `group-reactive-mode` D9）。
///
/// `source` / `status` 的取值是**封闭枚举**（见 `group_reaction.dart` 的
/// `kReactionStepSources` / `kReactionStepStatuses`）；本类只负责把它们带到
/// `group.send` 的结果里，**不是第二套消息存储**。
class GroupSendStep {
  const GroupSendStep({
    required this.memberId,
    required this.source,
    required this.status,
    this.triggerSeq,
    this.publicSeq,
    this.finalText,
    this.error,
  }) : _correction = null, stepId = null, attemptId = null;

  const GroupSendStep._result({
    required this.memberId,
    required this.source,
    required this.status,
    this.triggerSeq,
    this.publicSeq,
    this.finalText,
    this.error,
    _CorrectionAttempt? correction,
    this.stepId,
    this.attemptId,
  }) : _correction = correction;

  final String memberId;

  /// `speaker` / `mention` / `reaction`。
  final String source;

  /// `replied` / `passed` / `forced_pass` / `forced_empty` / `empty` / `failed` /
  /// `cancelled`。
  final String status;

  /// 这一步回应的是哪条公开消息的 seq（安静态的定向轮可为 null）。
  final int? triggerSeq;

  /// 这一步产生的公开行 seq（`replied` 时非空）。
  final int? publicSeq;

  final String? finalText;
  final String? error;
  final _CorrectionAttempt? _correction;
  final String? stepId;
  final String? attemptId;

  bool get isFailure => status == 'failed';

  Map<String, dynamic> toJson({bool allowActions = true}) => {
        'memberId': memberId,
        'source': source,
        'status': status,
        'triggerSeq': triggerSeq,
        'publicSeq': publicSeq,
        'finalText': finalText,
        'error': error,
        if (stepId != null) 'stepId': stepId,
        if (attemptId != null) 'attemptId': attemptId,
        if (_correction case final attempt?) ...attempt.json(allowActions),
      };
}

/// Process-local continuation and a compare-and-swap token for the two clients.
class _CorrectionAttempt {
  _CorrectionAttempt({
    required this.stepId,
    required this.member,
    required this.ownerRound,
    required this.runner,
    required this.resume,
    required this.used,
    required this.requestNumber,
  });
  final String stepId;
  String attemptId = const Uuid().v4();
  final GroupMember member;
  final bool ownerRound;
  AgentRunner? runner;
  final int used;
  final int requestNumber;
  Future<AgentRunResult> Function()? resume;
  String? resolution;

  void close(String value) {
    resolution = value;
    resume = null;
    runner = null;
  }

  Map<String, dynamic> json(bool available) => {
    'stepId': stepId,
    'attemptId': attemptId,
    'reasonCode': 'protocol_corrections_exhausted',
    'correctionsUsed': used,
    'canRetry': available && resume != null && resolution == null,
    'canEnd': available && resolution == null,
    if (resolution != null) 'resolution': resolution,
  };
}

/// 一次群发送的**同步回包**（change `group-reactive-mode` R.2/R.8 / design D3 / D9）。
///
/// 异步契约：`started` = 前置校验与（若有文本的）用户消息写入已完成、请求已入执行器
/// 队列并在后台跑。**`group.send` 永不返回 busy**：执行器在跑时新请求照常入队/被吸收。
/// 回包**不再携带** `steps` / `rounds` / `finalText` / `memberId` —— 链进度只从
/// `group.chain` 与 `group.chain.completed` 读。
class GroupSendOutcome {
  const GroupSendOutcome({
    required this.status,
    this.triggerSeq,
    this.error,
  });

  /// 恒为 `started`（保留字段是为了回包形状稳定；没有 busy 分支）。
  final String status;

  /// 带文本时 = 用户消息 seq；speaker-only 时为 null（由链状态后续更新）。
  final int? triggerSeq;

  final String? error;

  bool get isStarted => status == 'started';

  Map<String, dynamic> toJson() => {
        'status': status,
        'triggerSeq': triggerSeq,
        if (error != null) 'error': error,
      };
}

/// 一条链在某时刻的**只读快照**（`group.chain` 的返回体；change
/// `group-reactive-mode` R.2 / D9）。
///
/// `steps` 只用于观察与测试，**不是第二套消息存储**。
class GroupChainSnapshot {
  const GroupChainSnapshot({
    required this.groupId,
    required this.status,
    required this.rounds,
    required this.steps,
    this.triggerSeq,
    this.stopReason,
    this.error,
    this.runningMemberIds = const [],
    this.routingDecisions = const [],
  });

  final String groupId;

  /// `idle` / `running` / `completed` / `cancelled` / `failed`
  /// （封闭枚举见 `kGroupChainStatuses`）。
  final String status;

  /// 只计**反应轮**；定向轮与安静态 mention 轮不计。
  final int rounds;

  final List<GroupSendStep> steps;

  /// 当前触发：带文本时为用户消息 seq，speaker-only 时在 speaker 产生公开回复后更新。
  final int? triggerSeq;

  /// 运行中为 null；封闭枚举见 `kGroupChainStopReasons`。
  final String? stopReason;

  /// 失败真因（change `group-chat-layout` R.15 / design D13）。
  ///
  /// `failed` 时非空且含可归因文本（provider 错误 / `unknown_context` / 成员轮异常
  /// 原因）；`completed` / `cancelled` / `running` / `idle` 时为 null。界面与测试据它
  /// 显示失败原因，**MUST NOT** 只回 `failed` 把原因吞掉。
  final String? error;

  /// 并行组当前在途的成员 id（change `group-parallel-reactions` D7）。
  ///
  /// 串行组在成员间隙为空、在跑时至多一个元素；并行组可同时多个。`group.chain`
  /// 也暴露它，使断线重连的客户端能按集合恢复多成员运行态（不只首元素）。
  final List<String> runningMemberIds;

  /// 本次执行器运行内的群主路由决策（`group.chain.routingDecisions`；change
  /// `group-smart-routing` D7 / 任务 1.2）。
  ///
  /// **additive** 字段：无群主 / 未走路由时是空数组（不是 null）；`steps` 的封闭枚举
  /// 不因它改变（路由记录 MUST NOT 进 steps）。每条都带 `reason`（可空）供界面与日志
  /// 归因，降级记录带 `fallback: true`。
  final List<GroupRoutingDecision> routingDecisions;

  bool get isRunning => status == 'running';

  Map<String, dynamic> toJson() => {
        'groupId': groupId,
        'sessionId': groupId,
        'status': status,
        'triggerSeq': triggerSeq,
        'rounds': rounds,
        'stopReason': stopReason,
        'error': error,
        'runningMemberIds': List<String>.unmodifiable(runningMemberIds),
        'steps': [for (final step in steps) step.toJson(allowActions: !isRunning)],
        'routingDecisions': [
          for (final decision in routingDecisions) decision.toJson(),
        ],
      };
}

/// 取消结果：组级或成员级都给出**真话**（不说"查不到实例"）。
class GroupCancelOutcome {
  const GroupCancelOutcome({
    required this.cancelled,
    required this.reason,
    this.memberId,
    this.reactionChainStopped = false,
  });

  final bool cancelled;
  final String reason;
  final String? memberId;

  /// 本次取消是否停掉了整条反应链（change `group-reactive-mode` D7）。
  ///
  /// 带 `memberId` 取消**排队**成员时 `cancelled=false` 但本字段为 true：
  /// 它确实没在运行（不谎报 cancelled），但链被停了（不冒领没发生的事）。
  final bool reactionChainStopped;

  Map<String, dynamic> toJson() => {
        'cancelled': cancelled,
        'reason': reason,
        if (memberId != null) 'memberId': memberId,
        if (reactionChainStopped) 'reactionChainStopped': true,
      };
}

class _GroupTask {
  _GroupTask(this.store);
  final GroupTaskStore store;
  bool absorbed = false;
  bool started = false;
  bool settled = false;
  int inFlight = 0;
  final Set<String> failedSteps = {};

  Future<void> finish(String status, String reason) async {
    if (settled) return;
    settled = true;
    if (failedSteps.isNotEmpty && status == 'completed') {
      status = 'failed';
      reason = 'member_failed';
    }
    await store.setStatus(status, stopReason: reason);
  }
}

/// 一条**用户请求**在组执行器里的排队条目（change `group-reactive-mode` R.8 / D3）。
///
/// `group.send` 永不因执行器在跑而拒绝：请求写进队列，由执行器在轮边界吸收。
class _QueuedGroupRequest {
  const _QueuedGroupRequest({
    required this.id,
    required this.ordinal,
    required this.members,
    required this.task,
    required this.receipt,
    required this.speakerId,
    required this.mentioned,
    required this.userSeq,
    required this.visibilitySeq,
    required this.reactionsEnabled,
  });

  final String id;
  final int ordinal;
  final List<GroupMember> members;
  final _GroupTask? task;
  final SendReceipt? receipt;
  final String? speakerId;
  final List<String> mentioned;
  final int? userSeq;
  final int? visibilitySeq;
  final bool reactionsEnabled;
}

/// 一个组的**吸收式长驻执行器**状态（R.8 / design D3）。
///
/// 每个组一个：同一时刻至多一条链在写原文。`group.send` 只入队并唤醒它，**永不**
/// 返回 busy。执行器在轮边界吸收最新用户请求（更新触发、重置该用户触发的预算），
/// 队列空且无可反应成员时进入终态；`steps` 是本次执行器运行内累积的步骤，
/// `rounds` 是**当前用户触发**已消耗的反应轮数（吸收新用户消息时重置为 0）。
class _GroupExecutorState {
  _GroupExecutorState({
    required this.groupId,
    required this.participants,
  });

  final String groupId;

  /// 本次执行器运行开始时快照的参与成员 id（中途加入的成员不进本次运行）。
  Set<String> participants;

  /// 排队等待吸收的用户请求（有序；定向 / mention 请求按序执行）。
  final List<_QueuedGroupRequest> queue = [];
  final hostRequests = <String, _QueuedGroupRequest>{};
  final hostSettledRequests = <String>{};
  final hostStepRequests = <String, String>{};
  final hostLeasedMembers = <String>{};
  HostGroupControl? hostControl;
  String? hostEpoch;
  bool hostPaused = false;
  int hostRosterRevision = 0;
  bool hostAdmitting = false;
  Object? hostFailure;

  /// `running` / `completed` / `cancelled` / `failed`。
  String status = 'running';

  /// 当前触发 seq。
  int? triggerSeq;
  int requestsAccepted = 0;
  int requestsStarted = 0;

  bool expireCorrections({String? memberId}) {
    var changed = false;
    for (final step in steps) {
      final attempt = step._correction;
      if (attempt != null &&
          attempt.resolution == null &&
          (memberId == null || step.memberId == memberId)) {
        attempt.close('expired');
        changed = true;
      }
    }
    return changed;
  }

  final tasks = <_GroupTask>[];
  final retryOrigins = <String, _GroupTask>{};
  final origins = <int, _GroupTask>{};
  final activeMemberTasks = <String, _GroupTask>{};
  _GroupTask? currentRequest;

  // Parallel turns capture their own origin even when a directed-only send
  // has no user sequence, or an untracked turn outlives a tracked one.
  _GroupTask? origin(int? seq) {
    if (seq != null) return origins[seq];
    if (Zone.current[#parallelTask] == true) {
      return Zone.current[#groupRequest] as _GroupTask?;
    }
    return currentRequest;
  }

  final receipts = <SendReceipt, int>{};
  bool failedInMemberRound = false;

  /// **当前用户触发**已消耗的反应轮数；吸收新用户请求时重置 0。
  int rounds = 0;

  String? stopReason;

  /// 本次执行器运行内累积的步骤。
  final List<GroupSendStep> steps = [];

  /// 已被要求停止（cancel / 结构操作）：停当前轮并清空排队。
  bool cancelled = false;

  /// 当前正在跑的成员（成员间隙为 null）。串行路径的**单数**语义逐字保留。
  String? runningMemberId;

  /// 并行组当前在途成员（按起跑顺序；串行路径恒为空 —— 单数用 [runningMemberId]）。
  ///
  /// change `group-parallel-reactions` D2 / D7：并行分支同时可有多名成员在跑；
  /// `runningMemberIdsOf` / `group.chain.runningMemberIds` 从这里读。
  final List<String> parallelRunningMemberIds = [];

  /// 本链是否走并行分支（链开始时从组设置拍快照；链中途改开关会被 busy 拒绝）。
  bool parallel = false;

  /// 在途成员 id 的对外形状：并行 = 数组（可多个）；串行 = 至多一个元素。
  List<String> get runningMemberIds => parallel
      ? List<String>.unmodifiable(parallelRunningMemberIds)
      : (runningMemberId == null
          ? const <String>[]
          : <String>[runningMemberId!]);

  /// 并行分支的在途回合（每个成员一个 Future；等待"有完成 / 有新请求"用）。
  final Set<Future<void>> inFlight = <Future<void>>{};

  /// 成员 id → 在跑的实例（取消时**全部**取消；串行也最多一个）。
  final Map<String, AgentRunner> runningAgents = <String, AgentRunner>{};

  /// 排队新用户请求的唤醒信号（并行分支在等待在途回合时被新请求叫醒）。
  Completer<void>? wakeUp;

  /// 并行分支：预算是否已耗尽（只停新启动，在途跑完再以 round_cap 收尾）。
  bool budgetExhausted = false;

  /// 并行分支：成功完成的成员轮数（含 PASS；用于"全员失败才 failed"判定）。
  int successCount = 0;

  /// 并行分支：硬失败的成员轮数（用于"全员失败才 failed"与部分失败可辨）。
  int failureCount = 0;

  /// 并行分支：真正起跑的反应成员轮数（定向 / 点名轮不计；首轮无人 ⇒ no_members）。
  int reactionStartCount = 0;

  /// 最近一个跑过的成员（后台异常兜底时用来归因，不会被清空）。
  String? lastMemberId;

  /// 当前成员的实例（停链时要 cancel 它）。
  AgentRunner? currentAgent;

  /// 群主合并轮是否正在跑（并行分支同一时刻至多一个；串行在规划里同步跑）。
  bool ownerRoundInFlight = false;

  /// 本触发的**wave**（群主点名的那一波成员 id）：群主下一轮等它们全部终态。
  /// 成员终态（`kReactionStepStatuses` 任意值）即从集合移除；停链/取消清空。
  List<String> waveMemberIds = const [];

  /// 本次规划是否刚跑过群主轮（串行）：用于「无成员时这一轮也要计预算 / 选空收敛」。
  bool ownerRoundRanThisPlan = false;

  /// 串行：群主轮因预算耗尽被跳过（循环据此以 round_cap 收尾）。
  bool ownerRoundCapped = false;

  /// 本触发的群主合并轮失败（缺调用 / 参数非法 / provider / 实例不可用 / 悬空）。
  ///
  /// 失败语义（change `persistent-group-owner` 11.5/11.6）：群主步骤记 `failed`、
  /// 核心日志一行、**不产生 routingDecisions**、本轮零接话、不降级全员；链以
  /// `completed/no_members` 收尾（不停、不 failed），下一条触发群主照常再试。
  bool ownerRoundFailedThisPlan = false;

  /// 群主合并轮的实测 token 增量（并行分支由 `_runMemberRound` 回填）。
  int ownerRoundInputTokens = 0;
  int ownerRoundOutputTokens = 0;
  String ownerRoundModel = '';

  /// 终态失败原因（`failed` 时非空）。
  String? error;

  /// 队列循环是否已启动（同一时刻只允许一个循环）。
  bool loopStarted = false;

  /// **当前用户触发**的轮数预算（吸收请求时从组设置读取）。
  int maxRounds = kDefaultMaxReactionRounds;

  /// 当前用户请求对应的自发反应开关快照。
  bool reactionsEnabled = true;

  /// 吸收请求后、下一反应轮要强制的 `@mention` 成员（消费一次即清空）。
  List<String> pendingForcedIds = const [];

  /// 已为哪条触发 seq 做过群主路由（change `group-smart-routing` D3：**每条触发一次**，
  /// 不是每轮一次；同一触发的后续规划复用同一个选中集合，不重复烧路由调用）。
  int? routedTriggerSeq;

  /// 当前触发的群主路由选中集合（null = 没有路由：无群主 / 尚未计算）。
  ///
  /// 规划时作为 `planReactionRound.allowedMemberIds` 传入（候选收窄）；`@mention` 点名
  /// 成员绕过它（硬语义）。空集合 = 群主选空（保持非 null，用来判 `all_passed`）。
  Set<String>? routingSelection;

  /// 当前触发的路由**有序**选择（= 起跑优先级；`planReactionRound.preferredOrder`）。
  List<String> routingOrder = const [];

  /// 本次执行器运行进入终态的完成信号（`waitForChain` / 测试夹具等它）。
  Completer<void> done = Completer<void>();

  /// 本次执行器运行内的群主路由决策（`group.chain.routingDecisions`）。
  ///
  /// 每次执行器运行从空开始（与 `steps` 同口径：只属于一次运行）。无群主时恒为空。
  final List<GroupRoutingDecision> routingDecisions = [];

  GroupChainSnapshot snapshot() => GroupChainSnapshot(
        groupId: groupId,
        status: status,
        rounds: rounds,
        steps: List<GroupSendStep>.unmodifiable(steps),
        triggerSeq: triggerSeq,
        stopReason: stopReason,
        error: error,
        runningMemberIds: runningMemberIds,
        routingDecisions: List<GroupRoutingDecision>.unmodifiable(routingDecisions),
      );
}

class GroupService {
  GroupService({
    required this.sidecar,
    required this.sessionRepo,
    required this.memberRepo,
    required this.messageRepo,
    required this.summaryNodeRepo,
    required this.agents,
    required this.factory,
    required this.templates,
    required this.callbacksForMember,
    this.knownTools,
    this.onUserMessage,
    this.onTitleChanged,
    this.onChainCompleted,
    this.onStepChanged,
    this.onTurnFailed,
  });

  final ISidecar sidecar;
  final SessionRepository sessionRepo;
  final GroupMemberRepository memberRepo;
  final MessageRepository messageRepo;
  final SummaryNodeRepository summaryNodeRepo;
  final AgentRegistry agents;
  final AgentFactory factory;

  /// 模板注册表（成员加入时校验模板存在）。
  final AgentTypeRegistry templates;

  /// 组成员的事件回调（由核心注入：agent.event 带 groupId/memberId）。
  final AgentCallbacks Function(GroupMember member) callbacksForMember;

  /// 工具目录里已知的工具名（覆盖层校验用；默认读唯一目录）。
  final Set<String> Function()? knownTools;

  /// 组服务**自己写入**用户消息时的回调（change `group-reactive-mode` D9）。
  ///
  /// 只带 `groupId` —— 这条消息没有成员作者，**不许伪造 `memberId`**。核心据此发
  /// `agent.event` 的 `user.message`（事件类型复用既有模型，不新造）。
  final void Function(String groupId, Message message)? onUserMessage;

  /// 组服务自己写入用户消息后，标题真的变了时的回调（发 `session.title`）。
  final void Function(String groupId, String title)? onTitleChanged;

  /// 链进入**任意终态**时的回调（发唯一新增的事件类型 `group.chain.completed`；
  /// change `group-reactive-mode` R.2 / D7）。`steps` 不塞进事件，需要时查
  /// `group.chain`。
  final void Function(GroupChainSnapshot chain)? onChainCompleted;
  final void Function(String groupId)? onStepChanged;

  /// 成员轮**硬失败**（`step.status == 'failed'`）时的回调（发 `turn.failed`，
  /// 带 memberId；`forced_pass` / `forced_empty` 不走这里）。
  final void Function(String groupId, GroupSendStep step)? onTurnFailed;

  /// 每个组共享一份成员视图装配器（公开原文行的解析结果跨成员复用）。
  final Map<String, GroupViewLoader> _loaders = {};

  /// 本次运行内每个成员最近一次**真实发出**的上下文快照（重启后为空）。
  final Map<String, ContextSnapshot> _lastSnapshots = {};

  /// 组级单运行门：正在跑的组（set 里有 = 该组已有成员在运行）。
  final Set<String> _runningGroups = <String>{};

  /// 正在跑的反应链（每个组至多一条；安静态的定向轮不登记链）。
  final Map<String, _GroupExecutorState> _chains = {};
  final _workspaceChanges = <String, Completer<void>>{};
  final _correctionRequests = Expando<int>();

  Set<String> get knownToolNames => knownTools?.call() ?? ToolCatalog.instance.nameSet;

  GroupViewLoader loaderFor(String groupId) => _loaders.putIfAbsent(
        groupId,
        () => GroupViewLoader(groupId: groupId, messageRepo: messageRepo),
      );

  // ---------------------------------------------------------------------------
  // 组与成员
  // ---------------------------------------------------------------------------

  /// 建组：会话行（`kind = group`）+ **组上下文**（工作区来自 RPC 可选参数，缺省
  /// 复用 `Agent.ensureContext` 的既有缺省 `ConfigService.workspaceDir`，不发明第二个缺省）。
  ///
  /// change `custom-workspace` design D4 / D6：带 `workspace` 时**先校验再建行**
  /// （绝对路径 / 存在 / 是目录），不合法抛 `GroupException('invalid_workspace', …)`
  /// 且不创建任何会话行；合法则把**规范化后的设置值**落库（`sessions.workspace`）。
  /// 只有空白字符 = 省略（写 NULL、用缺省）。
  ///
  /// [reactionsEnabled]：组的自发反应开关（change `group-reactive-mode` D1 / D9）。
  /// 省略 = **新建组默认开启**（`SessionRepository.create` 的缺省）；显式 `false`
  /// 落 0（安静态）。行为用例在任务 3.1，这里只做签名与透传 —— 夹具（任务 0.3）
  /// 依赖它，不能等 3.1 才落地。
  ///
  /// [maxRounds]：组的反应轮数上限（任务 R.1 / D13）。省略 / `null` = 用产品默认
  /// （列写 NULL）。透传 `SessionRepository.create`；范围校验在 RPC 入口。
  ///
  /// [parallelEnabled]：组的**并行反应开关**（change `group-parallel-reactions` D1）。
  /// 省略 = **新建组默认开启**（`true`）；显式 `false` 写 0（串行）。它透传
  /// `SessionRepository.create`，链的行为由 `parallel_enabled` 值决定。
  Future<Session> createGroup({
    String? title,
    String? workspace,
    bool? reactionsEnabled,
    int? maxRounds,
    bool? parallelEnabled,
    String? commonNotes,
  }) async {
    // 先校验再建行：非法路径不许留下半个组（没有会话行、没有上下文）。
    final setting = stripWorkspaceInput(workspace ?? '');
    if (setting.isNotEmpty) {
      final problem = workspaceProblem(setting);
      if (problem != null) {
        throw GroupException('invalid_workspace', '建组的工作路径被拒绝：$problem');
      }
    }
    final session = await sessionRepo.create(
      title: (title == null || title.trim().isEmpty) ? '新组' : title.trim(),
      kind: Session.kindGroup,
      reactionsEnabled: reactionsEnabled ?? true,
      maxRounds: maxRounds,
      workspace: setting.isEmpty ? null : setting,
      parallelEnabled: parallelEnabled ?? true,
      onInsert: commonNotes == null
          ? null
          : (txn, session) => const ScenarioPromptService().writeCommonNotes(
              txn,
              session.id,
              commonNotes,
            ),
    );
    await ensureGroupContext(session.id, workspace: setting);
    final reread = await sessionRepo.get(session.id);
    return reread ?? session;
  }

  /// 确保组上下文已注册（按需重注册）的**统一入口**（change `group-chat-layout`
  /// R.14 / design D13）。
  ///
  /// 群上下文只在 `group.create` 时经 `sidecar.ensureContext` 登记进 sidecar **内存**；
  /// 核心重启后 sidecar 是全新进程，存量群的上下文全丢。任何"取组工作区"的路径都必须
  /// 先经过这里，否则 `getWorkspace` 会返回 `unknown_context`，成员轮在调模型前就失败。
  ///
  /// 返回 sidecar 的 `created` 语义：`true` = 本次新建上下文（工作区由 [workspace]
  /// 落定）；`false` = 上下文已存在（**不覆盖**已有工作区，同进程幂等）。
  ///
  /// [workspace] 省略 / 空串 = 产品既有缺省 `ConfigService.workspaceDir`（不发明第二个
  /// 缺省）。change `custom-workspace` design D4：非空时**先校验**，不合法抛
  /// `GroupException('workspace_unavailable', …)`（不建上下文、不静默用别的目录）。
  ///
  /// `sidecar.ensureContext` 的 `StateError` 在这里包成可归因 [GroupException]：
  /// 否则 member.add / send 的 `on GroupException` 接不住，会变成 -32603。
  Future<bool> ensureGroupContext(String groupId, {String? workspace}) async {
    final resolvedWorkspace = (workspace == null || workspace.trim().isEmpty)
        ? ConfigService.workspaceDir
        : stripWorkspaceInput(workspace);
    final problem = workspaceProblem(resolvedWorkspace);
    if (problem != null) {
      throw GroupException(
        'workspace_unavailable',
        '组 "$groupId" 的工作路径「$resolvedWorkspace」不可用：$problem'
            ' —— 不注册上下文、也不用别的目录顶替',
      );
    }
    try {
      return await sidecar.ensureContext(groupId,
          defaultWorkspace: resolvedWorkspace);
    } on StateError catch (error) {
      throw GroupException(
          'workspace_unavailable',
          '注册组 "$groupId" 的工作区上下文失败（ensureContext）：$error');
    }
  }

  /// 全部组（含成员清单，成员含已移除行）。
  Future<List<({Session session, List<GroupMember> members})>> listGroups() async {
    final sessions = await sessionRepo.list();
    final groups = <({Session session, List<GroupMember> members})>[];
    for (final session in sessions) {
      if (!session.isGroup) continue;
      groups.add((
        session: session,
        members: await memberRepo.listByGroup(session.id),
      ));
    }
    return groups;
  }

  Future<Session> requireGroup(String groupId) async {
    final session = await sessionRepo.get(groupId);
    if (session == null) {
      throw GroupException('group_not_found', '组会话 "$groupId" 不存在');
    }
    if (!session.isGroup) {
      throw GroupException(
          'group_not_found', '会话 "$groupId" 不是组会话（kind=${session.kind}）');
    }
    return session;
  }

  Future<GroupMember> requireMember(String groupId, String memberId) async {
    final member = await memberRepo.get(memberId);
    if (member == null || member.groupSessionId != groupId) {
      throw GroupException(
          'member_not_found', '组 "$groupId" 里没有成员 "$memberId"');
    }
    return member;
  }

  /// 加入成员：校验名字/模板/覆盖层 → 写成员行 → 建成员实例（持久实例）。
  ///
  /// 实例创建失败时把刚写的成员行软删（不留"界面有成员、实际建不出实例"的半状态），
  /// 并把可归因错误抛回调用方。
  Future<GroupMember> addMember({
    required String groupId,
    required String name,
    required String templateName,
    AgentInstanceOverrides? overrides,
    Map<String, dynamic>? promptComposition,
    bool replacePromptComposition = false,
    String? commonNotes,
    String? privateNotes,
  }) async {
    await requireGroup(groupId);
    final AgentTypeConfig? template = templates.lookup(templateName);
    if (template == null) {
      throw GroupException(
        'template_not_found',
        'Agent 模板 "$templateName" 不存在：拒绝加入成员（不会退回 general）',
      );
    }
    if (overrides != null && !overrides.isEmpty) {
      try {
        overrides.validateForSave(
          template: template,
          knownTools: knownToolNames,
          skipEffortValidation: factory.templateUsesExternalProvider(
            templateName,
          ),
        );
      } on AgentOverridesException catch (e) {
        throw GroupException('invalid_overrides', '$e');
      }
    }
    const library = ScenarioPromptService();
    final composition = replacePromptComposition
        ? promptComposition
        : promptComposition ?? template.promptComposition;
    final memberNotes =
        await library.commonNotesForMember(groupId, commonNotes) ?? '';
    final snapshot =
        composition != null ||
            memberNotes.isNotEmpty ||
            (privateNotes?.trim().isNotEmpty ?? false)
        ? await library.preview({
            'promptComposition': composition,
            'systemPrompt': template.systemPrompt,
            'tools':
                overrides?.effectiveTools(template.tools) ?? template.tools,
            'commonNotes': memberNotes,
            'privateNotes': privateNotes,
            'systemPromptAppend': overrides?.systemPromptAppend,
          })
        : null;
    final member = await memberRepo.add(
      groupId: groupId,
      name: name,
      templateName: templateName,
      overridesJson: overrides?.toJsonString(),
      onInsert: snapshot == null
          ? null
          : (txn, member) => library.writeSnapshot(
              txn,
              sessionId: groupId,
              memberId: member.id,
              snapshot: snapshot,
            ),
    );
    try {
      await ensureMemberAgent(member);
    } catch (e) {
      // 建不出实例的成员不留在组里（否则界面显示"已加入"但永远发不出言）。
      await memberRepo.softRemove(member.id);
      rethrow;
    }
    if (_chains[groupId] case final chain? when chain.status != 'running') {
      await _expireHostCorrections(chain);
    }
    return member;
  }

  /// 移除成员：先停反应链、再取消在跑的实例、销毁上下文，最后软删（行与历史一律保留）。
  Future<void> removeMember(String groupId, String memberId) async {
    final member = await requireMember(groupId, memberId);
    // 结构操作先停链（change `group-reactive-mode` D7）：链不会在成员被销毁后
    // 继续调用它的实例。
    await _stopChain(groupId);
    final agent = agents.lookup(member.handle);
    if (agent != null) {
      agent.cancel();
      await agents.disposeAndRemove(member.handle);
    }
    await memberRepo.softRemove(member.id);
  }

  /// 原地改成员（id 不变）并**重建实例**：新的工具子集与提示词追加下一次发言生效。
  Future<GroupMember> updateMember({
    required String groupId,
    required String memberId,
    String? name,
    String? templateName,
    AgentInstanceOverrides? overrides,
    bool clearOverrides = false,
    String? expectedRevision,
  }) async {
    final existing = await requireMember(groupId, memberId);
    if (expectedRevision != null && existing.configRevision != expectedRevision) {
      throw const GroupMemberChangedException();
    }
    final resolvedTemplateName = templateName ?? existing.templateName;
    final AgentTypeConfig? template = templates.lookup(resolvedTemplateName);
    if (template == null) {
      throw GroupException('template_not_found',
          'Agent 模板 "$resolvedTemplateName" 不存在：拒绝修改成员');
    }
    final effectiveOverrides = clearOverrides
        ? null
        : (overrides ?? existing.overrides);
    final isExternalTemplate =
        factory.templateUsesExternalProvider(resolvedTemplateName);
    if (effectiveOverrides != null && !effectiveOverrides.isEmpty) {
      try {
        effectiveOverrides.validateForSave(
          template: template,
          knownTools: knownToolNames,
          // 外部 harness 的 tools 子集与内置同语义（2026-12-05 用户裁定）：
          // 只收窄该成员经 MCP 桥暴露的应用工具面，照常校验名字。
          skipEffortValidation: isExternalTemplate,
        );
      } on AgentOverridesException catch (e) {
        throw GroupException('invalid_overrides', '$e');
      }
    }
    final updated = await memberRepo.update(
      memberId,
      name: name,
      templateName: templateName,
      overridesJson: clearOverrides
          ? null
          : (overrides == null ? existing.overridesJson : overrides.toJsonString()),
      clearOverrides: clearOverrides,
      expectedRevision: expectedRevision,
    );
    // 编辑成员会重建实例，先停止链再销毁原实例。
    await _stopChain(groupId);
    // 编辑即重建：销毁旧实例（先取消在跑的请求），下一次发言按新配置创建。
    final old = agents.lookup(existing.handle);
    if (old != null) {
      old.cancel();
      await agents.disposeAndRemove(existing.handle);
    }
    // change `add-external-harness-agent` 任务 8.5：新人格 / 新进程 ⇒ 旧 thread 不再
    // 被引用，重建时清空该成员行的 external 状态（下一次从 bootstrap 开始）。
    if (isExternalTemplate ||
        factory.templateUsesExternalProvider(existing.templateName)) {
      await memberRepo.updateExternalState(
        memberId,
        threadId: null,
        lastSeq: null,
      );
    }
    // 名称/模板/覆盖层都在下一个实例上生效；这里顺带重建一次，让"改了但没生效"
    // 不可能发生（界面显示与请求对得上）。
    await ensureMemberAgent(updated);
    return updated;
  }

  /// 删除组：先停链、再销毁全部成员实例，最后删会话行（成员/消息/摘要随外键级联删除）。
  Future<void> deleteGroup(String groupId) async {
    await requireGroup(groupId);
    await _stopChain(groupId);
    for (final member in await memberRepo.listByGroup(groupId)) {
      final agent = agents.lookup(member.handle);
      if (agent != null) {
        agent.cancel();
        await agents.disposeAndRemove(member.handle);
      }
      _lastSnapshots.remove(member.id);
    }
    await sessionRepo.delete(groupId);
    _loaders.remove(groupId);
    _chains.remove(groupId);
    _runningGroups.remove(groupId);
  }

  /// 取（必要时创建）成员实例。
  Future<AgentRunner> ensureMemberAgent(GroupMember member) async {
    final existing = agents.lookup(member.handle);
    if (existing != null) return existing;
    final group = await requireGroup(member.groupSessionId);
    // R.14：核心重启后 sidecar 内存上下文丢失，存量群必须先按需重注册，否则下面的
    // getWorkspace 会 unknown_context（成员轮在调模型前就失败、steps 一条都没有）。
    // change `custom-workspace` design D3：统一入口传**组行持久化的工作区** —— 上下文
    // 已存在（created:false）时不会覆盖；重启后必然新建（created:true）⇒ 按持久化值
    // 重建（旧组 workspace 为 NULL ⇒ 仍用缺省 homeDir）。
    await ensureGroupContext(group.id, workspace: group.workspace);
    // 成员工作区 = 组上下文保存的工作区（只读读取，不给成员私有工作区）。
    final workspace = sidecar.getWorkspace(group.id);
    if (!workspace.ok) {
      throw GroupException(
          'workspace_unavailable',
          '读取组 "${group.id}" 的工作区失败（${workspace.code}）：${workspace.error}'
              ' —— 成员不能用别的目录顶替');
    }
    final resolvedWorkspace = workspace.workspace ?? '';
    if (resolvedWorkspace.trim().isEmpty) {
      throw GroupException(
          'workspace_unavailable',
          '组 "${group.id}" 的工作区为空（get_workspace 返回 ok 但 workspace 为空串）：'
              '拒绝用空工作区创建成员，不能用别的目录顶替');
    }
    final agent = await factory.createMember(
      group: group,
      member: member,
      workspace: resolvedWorkspace,
      viewLoader: loaderFor(group.id),
      displayNamesResolver: () => displayNamesOf(group.id),
      // 群成员名单**每轮现读**（change `group-member-identity`）：成员增减下一轮
      // 系统提示词即更新；已移除成员不进名单（历史归属仍由 displayNamesOf 保留）。
      groupRosterProvider: () async {
        final members = await memberRepo.listByGroup(group.id);
        return [
          for (final item in members)
            if (!item.isRemoved) item.name,
        ];
      },
      // 每轮现读成员行的覆盖层：思考强度改档位不必重建实例即生效。
      overridesLookup: () async => (await memberRepo.get(member.id))?.overrides,
      callbacks: callbacksForMember(member),
    );
    return agent;
  }

  /// 该成员是否使用外部 harness（Codex provider）的模板。
  ///
  /// change `add-external-harness-agent` 任务 8.4：`group.view` 据此返回外部占位，
  /// `group.list` / 成员编辑面板据此不声称本产品的工具清单与窗口。
  Future<bool> isExternalMember(String groupId, String memberId) async {
    final member = await memberRepo.get(memberId);
    if (member == null || member.groupSessionId != groupId) return false;
    return factory.templateUsesExternalProvider(member.templateName);
  }

  /// 成员 id → 显示名（**含已移除成员**：历史行一直要有归属）。
  Future<Map<String, String>> displayNamesOf(String groupId) async {
    final members = await memberRepo.listByGroup(groupId);
    return {for (final member in members) member.id: member.name};
  }

  /// 成员清单的对外形状（`group.list` 的 `members` 字段）。
  Future<List<Map<String, dynamic>>> describeMembers(String groupId) async {
    final members = await memberRepo.listByGroup(groupId);
    final out = <Map<String, dynamic>>[];
    for (final member in members) {
      final AgentTypeConfig? template = templates.lookup(member.templateName);
      Map<String, dynamic>? effective;
      if (template != null) {
        try {
          final candidate = factory.resolveCandidate(member.templateName,
              overrides: member.overrides);
          final thinking = member.overrides?.effectiveThinking();
          if (candidate is ExternalCandidate) {
            // change 任务 8.4：外部成员不声称本产品的工具/窗口；档位不套五档白名单。
            final override = member.overrides;
            final externalEffort = override?.hasThinkingEffort == true
                ? ((override!.thinkingEffort ?? '').isEmpty
                    ? null
                    : override.thinkingEffort)
                : candidate.template.thinkingEffort;
            effective = {
              'providerKind': candidate.provider.kind,
              'model': candidate.template.model,
              'thinkingEffort': externalEffort,
            };
          } else {
            final httpCandidate = candidate as AgentCandidate;
            effective = {
              'tools': httpCandidate.resolved.tools,
              'systemPrompt': httpCandidate.resolved.systemPrompt,
              'thinkingMode':
                  thinking?.mode ?? httpCandidate.resolved.thinkingMode,
              'thinkingEffort':
                  thinking?.effort ?? httpCandidate.resolved.thinkingEffort,
              'model': httpCandidate.resolved.model,
              'maxContextTokens': httpCandidate.resolved.maxContextTokens,
            };
          }
        } catch (e) {
          effective = {'error': '$e'};
        }
      }
      out.add({
        'id': member.id,
        'configRevision': member.configRevision,
        'name': member.name,
        'template': member.templateName,
        'removedAt': member.removedAt,
        'overrides': member.overrides?.toJson(),
        'effective': effective,
      });
    }
    return out;
  }

  // ---------------------------------------------------------------------------
  // 调度
  // ---------------------------------------------------------------------------

  /// 组级单运行门：组内**任一**成员在跑就算忙（不只查目标成员）。
  bool isGroupBusy(String groupId) {
    if (_hostClaims.containsKey(groupId)) return true;
    if (_runningGroups.contains(groupId)) return true;
    for (final agent in agents.instances) {
      if (agent.handle.startsWith('$groupId::') && agent.isStreaming) {
        return true;
      }
    }
    return false;
  }

  /// 当前占着组级单运行门的组 id（只读；测试夹具据此在销毁侧车 / 删临时目录前
  /// 等链终态 —— change `group-reactive-mode` R.7）。
  Set<String> get runningGroupIds => Set<String>.unmodifiable(_runningGroups);

  /// 该组当前正在运行的成员 id（**复数**；change `group-parallel-reactions` D7）。
  ///
  /// 并行组可同时多名成员在跑；串行组在成员间隙为空、在跑时至多一个元素。
  /// 断线重连的客户端据 `group.list` / `group.chain` 的这个集合恢复多成员运行态
  /// （不只首元素，D7 的优先级条款）。
  List<String> runningMemberIdsOf(String groupId) {
    final chain = _chains[groupId];
    if (chain != null && chain.runningMemberIds.isNotEmpty) {
      return List<String>.of(chain.runningMemberIds);
    }
    final out = <String>[];
    for (final agent in agents.instances) {
      if (!agent.handle.startsWith('$groupId::')) continue;
      if (!agent.isStreaming) continue;
      final id = agent.member?.memberId;
      if (id != null && !out.contains(id)) out.add(id);
    }
    return out;
  }

  /// 该组当前正在运行的成员 id（单数兼容入口 = [runningMemberIdsOf] 的首元素）。
  ///
  /// 链在成员间隙时为 null（spec「组项带忙碌状态」允许）；断线重连的客户端据
  /// `busy` + 本字段恢复"链在跑/谁在跑"，因此取消按钮不依赖本地 `sending`。
  String? runningMemberIdOf(String groupId) {
    final ids = runningMemberIdsOf(groupId);
    return ids.isEmpty ? null : ids.first;
  }

  /// 改组设置（`group.update` 的唯一行为；change `group-reactive-mode` D1 / D7 / D9 /
  /// R.2 / R.3；change `group-parallel-reactions` D1 加并行开关；change
  /// `group-smart-routing` D1 加群主）。
  ///
  /// 链运行中**返回 busy、不排队、不改值**：改设置会让"这条链按哪套语义跑"变得
  /// 不可解释。[setMaxRounds] 区分「字段缺席」与「显式 null」——缺席 = 不改；
  /// 显式 null = 恢复默认（列写 NULL）。[parallelEnabled] 用 [setParallelEnabled]
  /// 区分缺席与显式 false（`false` 本身是合法值）。返回更新后的会话（重新读取）。
  ///
  /// [ownerMemberId] + [setOwnerMemberId]（change `group-smart-routing` D1）：值必须是
  /// 该组**未移除成员**，否则抛 `invalid_owner_member`（RPC 层转 `-32602` 并点名原因）；
  /// **显式 null = 取消群主**、字段缺席 = 不改。写入走 `SessionRepository.updateOwnerMember`
  /// 的**原子条件写入**（写时复核目标仍未移除，防与并发移除交错的 TOCTOU 悬空，D6 ②）；
  /// 群主写入排在其它字段之前，被拒绝时其它设置一个都没动。
  Future<Session> updateGroupSettings(
    String groupId, {
    bool? reactionsEnabled,
    int? maxRounds,
    bool setMaxRounds = false,
    bool? parallelEnabled,
    bool setParallelEnabled = false,
    String? ownerMemberId,
    bool setOwnerMemberId = false,
    String? commonNotes,
  }) async {
    final group = await requireGroup(groupId);
    if (reactionsEnabled == null &&
        !setMaxRounds &&
        !setParallelEnabled &&
        !setOwnerMemberId) {
      if (commonNotes != null) {
        await const ScenarioPromptService().writeCommonNotes(await DatabaseService.database, groupId, commonNotes);
        return group;
      }
      throw const GroupException('invalid_params',
          'group.update 至少要给一个字段（reactionsEnabled / maxRounds / parallelEnabled / ownerMemberId / commonNotes）');
    }
    if (setMaxRounds && !isValidMaxReactionRounds(maxRounds)) {
      throw GroupException(
          'invalid_max_rounds',
          '反应轮数上限必须是 $kMinMaxReactionRounds..$kMaxMaxReactionRounds 的整数'
              '或显式 null（收到 $maxRounds）：已拒绝，组设置未改动');
    }
    if (isGroupBusy(groupId)) {
      throw GroupException(
          'busy',
          '组 "$groupId" 已有成员在运行（含反应链）：改组的运行设置会中途改变链的语义，'
              '本次没有排队、设置未改动');
    }
    // 群主先校验 + 先写（它的失败面最可能在并发移除上；被拒绝时其它设置一个都不动）。
    if (setOwnerMemberId) {
      if (ownerMemberId != null) {
        final target = await memberRepo.get(ownerMemberId);
        if (target == null || target.groupSessionId != groupId) {
          throw GroupException(
              'invalid_owner_member',
              '成员 "$ownerMemberId" 不是组 "$groupId" 的成员：拒绝设为群主，'
                  '组设置未改动');
        }
        if (target.isRemoved) {
          throw GroupException(
              'invalid_owner_member',
              '成员 "${target.name}"（${target.id}）已被移除：拒绝设为群主，'
                  '组设置未改动');
        }
      }
    }
    if (setOwnerMemberId && ownerMemberId != group.ownerMemberId) {
      if (isGroupBusy(groupId)) {
        throw GroupException('busy', '组 "$groupId" 已开始新一轮，不能切换群主');
      }
      _chains[groupId]?.expireCorrections();
    }
    if (commonNotes != null) {
      // A request can edit the announcement and routing settings together.
      // Keep their validation and commit atomic if saving either value fails.
      final db = await DatabaseService.database;
      await db.transaction((txn) async {
        final requireOwner = setOwnerMemberId && ownerMemberId != null;
        final changed = await txn.update('sessions', {
          if (setOwnerMemberId) 'owner_member_id': ownerMemberId,
          if (reactionsEnabled != null) 'reactions_enabled': reactionsEnabled ? 1 : 0,
          if (setMaxRounds) 'max_reaction_rounds': maxRounds,
          if (setParallelEnabled) 'parallel_enabled': parallelEnabled == true ? 1 : 0,
        }, where: requireOwner
            ? 'id = ? AND EXISTS (SELECT 1 FROM group_members WHERE id = ? AND group_session_id = ? AND removed_at IS NULL)'
            : 'id = ?', whereArgs: [groupId, if (requireOwner) ...[ownerMemberId, groupId]]);
        if (changed != 1) throw const GroupException('invalid_owner_member', '群或指定的群主已失效，请刷新后重试');
        await const ScenarioPromptService().writeCommonNotes(txn, groupId, commonNotes);
      });
      if (_chains[groupId] case final chain?) await _expireHostCorrections(chain);
      return requireGroup(groupId);
    }
    if (setOwnerMemberId) {
      final written = await sessionRepo.updateOwnerMember(groupId, ownerMemberId);
      if (written != 1) {
        // 原子条件写入未命中：校验通过但写入时目标已被移除（并发软删），或会话行消失。
        throw GroupException(
            'invalid_owner_member',
            '群主写入被原子条件拒绝（实际更新 $written 行，期望 1 行）：'
                '目标成员在写入前已不是该组的未移除成员；组设置未改动（不产生悬空群主）');
      }
    }
    if (reactionsEnabled != null) {
      await sessionRepo.updateReactionsEnabled(groupId, reactionsEnabled);
    }
    if (setMaxRounds) {
      await sessionRepo.updateMaxRounds(groupId, maxRounds);
    }
    if (setParallelEnabled) {
      await sessionRepo.updateParallelEnabled(groupId, parallelEnabled ?? false);
    }
    if (_chains[groupId] case final chain?) await _expireHostCorrections(chain);
    return requireGroup(groupId);
  }

  /// 只改群主（递增入口；语义同 [updateGroupSettings]）。`null` = 取消群主。
  Future<Session> updateOwnerMember(String groupId, String? memberId) =>
      updateGroupSettings(groupId,
          ownerMemberId: memberId, setOwnerMemberId: true);

  /// 只改并行反应开关（递增入口；语义同 [updateGroupSettings]）。
  Future<Session> updateParallelEnabled(String groupId, bool enabled) =>
      updateGroupSettings(groupId,
          parallelEnabled: enabled, setParallelEnabled: true);

  /// 只改自发反应开关（既有调用方的便捷入口；语义同 [updateGroupSettings]）。
  Future<Session> updateReactionsEnabled(String groupId, bool enabled) =>
      updateGroupSettings(groupId, reactionsEnabled: enabled);

  /// 只改反应轮数上限（整数 1..50 或显式 null = 恢复默认）。
  Future<Session> updateMaxRounds(String groupId, int? maxRounds) =>
      updateGroupSettings(groupId, maxRounds: maxRounds, setMaxRounds: true);

  /// 切换组的**共享工作路径**（change `custom-workspace` design D6 / D7）。
  ///
  /// 顺序钉死：requireGroup → busy 拒绝（**不排队、不改值**）→ 规范化 + 校验（非法
  /// 路径时任何状态都不改）→ `ensureGroupContext` + `sidecar.setWorkspace(groupId)`
  /// （读回确认为非空）→ 落库（核对恰好一行）→ **传播到所有在册成员实例**的上下文 →
  /// 返回重读的组会话。
  ///
  /// 传播失败不静默：此时组与库**已经**切到新目录，错误消息点名失败成员；每个成员轮
  /// 开始还有一道对齐保险（[_alignMemberWorkspace]），下一轮会收敛。
  Future<Session> setWorkspace(String groupId, String path) async {
    while (_workspaceChanges.containsKey(groupId)) {
      await _workspaceChanges[groupId]!.future;
    }
    final change = Completer<void>();
    _workspaceChanges[groupId] = change;
    try {
      return await _setWorkspace(groupId, path);
    } finally {
      _workspaceChanges.remove(groupId);
      change.complete();
    }
  }

  Future<Session> _setWorkspace(String groupId, String path) async {
    final group = await requireGroup(groupId);
    if (isGroupBusy(groupId)) {
      throw GroupException(
        'busy',
        '组 "$groupId" 已有成员在运行（含反应链）：中途换根会让该轮的工具边界跳变，'
            '本次没有排队、工作路径未改动',
      );
    }
    final setting = stripWorkspaceInput(path);
    final problem = workspaceProblem(setting);
    if (problem != null) {
      throw GroupException(
          'invalid_workspace', '组 "$groupId" 的工作路径被拒绝：$problem');
    }

    // ① 让上下文先生效：ensure（校验过才建）+ 显式 set（已存在时 ensure 不覆盖）。
    final created = await ensureGroupContext(groupId, workspace: setting);
    final configured = group.workspace ?? ConfigService.workspaceDir;
    final previous = created ? configured : sidecar.getWorkspace(groupId).workspace;
    // A new context already took its root in ensureGroupContext. For an existing
    // context, a successful set is the first mutation, even if readback,
    // persistence or propagation subsequently fails.
    Future<void> expirePreviousWorkspace() async {
      final chain = _chains[groupId];
      if ((previous == null || !p.equals(stripWorkspaceInput(previous), setting)) && chain != null) {
        if (chain.expireCorrections()) onStepChanged?.call(groupId);
        await _expireHostCorrections(chain);
      }
    }
    if (created) await expirePreviousWorkspace();
    final error = sidecar.setWorkspace(groupId, setting);
    if (error != null && error.isNotEmpty) {
      throw GroupException(
        'workspace_unavailable',
        '组 "$groupId" 的上下文拒绝该工作路径（set_workspace）：$error',
      );
    }
    if (!created) await expirePreviousWorkspace();
    final readBack = sidecar.getWorkspace(groupId);
    final readPath = (readBack.workspace ?? '').trim();
    if (!readBack.ok || readPath.isEmpty) {
      throw GroupException(
        'workspace_unavailable',
        '组 "$groupId" 切换后读回的工作区${readBack.ok ? '为空串' : '失败（${readBack.code}）'}：'
            '拒绝把未生效的值写进库',
      );
    }

    // ② 落库（设置值 = 规范化后的用户输入），必须核对**恰好一行**。
    final updated = await sessionRepo.updateWorkspace(groupId, setting);
    if (updated != 1) {
      throw GroupException(
        'workspace_persist_failed',
        '上下文已切换到「$setting」，但没有更新到唯一既有行（实际更新 $updated 行，期望 1 行）：'
            '数据库里的工作路径未持久化（不假装成功）',
      );
    }

    // ③ 传播到所有在册成员实例的上下文（成员没有私有工作区）。
    final failures = <String>[];
    for (final member in await memberRepo.listByGroup(groupId)) {
      if (member.isRemoved) continue;
      final agent = agents.lookup(member.handle);
      if (agent == null) continue; // 还没建过实例：下一轮创建时直接用组值
      try {
        if (factory.templateUsesExternalProvider(member.templateName)) {
          // change `add-external-harness-agent` 13.3：外部成员没有 sidecar
          // 上下文，传播走 runner 接口；对它调 sidecar.set_workspace 只会
          // 得到 unknown_context。
          await agent.setWorkspace(setting);
        } else {
          // 上下文丢失时直接建对；已存在时 ensure 不覆盖，随后 set 显式改。
          await agent.ensureContext(defaultWorkspace: setting);
          final memberError = sidecar.setWorkspace(member.handle, setting);
          if (memberError != null && memberError.isNotEmpty) {
            throw GroupException('workspace_unavailable',
                '成员上下文拒绝该路径（set_workspace）：$memberError');
          }
        }
      } catch (e) {
        failures.add('${member.name}（${member.id}）：$e');
      }
    }
    if (failures.isNotEmpty) {
      throw GroupException(
        'workspace_propagation_failed',
        '组 "$groupId" 与数据库已切到「$setting」，但以下成员实例即时更新失败：'
            '${failures.join('；')} —— 它们会在下一轮开始前对齐到组工作区（不静默）',
      );
    }

    final reread = await sessionRepo.get(groupId);
    return reread ?? group.copyWith(workspace: setting);
  }

  /// 当前 / 最近一条链的只读快照；本进程内还没有链时返回 `status = idle`。
  ///
  /// 核心重启后自然回到 `idle`（本进程内语义，与 `group.view` 先例一致）。
  GroupChainSnapshot chainOf(String groupId) {
    final chain = _chains[groupId];
    if (chain == null) {
      return GroupChainSnapshot(
        groupId: groupId,
        status: 'idle',
        rounds: 0,
        steps: const [],
      );
    }
    return chain.snapshot();
  }

  /// 等该组当前链进入终态（测试夹具 / 内部收尾用；没有在跑的链立即完成）。
  ///
  /// 上界由调用方控制（测试侧按 design 推导公式给 `timeout`），这里不写产品上限。
  Future<void> waitForChain(String groupId) {
    final chain = _chains[groupId];
    return chain?.done.future ?? Future<void>.value();
  }

  Future<GroupChainSnapshot> resolveStep(
    String groupId,
    String stepId,
    String attemptId, {
    required bool retry,
  }) async {
    final group = await requireGroup(groupId);
    final members = await memberRepo.listByGroup(groupId);
    final chain = _chains[groupId];
    if (chain == null) return chainOf(groupId);
    if (chain.loopStarted && chain.status != 'running') await chain.done.future;
    // A retry claimed first marks the chain busy. A root change claimed first
    // completes its propagation before we decide whether this token survived.
    while (retry && _workspaceChanges.containsKey(groupId)) {
      await _workspaceChanges[groupId]!.future;
    }
    if (chain.hostEpoch != null) {
      return _resolveHostStep(chain, group, members, stepId, attemptId, retry: retry);
    }
    if (chain.loopStarted) return chain.snapshot();
    final index = chain.steps.indexWhere(
      (step) =>
          step._correction?.stepId == stepId &&
          step._correction?.attemptId == attemptId,
    );
    if (index < 0) return chain.snapshot();
    final step = chain.steps[index];
    final attempt = step._correction!;
    if (attempt.resolution != null) return chain.snapshot();
    final member = members
        .where((m) => m.id == step.memberId && !m.isRemoved)
        .firstOrNull;
    final runner = agents.lookup(attempt.member.handle);
    final resume = attempt.resume;
    if (member == null ||
        member.configRevision != attempt.member.configRevision ||
        runner == null ||
        !identical(runner, attempt.runner) ||
        (attempt.ownerRound && group.ownerMemberId != member.id)) {
      attempt.close('expired');
    } else if (!retry) {
      attempt.close('ended');
    } else if (resume != null) {
      // Claim the exact attempt before the next await. A simultaneous retry/end
      // observes the new version and cannot consume the continuation again.
      attempt.close('retrying');
      attempt.attemptId = const Uuid().v4();
      final previousStopReason = chain.stopReason;
      chain
        ..status = 'running'
        ..stopReason = null
        ..error = null
        ..cancelled = false
        ..loopStarted = true
        ..done = Completer<void>()
        ..runningMemberId = member.id
        ..currentAgent = runner;
      if (chain.parallel) chain.parallelRunningMemberIds.add(member.id);
      chain.runningAgents[member.id] = runner;
      _runningGroups.add(groupId);
      final task = chain.retryOrigins[attempt.stepId];
      chain.currentRequest = task;
      if (task != null) {
        task.settled = false;
        await task.store.setStatus('running');
      }
      onStepChanged?.call(groupId);
      unawaited(
        _resumeStep(chain, group, members, index, step, runner, resume, previousStopReason),
      );
      return chain.snapshot();
    }
    onStepChanged?.call(groupId);
    return chain.snapshot();
  }

  final _hostClaims = <String, Completer<void>>{};
  bool _hostSchedulingRequired = false;

  Future<GroupChainSnapshot> _resolveHostStep(
    _GroupExecutorState state,
    Session group,
    List<GroupMember> members,
    String stepId,
    String attemptId, {
    required bool retry,
  }) async {
    if (state.loopStarted || !identical(_chains[group.id], state) ||
        !state.hostPaused || _hostClaims.containsKey(group.id)) {
      return state.snapshot();
    }
    final index = state.steps.indexWhere((step) =>
        step._correction?.stepId == stepId && step._correction?.attemptId == attemptId);
    if (index < 0) return state.snapshot();
    final attempt = state.steps[index]._correction!;
    if (attempt.resolution != null) return state.snapshot();
    final member = members.where((member) => member.id == attempt.member.id && !member.isRemoved).firstOrNull;
    final runner = agents.lookup(attempt.member.handle);
    final resume = attempt.resume;
    if (member == null || member.configRevision != attempt.member.configRevision ||
        runner == null || !identical(runner, attempt.runner) || resume == null ||
        (attempt.ownerRound && group.ownerMemberId != member.id)) {
      attempt.close('expired');
      onStepChanged?.call(group.id);
      _pruneHostRequests(state);
      return state.snapshot();
    }
    final claim = Completer<void>();
    _hostClaims[group.id] = claim;
    try {
      final epoch = state.hostEpoch!;
      final control = HostGroupControl.open(group.id, epoch, resume: true);
      if (control == null) throw StateError('group_host_ended');
      state.hostPaused = false;
      Map<String, dynamic> reply;
      try {
        reply = await control.call('claim', {
          'stepId': stepId, 'attemptId': attemptId, 'retry': retry,
          'rosterRevision': state.hostRosterRevision,
        });
      } on StateError catch (error) {
        try {
          await control.close();
        } catch (_) {
          control.cancelTransport();
        }
        if (error.message != 'stale_group_attempt') rethrow;
        _expireHostRetries(state);
        return state.snapshot();
      }
      if (!retry) {
        attempt.close('ended');
        onStepChanged?.call(group.id);
        if (state.steps.any((step) => step._correction?.resolution == null && step._correction != null)) {
          await control.park();
          state.hostPaused = true;
        } else {
          await control.close();
        }
        _pruneHostRequests(state);
        return state.snapshot();
      }
      final lease = reply['lease'];
      if (lease is! Map<String, dynamic> || lease['groupId'] != group.id ||
          lease['chainEpoch'] != state.hostEpoch || lease['memberId'] != member.id ||
          lease['stepId'] != stepId || lease['attemptId'] == attemptId) {
        control.cancelTransport();
        throw StateError('Rust returned a mismatched group retry');
      }
      final entry = state.hostRequests[lease['requestId']];
      if (entry == null) {
        control.cancelTransport();
        throw StateError('Rust returned a retry for an unknown group request');
      }
      attempt.close('retrying');
      attempt.attemptId = lease['attemptId'] as String;
      state.hostSettledRequests.remove(entry.id);
      state
        ..hostControl = control
        ..status = 'running'
        ..stopReason = null
        ..error = null
        ..cancelled = false
        ..hostFailure = null
        ..done = Completer<void>();
      if (entry.task case final task?) {
        task.settled = false;
        try {
          await task.store.setStatus('running');
        } catch (error) {
          control.cancelTransport();
          state.hostControl = null;
          await _failChainFromException(state, error);
          await _finishExecutor(state);
          rethrow;
        }
      }
      _launchHostDispatch(state, group, control, lease, entry, member,
          resumeRunner: runner, resume: resume, replaceAt: index);
      onStepChanged?.call(group.id);
      _ensureExecutorRunning(state, group);
      return state.snapshot();
    } catch (_) {
      _expireHostRetries(state);
      rethrow;
    } finally {
      _hostClaims.remove(group.id);
      claim.complete();
    }
  }

  Future<void> _resumeStep(
    _GroupExecutorState chain,
    Session group,
    List<GroupMember> members,
    int index,
    GroupSendStep step,
    AgentRunner runner,
    Future<AgentRunResult> Function() resume,
    String? previousStopReason,
  ) async {
    final attempt = step._correction!;
    final before = AgentMeteringSnapshot.of(runner.metering);
    final generation = chain.requestsStarted;
    try {
      AgentRunResult result;
      try {
        result = await _runForTask(chain, step.memberId, chain.retryOrigins[attempt.stepId], resume);
      } catch (error) {
        result = AgentRunResult.failed(
          error: '$error',
          metering: AgentMeteringSnapshot.of(runner.metering),
        );
      } finally {
        chain.runningMemberId = null;
        chain.currentAgent = null;
        chain.parallelRunningMemberIds.remove(step.memberId);
        chain.runningAgents.remove(step.memberId);
      }
      final snapshot = runner.contextSnapshot;
      if (snapshot != null) _lastSnapshots[step.memberId] = snapshot;
      if (result.isProtocolExhausted) {
        _correctionRequests[result] = generation;
      }
      chain.steps[index] = _stepFor(
        attempt.member,
        step.source,
        forced: step.source != 'reaction',
        result: result,
        triggerSeq: step.triggerSeq,
        ownerRound: attempt.ownerRound,
        stepId: attempt.stepId,
        attemptId: attempt.attemptId,
      );
      await _recordTaskStep(chain, chain.steps[index]);
      if (chain.cancelled || result.isCancelled) {
        _cancelChain(chain);
      } else {
        final lastReacted = <String, int>{
          for (final previous in chain.steps)
            if (previous.triggerSeq != null)
              previous.memberId: previous.triggerSeq!,
        };
        if (attempt.ownerRound) {
          final after = AgentMeteringSnapshot.of(runner.metering);
          chain.ownerRoundFailedThisPlan = false;
          await _applyOwnerRoundResult(
            state: chain,
            group: group,
            owner: attempt.member,
            members: members.where((m) => !m.isRemoved).toList(),
            triggerSeq: step.triggerSeq!,
            result: result,
            failure: null,
            inputTokens: after.inputTokens - before.inputTokens,
            outputTokens: after.outputTokens - before.outputTokens,
            model: runner.modelName,
            lastReactedSeq: lastReacted,
          );
        }
        if (chain.queue.isNotEmpty ||
            (attempt.ownerRound &&
                !result.isFailed &&
                chain.routingOrder.isNotEmpty)) {
          if (chain.parallel) {
            await _executorLoopParallel(
              chain,
              group,
              lastReactedSeq: lastReacted,
            );
          } else {
            await _executorLoop(
              chain,
              group,
              lastReactedSeq: lastReacted,
              ownerWaveAlreadyCounted: attempt.ownerRound && !result.isFailed,
            );
          }
        } else if (result.isFailed && !attempt.ownerRound &&
            !chain.steps.any((s) => s.memberId != step.memberId && !s.isFailure && s.status != 'cancelled')) {
          _failChain(chain, result);
        } else {
          chain.status = 'completed';
          if (previousStopReason == 'round_cap') {
            chain.stopReason = 'round_cap';
          } else if (attempt.ownerRound && result.isFailed || result.publicMessage != null ||
              !group.reactionsEnabled) {
            chain.stopReason = 'no_members';
          } else {
            chain.stopReason = 'all_passed';
          }
        }
      }
    } catch (error) {
      await _failChainFromException(chain, error);
    } finally {
      await _finishExecutor(chain);
    }
  }

  /// 写一条用户公开消息（组服务路径：`author` 空、`public`），并做标题与事件。
  ///
  /// **只写一次**：开启态的每次发送由这里写（caller 之后用 `writeUserMessage:false`
  /// 跑成员轮），关闭态只有"仅 @mention"那条路径由这里写。
  Future<Message> _writeUserMessage(Session group, String text,
      {SendReceipt? receipt}) async {
    final message = await messageRepo.insert(
      receipt: receipt,
      sessionId: group.id,
      role: 'user',
      content: text,
      author: null,
      visibility: Message.visibilityPublic,
    );
    await sessionRepo.touch(group.id);
    // 事件不带 memberId（这条消息没有成员作者，不伪造身份）。
    onUserMessage?.call(group.id, message);
    final titleUpdated = await sessionRepo.updateTitleIfDefault(group.id, text);
    if (titleUpdated) {
      final fresh = await sessionRepo.get(group.id);
      onTitleChanged?.call(group.id, fresh?.title ?? '新组');
    }
    return message;
  }

  /// 群发送（**永不拒绝用户**；change `group-reactive-mode` R.8 / design D3 / D4 / D9）。
  ///
  /// 同步阶段只做：组/成员/参数校验、两个前置门、写一次用户消息（若有文本）与标题、
  /// 把请求放入该组**吸收式执行器**的队列并唤醒它，然后**立刻返回** `started`。
  /// 执行器在跑时新请求照常入队/被吸收（下一轮反应使用更新的触发），不返回 busy。
  Future<GroupSendOutcome> send({
    required String groupId,
    required String? memberId,
    String? text,
    SendReceipt? receipt,
  }) async {
    final group = await requireGroup(groupId);
    final rawText = text ?? '';
    final trimmed = rawText.trim();
    final members = await memberRepo.listByGroup(groupId);
    // `@显示名` 只解析**用户消息**（agent 公开回复里的 @ 只是正文，design D4）。
    final mentioned = trimmed.isEmpty
        ? const <String>[]
        : parseMentionedMemberIds(rawText, members);
    final speakerId =
        (memberId == null || memberId.trim().isEmpty) ? null : memberId;
    // 成员存在性 / 已移除先判（可归因错误，且不写行）。
    final speaker = speakerId == null
        ? null
        : _findActiveMember(members, speakerId, groupId: groupId);

    int? userSeq;
    int? visibilitySeq;
    // 模式判定（不写任何行；可归因错误）。
    if (group.reactionsEnabled) {
      if (speaker == null && trimmed.isEmpty) {
        throw const GroupException('no_trigger',
            '群发送既没有用户文本、也没有发言者（该组已开启自发反应）：'
                '没有可触发的公开消息，未写入任何消息');
      }
    } else {
      if (speaker == null && mentioned.isEmpty) {
        throw const GroupException('no_speaker',
            '群发送没有指定发言者，且消息里没有 @任何成员（该组已关闭自发反应）：'
                '没有可运行的成员，未写入任何消息');
      }
    }
    // 两个前置门只对「带 speaker 且不带文本」的定向轮成立（两态都适用）：
    // 空视图不发空 messages、本人 assistant 结尾不退化成 prefill。
    if (speaker != null && trimmed.isEmpty) {
      final agent = await ensureMemberAgent(speaker);
      await agent.assembleMemberView();
      await _assertDirectedGates(agent, speaker);
    }
    // 用户消息：**所有发送**都由组服务在返回前写一次（design D2）。
    if (trimmed.isNotEmpty) {
      final userMessage = await _writeUserMessage(group, rawText, receipt: receipt);
      userSeq = userMessage.seq;
      visibilitySeq = userSeq;
    } else {
      if (_hostSchedulingRequired || HostExecution.active != null) {
        visibilitySeq = await _latestPublicSeq(groupId);
      }
      await receipt?.acceptWithoutMessage();
    }

    // 入队 + 唤醒执行器（**不因执行器在跑而拒绝**）。请求按到达顺序入队；
    // 执行器在轮边界吸收它（更新触发、重置该用户触发的预算）。并行分支在等待在途
    // 回合时靠这个唤醒信号立刻吸收新消息（不让 30 分钟长任务拖住新触发）。
    // A terminal chain is still finalizing until its receipts are durable.
    // Wait before reusing the mutable executor state for a new chain.
    while (true) {
      if (_hostClaims[groupId] case final claim?) {
        await claim.future;
        continue;
      }
      final previous = _chains[groupId];
      if (previous != null && previous.status != 'running' && !previous.done.isCompleted) {
        await previous.done.future;
        continue;
      }
      break;
    }
    final executor = _executorFor(groupId, members);
    executor.expireCorrections();
    executor.requestsAccepted++;
    if (receipt != null) executor.receipts[receipt] = executor.requestsAccepted;
    final task = receipt == null
        ? null
        : _GroupTask(GroupTaskStore(groupId, receipt.clientSendId));
    if (task != null) {
      executor.tasks.add(task);
      if (userSeq != null) executor.origins[userSeq] = task;
    }
    if (!executor.loopStarted) {
      _hostSchedulingRequired |= HostExecution.active != null;
      executor.hostEpoch = _hostSchedulingRequired ? const Uuid().v4() : null;
    }
    executor.queue.add(_QueuedGroupRequest(
      id: const Uuid().v4(),
      ordinal: executor.requestsAccepted,
      members: members,
      task: task,
      receipt: receipt,
      speakerId: speaker?.id,
      mentioned: mentioned,
      userSeq: userSeq,
      visibilitySeq: visibilitySeq,
      reactionsEnabled: group.reactionsEnabled,
    ));
    _ensureExecutorRunning(executor, group);
    _wakeExecutor(executor);
    return GroupSendOutcome(status: 'started', triggerSeq: userSeq);
  }

  /// 取（或在上一轮运行已终态后重置）该组的执行器状态。
  _GroupExecutorState _executorFor(
      String groupId, List<GroupMember> members) {
    final participants = {
      for (final member in members)
        if (!member.isRemoved) member.id,
    };
    final existing = _chains[groupId];
    if (existing == null) {
      final created =
          _GroupExecutorState(groupId: groupId, participants: participants);
      _chains[groupId] = created;
      return created;
    }
    if (existing.status == 'running') return existing;
    // 上一次运行已终态：新请求开始**新一次运行**（steps 只属于一次执行器运行；
    // `group.chain` 的 `rounds` 是新用户触发的预算）。
    existing
      ..participants = participants
      ..tasks.clear()
      ..origins.clear()
      ..retryOrigins.clear()
      ..hostRequests.clear()
      ..hostSettledRequests.clear()
      ..hostStepRequests.clear()
      ..hostLeasedMembers.clear()
      ..hostFailure = null
      ..hostAdmitting = false
      ..hostPaused = false
      ..hostControl = null
      ..activeMemberTasks.clear()
      ..currentRequest = null
      ..requestsStarted = 0
      ..requestsAccepted = 0
      ..failedInMemberRound = false
      ..status = 'running'
      ..triggerSeq = null
      ..rounds = 0
      ..stopReason = null
      ..steps.clear()
      ..cancelled = false
      ..runningMemberId = null
      ..parallelRunningMemberIds.clear()
      ..parallel = false
      ..inFlight.clear()
      ..runningAgents.clear()
      ..wakeUp = null
      ..budgetExhausted = false
      ..successCount = 0
      ..failureCount = 0
      ..reactionStartCount = 0
      ..lastMemberId = null
      ..currentAgent = null
      ..ownerRoundInFlight = false
      ..waveMemberIds = const []
      ..ownerRoundRanThisPlan = false
      ..ownerRoundCapped = false
      ..ownerRoundFailedThisPlan = false
      ..error = null
      ..loopStarted = false
      ..maxRounds = kDefaultMaxReactionRounds
      ..reactionsEnabled = true
      ..pendingForcedIds = const []
      ..routedTriggerSeq = null
      ..routingSelection = null
      ..routingOrder = const []
      ..done = Completer<void>();
    // 路由决策只属于一次执行器运行（与 steps 同口径）。
    existing.routingDecisions.clear();
    return existing;
  }

  Future<void> _hostExecutorLoop(
    _GroupExecutorState state, Session group, HostGroupControl control,
  ) async {
    state.parallel = group.parallelEnabled;
    while (true) {
      final wake = state.wakeUp ??= Completer<void>();
      if (state.hostFailure case final failure?) throw failure;
      while (state.queue.isNotEmpty && !state.cancelled) {
        final entry = state.queue.first;
        final fresh = await sessionRepo.get(group.id) ?? group;
        if (state.cancelled) break;
        state.queue.removeAt(0);
        state.hostAdmitting = true;
        Map<String, dynamic> admitted;
        try {
          admitted = await control.call('admit', {
            'groupId': state.groupId,
            'requestId': entry.id,
            'clientSendId': ?entry.receipt?.clientSendId,
            'userSeq': ?entry.userSeq,
            'visibilitySeq': entry.visibilitySeq ?? 0,
            'rosterRevision': state.hostRosterRevision,
            'members': [
              for (final member in entry.members)
                if (!member.isRemoved && state.participants.contains(member.id))
                  {'id': member.id, 'configRevision': member.configRevision},
            ],
            'speakerId': ?entry.speakerId,
            'mentionedIds': entry.mentioned,
            'ownerId': ?fresh.ownerMemberId,
            'parallel': state.parallel,
            'reactionsEnabled': entry.reactionsEnabled,
            'maxRounds': fresh.maxRounds ?? kDefaultMaxReactionRounds,
          });
        } finally {
          state.hostAdmitting = false;
        }
        if (admitted['accepted'] != true) {
          throw StateError('Rust did not admit the group request');
        }
        state.hostRequests[entry.id] = entry;
        if (entry.task case final task?) {
          task.absorbed = true;
          await task.store.setStatus('running');
        }
      }
      final progress = await control.call('next', {});
      state.rounds = progress['rounds'] as int;
      state.triggerSeq = progress['triggerSeq'] as int?;
      for (final settled in (progress['settled'] as List).cast<Map<String, dynamic>>()) {
        await _settleHostRequest(state, settled);
      }
      _pruneHostRequests(state);
      final dispatches = (progress['dispatch'] as List).cast<Map<String, dynamic>>();
      for (final lease in dispatches) {
        final entry = state.hostRequests[lease['requestId']];
        if (entry == null || lease['groupId'] != state.groupId ||
            lease['chainEpoch'] != state.hostEpoch) {
          throw StateError('Rust returned a mismatched group dispatch');
        }
        final memberId = lease['memberId'] as String;
        final member = entry.members.firstWhere((member) => member.id == memberId && !member.isRemoved);
        _launchHostDispatch(state, group, control, lease, entry, member);
      }
      final status = progress['status'] as String;
      if (status != 'running' && state.inFlight.isEmpty && state.queue.isEmpty) {
        state.status = status;
        state.stopReason = progress['reason'] as String? ??
            (status == 'completed' ? 'no_members' : status);
        if (status == 'failed') {
          state.failedInMemberRound = true;
          state.error = state.steps.isEmpty ? null : state.steps.last.error;
        }
        if ((progress['retryable'] as int? ?? 0) > 0) {
          await control.park();
          state.hostPaused = true;
        } else {
          await control.close();
        }
        state.hostControl = null;
        return;
      }
      if (state.queue.isEmpty) await wake.future;
    }
  }

  Future<void> _settleHostRequest(
      _GroupExecutorState state, Map<String, dynamic> settled) async {
    final entry = state.hostRequests[settled['requestId']];
    if (entry == null) throw StateError('Rust settled an unknown group request');
    state.hostSettledRequests.add(entry.id);
    final status = settled['status'] as String;
    final reason = (settled['reason'] as String?) ?? status;
    await entry.task?.finish(status, reason);
    final receipt = entry.receipt;
    if (receipt == null || !state.receipts.containsKey(receipt)) return;
    final failures = state.steps.where((step) =>
        step.isFailure && state.hostStepRequests[step.stepId] == entry.id).toList();
    final paused = failures.isNotEmpty && failures.every((step) => step._correction != null);
    await receipt.finish(status == 'failed' ? 'failed' : 'completed', {
      'status': status == 'superseded' ? 'completed' : status,
      'stopReason': reason,
      'error': failures.isEmpty ? null : failures.last.error,
      if (status == 'failed')
        'reasonCode': paused ? 'protocol_corrections_exhausted' : 'group_execution_failed',
    });
    state.receipts.remove(receipt);
  }

  void _pruneHostRequests(_GroupExecutorState state) {
    final retryableRequests = <String>{
      for (final step in state.steps)
        if (step._correction case final attempt? when attempt.resolution == null)
          ?state.hostStepRequests[step.stepId],
    };
    final completed = state.hostSettledRequests.difference(retryableRequests);
    if (completed.isEmpty) return;
    state.hostRequests.removeWhere((id, _) => completed.contains(id));
    state.hostStepRequests.removeWhere((_, id) => completed.contains(id));
    state.hostSettledRequests.removeAll(completed);
  }

  void _expireHostRetries(_GroupExecutorState state) {
    state.hostPaused = false;
    if (state.expireCorrections()) onStepChanged?.call(state.groupId);
    _pruneHostRequests(state);
  }

  Future<int> _latestPublicSeq(String groupId) async {
    final db = await DatabaseService.database;
    final rows = await db.query('messages',
        columns: ['seq'],
        where: 'session_id = ? AND visibility = ?',
        whereArgs: [groupId, Message.visibilityPublic],
        orderBy: 'seq DESC',
        limit: 1);
    return (rows.firstOrNull?['seq'] as int?) ?? 0;
  }

  void _launchHostDispatch(
    _GroupExecutorState state,
    Session group,
    HostGroupControl control,
    Map<String, dynamic> lease,
    _QueuedGroupRequest entry,
    GroupMember member, {
    AgentRunner? resumeRunner,
    Future<AgentRunResult> Function()? resume,
    int? replaceAt,
  }) {
    if (!state.hostLeasedMembers.add(member.id)) {
      throw StateError('Rust dispatched a group member twice while active');
    }
    if (state.parallel) {
      state.parallelRunningMemberIds.add(member.id);
    } else {
      state.runningMemberId = member.id;
    }
    late final Future<void> turn;
    turn = _runHostDispatch(state, group, control, lease, entry, member,
        resumeRunner: resumeRunner, resume: resume, replaceAt: replaceAt)
        .catchError((Object error, StackTrace _) {
      state.hostFailure ??= error;
    }).whenComplete(() {
      state.inFlight.remove(turn);
      state.hostLeasedMembers.remove(member.id);
      state.parallelRunningMemberIds.remove(member.id);
      if (state.runningMemberId == member.id) state.runningMemberId = null;
      _wakeExecutor(state);
    });
    state.inFlight.add(turn);
  }

  Future<void> _runHostDispatch(
    _GroupExecutorState state,
    Session group,
    HostGroupControl control,
    Map<String, dynamic> lease,
    _QueuedGroupRequest entry,
    GroupMember member, {
    AgentRunner? resumeRunner,
    Future<AgentRunResult> Function()? resume,
    int? replaceAt,
  }) async {
    final mode = lease['mode'] as String;
    final forced = lease['forced'] as bool;
    final trigger = lease['triggerSeq'] as int?;
    final task = entry.task;
    int? durableSeq;
    Object? publicationFailure;
    final publication = GroupPublicationGuard(
      groupId: group.id,
      memberId: member.id,
      prepare: () async => (await control.call('preparePublication', {'lease': lease}))['allowed'] == true,
      validate: (txn) async {
        final members = await txn.query('group_members', where: 'id = ? AND group_session_id = ?',
            whereArgs: [member.id, group.id], limit: 1);
        if (members.isEmpty || GroupMember.fromRow(members.single).configRevision != member.configRevision) {
          return false;
        }
        if (mode != 'owner') return true;
        final groups = await txn.query('sessions', columns: ['owner_member_id'], where: 'id = ?',
            whereArgs: [group.id], limit: 1);
        return groups.firstOrNull?['owner_member_id'] == member.id;
      },
      acknowledge: (seq) async {
        durableSeq = seq;
        try {
          await control.call('ackPublication', {'lease': lease, 'publicSeq': ?seq});
        } catch (error) {
          publicationFailure = error;
        }
      },
    );
    if (task != null) task.inFlight++;
    try {
      AgentRunResult result;
      try {
        result = await runZoned(
          () async {
            if (state.cancelled) return const AgentRunResult.cancelled(metering: _emptyGroupMetering);
            if (resume != null && resumeRunner != null) {
              final before = AgentMeteringSnapshot.of(resumeRunner.metering);
              state.runningAgents[member.id] = resumeRunner;
              state.currentAgent = resumeRunner;
              try {
                return await _runForTask(state, member.id, task, resume);
              } finally {
                state.runningAgents.remove(member.id);
                if (state.runningAgents.isEmpty) state.currentAgent = null;
                if (resumeRunner.contextSnapshot case final snapshot?) {
                  _lastSnapshots[member.id] = snapshot;
                }
                if (mode == 'owner') {
                  final after = AgentMeteringSnapshot.of(resumeRunner.metering);
                  state.ownerRoundInputTokens = after.inputTokens - before.inputTokens;
                  state.ownerRoundOutputTokens = after.outputTokens - before.outputTokens;
                  state.ownerRoundModel = resumeRunner.modelName;
                }
              }
            }
            return _runMemberRound(
              group: group,
              member: member,
              chain: state,
              reaction: mode != 'ordinary',
              mustRespond: forced,
              writeUserMessage: false,
              groupRoute: mode == 'owner',
            );
          },
          zoneValues: {
            #parallelTask: true,
            #groupRequest: task,
            #aliasGroupVisibilitySeq: lease['visibilitySeq'],
            GroupPublicationGuard.zoneKey: publication,
          },
        );
      } catch (error) {
        result = state.cancelled
            ? const AgentRunResult.cancelled(metering: _emptyGroupMetering)
            : AgentRunResult.failed(error: '$error', metering: _emptyGroupMetering);
      }
      if (result.isProtocolExhausted) _correctionRequests[result] = entry.ordinal;
      final step = _stepFor(
        member,
        lease['source'] as String,
        forced: forced,
        result: result,
        triggerSeq: trigger,
        ownerRound: mode == 'owner',
        stepId: lease['stepId'] as String,
        attemptId: lease['attemptId'] as String,
        committedSeq: durableSeq,
      );
      state.hostStepRequests[lease['stepId'] as String] = entry.id;
      List<String>? routeIds;
      if (mode == 'owner' && trigger != null && !result.isFailed && !result.isCancelled) {
        await _applyOwnerRoundResult(
          state: state,
          group: group,
          owner: member,
          members: entry.members,
          triggerSeq: trigger,
          result: result,
          failure: null,
          inputTokens: state.ownerRoundInputTokens,
          outputTokens: state.ownerRoundOutputTokens,
          model: state.ownerRoundModel,
          lastReactedSeq: <String, int>{},
        );
        if (!state.cancelled) routeIds = state.routingOrder;
      }
      if (replaceAt != null) {
        state.steps[replaceAt] = step;
        await _recordTaskStep(state, step, hostTask: entry);
      } else {
        await _addStep(state, step, hostTask: entry);
      }
      if (publicationFailure case final failure?) throw failure;
      await control.call('complete', {
        'lease': lease,
        'status': step.status,
        'routeIds': ?routeIds,
        if (step._correction?.resolution == null && step._correction != null) 'retryable': true,
      });
    } finally {
      if (task != null) task.inFlight--;
    }
  }

  /// 启动执行器循环（若还没在跑）：异常必须写进链状态（`failed`），不能变成未处理
  /// 异常；无论怎么结束都要进入终态、释放忙碌状态并发 `group.chain.completed`。
  ///
  /// change `group-parallel-reactions` D2 / D8：**按组的 `parallel_enabled` 分流**——
  /// 关闭时走既有串行循环（[`_executorLoop`] 逐字不动），开启时走事件驱动并行分支。
  void _ensureExecutorRunning(_GroupExecutorState state, Session group) {
    if (state.loopStarted) return;
    state.loopStarted = true;
    _runningGroups.add(state.groupId);
    // `Future(...)` 把循环推到下一个事件循环再开始：`send` 一定先返回 `started`。
    Future<void>(() async {
      try {
        if (state.hostEpoch case final epoch?) {
          if (state.cancelled && state.hostControl == null) {
            state.status = 'cancelled';
            state.stopReason = 'cancelled';
            return;
          }
          final control = state.hostControl ??= HostGroupControl.open(state.groupId, epoch);
          if (control == null) throw StateError('group_host_ended');
          await _hostExecutorLoop(state, group, control);
        } else if (group.parallelEnabled) {
          await _executorLoopParallel(state, group);
        } else {
          await _executorLoop(state, group);
        }
      } catch (error) {
        if (state.hostEpoch != null) state.hostFailure ??= error;
        if (state.hostControl case final control?) {
          state.expireCorrections();
          control.cancelTransport();
          state.hostControl = null;
          for (final agent in state.runningAgents.values.toList()) {
            agent.cancel();
          }
          await Future.wait(state.inFlight.toList());
        }
        await _failChainFromException(state, error);
      } finally {
        await _finishExecutor(state);
      }
    });
  }

  /// 叫醒并行执行器去吸收新排队请求（串行循环不等待唤醒信号，调用无副作用）。
  void _wakeExecutor(_GroupExecutorState state) {
    final wake = state.wakeUp;
    if (wake == null || wake.isCompleted) return;
    state.wakeUp = null;
    wake.complete();
  }

  /// A trigger displaced by a later message can finish before the shared chain.
  Future<void> _settleDisplaced(_GroupExecutorState state, int? triggerSeq) async {
    final current = state.origin(triggerSeq);
    for (final task in state.tasks.toList()) {
      if (task.settled || !task.absorbed || task.inFlight != 0 ||
          identical(task, current)) {
        continue;
      }
      await task.finish(task.started ? 'completed' : 'superseded',
          task.started ? 'trigger_advanced' : 'superseded');
    }
  }

  GroupTaskStore? taskForMember(String groupId, String memberId) =>
      _chains[groupId]?.activeMemberTasks[memberId]?.store;

  Future<AgentRunResult> _runForTask(_GroupExecutorState? state, String memberId,
      _GroupTask? task, Future<AgentRunResult> Function() run) async {
    if (task == null || state == null) return run();
    task.started = true;
    state.activeMemberTasks[memberId] = task;
    try {
      return await runZoned(run, zoneValues: {GroupTaskStore.zoneKey: task.store});
    } finally {
      state.activeMemberTasks.remove(memberId);
    }
  }

  /// 并行分支：等任一在途回合完成或新请求排队。
  Future<void> _waitForParallelEvent(_GroupExecutorState state) async {
    final wake = Completer<void>();
    state.wakeUp = wake;
    final waiting = <Future<void>>[...state.inFlight, wake.future];
    try {
      await Future.any(waiting);
    } finally {
      if (identical(state.wakeUp, wake)) state.wakeUp = null;
    }
  }

  /// 吸收式执行器主循环（R.8 / design D3）。
  ///
  /// 顺序钉死：**先看队列有没有新用户请求 → 再规划可反应成员 → 最后查上限**。
  /// 队列里有请求时先吸收它（更新触发、`rounds = 0`），所以「本轮本该自然停」不会被
  /// 误报成 `round_cap`，用户连发消息也能立刻获得新预算。
  Future<void> _executorLoop(
      _GroupExecutorState state, Session group, {Map<String, int>? lastReactedSeq,
          bool ownerWaveAlreadyCounted = false}) async {
    final allMembers = await memberRepo.listByGroup(state.groupId);
    final chainMembers = [
      for (final member in allMembers)
        if (state.participants.contains(member.id) && !member.isRemoved) member,
    ];
    lastReactedSeq ??= <String, int>{};
    var triggerSeq = state.triggerSeq;
    String? triggerAuthor;
    var lastRoundHadReplies = false;

    while (true) {
      if (state.cancelled) {
        _cancelChain(state);
        return;
      }

      await _settleDisplaced(state, triggerSeq);
      // ① 吸收排队中的用户请求（按到达顺序，定向 / mention 请求逐条执行）。
      if (state.queue.isNotEmpty) {
        final request = state.queue.removeAt(0);
        ownerWaveAlreadyCounted = false;
        state.requestsStarted++;
        state.currentRequest = request.task;
        request.task?.absorbed = true;
        await request.task?.store.setStatus('running');
        final fresh = await sessionRepo.get(state.groupId) ?? group;
        state.maxRounds = fresh.maxRounds ?? kDefaultMaxReactionRounds;
        state.reactionsEnabled = request.reactionsEnabled;
        state.rounds = 0;
        lastRoundHadReplies = false;
        state.pendingForcedIds = List<String>.from(request.mentioned);
        triggerAuthor = null;
        triggerSeq = request.userSeq;
        state.triggerSeq = triggerSeq;

        // 安静态：speaker 普通轮 + mention 强制轮；没有反应轮。
        if (!request.reactionsEnabled) {
          final ok = await _runQuietRequest(
            state: state,
            group: group,
            members: allMembers,
            request: request,
          );
          if (!ok) return;
          continue;
        }

        // 开启态：speaker 定向轮先跑（强制轮），随后其公开回复成为首触发；
        // 若 speaker 没产生公开回复，触发保持该用户消息 seq（@mention 仍有机会）。
        final speakerId = request.speakerId;
        if (speakerId != null) {
          final speaker =
              _findActiveMember(allMembers, speakerId, groupId: state.groupId);
          final result = await _runMemberRound(
            group: group,
            member: speaker,
            chain: state,
            reaction: true,
            mustRespond: true,
            writeUserMessage: false,
          );
          await _addStep(
            state,
            _stepFor(speaker, 'speaker',
                forced: true, result: result, triggerSeq: request.userSeq),
          );
          if (result.isFailed) {
            _failChain(state, result);
            return;
          }
          if (result.isCancelled || state.cancelled) {
            _cancelChain(state);
            return;
          }
          // 它已经对这条用户消息做过响应（即使 pass=true / 空 message）。
          if (request.userSeq != null) {
            lastReactedSeq[speaker.id] = request.userSeq!;
          }
          final publicSeq = result.publicMessage?.seq;
          if (publicSeq != null) {
            triggerSeq = publicSeq;
            triggerAuthor = speaker.id;
            state.triggerSeq = publicSeq;
          }
        }
        continue;
      }

      // ② 队列空：安静态没有反应轮可跑，直接终态。
      if (!state.reactionsEnabled) {
        state.status = 'completed';
        state.stopReason = 'no_members';
        return;
      }
      if (triggerSeq == null) {
        state.status = 'completed';
        state.stopReason =
            _stopReasonWithoutResponders(state.rounds, lastRoundHadReplies);
        return;
      }

      // ③ 规划可反应成员（先规划；有群主时先收窄候选，change `group-smart-routing` D3）。
      final responders = await _planRoutedRound(
        state: state,
        group: group,
        members: chainMembers,
        triggerSeq: triggerSeq,
        triggerAuthor: triggerAuthor,
        lastReactedSeq: lastReactedSeq,
        forcedMemberIds: state.pendingForcedIds,
      );
      state.pendingForcedIds = const [];
      if (state.cancelled) {
        // 规划期间被取消（例如群主轮在途被 `_stopChain` 取消）：不记决策、不再起跑。
        _cancelChain(state);
        return;
      }
      if (state.ownerRoundCapped) {
        state.status = 'completed';
        state.stopReason = 'round_cap';
        return;
      }
      if (responders.isEmpty) {
        // 群主轮跑过但这一波无人可跑：群主轮所在的一轮也要计 1（串行口径）。
        if (state.ownerRoundRanThisPlan) state.rounds += 1;
        if (state.ownerRoundFailedThisPlan) {
          // 11.5/11.6：群主轮失败 ⇒ 本轮零接话，链 completed/no_members（不 failed）。
          // 若队列里还有下一条触发，继续跑它（群主下一轮照常再试）。
          if (state.queue.isNotEmpty) continue;
          state.status = 'completed';
          state.stopReason = 'no_members';
          return;
        }
        state.status = 'completed';
        state.stopReason = _plannedEmptyStopReason(state,
            lastRoundHadReplies: lastRoundHadReplies);
        return;
      }
      if (state.ownerRoundRanThisPlan) {
        // 群主轮与这一波成员同属本轮（串行：群主轮所在的一轮计 1）——不再额外计。
        state.ownerRoundRanThisPlan = false;
      }

      // ④ 再查上限：队列已在上面处理过，所以这里该报 round_cap 就是真的到顶。
      if (!ownerWaveAlreadyCounted && state.rounds >= state.maxRounds) {
        state.status = 'completed';
        state.stopReason = 'round_cap';
        return;
      }

      if (!ownerWaveAlreadyCounted) state.rounds += 1;
      ownerWaveAlreadyCounted = false;
      lastRoundHadReplies = false;
      int? roundLastSeq;
      String? roundLastAuthor;
      for (final target in responders) {
        if (state.cancelled) {
          _cancelChain(state);
          return;
        }
        lastReactedSeq[target.member.id] = triggerSeq;
        final result = await _runMemberRound(
          group: group,
          member: target.member,
          chain: state,
          reaction: true,
          mustRespond: target.forced,
          writeUserMessage: false,
        );
        state.waveMemberIds = List<String>.unmodifiable(
            state.waveMemberIds.where((id) => id != target.member.id));
        await _addStep(
          state,
          _stepFor(
            target.member,
            target.forced ? 'mention' : 'reaction',
            forced: target.forced,
            result: result,
            triggerSeq: triggerSeq,
          ),
        );
        if (result.isFailed && !target.groupRoute) {
          _failChain(state, result);
          return;
        }
        if (result.isFailed && target.groupRoute) {
          // 群主轮失败只降级（决策已记 fallback），不把链标 failed。
          continue;
        }
        if (result.isCancelled || state.cancelled) {
          _cancelChain(state);
          return;
        }
        final publicSeq = result.publicMessage?.seq;
        if (publicSeq != null) {
          lastRoundHadReplies = true;
          roundLastSeq = publicSeq;
          roundLastAuthor = target.member.id;
        }
      }
      // 轮末最后一条公开消息决定下一触发（没有新公开消息 ⇒ 下一轮规划为空 ⇒ 停）。
      if (roundLastSeq != null) {
        triggerSeq = roundLastSeq;
        triggerAuthor = roundLastAuthor;
        state.triggerSeq = roundLastSeq;
      }
    }
  }

  /// 并行分支的事件驱动执行器（change `group-parallel-reactions` D2 / D3 / D4 / D5）。
  ///
  /// 口径与串行分支的差异（串行代码在 [`_executorLoop`]，**逐字不动**）：
  ///   - 规划：取"最新未反应公开 seq"（`triggerSeq`，每次成员产生公开回复就前移），
  ///     选出空闲可反应成员**立即起跑**，不等其他成员；
  ///   - 完成：在途回合结束时记 `lastReactedSeq`、按**完成顺序**落 step（带 memberId）、
  ///     前移触发、重规划；没有轮末屏障；
  ///   - 预算（D4）：`maxRounds` 是**新反应启动预算**——每个自愿反应成员起跑消耗 1，
  ///     耗尽只停新启动、在途 MUST 跑完（自动预算绝不取消在途），drain 完 `round_cap`；
  ///     定向 / 点名轮不计数、不被拦截；
  ///   - 失败（D5）：成员轮硬失败只记该成员 failed（`turn.failed` 已由 `_addStep` 发），
  ///     不中止整链、不把它的 `Error: …` 行当新刺激；全员失败（无任何成功）才 failed；
  ///   - quiescent：无可起跑 + 无在途 + 无未反应新消息 ⇒ `all_passed` 收尾。
  ///
  /// 吸收 / 队列语义与串行相同（`group.send` 永不 busy；新请求在事件边界吸收、重置预算）。
  Future<void> _executorLoopParallel(
      _GroupExecutorState state, Session group, {Map<String, int>? lastReactedSeq}) async {
    state.parallel = true;
    final allMembers = await memberRepo.listByGroup(state.groupId);
    final chainMembers = [
      for (final member in allMembers)
        if (state.participants.contains(member.id) && !member.isRemoved) member,
    ];
    lastReactedSeq ??= <String, int>{};
    var triggerSeq = state.triggerSeq;
    String? triggerAuthor;
    var forcedIds = List<String>.from(state.pendingForcedIds);
    state.pendingForcedIds = const [];

    void advanceTrigger(int publicSeq, String authorId) {
      triggerSeq = publicSeq;
      triggerAuthor = authorId;
      state.triggerSeq = publicSeq;
    }

    while (true) {
      if (state.cancelled) {
        // 等全部在途回合收尾（取消只让它们尽快返回，不丢弃它们的步骤记录），
        // 再进入终态：`group.chain` 不会带着"仍在跑"的假象进入 cancelled。
        if (state.inFlight.isNotEmpty) {
          await Future.wait(List<Future<void>>.of(state.inFlight));
        }
        _cancelChain(state);
        return;
      }

      await _settleDisplaced(state, triggerSeq);
      // ① 吸收排队中的用户请求（与串行同口径：更新触发、重置该用户触发的预算）。
      if (state.queue.isNotEmpty) {
        final request = state.queue.removeAt(0);
        state.requestsStarted++;
        state.currentRequest = request.task;
        request.task?.absorbed = true;
        await request.task?.store.setStatus('running');
        final fresh = await sessionRepo.get(state.groupId) ?? group;
        state.maxRounds = fresh.maxRounds ?? kDefaultMaxReactionRounds;
        state.reactionsEnabled = request.reactionsEnabled;
        state.rounds = 0;
        state.budgetExhausted = false;
        triggerAuthor = null;
        triggerSeq = request.userSeq;
        state.triggerSeq = triggerSeq;
        forcedIds = List<String>.from(request.mentioned);
        state.pendingForcedIds = forcedIds;

        // 安静态：串行语义（speaker 普通轮 + mention 强制轮），不进入并行规划。
        if (!request.reactionsEnabled) {
          final ok = await _runQuietRequest(
            state: state,
            group: group,
            members: allMembers,
            request: request,
          );
          if (!ok) return;
          continue;
        }

        // 开启态：speaker 定向轮**立即起跑**（强制轮，不计数）；其余成员由下面的
        // 规划按"空闲即起跑"并行起跑 —— 它们可能在 speaker 回复前就开始反应用户
        // 消息（并行语义），speaker 的公开回复到达后成为更新的触发，下轮再 catch-up。
        final speakerId = request.speakerId;
        if (speakerId != null) {
          final speaker =
              _findActiveMember(allMembers, speakerId, groupId: state.groupId);
          _startParallelRound(
            state: state,
            group: group,
            member: speaker,
            source: 'speaker',
            forced: true,
            reactToSeq: request.userSeq,
            lastReactedSeq: lastReactedSeq,
            onPublicSeq: advanceTrigger,
          );
        }
        continue;
      }

      // ② 队列空：安静态没有反应轮可跑，直接终态（与串行同一条出口）。
      if (!state.reactionsEnabled) {
        state.status = 'completed';
        state.stopReason = 'no_members';
        return;
      }
      if (triggerSeq == null) {
        // speaker-only 定向轮可能在途（还没有公开回复作为触发）：等它收尾。
        if (state.parallelRunningMemberIds.isNotEmpty) {
          await _waitForParallelEvent(state);
          continue;
        }
        _finishParallelQuiescent(state);
        return;
      }

      // ③ 规划：最新未反应公开 seq → 空闲可反应成员（在途的排除，避免重复起跑）。
      // 有群主时**先收窄候选**（change `group-smart-routing` D3 / D8）：并行规划只从
      // 群主路由选中的子集里取人，MUST NOT 绕过路由按「空闲即起跑」全员起跑。
      final currentTrigger = triggerSeq!;
      final responders = await _planRoutedRound(
        state: state,
        group: group,
        members: chainMembers,
        triggerSeq: currentTrigger,
        triggerAuthor: triggerAuthor,
        lastReactedSeq: lastReactedSeq,
        forcedMemberIds: forcedIds,
      );
      forcedIds = const [];
      state.pendingForcedIds = const [];
      if (state.cancelled) {
        // 规划期间被取消（路由轮在途被取消）：回到循环顶部，等全部在途收尾后标 cancelled。
        continue;
      }

      final toStart = <ReactionTarget>[];
      for (final target in responders) {
        if (state.parallelRunningMemberIds.contains(target.member.id)) continue;
        if (!target.forced) {
          // 预算闸新不闸旧（D4）：定向 / 点名轮不计数、不被拦截。
          if (state.budgetExhausted || state.rounds >= state.maxRounds) {
            state.budgetExhausted = true;
            continue;
          }
          state.rounds += 1;
        }
        // 起跑计数用于区分"首轮无人可反应（no_members）"与"跑过但全沉默
        // （all_passed）"；定向 / 点名轮也证明真的起跑过（只是不占预算）。
        state.reactionStartCount += 1;
        toStart.add(target);
      }

      if (toStart.isNotEmpty) {
        for (final target in toStart) {
          _startParallelRound(
            state: state,
            group: group,
            member: target.member,
            source: target.forced ? 'mention' : 'reaction',
            forced: target.forced,
            reactToSeq: currentTrigger,
            lastReactedSeq: lastReactedSeq,
            onPublicSeq: advanceTrigger,
            groupRoute: target.groupRoute,
          );
        }
        continue;
      }

      // ④ quiescent：无可起跑且无在途 ⇒ 收敛。还有在途就等事件（完成 / 新请求）。
      if (state.parallelRunningMemberIds.isEmpty) {
        // 群主路由选空 ⇒ 链以 all_passed 收尾（spec「路由选空即自然收敛」），
        // 不用 `no_members` 冒充「没人可反应」——路由已经给了结论。
        final selection = state.routingSelection;
        if (selection != null && selection.isEmpty) {
          state.status = 'completed';
          state.stopReason = 'all_passed';
          return;
        }
        _finishParallelQuiescent(state);
        return;
      }
      await _waitForParallelEvent(state);
    }
  }

  /// 并行分支：起跑一个成员回合（不等待）。完成时按**完成顺序**落 step、记
  /// `lastReactedSeq`、推进触发，并在 finally 里释放在途登记（D2）。
  ///
  /// [reactToSeq] 是这一回合"算作回应了哪条公开 seq"（speaker-only 定向轮为 null，
  /// 此时不记 `lastReactedSeq`）。
  void _startParallelRound({
    required _GroupExecutorState state,
    required Session group,
    required GroupMember member,
    required String source,
    required bool forced,
    required int? reactToSeq,
    required Map<String, int> lastReactedSeq,
    required void Function(int publicSeq, String authorId) onPublicSeq,
    bool groupRoute = false,
  }) {
    if (!state.parallelRunningMemberIds.contains(member.id)) {
      state.parallelRunningMemberIds.add(member.id);
    }
    final gate = Completer<void>();
    state.inFlight.add(gate.future);
    final origin = state.origin(reactToSeq);
    if (origin != null) origin.inFlight++;
    unawaited(runZoned(() async {
      try {
        final result = await _runMemberRound(
          group: group,
          member: member,
          chain: state,
          reaction: true,
          mustRespond: forced,
          writeUserMessage: false,
          groupRoute: groupRoute,
        );
        final step = _stepFor(member, source,
            forced: forced, result: result, triggerSeq: reactToSeq, ownerRound: groupRoute);
        if (groupRoute && result.isFailed) {
          // 群主失败是内部编排失败：只落 steps、不发 `turn.failed`（用户不需要看到）。
          await _addStep(state, step, notifyFailure: false);
        } else {
          await _addStep(state, step);
        }
        if (result.isCancelled || state.cancelled) {
          // 取消由执行器循环统一收尾（它会把整链标 cancelled）。
          state.cancelled = true;
          return;
        }
        if (groupRoute) {
          // 群主合并轮：记决策 / selection / wave；群主的公开回复**不推进触发**
          // （它是本波的一部分，触发由被点名成员的回复推进），避免自触发循环。
          // 失败不记决策、不降级、不计入 failureCount（11.5/11.6）。
          await _applyOwnerRoundResult(
            state: state,
            group: group,
            owner: member,
            members: await memberRepo.listByGroup(state.groupId),
            triggerSeq: reactToSeq!,
            result: result,
            failure: null,
            inputTokens: state.ownerRoundInputTokens,
            outputTokens: state.ownerRoundOutputTokens,
            model: state.ownerRoundModel,
            lastReactedSeq: lastReactedSeq,
          );
          return;
        }
        if (result.isFailed) {
          // 失败隔离（D5）：只记该成员 failed；它的 `Error: …` 公开行**不推进触发**，
          // 因此不会成为新刺激。其他在途成员不受影响。
          state.failureCount += 1;
        } else {
          state.successCount += 1;
          final publicSeq = result.publicMessage?.seq;
          if (publicSeq != null) onPublicSeq(publicSeq, member.id);
        }
      } catch (error) {
        // 成员轮抛出（工作区对齐 / 装配失败等）：同样只算该成员失败，不中止整链。
        final step = GroupSendStep(
          memberId: member.id,
          source: source,
          status: 'failed',
          triggerSeq: reactToSeq,
          error: '$error',
        );
        if (groupRoute) {
          await _addStep(state, step, notifyFailure: false);
          await _applyOwnerRoundResult(
            state: state,
            group: group,
            owner: member,
            members: await memberRepo.listByGroup(state.groupId),
            triggerSeq: reactToSeq!,
            result: null,
            failure: error,
            inputTokens: 0,
            outputTokens: 0,
            model: '',
            lastReactedSeq: lastReactedSeq,
          );
        } else {
          state.failureCount += 1;
          await _addStep(state, step);
        }
      } finally {
        if (reactToSeq != null) lastReactedSeq[member.id] = reactToSeq;
        state.waveMemberIds = List<String>.unmodifiable(
            state.waveMemberIds.where((id) => id != member.id));
        state.parallelRunningMemberIds.remove(member.id);
        if (origin != null) origin.inFlight--;
        state.inFlight.remove(gate.future);
        if (!gate.isCompleted) gate.complete();
        _wakeExecutor(state);
      }
    }, zoneValues: {#groupRequest: origin, #parallelTask: true}));
  }

  /// 并行分支的终态判定（quiescent 出口；D4 / D5）。
  ///
  /// 优先级：全员失败（failed）→ 预算耗尽（round_cap）→ 没有起跑过反应成员
  /// （no_members）→ all_passed。**部分失败**落在 all_passed / round_cap 上，
  /// 失败成员已由 steps 的 `failed` 步骤与 `turn.failed` 事件可辨（D5）。
  void _finishParallelQuiescent(_GroupExecutorState state) {
    state.status = 'completed';
    if (state.ownerRoundFailedThisPlan) {
      // 11.5/11.6：群主轮失败 ⇒ 本轮零接话、链 completed/no_members（不 failed、
      // 不降级；steps 里已有 failed 步骤 + 核心日志）。
      state.stopReason = 'no_members';
      return;
    }
    if (state.failureCount > 0 && state.successCount == 0) {
      state.failedInMemberRound = true;
      state.status = 'failed';
      state.stopReason = 'failed';
      state.error = '全部参与成员都失败了（${state.failureCount} 名成员硬失败、'
          '没有任何成员成功完成）：链以 failed 收尾';
      return;
    }
    if (state.budgetExhausted) {
      state.stopReason = 'round_cap';
      return;
    }
    if (state.reactionStartCount == 0) {
      state.stopReason = 'no_members';
      return;
    }
    state.stopReason = 'all_passed';
  }

  /// 安静态的一条用户请求：speaker 普通轮 + 按点名顺序的 mention 强制轮。
  ///
  /// 返回 false 表示已经进入 failed / cancelled（调用方直接返回）。
  Future<bool> _runQuietRequest({
    required _GroupExecutorState state,
    required Session group,
    required List<GroupMember> members,
    required _QueuedGroupRequest request,
  }) async {
    final speakerId = request.speakerId;
    if (speakerId != null) {
      final speaker =
          _findActiveMember(members, speakerId, groupId: state.groupId);
      final result = await _runMemberRound(
        group: group,
        member: speaker,
        chain: state,
        reaction: false,
        mustRespond: false,
        writeUserMessage: false,
      );
      await _addStep(
        state,
        _stepFor(speaker, 'speaker',
            forced: false, result: result, triggerSeq: request.userSeq),
      );
      if (result.isFailed) {
        _failChain(state, result);
        return false;
      }
      if (result.isCancelled || state.cancelled) {
        _cancelChain(state);
        return false;
      }
    }
    for (final id in request.mentioned) {
      if (state.cancelled) {
        _cancelChain(state);
        return false;
      }
      final member = _findActiveMember(members, id, groupId: state.groupId);
      final result = await _runMemberRound(
        group: group,
        member: member,
        chain: state,
        reaction: true,
        mustRespond: true,
        writeUserMessage: false,
      );
      await _addStep(
        state,
        _stepFor(member, 'mention',
            forced: true, result: result, triggerSeq: request.userSeq),
      );
      if (result.isFailed) {
        _failChain(state, result);
        return false;
      }
      if (result.isCancelled || state.cancelled) {
        _cancelChain(state);
        return false;
      }
    }
    return true;
  }

  GroupMember _findActiveMember(List<GroupMember> members, String id,
      {required String groupId}) {
    for (final member in members) {
      if (member.id != id) continue;
      if (member.isRemoved) {
        throw GroupException(
            'member_removed', '成员 "${member.name}"（${member.id}）已被移除：不能发言');
      }
      return member;
    }
    throw GroupException('member_not_found', '组 "$groupId" 里没有成员 "$id"');
  }

  /// 没有可反应成员时的 `stopReason` 映射（design D3）：
  /// 首轮就无人 ⇒ `no_members`；末轮有回复但无人可接 ⇒ `no_members`；否则全 PASS。
  ///
  /// 有群主且本轮路由**选空**是例外：规范要求「路由返回空数组且无 mention ⇒ 链以
  /// `all_passed` 收尾」（change `group-smart-routing` 的 ADDED 要求）。
  String _plannedEmptyStopReason(_GroupExecutorState state,
      {bool lastRoundHadReplies = false}) {
    final selection = state.routingSelection;
    if (selection != null && selection.isEmpty) return 'all_passed';
    return _stopReasonWithoutResponders(state.rounds, lastRoundHadReplies);
  }

  String _stopReasonWithoutResponders(int rounds, bool lastRoundHadReplies) {
    if (rounds == 0) return 'no_members';
    return lastRoundHadReplies ? 'no_members' : 'all_passed';
  }

  /// 规划一轮反应：有群主时先跑/启动**群主合并轮**（判断 + 发言同体），再用它给出的
  /// `members`（过滤自点名后）收窄候选；mention 点名强制并入、排最前。
  ///
  /// 串行：群主轮在规划里**同步**跑完（串行本就没有并行可破），随后本批成员照常跑，
  /// 整批计 1 轮（群主轮所在的一轮计 1）。并行：群主轮作为**一个成员回合**起跑，
  /// 完成时回填 selection/order，循环下一圈据此起跑被点名成员（不阻塞其他成员）。
  Future<List<ReactionTarget>> _planRoutedRound({
    required _GroupExecutorState state,
    required Session group,
    required List<GroupMember> members,
    required int triggerSeq,
    required String? triggerAuthor,
    required Map<String, int> lastReactedSeq,
    List<String> forcedMemberIds = const [],
  }) async {
    state.ownerRoundRanThisPlan = false;
    state.ownerRoundCapped = false;
    if (state.routedTriggerSeq != triggerSeq) {
      // 新触发：上一条触发的失败标记不带过来；同一条触发重规划时保留（零接话）。
      state.ownerRoundFailedThisPlan = false;
    }
    if (group.ownerMemberId == null) {
      // 无群主：既有路径逐字不动（不建群主轮、不记 decision、候选不收窄）。
      state.routingSelection = null;
      state.routingOrder = const [];
      state.routedTriggerSeq = null;
      return planReactionRound(
        members: members,
        triggerSeq: triggerSeq,
        triggerAuthor: triggerAuthor,
        lastReactedSeq: lastReactedSeq,
        forcedMemberIds: forcedMemberIds,
      );
    }
    if (state.routedTriggerSeq != triggerSeq) {
      final owner = _ownerOf(group, members);
      if (owner == null) {
        // 悬空群主（理论上不会发生：softRemove 同事务清空）：记 failed 步骤，
        // **不降级全员**、不记决策；本轮零接话。
        await _recordOwnerFailureStep(
          state: state,
          ownerMemberId: group.ownerMemberId!,
          source: 'reaction',
          triggerSeq: triggerSeq,
          error: '群主成员不在组里（可能已被移除）',
        );
        _markOwnerRoundFailure(
          state: state,
          triggerSeq: triggerSeq,
          reason: '群主成员不在组里（可能已被移除）',
        );
        state.ownerRoundRanThisPlan = true;
        return const [];
      }
      final ownerForced = forcedMemberIds.contains(owner.id);
      if (state.waveMemberIds.isNotEmpty && !ownerForced) {
        // wave 屏障：上一波还没跑完 ⇒ 群主下一轮先不起跑；成员（mention）照旧可起。
        debugPrint('[AliasAgent] 群主轮等待 wave 收尾：group=${group.id} '
            'triggerSeq=$triggerSeq pending=${state.waveMemberIds}');
        return planReactionRound(
          members: members,
          triggerSeq: triggerSeq,
          triggerAuthor: triggerAuthor,
          lastReactedSeq: lastReactedSeq,
          forcedMemberIds: forcedMemberIds,
          allowedMemberIds: const <String>{},
        );
      }
      if (state.parallel) {
        if (state.ownerRoundInFlight) {
          return planReactionRound(
            members: members,
            triggerSeq: triggerSeq,
            triggerAuthor: triggerAuthor,
            lastReactedSeq: lastReactedSeq,
            forcedMemberIds: forcedMemberIds,
            allowedMemberIds: const <String>{},
          );
        }
        if (state.budgetExhausted || state.rounds >= state.maxRounds) {
          // 群主轮也是成员启动：预算耗尽只停新启动（含群主轮）。
          state.budgetExhausted = true;
          return planReactionRound(
            members: members,
            triggerSeq: triggerSeq,
            triggerAuthor: triggerAuthor,
            lastReactedSeq: lastReactedSeq,
            forcedMemberIds: forcedMemberIds,
            allowedMemberIds: const <String>{},
          );
        }
        state.ownerRoundInFlight = true;
        return <ReactionTarget>[
          ReactionTarget(member: owner, forced: ownerForced, groupRoute: true),
          ...planReactionRound(
            members: members,
            triggerSeq: triggerSeq,
            triggerAuthor: triggerAuthor,
            lastReactedSeq: lastReactedSeq,
            forcedMemberIds: forcedMemberIds,
            allowedMemberIds: const <String>{},
          ).where((target) => target.member.id != owner.id),
        ];
      }
      // 串行：预算闸在起飞前（群主轮计 1）；规划里同步跑完群主轮。
      if (state.rounds >= state.maxRounds) {
        state.ownerRoundCapped = true;
        return const [];
      }
      await _runOwnerRoundSerial(
        state: state,
        group: group,
        owner: owner,
        members: members,
        triggerSeq: triggerSeq,
        lastReactedSeq: lastReactedSeq,
        forced: ownerForced,
      );
      state.ownerRoundRanThisPlan = true;
      if (state.cancelled) return const [];
      if (state.ownerRoundFailedThisPlan) return const [];
    }
    if (state.ownerRoundFailedThisPlan) {
      // 失败标记只在「本触发」有效：本轮零接话（不跑任何成员、不降级）。
      return const [];
    }
    final targets = planReactionRound(
      members: members,
      triggerSeq: triggerSeq,
      triggerAuthor: triggerAuthor,
      lastReactedSeq: lastReactedSeq,
      forcedMemberIds: forcedMemberIds,
      allowedMemberIds: state.routingSelection,
      // 群主输出的顺序 = 下一波起跑优先级；跟选中集合一起传下去。
      preferredOrder: state.routingOrder,
    );
    if (state.waveMemberIds.isNotEmpty) {
      // 只保留**真正会起跑**的本波成员：不能起跑的（作者 / 已移除 / 已反应）从
      // 屏障里剔除，避免群主永远等一个不会跑的人。
      final waveTargets = <String>[
        for (final target in targets)
          if (state.waveMemberIds.contains(target.member.id)) target.member.id,
      ];
      state.waveMemberIds = List<String>.unmodifiable(waveTargets);
    }
    return targets;
  }

  GroupMember? _ownerOf(Session group, List<GroupMember> members) {
    for (final member in members) {
      if (member.id == group.ownerMemberId && !member.isRemoved) return member;
    }
    return null;
  }

  /// 群主轮失败：记 failed step（**不触发 turn.failed 事件**，用户不需要看到群主失败）。
  Future<void> _recordOwnerFailureStep({
    required _GroupExecutorState state,
    required String ownerMemberId,
    required String source,
    required int triggerSeq,
    required String error,
  }) async {
    // 直接入 steps，不走 `_addStep`：后者会对 failed 步骤发 `turn.failed`，
    // 而群主轮失败是**内部编排失败**（用户不需要看到告警）。steps 仍可归因。
    await _addStep(state, GroupSendStep(
      memberId: ownerMemberId,
      source: source,
      status: 'failed',
      triggerSeq: triggerSeq,
      error: error,
    ), notifyFailure: false);
  }

  /// 群主轮失败收口（11.5/11.6）：零接话、不记决策、不降级；链 completed/no_members。
  ///
  /// 不产生 `routingDecisions`（没有决定可记；界面头部保持上一个状态、不撒谎）；
  /// 只留 steps 的 failed 步骤 + 核心日志供排查。下一条触发群主照常再试。
  void _markOwnerRoundFailure({
    required _GroupExecutorState state,
    required int triggerSeq,
    required String reason,
  }) {
    debugPrint('[AliasAgent] 群主轮失败（$reason）：本轮零接话、不记决策、不降级；'
        '链继续等下一条触发（组 "${state.groupId}" triggerSeq=$triggerSeq）');
    state.ownerRoundFailedThisPlan = true;
    state.ownerRoundInFlight = false;
    state.routedTriggerSeq = triggerSeq;
    // null = 没有决定（不是“群主选空”）；并行循环的“选空 ⇒ all_passed”分支因此不会
    // 误吞失败态，交给 quiescent 的失败分支收 no_members。
    state.routingSelection = null;
    state.routingOrder = const [];
    state.waveMemberIds = const [];
  }

  /// 串行分支：同步跑一轮群主合并轮（含失败降级），并落 step / 决策 / selection。
  Future<void> _runOwnerRoundSerial({
    required _GroupExecutorState state,
    required Session group,
    required GroupMember owner,
    required List<GroupMember> members,
    required int triggerSeq,
    required Map<String, int> lastReactedSeq,
    required bool forced,
  }) async {
    final AgentRunner instance;
    try {
      instance = await ensureMemberAgent(owner);
      await _alignMemberWorkspace(
          group: group, member: owner, instance: instance);
      await instance.assembleMemberView();
    } catch (error) {
      await _recordOwnerFailureStep(
        state: state,
        ownerMemberId: owner.id,
        source: forced ? 'mention' : 'reaction',
        triggerSeq: triggerSeq,
        error: '群主成员实例不可用：$error',
      );
      _markOwnerRoundFailure(
        state: state,
        triggerSeq: triggerSeq,
        reason: '群主成员实例不可用：$error',
      );
      return;
    }
    if (state.cancelled) return;
    final before = AgentMeteringSnapshot.of(instance.metering);
    final generation = state.requestsStarted;
    AgentRunResult? result;
    Object? failure;
    state.runningMemberId = owner.id;
    state.currentAgent = instance;
    state.runningAgents[owner.id] = instance;
    try {
      state.expireCorrections(memberId: owner.id);
      result = await _runForTask(state, owner.id, state.origin(triggerSeq), () => instance.send(
        '',
        writeUserMessage: false,
        reaction: true,
        groupRoute: true,
        mustRespond: forced,
      ));
    } catch (error) {
      failure = error;
    } finally {
      state.runningMemberId = null;
      state.currentAgent = null;
      state.runningAgents.remove(owner.id);
    }
    final after = AgentMeteringSnapshot.of(instance.metering);
    final stepResult = result ??
        AgentRunResult.failed(error: '$failure', metering: after);
    if (stepResult.isProtocolExhausted) {
      _correctionRequests[stepResult] = generation;
    }
    final step = _stepFor(owner, forced ? 'mention' : 'reaction',
        forced: forced, result: stepResult, triggerSeq: triggerSeq, ownerRound: true);
    if (stepResult.isFailed) {
      // 群主失败是内部编排失败：只落 steps、不发 `turn.failed`（用户不需要看到）。
      await _addStep(state, step, notifyFailure: false);
    } else {
      await _addStep(state, step);
    }
    await _applyOwnerRoundResult(
      state: state,
      group: group,
      owner: owner,
      members: members,
      triggerSeq: triggerSeq,
      result: result,
      failure: failure,
      inputTokens: after.inputTokens - before.inputTokens,
      outputTokens: after.outputTokens - before.outputTokens,
      model: instance.modelName,
      lastReactedSeq: lastReactedSeq,
    );
  }

  /// 群主合并轮完成后的统一收口：成功记决策/回填 selection；失败记 failed + 零接话。
  ///
  /// 失败（11.5/11.6）：不产生 `routingDecisions`、不降级全员、本轮零接话；
  /// 只留 steps 的 failed 步骤 + 核心日志，链 completed/no_members（不 failed）。
  Future<void> _applyOwnerRoundResult({
    required _GroupExecutorState state,
    required Session group,
    required GroupMember owner,
    required List<GroupMember> members,
    required int triggerSeq,
    required AgentRunResult? result,
    required Object? failure,
    required int inputTokens,
    required int outputTokens,
    required String model,
    required Map<String, int> lastReactedSeq,
  }) async {
    state.ownerRoundInFlight = false;
    if (result != null && result.isCancelled) return; // 取消不记决策、也不算失败
    if (state.cancelled) return;
    final succeeded = result != null && !result.isFailed;
    if (!succeeded) {
      _markOwnerRoundFailure(
        state: state,
        triggerSeq: triggerSeq,
        reason: result?.error ?? '$failure',
      );
      return;
    }
    final idByName = <String, String>{
      for (final member in members) member.name: member.id,
    };
    final filtered = <String>[];
    for (final name in result.routeNames ?? const <String>[]) {
      final id = idByName[name];
      if (id == null) continue; // 理论上不会：Agent 已按同一份名单校验过。
      if (id == owner.id) {
        // 自点名过滤（design D2）：群主说不说只由 pass 决定。
        debugPrint('[AliasAgent] 群主把自己的名字写进 members，已忽略：'
            'group=${group.id} triggerSeq=$triggerSeq');
        continue;
      }
      if (!filtered.contains(id)) filtered.add(id);
    }
    debugPrint('[OBS] 群主合并轮：group=${group.id} triggerSeq=$triggerSeq '
        'owner=${owner.name}（${owner.id}） pass=${result.reactionPassed} '
        'public=${result.publicMessage?.seq} members=${result.routeNames} '
        'filtered=$filtered model=$model in=$inputTokens out=$outputTokens');
    final decision = GroupRoutingDecision(
      triggerSeq: triggerSeq,
      ownerMemberId: owner.id,
      selectedMemberIds: List<String>.unmodifiable(filtered),
      fallback: false,
      reason: filtered.isEmpty ? '群主判断无人需要回应（选空）' : null,
      model: model,
      inputTokens: inputTokens,
      outputTokens: outputTokens,
    );
    state.routingDecisions.add(decision);
    await state.origin(triggerSeq)?.store.route(decision.toJson());
    state.routedTriggerSeq = triggerSeq;
    state.routingSelection = filtered.toSet();
    state.routingOrder = List<String>.unmodifiable(filtered);
    state.waveMemberIds = List<String>.unmodifiable(filtered);
    // 群主已经对这条触发做过反应（成功才记；失败时它按普通成员再跑）。
    lastReactedSeq[owner.id] = triggerSeq;
  }

  Future<void> _recordTaskStep(_GroupExecutorState chain, GroupSendStep step, {_QueuedGroupRequest? hostTask}) async {
    final task = hostTask == null ? chain.origin(step.triggerSeq) : hostTask.task;
    if (task == null) return;
    task.started = true;
    final json = step.toJson(allowActions: false);
    final stepId = json['stepId'] ??= const Uuid().v4();
    json['attemptId'] ??= const Uuid().v4();
    if (step.isFailure) {
      task.failedSteps.add(stepId as String);
    } else {
      task.failedSteps.remove(stepId);
    }
    if (step._correction != null) chain.retryOrigins[step._correction.stepId] = task;
    if (step.publicSeq != null) chain.origins[step.publicSeq!] = task;
    await task.store.step(json);
  }

  Future<void> _addStep(_GroupExecutorState chain, GroupSendStep step,
      {bool notifyFailure = true, _QueuedGroupRequest? hostTask}) async {
    chain.steps.add(step);
    // `turn.failed` 只按**真实失败**步骤发（forced_pass / forced_empty 不是整轮失败）。
    if (notifyFailure && step.isFailure && step._correction == null) onTurnFailed?.call(chain.groupId, step);
    await _recordTaskStep(chain, step, hostTask: hostTask);
  }

  void _failChain(_GroupExecutorState chain, AgentRunResult result) {
    chain.failedInMemberRound = true;
    chain.status = 'failed';
    chain.stopReason = 'failed';
    chain.error = result.error;
  }

  /// 后台异常兜底：链状态 `failed` + 可归因（不变成未处理异常）。
  ///
  /// change `custom-workspace`：`GroupException` 的可归因**错误码**要一起进链错误文本
  /// （例如 `workspace_unavailable`），否则界面 / 测试只看到一句人话、拿不到码。
  Future<void> _failChainFromException(_GroupExecutorState chain, Object error) async {
    chain.failedInMemberRound = false;
    chain.status = 'failed';
    chain.stopReason = 'failed';
    chain.error = error is GroupException
        ? '${error.code}: ${error.message}'
        : '$error';
    final memberId = chain.runningMemberId ??
        (chain.runningMemberIds.isEmpty ? null : chain.runningMemberIds.first) ??
        chain.lastMemberId;
    if (memberId != null &&
        !chain.steps.any((step) => step.memberId == memberId && step.isFailure)) {
      await _addStep(
        chain,
        GroupSendStep(
          memberId: memberId,
          source: chain.reactionsEnabled ? 'reaction' : 'speaker',
          status: 'failed',
          triggerSeq: chain.triggerSeq,
          error: '$error',
        ),
      );
    }
  }

  void _cancelChain(_GroupExecutorState chain) {
    chain.status = 'cancelled';
    chain.stopReason = 'cancelled';
  }

  /// 执行器收尾：终态（若循环忘了写就按实现缺陷记 failed，不静默）+ 释放忙碌状态 +
  /// 发 `group.chain.completed`（`steps` 不塞事件，需要时查 `group.chain`）。
  Future<void> _finishExecutor(_GroupExecutorState chain) async {
    if (chain.status == 'running') {
      chain.status = 'failed';
      chain.stopReason = 'failed';
      chain.error ??= '执行器在后台跑完却没有写终态（实现缺陷）';
    }
    final hostFailed = chain.hostEpoch != null && chain.hostFailure != null;
    for (final task in chain.tasks) {
      final cancelled = chain.cancelled || (!task.absorbed && !hostFailed);
      final failed = hostFailed ||
          (chain.status == 'failed' && identical(task, chain.origin(chain.triggerSeq)));
      final status = cancelled ? 'cancelled' : failed ? 'failed' : 'completed';
      try {
        await task.finish(status, cancelled ? 'cancelled' : chain.stopReason ?? status);
      } catch (error) {
        // Keep the legacy receipt and executor completion paths alive on disk errors.
        debugPrint('[AliasAgent] group task completion failed: $error');
      }
    }
    final snapshot = chain.snapshot();
    final failures = snapshot.steps.where((step) => step.isFailure);
    final purePause = snapshot.status == 'failed' && chain.failedInMemberRound &&
        failures.isNotEmpty && failures.every((step) => step._correction != null);
    final pausedRequests = purePause
        ? failures.map((step) => step._correction!.requestNumber).toSet()
        : const <int>{};
    for (final entry in chain.receipts.entries) {
      try {
        await entry.key.finish(
          snapshot.status == 'failed' ? 'failed' : 'completed',
          {
            'status': snapshot.status,
            'stopReason': snapshot.stopReason,
            'error': snapshot.error,
            if (snapshot.status == 'failed')
              'reasonCode': pausedRequests.contains(entry.value)
                  ? 'protocol_corrections_exhausted'
                  : 'group_execution_failed',
          },
        );
      } catch (error) {
        debugPrint('[AliasAgent] send receipt completion failed: $error');
      }
    }
    chain.receipts.clear();
    if (hostFailed) {
      chain.hostSettledRequests.addAll(chain.hostRequests.keys);
      _expireHostRetries(chain);
    }
    chain.loopStarted = false;
    _runningGroups.remove(chain.groupId);
    if (!chain.done.isCompleted) chain.done.complete();
    onChainCompleted?.call(snapshot);
  }

  /// 定向轮的两个前置门（不带文本时）：空视图 / 本人 assistant 结尾。
  ///
  /// 两个都抛**可归因**错误、都在发请求**之前**：绝不发空 messages、绝不退化成
  /// prefill 续写（spec「空视图不许发」「本人 assistant 结尾不许 prefill」）。
  Future<void> _assertDirectedGates(AgentRunner agent, GroupMember member) async {
    final view = await agent.memberViewForRound();
    if (view.isEmpty) {
      throw GroupException('empty_view',
          '成员 "${member.name}"（${member.id}）的视图为空：不带文本点名会发出空 messages，'
              '已被拒绝；请带一条用户消息或先让别的成员发言');
    }
    final last = view.last;
    if (last.role == 'assistant' && last.author == member.id) {
      throw GroupException('prefill',
          '成员 "${member.name}"（${member.id}）的视图最后一条可见项是**本人**的 assistant 轮：'
              '不带文本继续会退化成 prefill 续写，已被拒绝；请带用户文本');
    }
  }

  /// 成员轮开始前的**工作区对齐**（change `custom-workspace` design D7 第 2 条）。
  ///
  /// 先经统一入口按需重注册组上下文（重启后 created:true 用持久化值），再读组**当前**
  /// 工作区；与成员上下文不一致就 `set_workspace` 到组值并留一行日志。读不到 / 为空
  /// 一律按可归因 `workspace_unavailable` 拒绝 —— 不让成员在空工作区或别的目录里干活。
  ///
  /// 这是"成员继承组工作区"成为**每轮成立**的不变量，而不只依赖切换那一刻的传播。
  Future<void> _alignMemberWorkspace({
    required Session group,
    required GroupMember member,
    required AgentRunner instance,
  }) async {
    await ensureGroupContext(group.id, workspace: group.workspace);
    final groupWorkspace = sidecar.getWorkspace(group.id);
    if (!groupWorkspace.ok) {
      throw GroupException(
        'workspace_unavailable',
        '成员轮开始前读取组 "${group.id}" 的工作区失败'
            '（${groupWorkspace.code}）：${groupWorkspace.error}',
      );
    }
    final groupPath = (groupWorkspace.workspace ?? '').trim();
    if (groupPath.isEmpty) {
      throw GroupException(
        'workspace_unavailable',
        '组 "${group.id}" 的工作区为空（get_workspace 返回 ok 但为空串）：'
            '拒绝让成员 "${member.name}" 在空工作区里发言（不能用别的目录顶替）',
      );
    }
    // change `add-external-harness-agent` 13.3：外部成员**没有** sidecar 上下文
    // （design D10：ensureContext 不建 sidecar 上下文），工作区由 runner 自己记录；
    // 对它调 sidecar.get/set_workspace 只会得到 unknown_context（真实 DLL 严格，
    // 假桩 set_workspace 的宽容默认值曾掩盖此洞）。对齐走统一接口。
    if (factory.templateUsesExternalProvider(member.templateName)) {
      try {
        await instance.setWorkspace(groupPath);
      } catch (e) {
        throw GroupException(
          'workspace_unavailable',
          '成员 "${member.name}"（${member.id}）对齐组工作区「$groupPath」失败'
              '（外部 runner setWorkspace）：$e',
        );
      }
      debugPrint('[AliasAgent] 成员轮对齐工作区（外部）：${member.name}'
          '（${member.id}）→ 「$groupPath」');
      return;
    }
    final memberWorkspace = sidecar.getWorkspace(instance.handle);
    final memberPath =
        memberWorkspace.ok ? (memberWorkspace.workspace ?? '').trim() : '';
    if (memberWorkspace.ok && p.equals(memberPath, groupPath)) return;
    final error = sidecar.setWorkspace(instance.handle, groupPath);
    if (error != null && error.isNotEmpty) {
      throw GroupException(
        'workspace_unavailable',
        '成员 "${member.name}"（${member.id}）对齐组工作区「$groupPath」失败'
            '（set_workspace）：$error',
      );
    }
    debugPrint('[AliasAgent] 成员轮对齐工作区：${member.name}（${member.id}）'
        '「${memberWorkspace.ok ? memberPath : '读取失败（${memberWorkspace.code}）'}」'
        ' → 「$groupPath」');
  }

  /// 跑一个成员的一轮（登记链的当前成员 + 更新"本次运行内最近一次真实发出"快照）。
  ///
  /// change `custom-workspace` design D7：装配前先**对齐工作区**（成员继承组当前工作
  /// 区，成员轮开始再核对一次）；对齐失败按可归因 `workspace_unavailable` 拒绝。
  ///
  /// 注意：异步契约下用户的文本已由 `send` 在返回前写入库，这里一律
  /// `writeUserMessage: false`（成员视图装配会读到那条用户消息）。
  Future<AgentRunResult> _runMemberRound({
    required Session group,
    required GroupMember member,
    required _GroupExecutorState? chain,
    required bool reaction,
    required bool mustRespond,
    required bool writeUserMessage,
    String text = '',
    AgentRunner? agent,
    bool groupRoute = false,
  }) async {
    final generation = chain?.requestsStarted;
    final task = Zone.current[#parallelTask] == true
        ? Zone.current[#groupRequest] as _GroupTask?
        : chain?.origin(chain.triggerSeq);
    final instance = agent ?? await ensureMemberAgent(member);
    // 双保险的第二道：即时传播失败 / 上下文被别处改过时，成员轮开始前回正。
    await _alignMemberWorkspace(group: group, member: member, instance: instance);
    // 每轮开始前增量装配：后跑者能看到先跑者刚落库的公开回复（串行可见）。
    // 并行分支里这就是"D3 的轮初快照"：起跑后同伴的回复不会插入在途视图，
    // 在该成员下一次起跑（再次装配）时才可见。
    await instance.assembleMemberView();
    if (chain?.hostEpoch != null && (chain?.cancelled == true || chain?.hostFailure != null)) {
      return const AgentRunResult.cancelled(metering: _emptyGroupMetering);
    }
    var registeredHere = false;
    if (chain != null) {
      // 串行保持单数语义逐字不变；并行由 `_startParallelRound` 统一登记在途集合
      // （多个成员同时跑时不能互相覆盖）。安静态走 `_runQuietRequest`（并行组 +
      // 自发反应关闭）时没有 helper 登记，这里补登记，使 `runningMemberIds` /
      // 取消语义在那种组合下也说真话。
      if (!chain.parallel) {
        chain.runningMemberId = member.id;
      } else if (!chain.parallelRunningMemberIds.contains(member.id)) {
        chain.parallelRunningMemberIds.add(member.id);
        registeredHere = true;
      }
      chain.lastMemberId = member.id;
      chain.currentAgent = instance;
      chain.runningAgents[member.id] = instance;
    }
    try {
      final beforeMetering =
          groupRoute ? AgentMeteringSnapshot.of(instance.metering) : null;
      chain?.expireCorrections(memberId: member.id);
      final result = await _runForTask(chain, member.id, task, () => instance.send(
        text,
        writeUserMessage: writeUserMessage,
        reaction: reaction,
        mustRespond: mustRespond,
        groupRoute: groupRoute,
      ));
      if (result.isProtocolExhausted && generation != null) {
        _correctionRequests[result] = generation;
      }
      if (groupRoute && chain != null && beforeMetering != null) {
        final afterMetering = AgentMeteringSnapshot.of(instance.metering);
        chain.ownerRoundInputTokens =
            afterMetering.inputTokens - beforeMetering.inputTokens;
        chain.ownerRoundOutputTokens =
            afterMetering.outputTokens - beforeMetering.outputTokens;
        chain.ownerRoundModel = instance.modelName;
      }
      // 反应轮**也算真实发出**：`group.view` 必须返回它实际发出的那份上下文。
      final snapshot = instance.contextSnapshot;
      if (snapshot != null) _lastSnapshots[member.id] = snapshot;
      return result;
    } finally {
      if (chain != null) {
        if (!chain.parallel && chain.runningMemberId == member.id) {
          chain.runningMemberId = null;
          chain.currentAgent = null;
        }
        if (registeredHere) {
          chain.parallelRunningMemberIds.remove(member.id);
        }
        chain.runningAgents.remove(member.id);
        if (chain.runningAgents.isEmpty) chain.currentAgent = null;
      }
    }
  }

  GroupSendStep _stepFor(
    GroupMember member,
    String source, {
    required bool forced,
    required AgentRunResult result,
    required int? triggerSeq,
    bool ownerRound = false,
    String? stepId,
    String? attemptId,
    int? committedSeq,
  }) {
    final String status;
    if (committedSeq != null) {
      status = 'replied';
    } else if (result.isCancelled) {
      status = 'cancelled';
    } else if (result.isFailed) {
      status = 'failed';
    } else if (result.reactionPassed) {
      status = forced ? 'forced_pass' : 'passed';
    } else if (result.publicMessage != null) {
      status = 'replied';
    } else {
      status = forced ? 'forced_empty' : 'empty';
    }
    final correction = committedSeq == null && result.isProtocolExhausted
        ? _CorrectionAttempt(
            stepId: stepId ?? const Uuid().v4(),
            member: member,
            ownerRound: ownerRound,
            runner: agents.lookup(member.handle),
            resume: result.resumeProtocolStep,
            used: result.correctionsUsed!,
            requestNumber: _correctionRequests[result]!,
          )
        : null;
    if (correction != null) {
      if (attemptId != null) correction.attemptId = attemptId;
      final chain = _chains[member.groupSessionId];
      if (chain == null || chain.cancelled || correction.resume == null ||
          correction.runner == null || correction.requestNumber != chain.requestsAccepted) {
        correction.close('expired');
      }
    }
    return GroupSendStep._result(
      memberId: member.id,
      source: source,
      status: status,
      triggerSeq: triggerSeq,
      publicSeq: committedSeq ?? result.publicMessage?.seq,
      finalText: result.finalText,
      error: result.error,
      correction: correction,
      stepId: stepId,
      attemptId: attemptId,
    );
  }

  /// 停链：标取消 + 取消**全部**在途成员 + **清空排队**（结构操作前调用；链会自己收尾）。
  ///
  /// 只对**还在跑**的执行器生效：最近一条已终态的链不该被结构操作改成 cancelled。
  /// 已写入的用户消息保留（用户可以重发）。并行分支同时有多个在途回合，全部取消。
  Future<void> _stopChain(String groupId) async {
    final chain = _chains[groupId];
    if (chain == null) return;
    _stopLocalChain(chain);
    await _invalidateHostChain(chain);
  }

  Future<void> _invalidateHostChain(_GroupExecutorState chain) async {
    var control = chain.hostControl;
    if (control == null && chain.hostPaused) {
      chain.hostPaused = false;
      try {
        control = HostGroupControl.open(chain.groupId, chain.hostEpoch!, resume: true);
      } catch (_) {
        // Locally expired attempts remain unusable while the bounded Rust
        // parked slot awaits eviction or a fresh admission for this group.
        return;
      }
    }
    if (control == null) return;
    try {
      await control.call('invalidate', {'rosterRevision': ++chain.hostRosterRevision});
      if (!chain.loopStarted) {
        await control.close();
        if (identical(chain.hostControl, control)) chain.hostControl = null;
      } else {
        _wakeExecutor(chain);
      }
    } catch (error) {
      control.cancelTransport();
      if (!chain.loopStarted && identical(chain.hostControl, control)) {
        chain.hostControl = null;
      } else {
        chain.hostFailure ??= error;
        _wakeExecutor(chain);
      }
    }
  }

  Future<void> _expireHostCorrections(_GroupExecutorState chain) async {
    if ((chain.hostControl == null && !chain.hostPaused) || chain.loopStarted) return;
    if (chain.expireCorrections()) onStepChanged?.call(chain.groupId);
    await _invalidateHostChain(chain);
    _pruneHostRequests(chain);
  }

  void _stopLocalChain(_GroupExecutorState chain) {
    chain.expireCorrections();
    if (chain.status != 'running') return;
    chain.cancelled = true;
    chain.queue.clear();
    // wave 屏障随停链清空（不让链等一个不会再跑的 wave）。
    chain.waveMemberIds = const [];
    chain.ownerRoundInFlight = false;
    final agents = <AgentRunner>{
      ...chain.runningAgents.values,
      if (chain.currentAgent != null) chain.currentAgent!,
    };
    for (final agent in agents) {
      agent.cancel();
    }
    _wakeExecutor(chain);
  }

  /// 本次运行内该成员最近一次真实发出的快照；从未发言（或已重启）⇒ null。
  ContextSnapshot? snapshotOf(String memberId) => _lastSnapshots[memberId];

  /// `agent.cancel` 的组路由。
  ///
  /// 反应链的取消语义（change `group-reactive-mode` D3 / D7；change
  /// `group-parallel-reactions` D2 起取消全部在途成员）：
  ///   - 不带 `memberId`：停链 + 取消全部在途成员，`cancelled` = 是否真有成员在跑；
  ///   - 带 `memberId` 且该成员**正在跑** ⇒ 取消它 + 停整链（并行组其余在途一并取消、
  ///     不再启动新成员），`cancelled:true`；
  ///   - 带 `memberId` 且该成员在链的**参与快照里但尚未轮到** ⇒ 停整条链，
  ///     `cancelled:false` + `reactionChainStopped:true`（它确实没在运行，不谎报）；
  ///   - 带 `memberId` 但既不在链里也没在运行 ⇒ 既有"该成员当前没有在运行"结果，
  ///     不冒领停链（链继续）。
  Future<GroupCancelOutcome> cancel(String groupId, {String? memberId}) async {
    await requireGroup(groupId);
    final chain = _chains[groupId];
    // 只有**在跑**的执行器才能被取消；最近一条已终态的链不影响取消语义。
    if (chain != null && chain.status == 'running') {
      if (chain.hostControl case final control?) {
        final requested = memberId == null || memberId.trim().isEmpty
            ? null : await requireMember(groupId, memberId);
        if (chain.status != 'running' || !identical(chain.hostControl, control)) {
          return const GroupCancelOutcome(cancelled: false, reason: '反应链已经结束');
        }
        final result = await control.call('cancel', {'memberId': ?requested?.id});
        final stopped = result['reactionChainStopped'] == true ||
            ((chain.queue.isNotEmpty || chain.hostAdmitting) &&
                (requested == null || chain.participants.contains(requested.id)));
        if (stopped) _stopLocalChain(chain);
        final running = result['cancelled'] == true;
        final target = requested?.id ?? result['memberId'] as String?;
        return GroupCancelOutcome(
          cancelled: running,
          memberId: target,
          reactionChainStopped: stopped,
          reason: stopped
              ? (running ? '已取消正在运行的成员，整条反应链已停止' : '已停止反应链（没有目标成员正在运行）')
              : '该成员当前没有在运行，反应链继续运行',
        );
      }
      final runningIds = chain.runningMemberIds;
      final runningId = runningIds.isEmpty ? null : runningIds.first;
      if (memberId != null && memberId.trim().isNotEmpty) {
        final member = await requireMember(groupId, memberId);
        if (runningIds.contains(member.id)) {
          _stopLocalChain(chain);
          return GroupCancelOutcome(
            cancelled: true,
            memberId: member.id,
            reactionChainStopped: true,
            reason: '已取消正在运行的成员 "${member.name}"（${member.id}），整条反应链已停止',
          );
        }
        if (chain.participants.contains(member.id)) {
          _stopLocalChain(chain);
          return GroupCancelOutcome(
            cancelled: false,
            memberId: member.id,
            reactionChainStopped: true,
            reason: '成员 "${member.name}"（${member.id}）在反应链里排队、尚未轮到：'
                '已停整条链，但它确实没有在运行（不谎报 cancelled）',
          );
        }
        return GroupCancelOutcome(
          cancelled: false,
          memberId: member.id,
          reason: '成员 "${member.name}"（${member.id}）当前没有在运行：'
              '它不在反应链里，链继续运行',
        );
      }
      _stopLocalChain(chain);
      return GroupCancelOutcome(
        cancelled: runningId != null,
        memberId: runningId,
        reactionChainStopped: true,
        reason: runningId == null
            ? '已停止反应链（成员间隙，没有成员正在运行）'
            : '已取消正在运行的成员（$runningId），整条反应链已停止',
      );
    }
    if (memberId != null && memberId.trim().isNotEmpty) {
      final member = await requireMember(groupId, memberId);
      final agent = agents.lookup(member.handle);
      if (agent == null || !agent.isStreaming) {
        return GroupCancelOutcome(
          cancelled: false,
          memberId: member.id,
          reason: '成员 "${member.name}"（${member.id}）当前没有在运行',
        );
      }
      agent.cancel();
      return GroupCancelOutcome(
        cancelled: true,
        memberId: member.id,
        reason: '已取消成员 "${member.name}"（${member.id}）',
      );
    }
    for (final agent in agents.instances) {
      if (!agent.handle.startsWith('$groupId::')) continue;
      if (!agent.isStreaming) continue;
      final runningMemberId = agent.member?.memberId;
      agent.cancel();
      return GroupCancelOutcome(
        cancelled: true,
        memberId: runningMemberId,
        reason: '已取消正在运行的成员（$runningMemberId）',
      );
    }
    return const GroupCancelOutcome(
      cancelled: false,
      reason: '该组当前没有成员在运行（不是查不到实例）',
    );
  }
}
