import 'package:flutter_test/flutter_test.dart';

import 'package:alias_agent/services/external/mcp_server.dart';
import 'package:alias_agent/services/external/group_react_bridge.dart';
import 'package:alias_agent/services/group_reaction.dart';

/// `group_react` 的 MCP 桥（change `add-external-harness-agent` 任务 6.2 / design D5）。
///
/// 首个**合法**调用即闩锁；同 turn 后续调用回 isError「本轮已交卷，后续调用被忽略。」；
/// 非法调用回 isError 一行（原因 + 「修正后重新调用 group_react。」），不计数、不闩锁、
/// 修正后可重试；pass=true 忽略 message；空 message 走 empty 分支。
void main() {
  void obs(String line) {
    // ignore: avoid_print
    print('  [OBS] $line');
  }

  ExternalGroupReactCall call(Map<String, dynamic> args) =>
      ExternalGroupReactCall(groupId: 'g-1', memberId: 'm-1', arguments: args);

  test('合法 pass=false：闩锁为 speak，返回成功结果', () {
    final bridge = GroupReactBridge(groupId: 'g-1', memberId: 'm-1');
    final result = bridge.handle(call({'pass': false, 'message': '我补充一点'}));
    obs('结果=${result.text} isError=${result.isError} '
        'latched=${bridge.latched} decision=${bridge.decision?.kind}');
    expect(result.isError, isFalse);
    expect(result.text, contains('记录'));
    expect(bridge.latched, isTrue);
    expect(bridge.decision!.isSpeak, isTrue);
    expect(bridge.decision!.message, '我补充一点');
  });

  test('首个合法调用后，同 turn 再调：isError「本轮已交卷，后续调用被忽略。」', () {
    final bridge = GroupReactBridge(groupId: 'g-1', memberId: 'm-1');
    bridge.handle(call({'pass': false, 'message': 'A'}));
    final second = bridge.handle(call({'pass': false, 'message': 'B'}));
    obs('第二次=${second.text} isError=${second.isError}');
    expect(second.isError, isTrue);
    expect(second.text, '本轮已交卷，后续调用被忽略。');
    expect(bridge.decision!.message, 'A', reason: '以首个合法调用为准');
  });

  test('非法 pass（缺失/非布尔）：isError 一行、不闩锁；修正后可以重试', () {
    for (final raw in <Object?>[
      null,
      'true',
      1,
    ]) {
      final bridge = GroupReactBridge(groupId: 'g-1', memberId: 'm-1');
      final args = <String, dynamic>{'message': 'x'};
      if (raw != null) args['pass'] = raw;
      final result = bridge.handle(call(args));
      obs('pass=$raw ⇒ ${result.text}');
      expect(result.isError, isTrue);
      expect(result.text, contains('修正后重新调用 group_react。'));
      expect(result.text, isNot(contains('\n')));
      expect(bridge.latched, isFalse);
      final fixed =
          bridge.handle(call({'pass': false, 'message': '修正后的正文'}));
      expect(fixed.isError, isFalse);
      expect(bridge.decision!.message, '修正后的正文');
    }
  });

  test('pass=false 但 message 不是字符串：非法，不闩锁', () {
    final bridge = GroupReactBridge(groupId: 'g-1', memberId: 'm-1');
    final result = bridge.handle(call({'pass': false, 'message': 42}));
    obs('message=42 ⇒ ${result.text}');
    expect(result.isError, isTrue);
    expect(result.text, contains('message'));
    expect(result.text, contains('修正后重新调用 group_react。'));
    expect(bridge.latched, isFalse);
  });

  test('pass=true 忽略 message（沉默），返回成功结果', () {
    final bridge = GroupReactBridge(groupId: 'g-1', memberId: 'm-1');
    final result = bridge.handle(call({'pass': true, 'message': '我这轮不发言'}));
    obs('pass=true ⇒ ${result.text} decision=${bridge.decision?.kind}');
    expect(result.isError, isFalse);
    expect(bridge.decision!.isPass, isTrue);
    expect(bridge.decision!.message, isNull,
        reason: 'pass=true 时 message 不进入任何公开内容');
  });

  test('pass=false + 空 message：合法闩锁为 speak("")（empty 分支）', () {
    final bridge = GroupReactBridge(groupId: 'g-1', memberId: 'm-1');
    final result = bridge.handle(call({'pass': false, 'message': ''}));
    obs('空 message ⇒ ${result.text} speak=${bridge.decision?.isSpeak} '
        'message="${bridge.decision?.message}"');
    expect(result.isError, isFalse);
    expect(bridge.decision!.isSpeak, isTrue);
    expect(bridge.decision!.message, '');
    expect(bridge.latched, isTrue);
  });

  test('registry：按成员路由；没有活动 bridge 的成员得到 isError、不闩锁别人', () {
    final registry = GroupReactBridgeRegistry();
    final bridge = GroupReactBridge(groupId: 'g-1', memberId: 'm-1');
    registry.attach(bridge);
    final routed = registry.handle(call({'pass': false, 'message': '甲说的'}));
    obs('路由结果=${routed.text}');
    expect(routed.isError, isFalse);
    expect(bridge.decision!.message, '甲说的');

    final missing = registry.handle(ExternalGroupReactCall(
      groupId: 'g-1',
      memberId: 'm-2',
      arguments: {'pass': true, 'message': ''},
    ));
    obs('无 bridge 成员=${missing.text}');
    expect(missing.isError, isTrue);
    expect(missing.text, contains('没有在等待交卷'));

    registry.detach('m-1');
    final afterDetach = registry.handle(call({'pass': true, 'message': ''}));
    obs('detach 后=${afterDetach.text}');
    expect(afterDetach.isError, isTrue);
    expect(bridge.latched, isTrue, reason: 'detach 不改已经交卷的决定');
  });

  test('错误文本与内置 groupReactErrorResult 同款（极简一行）', () {
    final bridge = GroupReactBridge(groupId: 'g-1', memberId: 'm-1');
    final result = bridge.handle(call({'pass': 'yes', 'message': 'x'}));
    final expected = groupReactErrorResult('invalid_group_react：pass 必须是布尔值');
    obs('错误文本="${result.text}" 期望="$expected"');
    expect(result.text, expected);
  });
}
