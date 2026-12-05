import 'package:flutter_test/flutter_test.dart';

import 'package:alias_agent/services/external/bootstrap_prompt.dart';

/// bootstrap 情境（change `add-external-harness-agent` 任务 4.2 / design D3/D4）。
///
/// 只装每轮会变/首轮需要的情境：单聊或群名、工作区、群名册（只显示名）、触发消息，
/// 以及「更早的 native 历史不在本 thread 里」这句边界。人格不在这里（走 thread 级
/// developerInstructions），模板名不得进入模型可见处。
void main() {
  void obs(String line) {
    // ignore: avoid_print
    print('  [OBS] $line');
  }

  test('群聊 bootstrap：群名 / 工作区 / 名册 / 触发消息 / 历史边界', () {
    final text = buildBootstrapPrompt(
      isGroup: true,
      groupName: '周会',
      workspace: r'C:\work\proj',
      rosterDisplayNames: const ['甲', '乙', '丙'],
      triggerMessage: '@甲 讲个笑话',
      triggeredByName: '用户',
    );
    obs('群聊 bootstrap=\n$text');
    expect(text, contains('周会'));
    expect(text, contains(r'C:\work\proj'));
    expect(text, contains('甲、乙、丙'));
    expect(text, contains('@甲 讲个笑话'));
    expect(text, contains('用户'));
    expect(text, contains('更早的 native 历史不在本 thread 里'),
        reason: '必须明确告诉模型 thread 从哪开始');
    expect(text, isNot(contains('模板')),
        reason: '模板名/角色名不是模型可见身份');
  });

  test('单聊 bootstrap：不与群名册混用', () {
    final text = buildBootstrapPrompt(
      isGroup: false,
      workspace: r'C:\work\single',
      triggerMessage: '你好',
      rosterDisplayNames: const ['不该出现'],
    );
    obs('单聊 bootstrap=\n$text');
    expect(text, contains('单聊'));
    expect(text, contains(r'C:\work\single'));
    expect(text, contains('你好'));
    expect(text, isNot(contains('不该出现')),
        reason: '单聊没有群名册');
    expect(text, contains('更早的 native 历史不在本 thread 里'));
  });

  test('名册随输入变化（改名 / 加人 / 移除在下一轮可见）', () {
    String build(List<String> roster) => buildBootstrapPrompt(
          isGroup: true,
          groupName: '组',
          workspace: 'ws',
          rosterDisplayNames: roster,
        );
    final before = build(const ['甲', '乙']);
    final after = build(const ['甲', '丁']);
    obs('名册前="$before"');
    obs('名册后="$after"');
    expect(before, contains('甲、乙'));
    expect(before, isNot(contains('丁')));
    expect(after, contains('甲、丁'));
    expect(after, isNot(contains('乙')));
    expect(before, isNot(equals(after)));
  });

  test('没有触发消息时不留空的「触发消息」段', () {
    final text = buildBootstrapPrompt(
      isGroup: true,
      groupName: '组',
      workspace: 'ws',
      rosterDisplayNames: const ['甲'],
    );
    obs('无触发消息=\n$text');
    expect(text, isNot(contains('【触发消息】')));
    expect(text, contains('【历史边界】'));
  });

  test('名册为空时不写空名单（但群名与工作区仍在）', () {
    final text = buildBootstrapPrompt(
      isGroup: true,
      groupName: '空组',
      workspace: 'ws',
      rosterDisplayNames: const [],
    );
    obs('空名册=\n$text');
    expect(text, isNot(contains('【群成员】')));
    expect(text, contains('空组'));
    expect(text, contains('ws'));
  });
}
