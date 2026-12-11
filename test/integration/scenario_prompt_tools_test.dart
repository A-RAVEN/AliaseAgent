import 'dart:convert';

import 'package:alias_agent/services/app_tool_executor.dart';
import 'package:alias_agent/services/prompt_library_tools.dart';
import 'package:flutter_test/flutter_test.dart';

import 'helpers/group_core_harness.dart';

void main() {
  test('工具执行时依据绑定的实例与授权检查，不能借用同模板成员身份', () async {
    final harness = await GroupCoreHarness.start();
    addTearDown(harness.stop);
    Future<Map> rpc(String name, Map<String, dynamic> params) async {
      final response = await harness.ws.request(name, params);
      expect(response['error'], isNull, reason: '$name: $response');
      return response['result'] as Map;
    }

    final scene = (await rpc('scene.create', {'name': '桌面跑团'}))['scene']['id'];
    final other = (await rpc('scene.create', {'name': '开发协作'}))['scene']['id'];
    final hidden = (await rpc('prompt.save', {
      'sceneId': other,
      'name': '另一场景的条目',
      'kind': 'fragment',
      'summary': '检索标记',
      'body': 'other-scene-canary',
    }))['item'];
    final group =
        (await rpc('group.create', {
              'title': '战役一',
              'commonNotes': 'public-world',
            }))['group']['id']
            as String;
    Future<String> add(String name, String secret) async =>
        (await rpc('group.member.add', {
              'groupId': group,
              'name': name,
              'templateName': 'general',
              'promptComposition': {'sceneId': scene, 'fragments': []},
              'privateNotes': secret,
            }))['member']['id']
            as String;
    final owner = await add('城主', 'owner-canary');
    final player = await add('玩家', 'player-canary');

    AppToolExecutor toolsFor(String member, List<String> grants) =>
        AppToolExecutor(
          sidecar: harness.sidecar,
          handle: member,
          model: 'fixture',
          commandTimeoutMs: 1,
          commandMaxTimeoutMs: 1,
          spillPreviewChars: 100,
          acceptsImages: false,
          promptContext: PromptToolContext(group, member, grants),
        );
    final readOnly = toolsFor(player, [promptLookupTool]);
    final writer = toolsFor(owner, [promptDraftTool]);
    final draft = {
      'name': '发言规则',
      'summary': '检索标记',
      'body': '轮流发言',
      'kind': 'fragment',
    };
    expect(
      (await writer.execute(promptDraftTool, draft, onWorker: false))['ok'],
      isTrue,
    );
    expect(
      (await readOnly.execute(promptDraftTool, draft, onWorker: false))['ok'],
      isFalse,
    );
    Future<Map<String, dynamic>> lookup(Map<String, dynamic> input) =>
        readOnly.execute(promptLookupTool, input, onWorker: false);
    final results =
        jsonDecode(
              (await lookup({'action': 'search', 'query': '检索标记'}))['content'],
            )
            as List;
    expect(results.map((e) => e['name']), ['发言规则']);
    final preview = (await lookup({'action': 'preview'}))['content'] as String;
    expect(preview, contains('player-canary'));
    expect(preview, contains('public-world'));
    expect(preview, isNot(contains('owner-canary')));
    expect(
      (await lookup({'action': 'preview', 'memberId': owner}))['ok'],
      false,
    );
    final rejected = await lookup({
      'action': 'read',
      'id': hidden['id'],
      'revision': 1,
    });
    final absent = await lookup({
      'action': 'read',
      'id': 'absent',
      'revision': 1,
    });
    expect(rejected, absent);
    expect(rejected['ok'], false);
    final forged = await writer.execute(promptDraftTool, {
      ...draft,
      'sceneId': other,
    }, onWorker: false);
    expect(forged['ok'], false);
    expect(
      (await rpc('prompt.search', {'sceneId': other}))['items'],
      hasLength(1),
    );
  });
}
