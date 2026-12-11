import 'package:flutter_test/flutter_test.dart';

import 'package:alias_agent/models/message.dart';

import 'helpers/external_group_harness.dart';

/// 外部成员的反应状态映射（change `add-external-harness-agent` 任务 8.3 / design D5）。
///
/// `group_react` 的四种结局 → 封闭状态：pass→passed / forced_pass，空 message→empty /
/// forced_empty，发言→replied；公开行只存正文、作者是成员、visibility=public。
void main() {
  late ExternalGroupHarness harness;

  tearDown(() async {
    await harness.stop();
  });

  void obs(String line) {
    // ignore: avoid_print
    print('  [OBS] $line');
  }

  Future<
      ({
        String groupId,
        List<Map<String, dynamic>> steps,
        List<Map<String, dynamic>> rows,
      })> runScenario({
    required String script,
    required String text,
    bool mention = false,
    List<String> extraEnv = const [],
  }) async {
    harness = await ExternalGroupHarness.start(reactScript: script, extraEnv: extraEnv);
    final groupId = await harness.createGroup(
      title: '反应组',
      reactionsEnabled: true,
      maxRounds: 1,
    );
    final externalId =
        await harness.addMember(groupId, '外部', templateName: 'external');
    final trigger = mention ? '@外部 $text' : text;
    final sent = await harness.ws.request('group.send', {
      'groupId': groupId,
      'text': trigger,
    });
    obs('group.send=${sent['result']}（script=$script mention=$mention）');
    final chain = await harness.waitForChain(groupId);
    final steps = (chain['steps'] as List).cast<Map<String, dynamic>>();
    obs('链=${chain['status']} steps='
        '${steps.map((s) => '${s['memberId']}/${s['status']}/${s['source']}').toList()}');
    final messages = (await harness.ws.request('message.query', {
      'sessionId': groupId,
      'pageSize': 100,
    }))['result'] as Map;
    final rows = (messages['messages'] as List).cast<Map<String, dynamic>>();
    obs('消息=${rows.map((m) => '${m['role']}/${m['author']}/${m['visibility']}/"${m['content']}"').toList()}');
    expect(steps, hasLength(1));
    expect(steps.single['memberId'], externalId);
    return (groupId: groupId, steps: steps, rows: rows);
  }

  test('普通成员工具桥初始化失败不会向模型发出提醒或占用纠正', () async {
    final result = await runScenario(script: 'text', text: '开会',
        extraEnv: ['set FAKE_CODEX_CATALOG_MODE=bridge-failure']);
    expect(result.steps.single['error'], contains('无法连接本地工具服务'));
    expect(result.steps.single['correctionsUsed'], isNull);
    expect(harness.turnInputs(), isEmpty);
  });

  test('自愿轮 pass=true ⇒ passed，无公开行', () async {
    final result = await runScenario(script: 'pass', text: '随便聊聊');
    expect(result.steps.single['status'], 'passed');
    expect(result.steps.single['source'], 'reaction');
    expect(result.rows.where((m) => m['role'] == 'assistant'), isEmpty);
  });

  test('点名强制轮 pass=true ⇒ forced_pass，无公开行', () async {
    final result =
        await runScenario(script: 'pass', text: '你必须说', mention: true);
    expect(result.steps.single['status'], 'forced_pass');
    expect(result.steps.single['source'], 'mention');
    expect(result.rows.where((m) => m['role'] == 'assistant'), isEmpty);
  });

  test('自愿轮空 message ⇒ empty', () async {
    final result = await runScenario(script: 'empty', text: '随便聊聊');
    expect(result.steps.single['status'], 'empty');
  });

  test('点名强制轮空 message ⇒ forced_empty', () async {
    final result = await runScenario(script: 'empty', text: '你说', mention: true);
    expect(result.steps.single['status'], 'forced_empty');
  });

  test('replied：公开行只存正文、作者=成员、visibility=public', () async {
    final result = await runScenario(script: 'valid', text: '讲一句');
    expect(result.steps.single['status'], 'replied');
    final public = result.rows.where((m) =>
        m['role'] == 'assistant' &&
        m['visibility'] == Message.visibilityPublic &&
        (m['content'] as String).isNotEmpty);
    obs('公开行=${public.map((m) => '${m['author']}/"${m['content']}"').toList()}');
    expect(public, hasLength(1));
    expect(public.single['author'], result.steps.single['memberId']);
    expect(public.single['content'], '第 1 轮发言');
    expect(public.single['toolCalls'], isNull,
        reason: '群成员最终公开行只存正文');
    expect(public.single['thinking'], isNull);
  });
}
