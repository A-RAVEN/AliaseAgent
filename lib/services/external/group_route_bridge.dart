// `group_route` 的 MCP 桥（change `add-external-harness-agent` 任务 14.4 / design D3）。
//
// 外部群主的合并轮交卷工具：三字段 `{pass, message, members}` 与内置
// `kGroupRouteToolDefinition` 逐字一致；校验复用 `parseGroupRouteCalls`（空白不敏感
// 名单匹配、恰好一次、members 必填），这里只做闩锁与 MCP 结果整形。
//
// 纪律与 `group_react` 同款：
//   - 首个合法调用即闩锁；同 turn 后续调用回 `isError`「本轮已交卷，后续调用被忽略。」；
//   - 非法调用回 `isError: true` 的极简一行（`groupRouteErrorResult`：原因 + 名单 +
//     「修正后重新调用 group_route。」），不计数、不闩锁、可改正；
//   - 提醒 turn 由 runner 追加（输入恰为 `kGroupRouteReminder`），无次数上限。
import '../group_router.dart';
import '../logging.dart';
import 'mcp_server.dart';
import '../generated_image_store.dart';

class GroupRouteBridge {
  GroupRouteBridge({
    required this.groupId,
    required this.memberId,
    required this.rosterNames,
  });

  final String groupId;
  final String memberId;

  /// 本群未移除成员的显示名（每轮现读；校验与错误一行都用同一份）。
  final List<String> rosterNames;

  GroupRouteParse? _decision;

  bool get latched => _decision != null;

  GroupRouteParse? get decision => _decision;

  ExternalToolCallResult handle(ExternalGroupReactCall call) {
    if (latched) {
      return const ExternalToolCallResult(
        text: '本轮已交卷，后续调用被忽略。',
        isError: true,
      );
    }
    final parse = parseGroupRouteCalls(
      [
        {'input': call.arguments},
      ],
      rosterNames, owns: (id) => GeneratedImageStore.current.owns(groupId, memberId, id),
    );
    if (!parse.isOk) {
      // 可归因：非法调用不闩锁，模型可以改正后重试（不计数）。
      debugPrint('[AliasAgent] group_route 非法调用（${call.memberId}）：${parse.error}');
      return ExternalToolCallResult(
        text: groupRouteErrorResult(parse.error!, rosterNames),
        isError: true,
      );
    }
    _decision = parse;
    debugPrint('[AliasAgent] group_route 已交卷（${call.memberId}）：'
        'names=${parse.names} pass=${parse.pass}');
    return const ExternalToolCallResult(text: '已记录：本轮路由已提交。');
  }
}

/// 进程内"哪个群主现在在等交卷"的登记处（runner 在合并轮开始时 attach、
/// 结束时 detach；同一成员同一时刻最多一个 bridge）。
class GroupRouteBridgeRegistry {
  final Map<String, GroupRouteBridge> _byMember = <String, GroupRouteBridge>{};

  void attach(GroupRouteBridge bridge) {
    _byMember[bridge.memberId] = bridge;
  }

  void detach(String memberId) {
    _byMember.remove(memberId);
  }

  GroupRouteBridge? lookup(String memberId) => _byMember[memberId];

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
