import 'dart:convert';
import 'dart:io';

import 'package:flutter/foundation.dart';
import 'package:flutter_test/flutter_test.dart';

import 'package:alias_agent/services/app_tool_executor.dart';
import 'package:alias_agent/services/external/mcp_server.dart';
import 'package:alias_agent/services/tool_catalog.dart';

import 'helpers/fake_sidecar.dart';

/// 作为 MCP server 的 group_react 桥——协议层（change `add-external-harness-agent`
/// 任务 6.1 / design D5）。
///
/// 真实 loopback HTTP：只暴露 `group_react`；每成员 UUID 令牌映射 (groupId, memberId)；
/// 未知令牌 → MCP 错误且不调业务处理；令牌不进日志/响应。
void main() {
  late HttpServer server;
  late ExternalMcpTokenRegistry tokens;
  late List<ExternalGroupReactCall> calls;
  late ExternalMcpServer mcp;

  setUp(() async {
    tokens = ExternalMcpTokenRegistry();
    calls = <ExternalGroupReactCall>[];
    mcp = ExternalMcpServer(
      tokens: tokens,
      handler: (call) async {
        calls.add(call);
        return const ExternalToolCallResult(text: '已记录：本轮发言。');
      },
    );
    server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
    server.listen((request) async {
      final handled = await mcp.handle(request);
      if (!handled) {
        request.response.statusCode = HttpStatus.notFound;
        await request.response.close();
      }
    });
  });

  tearDown(() async {
    await server.close(force: true);
  });

  void obs(String line) {
    // ignore: avoid_print
    print('  [OBS] $line');
  }

  Future<(int, String, Map<String, String>)> post(
    String path,
    Object body, {
    Map<String, String>? headers,
  }) async {
    final client = HttpClient();
    try {
      final request = await client.postUrl(
          Uri.parse('http://127.0.0.1:${server.port}$path'));
      request.headers.contentType =
          ContentType('application', 'json', charset: 'utf-8');
      request.headers.set('accept', 'application/json, text/event-stream');
      headers?.forEach(request.headers.set);
      request.add(utf8.encode(jsonEncode(body)));
      final response = await request.close();
      final text = await utf8.decoder.bind(response).join();
      final responseHeaders = <String, String>{};
      response.headers.forEach((name, values) {
        responseHeaders[name.toLowerCase()] = values.join(',');
      });
      return (response.statusCode, text, responseHeaders);
    } finally {
      client.close(force: true);
    }
  }

  test('initialize / tools/list：只暴露 group_react（schema 与内置一致）', () async {
    final token = tokens.issue(groupId: 'g-1', memberId: 'm-1');
    final init = await post('/mcp/$token', {
      'jsonrpc': '2.0',
      'id': 1,
      'method': 'initialize',
      'params': {
        'protocolVersion': '2025-06-18',
        'capabilities': <String, dynamic>{},
        'clientInfo': {'name': 'codex', 'version': '0.171.0'},
      },
    });
    obs('initialize ⇒ status=${init.$1} body=${init.$2}');
    final initJson = jsonDecode(init.$2) as Map<String, dynamic>;
    expect(init.$1, 200);
    expect(initJson['error'], isNull);
    final initResult = initJson['result'] as Map;
    expect(initResult['protocolVersion'], '2025-06-18');
    expect((initResult['capabilities'] as Map).containsKey('tools'), isTrue);
    expect(init.$3['content-type'], contains('application/json'));
    expect(init.$3.containsKey('mcp-session-id'), isFalse,
        reason: '本实现是无状态 Streamable HTTP：不发会话 id');

    final notification = await post('/mcp/$token', {
      'jsonrpc': '2.0',
      'method': 'notifications/initialized',
    });
    obs('initialized 通知 ⇒ status=${notification.$1} body="${notification.$2}"');
    expect(notification.$1, 202);
    expect(notification.$2, isEmpty);

    final list = await post('/mcp/$token', {
      'jsonrpc': '2.0',
      'id': 2,
      'method': 'tools/list',
    });
    final listJson = jsonDecode(list.$2) as Map<String, dynamic>;
    final tools = (listJson['result'] as Map)['tools'] as List;
    obs('tools/list ⇒ ${jsonEncode(tools)}');
    expect(tools, hasLength(1));
    final tool = tools.single as Map;
    expect(tool['name'], 'group_react');
    final schema = tool['inputSchema'] as Map;
    expect(schema['type'], 'object');
    expect((schema['properties'] as Map).keys.toSet(), {'pass', 'message', 'attachment_ids'});
    expect(schema['required'], containsAll(['pass', 'message']));
  });

  test('tools/call：按令牌归属 (groupId, memberId)，参数原样交给业务处理', () async {
    final token = tokens.issue(groupId: 'g-7', memberId: 'm-7');
    final response = await post('/mcp/$token', {
      'jsonrpc': '2.0',
      'id': 3,
      'method': 'tools/call',
      'params': {
        'name': 'group_react',
        'arguments': {'pass': false, 'message': '我补充一点'},
      },
    });
    final json = jsonDecode(response.$2) as Map<String, dynamic>;
    obs('tools/call ⇒ ${response.$2}');
    expect(response.$1, 200);
    expect(json['error'], isNull);
    final result = json['result'] as Map;
    expect(result['isError'], isFalse);
    expect((result['content'] as List).single['text'], '已记录：本轮发言。');
    expect(calls, hasLength(1));
    expect(calls.single.groupId, 'g-7');
    expect(calls.single.memberId, 'm-7');
    expect(calls.single.arguments['pass'], isFalse);
    expect(calls.single.arguments['message'], '我补充一点');
  });

  test('群主成员 tools/list 加挂 group_route；非群主不挂（任务 14.4）', () async {
    tokens = ExternalMcpTokenRegistry();
    mcp = ExternalMcpServer(
      tokens: tokens,
      handler: (call) async =>
          const ExternalToolCallResult(text: '已记录：本轮发言。'),
      routeHandler: (call) async =>
          const ExternalToolCallResult(text: '已记录：本轮路由已提交。'),
      isGroupOwner: (identity) async => identity.memberId == 'owner-1',
    );
    final ownerToken = tokens.issue(groupId: 'g-1', memberId: 'owner-1');
    final memberToken = tokens.issue(groupId: 'g-1', memberId: 'member-1');
    Future<List<Map>> listTools(String token) async {
      final response = await post('/mcp/$token', {
        'jsonrpc': '2.0',
        'id': 100,
        'method': 'tools/list',
      });
      final json = jsonDecode(response.$2) as Map<String, dynamic>;
      return (((json['result'] as Map)['tools'] as List))
          .cast<Map>()
          .toList();
    }

    final ownerToolList = await listTools(ownerToken);
    final memberToolList = await listTools(memberToken);
    final ownerTools = [for (final tool in ownerToolList) '${tool['name']}'];
    final memberTools = [for (final tool in memberToolList) '${tool['name']}'];
    obs('群主 tools/list=$ownerTools');
    obs('非群主 tools/list=$memberTools');
    expect(ownerTools, containsAll(['group_react', 'group_route']));
    expect(memberTools, contains('group_react'));
    expect(memberTools, isNot(contains('group_route')),
        reason: 'group_route 只对群主成员挂载');

    // MCP Tool 结构：键集合恰为 {name, description, inputSchema}；Anthropic 的
    // snake_case `input_schema` 会让真 rmcp 反序列化整份清单失败（2026-12-05 真机
    // 抓到：所有工具对模型不可见）。
    for (final tool in ownerToolList) {
      expect(tool.keys.toSet(), {'name', 'description', 'inputSchema'},
          reason: 'MCP tools/list 的工具对象键名必须是 camelCase inputSchema');
      expect(tool['inputSchema'], isA<Map>());
    }
    expect(jsonEncode(ownerToolList), isNot(contains('input_schema')));
  });

  test('按轮类型校验交卷工具：交错调用回 isError 一行点名该用哪个（任务 14.4）', () async {
    tokens = ExternalMcpTokenRegistry();
    final rounds = ExternalMcpRoundRegistry();
    mcp = ExternalMcpServer(
      tokens: tokens,
      handler: (call) async =>
          const ExternalToolCallResult(text: '已记录：本轮发言。'),
      routeHandler: (call) async =>
          const ExternalToolCallResult(text: '已记录：本轮路由已提交。'),
      rounds: rounds,
      isGroupOwner: (identity) async => true,
    );
    final token = tokens.issue(groupId: 'g-1', memberId: 'owner-1');
    Future<Map> callTool(String name) async {
      final response = await post('/mcp/$token', {
        'jsonrpc': '2.0',
        'id': 101,
        'method': 'tools/call',
        'params': {
          'name': name,
          'arguments': {
            'pass': true,
            'message': '',
            'members': <String>[],
          },
        },
      });
      return (jsonDecode(response.$2) as Map)['result'] as Map;
    }

    rounds.setMember('owner-1', ExternalMcpRoundMode.reaction);
    final routeInReaction = await callTool('group_route');
    obs('反应轮调 group_route ⇒ ${routeInReaction['content']}');
    expect(routeInReaction['isError'], isTrue);
    expect('${(routeInReaction['content'] as List).single['text']}',
        contains('本轮是反应轮：请用 group_react 交卷'));

    rounds.setMember('owner-1', ExternalMcpRoundMode.ownerRoute);
    final reactInOwner = await callTool('group_react');
    obs('群主轮调 group_react ⇒ ${reactInOwner['content']}');
    expect(reactInOwner['isError'], isTrue);
    expect('${(reactInOwner['content'] as List).single['text']}',
        contains('本轮是群主合并轮：请用 group_route 交卷'));
  });

  test('目录工具的 Anthropic 专属键不直通 MCP：只留三键并留一行日志', () async {
    final logs = <String>[];
    final original = debugPrint;
    debugPrint = (String? message, {int? wrapWidth}) {
      if (message != null) logs.add(message);
    };
    addTearDown(() => debugPrint = original);
    ToolCatalog.instance.seed({
      'custom_tool': {
        'name': 'custom_tool',
        'description': '自定义工具',
        'input_schema': {
          'type': 'object',
          'properties': <String, dynamic>{},
        },
        'cache_control': {'type': 'ephemeral'},
        'strict': true,
      },
    });
    addTearDown(ToolCatalog.instance.reset);

    final tokens = ExternalMcpTokenRegistry();
    final sidecar = FakeSidecar();
    final identity = ExternalMcpIdentity(sessionId: 's-1');
    final registry = ExternalMcpToolRegistry()
      ..register(ExternalToolBridge(
        identity: identity,
        sidecar: sidecar,
        handle: 's-1',
        toolNames: const ['custom_tool'],
        executor: AppToolExecutor(
          sidecar: sidecar,
          handle: 's-1',
          commandTimeoutMs: 120000,
          commandMaxTimeoutMs: 600000,
          spillPreviewChars: 1000,
          acceptsImages: false,
          model: 'm',
        ),
      ));
    mcp = ExternalMcpServer(tokens: tokens, appTools: registry);
    final token = tokens.issueForSession(sessionId: 's-1');
    final response = await post('/mcp/$token', {
      'jsonrpc': '2.0',
      'id': 200,
      'method': 'tools/list',
    });
    final json = jsonDecode(response.$2) as Map<String, dynamic>;
    final tools = ((json['result'] as Map)['tools'] as List).cast<Map>();
    obs('自定义工具 tools/list=$tools');
    expect(tools, hasLength(1));
    expect(tools.single.keys.toSet(), {'name', 'description', 'inputSchema'});
    expect(tools.single['inputSchema'], isA<Map>());
    expect(jsonEncode(tools), isNot(contains('input_schema')));
    expect(jsonEncode(tools), isNot(contains('cache_control')));
    expect(logs.join('\n'), contains('非 MCP 键已丢弃'));
  });

  test('未知令牌：MCP 错误、不调业务处理、响应与日志都不含令牌', () async {
    final logs = <String>[];
    final original = debugPrint;
    debugPrint = (String? message, {int? wrapWidth}) {
      if (message != null) logs.add(message);
    };
    addTearDown(() => debugPrint = original);

    const bogus = '00000000-0000-4000-8000-000000000000';
    final response = await post('/mcp/$bogus', {
      'jsonrpc': '2.0',
      'id': 4,
      'method': 'tools/call',
      'params': {
        'name': 'group_react',
        'arguments': {'pass': true, 'message': ''},
      },
    });
    final json = jsonDecode(response.$2) as Map<String, dynamic>;
    obs('未知令牌 ⇒ ${response.$2}');
    expect(json['error'], isNotNull);
    expect(calls, isEmpty, reason: '未知令牌不许改动任何群状态');
    expect(response.$2, isNot(contains(bogus)));
    expect(logs.join('\n'), isNot(contains(bogus)),
        reason: '令牌绝不进日志');
  });

  test('未知工具 / GET SSE / DELETE：可归因拒绝或事件流', () async {
    final token = tokens.issue(groupId: 'g-1', memberId: 'm-1');
    final unknown = await post('/mcp/$token', {
      'jsonrpc': '2.0',
      'id': 5,
      'method': 'tools/call',
      'params': {'name': 'rm_rf', 'arguments': <String, dynamic>{}},
    });
    final unknownJson = jsonDecode(unknown.$2) as Map<String, dynamic>;
    obs('未知工具 ⇒ ${unknown.$2}');
    expect(unknownJson['error'], isNotNull);
    expect(calls, isEmpty);

    final client = HttpClient();
    try {
      // 真实 Codex 的 rmcp 客户端会开一条 GET SSE 收 tool-list 变更；服务端要接受
      // 并保持事件流（只发心跳），不能回 405。
      final get = await client.getUrl(
          Uri.parse('http://127.0.0.1:${server.port}/mcp/$token'));
      final getResponse = await get.close();
      obs('GET ⇒ ${getResponse.statusCode} ${getResponse.headers.contentType}');
      expect(getResponse.statusCode, 200);
      expect(getResponse.headers.contentType?.mimeType, 'text/event-stream');

      final heartbeats = await utf8.decoder
          .bind(getResponse)
          .transform(const LineSplitter())
          .where((line) => line == ': ping')
          .take(2)
          .toList()
          .timeout(const Duration(seconds: 35));
      expect(heartbeats, [': ping', ': ping']);

      final delete = await client.deleteUrl(
          Uri.parse('http://127.0.0.1:${server.port}/mcp/$token'));
      final deleteResponse = await delete.close();
      await utf8.decoder.bind(deleteResponse).join();
      obs('DELETE ⇒ ${deleteResponse.statusCode}');
      expect(deleteResponse.statusCode, 405);

    } finally {
      client.close(force: true);
    }
  }, timeout: const Timeout(Duration(seconds: 45)));

  test('active direct MCP SSE ends when the server shuts down', () async {
    final token = tokens.issue(groupId: 'g-1', memberId: 'm-1');
    final client = HttpClient();
    try {
      final request = await client.getUrl(
        Uri.parse('http://127.0.0.1:${server.port}/mcp/$token'),
      );
      final response = await request.close().timeout(const Duration(seconds: 2));
      expect(response.statusCode, 200);
      mcp.closeEventStreams();
      final remaining = await utf8.decoder.bind(response).join().timeout(
        const Duration(seconds: 2),
      );
      expect(remaining, ':\n\n');
    } finally {
      client.close(force: true);
    }
  });

}
