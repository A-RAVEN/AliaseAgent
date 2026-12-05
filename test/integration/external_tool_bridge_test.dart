import 'dart:convert';

import 'package:flutter_test/flutter_test.dart';

import 'helpers/external_group_harness.dart';

/// 桥的**通用工具面**（change `add-external-harness-agent` 任务 14.1 / design D5 第③类）。
///
/// 真无头核心 + 真 WS + 假 sidecar + 假 App Server：假 App Server 像真实 Codex 一样经
/// Streamable HTTP MCP 端点调用我们暴露的应用工具。
/// 判据：
///   ① `tools/list` 只含调用方模板勾选的工具（+ 交卷工具），未勾选的看不到；
///   ② `tools/call` 转发 sidecar 既有执行路径，结果文本与截断标记原样透传；
///   ③ 执行错误回 `isError:true` 的极简一行（原因 + 重调提示）；
///   ④ 未勾选工具调用得到 MCP 未知工具错误，sidecar 一次都不被调用。
void main() {
  late ExternalGroupHarness harness;

  tearDown(() async {
    await harness.stop();
  });

  void obs(String line) {
    // ignore: avoid_print
    print('  [OBS] $line');
  }

  Future<Map<String, dynamic>> runGroupWithTools({
    required List<String> tools,
    required List<String> envLines,
    String reactScript = 'valid',
  }) async {
    harness = await ExternalGroupHarness.start(
      reactScript: reactScript,
      externalTools: tools,
      extraEnv: envLines,
    );
    final groupId = await harness.createGroup(
      title: '工具桥组',
      reactionsEnabled: true,
      maxRounds: 1,
      parallelEnabled: false,
    );
    final externalId =
        await harness.addMember(groupId, '外部', templateName: 'external');
    await harness.ws.request('group.send', {'groupId': groupId, 'text': '干活'});
    final chain = await harness.waitForChain(groupId);
    obs('链=${chain['status']} steps=${(chain['steps'] as List).map((s) => '${(s as Map)['memberId']}/${s['status']}').toList()}');
    expect(chain['status'], 'completed');
    final steps = (chain['steps'] as List).cast<Map>();
    expect(steps.single['status'], 'replied',
        reason: '工具调用后仍应经 group_react 正常交卷');
    return {'groupId': groupId, 'memberId': externalId};
  }

  test('tools/list 按模板勾选；tools/call 转发 sidecar 且文本/截断标记原样透传', () async {
    const readText = 'hello from sidecar\n'
        '[spill refs: content=spill-1 (1000 bytes, 500 omitted)]';
    harness = await ExternalGroupHarness.start(
      reactScript: 'valid',
      externalTools: const ['read_file', 'browser_navigate'],
      browserTools: true,
      extraEnv: const [
        'set FAKE_CODEX_LIST_TOOLS=1',
        'set FAKE_CODEX_APP_TOOL_SCRIPT=read_file={"path":"note.txt"};;'
            'browser_navigate={"url":"https://example.com"}',
      ],
    );
    harness.sidecar.stubReadFile(
        jsonEncode({'ok': true, 'content': readText, 'path': 'note.txt'}));
    harness.sidecar.stubBrowserNavigate(jsonEncode({
      'ok': true,
      'url': 'https://example.com',
      'title': 'Example',
      'snapshot': 'Example page body',
    }));
    final groupId = await harness.createGroup(
      title: '工具桥组',
      reactionsEnabled: true,
      maxRounds: 1,
      parallelEnabled: false,
    );
    await harness.addMember(groupId, '外部', templateName: 'external');
    await harness.ws.request('group.send', {'groupId': groupId, 'text': '干活'});
    final chain = await harness.waitForChain(groupId);
    expect(chain['status'], 'completed');

    final lists = harness.mcpToolLists();
    obs('tools/list 次数=${lists.length}');
    expect(lists, isNotEmpty, reason: '假 App Server 应当像真实 Codex 一样请求 tools/list');
    final tools = ((lists.first['response'] as Map)['result'] as Map)['tools']
        as List;
    final names = [for (final tool in tools) (tool as Map)['name']];
    obs('tools/list=$names');
    expect(names, containsAll(['read_file', 'browser_navigate', 'group_react']));
    expect(names, isNot(contains('run_command')),
        reason: '未勾选的工具不得暴露');
    // MCP Tool 结构要求 camelCase `inputSchema`：Anthropic 目录里的 `input_schema`
    // 会让真 rmcp 反序列化整份 tools/list 失败，所有工具对模型不可见（真机抓包 2026-12-05）。
    for (final tool in tools.cast<Map>()) {
      expect(tool.keys.toSet(), {'name', 'description', 'inputSchema'},
          reason: '每个工具对象只许有 MCP 的 name/description/inputSchema');
    }
    expect(jsonEncode(tools), isNot(contains('input_schema')));

    final reads = harness.sidecar.callsOf('read_file');
    obs('sidecar read_file=${reads.map((c) => c.requestJson).toList()}');
    expect(reads, hasLength(1));
    expect(reads.single.requestJson, contains('note.txt'));
    final navs = harness.sidecar.callsOf('browser_navigate');
    expect(navs, hasLength(1));
    expect(navs.single.requestJson, contains('https://example.com'));

    final calls = harness.mcpCalls();
    final readCall = calls.firstWhere((c) => c['tool'] == 'read_file');
    final readResult = (readCall['response'] as Map)['result'] as Map;
    obs('read_file 结果=${jsonEncode(readResult)}');
    expect(readResult['isError'], isFalse);
    expect((readResult['content'] as List).single['text'], readText,
        reason: '结果文本与截断标记必须原样透传，不得二次加工');
    final navCall = calls.firstWhere((c) => c['tool'] == 'browser_navigate');
    final navText =
        ((navCall['response'] as Map)['result'] as Map)['content'] as List;
    expect('${navText.single['text']}', contains('Example page body'));
  });

  test('未勾选工具：MCP 未知工具错误，sidecar 一次都不调', () async {
    await runGroupWithTools(
      tools: const ['read_file'],
      envLines: const [
        'set FAKE_CODEX_APP_TOOL_SCRIPT=run_command={"command":"echo hi"}',
      ],
    );
    final calls = harness.mcpCalls();
    final call = calls.firstWhere((c) => c['tool'] == 'run_command');
    obs('run_command 响应=${jsonEncode(call['response'])}');
    expect((call['response'] as Map)['error'], isNotNull,
        reason: '未勾选的应用工具必须得到 MCP 未知工具错误');
    expect(harness.sidecar.callsOf('run_command'), isEmpty,
        reason: '未勾选的工具绝不能被转发执行');
  });

  test('执行错误：isError 极简一行（原因 + 重调提示），不抛 MCP 协议错', () async {
    harness = await ExternalGroupHarness.start(
      reactScript: 'valid',
      externalTools: const ['read_file'],
      extraEnv: const [
        'set FAKE_CODEX_APP_TOOL_SCRIPT=read_file={"path":"secret.txt"}',
      ],
    );
    harness.sidecar.stubToolThrow('read_file', 'disk boom');
    final groupId = await harness.createGroup(
      title: '工具错误组',
      reactionsEnabled: true,
      maxRounds: 1,
      parallelEnabled: false,
    );
    await harness.addMember(groupId, '外部', templateName: 'external');
    await harness.ws.request('group.send', {'groupId': groupId, 'text': '再干活'});
    final chain = await harness.waitForChain(groupId);
    expect(chain['status'], 'completed');
    final calls = harness.mcpCalls()
        .where((c) => c['tool'] == 'read_file')
        .toList();
    expect(calls, isNotEmpty);
    final response = calls.last['response'] as Map;
    final result = response['result'] as Map;
    final text = '${(result['content'] as List).single['text']}';
    obs('错误返回 text="$text"');
    expect(result['isError'], isTrue);
    expect(text, contains('disk boom'));
    expect(text, contains('修正后重新调用 read_file。'));
    expect(text.split('\n'), hasLength(1), reason: '执行错误只回极简一行');
  });
}
