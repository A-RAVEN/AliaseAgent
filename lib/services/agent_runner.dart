// 运行实例的最小接口（change `add-external-harness-agent` design D10 / 任务 7.1）。
//
// `Agent`（内置 HTTP provider）与 `ExternalHarnessRunner`（外部 harness）都实现它；
// `AgentRegistry` / `AgentSessionController` / `GroupService` / `HeadlessCore` 只依赖
// 这个接口，不依赖具体实现。接口面按现有**真实调用点**收敛，不多给。
import '../models/compaction_status.dart';
import '../models/message.dart';
import 'context_snapshot.dart';
import 'group_member_context.dart';
import 'agent.dart';
import 'send_receipt.dart';

abstract interface class AgentRunner {
  // ---------------------------------------------------------------------------
  // 身份 / 状态
  // ---------------------------------------------------------------------------

  /// 实例句柄（单会话 = sessionId；组成员 = `<groupId>::<memberId>`）。
  String get handle;

  String get sessionId;

  String get agentTypeName;

  /// 组成员上下文；单会话实例为 null。
  GroupMemberContext? get member;

  /// 界面回调（可写：重连后指向当前 WS 订阅者）。
  AgentCallbacks get callbacks;
  set callbacks(AgentCallbacks value);

  bool get isStreaming;

  bool get isRetiring;

  AgentMetering get metering;

  /// 外部成员恒为 null（不伪造快照）；内置成员是本轮真实发出的上下文快照。
  ContextSnapshot? get contextSnapshot;

  CompactionStatus get compactionStatus;

  /// v1 外部成员不接受图片附件（false）；内置成员由配置决定。
  bool get acceptsImages;

  /// 当前生效模型名（路由/计量日志用；不暴露完整 ResolvedAgentConfig）。
  String get modelName;

  // ---------------------------------------------------------------------------
  // 生命周期
  // ---------------------------------------------------------------------------

  Future<bool> ensureContext({
    String? defaultWorkspace,
    bool validateWorkspace = true,
  });

  Future<void> restore();

  Future<void> assembleMemberView();

  Future<List<Message>> memberViewForRound();

  Future<void> setWorkspace(String path);

  Future<void> waitForRounds();

  void cancel();

  Future<void> dispose();

  Future<void> retire();

  Future<void> waitForRetirement();

  // ---------------------------------------------------------------------------
  // 执行
  // ---------------------------------------------------------------------------

  /// 跑一轮。四态（completed / failed / cancelled / busy）与内置一致。
  ///
  /// `groupRoute` 是群主合并轮参数：外部成员与内置成员**同语义**（2026-12-05 用户
  /// 裁定）——外部 runner 收到 true 时正常执行合并轮（路由纪律 + 名册、`group_route`
  /// 经 MCP 桥交卷），参数校验与内置一致（必须与 `reaction: true` 同时使用）。
  Future<AgentRunResult> send(
    String text, {
    List<String> attachments = const [],
    bool writeUserMessage = true,
    bool reaction = false,
    bool mustRespond = false,
    bool groupRoute = false,
    SendReceipt? receipt,
  });
}
