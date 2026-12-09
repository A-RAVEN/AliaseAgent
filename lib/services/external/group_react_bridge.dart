import '../group_reaction.dart';
import 'mcp_server.dart';
import 'submission_attempt.dart';
import '../generated_image_store.dart';

/// 一个成员**当前 turn** 的待定决定（闩锁）。
class GroupReactBridge with SubmissionAttempt {
  GroupReactBridge({required this.groupId, required this.memberId});

  final String groupId;
  final String memberId;

  GroupReactDecision? _decision;

  /// 首个合法调用已经发生。
  bool get latched => _decision != null;

  /// 闩锁的决定（未交卷时为 null）。
  GroupReactDecision? get decision => _decision;

  /// MCP server 的 `tools/call` 入口。
  ExternalToolCallResult handle(ExternalGroupReactCall call) =>
      submit(call, latched: latched, parse: () => _parse(call));

  ExternalToolCallResult _parse(ExternalGroupReactCall call) {
    final pass = call.arguments['pass'];
    if (pass is! bool) {
      return _invalid('pass 必须是布尔值');
    }
    if (pass) {
      // pass=true：message 被忽略（连「我这轮不发言」这类元话术一起吞掉）。
      _decision = const GroupReactDecision.pass();
      return const ExternalToolCallResult(text: '已记录：本轮不发言。');
    }
    final message = call.arguments['message'];
    if (message is! String) {
      return _invalid('pass=false 时 message 必须是字符串');
    }
    final parsed = parseGroupReactDecision([{'input': call.arguments}], owns: (id) => GeneratedImageStore.current.owns(groupId, memberId, id));
    if (parsed.isFailed) return _invalid(parsed.error!);
    _decision = parsed;
    return const ExternalToolCallResult(text: '已记录：本轮发言。');
  }

  ExternalToolCallResult _invalid(String reason) => ExternalToolCallResult(
        text: groupReactErrorResult('invalid_group_react：$reason'),
        isError: true,
      );
}

/// 进程内"哪个成员现在在等交卷"的登记处（group service 在成员轮开始时 attach、
/// 结束时 detach；同一个成员同一时刻最多一个 bridge）。
class GroupReactBridgeRegistry {
  final Map<String, GroupReactBridge> _byMember = <String, GroupReactBridge>{};

  void attach(GroupReactBridge bridge) {
    _byMember[bridge.memberId] = bridge;
  }

  void detach(String memberId) {
    _byMember.remove(memberId);
  }

  GroupReactBridge? lookup(String memberId) => _byMember[memberId];

  /// MCP server 的业务处理：按令牌解析出的成员路由到它的当前 bridge。
  ExternalToolCallResult handle(ExternalGroupReactCall call) {
    final bridge = _byMember[call.memberId];
    if (bridge == null) {
      return const ExternalToolCallResult(
        text: '本轮已结束或该成员没有在等待交卷：调用未被记录。',
        isError: true,
      );
    }
    return bridge.handle(call);
  }
}
