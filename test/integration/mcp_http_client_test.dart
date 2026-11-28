// Streamable HTTP 传输的集成用例（change `add-mcp-client` 任务 7.1，先红后绿）。
//
// 真 `HttpServer` 绑 `127.0.0.1:0`（不联网、无固定端口）。断言前先打印收到的请求头与
// 响应体。覆盖哪几件事：
//   ① modern + `application/json` 响应 ⇒ 能取到结果，且请求头含
//      `Accept: application/json, text/event-stream`、`MCP-Protocol-Version`、
//      `Mcp-Method`、`Mcp-Name`（用户头与必需头同名时必需头胜出）；
//   ② `text/event-stream` 响应（先发 notification，再发匹配 id 的 result）⇒ 能取到结果；
//   ③ `-32022` + `data.supported` ⇒ 选到本端支持的版本并继续；
//   ④ `400` 且 body 不是可识别 modern 错误 ⇒ 回退 `initialize` 并把 `Mcp-Session-Id`
//      带到后续请求；
//   ⑤ 会话 `404` ⇒ 该次调用失败并带 `httpStatus=404`（管理器据此标记需重连）；
//   ⑥ 服务端拖延 ⇒ 超时失败（注入小超时）；
//   ⑦ `tools/list` 第二页请求体里带第一页给的 `cursor`；
//   ⑧ `Mcp-Name` 含非 ASCII ⇒ 按 `=?base64?...?=` 编码。
import 'dart:convert';
import 'dart:io';

import 'package:flutter/foundation.dart';
import 'package:flutter_test/flutter_test.dart';

import 'package:alias_agent/models/mcp_config.dart';
import 'package:alias_agent/services/mcp/http_transport.dart';
import 'package:alias_agent/services/mcp/mcp_connection.dart';
import 'package:alias_agent/services/mcp/mcp_result.dart';
import 'package:alias_agent/services/mcp/mcp_tools.dart';

void _obs(String label, Object? value) {
  // ignore: avoid_print
  print('[mcp http] $label: $value');
}

class _Record {
  _Record(this.body, this.headers);

  final Map<String, dynamic> body;
  final Map<String, String> headers;

  String get method => '${body['method']}';
}

typedef _Handler = Future<void> Function(HttpRequest request);

class _Harness {
  _Harness(this._server) {
    _server.listen((request) async {
      final raw = await utf8.decodeStream(request);
      Map<String, dynamic> body = <String, dynamic>{};
      try {
        final decoded = jsonDecode(raw);
        if (decoded is Map) body = Map<String, dynamic>.from(decoded);
      } catch (_) {
        // 非 JSON 请求体：留空，交给 handler。
      }
      records.add(_Record(body, <String, String>{
        for (final name in <String>[
          'accept',
          'content-type',
          'mcp-protocol-version',
          'mcp-method',
          'mcp-name',
          'mcp-session-id',
          'x-custom',
        ])
          name: request.headers.value(name) ?? '',
      }));
      try {
        await handler(request);
      } catch (e) {
        _obs('handler 抛错', e);
        try {
          request.response.statusCode = 500;
          await request.response.close();
        } catch (_) {}
      }
    });
  }

  final HttpServer _server;
  final List<_Record> records = <_Record>[];
  late _Handler handler;

  int get port => _server.port;
  String get url => 'http://127.0.0.1:$port/mcp';

  static Future<_Harness> start() async {
    final server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
    return _Harness(server);
  }

  Future<void> close() async {
    await _server.close(force: true);
  }
}

Future<void> _json(HttpRequest request, Map<String, dynamic> payload,
    {int status = 200, Map<String, String> headers = const {}}) async {
  request.response.statusCode = status;
  request.response.headers.contentType = ContentType.json;
  headers.forEach((key, value) => request.response.headers.set(key, value));
  request.response.write(jsonEncode(payload));
  await request.response.close();
}

Map<String, dynamic> _result(Object? id, Map<String, dynamic> result) =>
    <String, dynamic>{'jsonrpc': '2.0', 'id': id, 'result': result};

Map<String, dynamic> _toolsResult(List<String> names, {String? cursor}) {
  final result = <String, dynamic>{
    'tools': <Object>[
      for (final name in names)
        <String, dynamic>{
          'name': name,
          'description': 'fake $name',
          'inputSchema': <String, dynamic>{'type': 'object'},
        },
    ],
  };
  if (cursor != null) result['nextCursor'] = cursor;
  return result;
}

void main() {
  late _Harness harness;
  final connections = <McpConnection>[];

  setUp(() async {
    harness = await _Harness.start();
  });

  tearDown(() async {
    for (final connection in connections) {
      try {
        await connection.close();
      } catch (_) {}
    }
    connections.clear();
    await harness.close();
  });

  McpConnection build(
      {int connectTimeoutMs = 3000, Map<String, String>? headers}) {
    final connection = McpConnection(
      server: 'remote',
      transport: StreamableHttpMcpTransport(
        serverName: 'remote',
        url: harness.url,
        headers: headers ?? const <String, String>{},
        connectTimeoutMs: connectTimeoutMs,
      ),
      connectTimeoutMs: connectTimeoutMs,
      toolCallTimeoutMs: 3000,
    );
    connections.add(connection);
    return connection;
  }

  /// 按「方法 → 响应」脚本化假服务端；未列出的方法回 `-32601`。
  void script(
      Map<String, Future<void> Function(HttpRequest, Map<String, dynamic>)>
          routes) {
    harness.handler = (HttpRequest request) async {
      final record = harness.records.last;
      final route = routes[record.method];
      if (route == null) {
        await _json(
            request,
            <String, dynamic>{
              'jsonrpc': '2.0',
              'id': record.body['id'],
              'error': <String, dynamic>{
                'code': -32601,
                'message': 'Method not found: ${record.method}',
              },
            },
            status: 404);
        return;
      }
      await route(request, record.body);
    };
  }

  test('① modern + JSON：必须头齐全，用户头不覆盖必需头', () async {
    script(<String, Future<void> Function(HttpRequest, Map<String, dynamic>)>{
      'server/discover': (request, body) async => _json(
          request,
          _result(body['id'], <String, dynamic>{
            'resultType': 'complete',
            'supportedVersions': <String>['2026-07-28'],
            'capabilities': <String, dynamic>{'tools': <String, dynamic>{}},
          })),
      'tools/call': (request, body) async => _json(
          request,
          _result(body['id'], <String, dynamic>{
            'resultType': 'complete',
            'content': <Object>[
              <String, dynamic>{'type': 'text', 'text': 'hello from http'},
            ],
          })),
    });
    final connection = build(headers: <String, String>{
      // 与必需头同名 ⇒ 必需头必须胜出（并记一行冲突日志）
      'Mcp-Method': 'bogus',
      'X-Custom': 'kept',
    });
    final logs = <String>[];
    final original = debugPrint;
    debugPrint = (String? message, {int? wrapWidth}) {
      if (message != null) logs.add(message);
    };
    try {
      await connection.open();
      final result = await connection.request(
        'tools/call',
        params: <String, dynamic>{
          'name': 'echo',
          'arguments': <String, dynamic>{},
        },
      );
      final mapped =
          mapMcpCallResult(server: 'remote', raw: 'echo', result: result);
      _obs('工具结果', mapped);
      expect(mapped['content'], 'hello from http');
    } finally {
      debugPrint = original;
    }

    final callRecord =
        harness.records.lastWhere((record) => record.method == 'tools/call');
    _obs('tools/call 请求头', callRecord.headers);
    _obs('tools/call 请求体', callRecord.body);
    expect(callRecord.headers['accept'], 'application/json, text/event-stream');
    expect(callRecord.headers['content-type'], contains('application/json'));
    expect(callRecord.headers['mcp-protocol-version'], '2026-07-28');
    expect(callRecord.headers['mcp-method'], 'tools/call');
    expect(callRecord.headers['mcp-name'], 'echo');
    expect(callRecord.headers['x-custom'], 'kept');
    expect(logs.join('\n'), contains('header'),
        reason: '用户头与必需头同名必须留一行日志（不静默覆盖）');
  });

  test('② SSE 响应：先 notification 再匹配 id 的 result', () async {
    script(<String, Future<void> Function(HttpRequest, Map<String, dynamic>)>{
      'server/discover': (request, body) async => _json(
          request,
          _result(body['id'], <String, dynamic>{
            'supportedVersions': <String>['2026-07-28'],
            'capabilities': <String, dynamic>{},
          })),
      'tools/list': (request, body) async {
        request.response.statusCode = 200;
        request.response.headers.contentType =
            ContentType('text', 'event-stream', charset: 'utf-8');
        // 保活注释行 + 一条通知 + 匹配 id 的 result，然后结束流。
        request.response.write(': keepalive\n\n');
        request.response.write('data: {"jsonrpc":"2.0",'
            '"method":"notifications/progress","params":{"progress":1}}\n\n');
        request.response.write('data: '
            '${jsonEncode(_result(body['id'], _toolsResult(['alpha', 'beta'])))}\n\n');
        await request.response.close();
      },
    });
    final connection = build();
    await connection.open();
    final set = await discoverMcpTools(
      connection: connection,
      server: 'remote',
      transport: McpTransportKind.streamableHttp,
    );
    _obs('SSE 里拿到的工具', [for (final tool in set.tools) tool.rawName]);
    expect([for (final tool in set.tools) tool.rawName], ['alpha', 'beta']);
  });

  test('③ -32022 + data.supported ⇒ 选到本端支持的版本并继续', () async {
    var discoverCount = 0;
    script(<String, Future<void> Function(HttpRequest, Map<String, dynamic>)>{
      'server/discover': (request, body) async {
        discoverCount++;
        await _json(
            request,
            <String, dynamic>{
              'jsonrpc': '2.0',
              'id': body['id'],
              'error': <String, dynamic>{
                'code': -32022,
                'message': 'Unsupported protocol version',
                'data': <String, dynamic>{
                  'supported': <String>['2026-07-28'],
                },
              },
            },
            status: 400);
      },
      'tools/list': (request, body) async => _json(
          request, _result(body['id'], _toolsResult(['alpha']))),
    });
    final connection = build();
    await connection.open();
    _obs('协商结果',
        '${connection.era} / ${connection.protocolVersion} （discover 次数=$discoverCount）');
    expect(connection.era, McpEra.modern);
    expect(connection.protocolVersion, '2026-07-28');
    final set = await discoverMcpTools(
      connection: connection,
      server: 'remote',
      transport: McpTransportKind.streamableHttp,
    );
    expect(set.tools, hasLength(1));
    final listRecord =
        harness.records.lastWhere((record) => record.method == 'tools/list');
    expect(listRecord.headers['mcp-protocol-version'], '2026-07-28',
        reason: '协商出的版本必须带在后续请求的头上');
  });

  test('④ 400 且 body 不可识别 ⇒ 回退 initialize 并带回 session id', () async {
    script(<String, Future<void> Function(HttpRequest, Map<String, dynamic>)>{
      'server/discover': (request, body) async {
        request.response.statusCode = 400;
        request.response.headers.contentType = ContentType.text;
        request.response.write('not a modern error');
        await request.response.close();
      },
      'initialize': (request, body) async => _json(
          request,
          _result(body['id'], <String, dynamic>{
            'protocolVersion': '2025-06-18',
            'capabilities': <String, dynamic>{},
            'serverInfo': <String, dynamic>{'name': 'fake', 'version': '1'},
          }),
          headers: <String, String>{'Mcp-Session-Id': 'sess-1'}),
      'tools/list': (request, body) async => _json(
          request, _result(body['id'], _toolsResult(['alpha']))),
    });
    final connection = build();
    await connection.open();
    _obs('协商结果', '${connection.era} / ${connection.protocolVersion}');
    expect(connection.era, McpEra.legacy);
    expect(connection.protocolVersion, '2025-06-18');
    await discoverMcpTools(
      connection: connection,
      server: 'remote',
      transport: McpTransportKind.streamableHttp,
    );
    final listRecord =
        harness.records.lastWhere((record) => record.method == 'tools/list');
    _obs('tools/list 请求头', listRecord.headers);
    expect(listRecord.headers['mcp-session-id'], 'sess-1',
        reason: 'legacy 的 initialize 响应里的 Mcp-Session-Id 必须带到后续请求');
  });

  test('⑤ 会话 404 ⇒ 该次调用失败并带 httpStatus=404', () async {
    script(<String, Future<void> Function(HttpRequest, Map<String, dynamic>)>{
      'server/discover': (request, body) async => _json(
          request,
          _result(body['id'], <String, dynamic>{
            'supportedVersions': <String>['2026-07-28'],
            'capabilities': <String, dynamic>{},
          })),
      'tools/call': (request, body) async {
        request.response.statusCode = 404;
        await request.response.close();
      },
    });
    final connection = build();
    await connection.open();
    Object? thrown;
    try {
      await connection.request('tools/call',
          params: <String, dynamic>{'name': 'echo'});
    } catch (e) {
      thrown = e;
    }
    _obs('404 的失败', thrown);
    expect(thrown, isA<McpRequestError>());
    expect((thrown as McpRequestError).httpStatus, 404);
  });

  test('⑥ 服务端拖延 ⇒ 超时失败（注入小超时）', () async {
    script(<String, Future<void> Function(HttpRequest, Map<String, dynamic>)>{
      'server/discover': (request, body) async => _json(
          request,
          _result(body['id'], <String, dynamic>{
            'supportedVersions': <String>['2026-07-28'],
            'capabilities': <String, dynamic>{},
          })),
      'tools/call': (request, body) async {
        await Future<void>.delayed(const Duration(milliseconds: 500));
        try {
          await _json(request, _result(body['id'], <String, dynamic>{}));
        } catch (_) {
          // 客户端已经超时断开：忽略。
        }
      },
    });
    final connection = build();
    await connection.open();
    Object? thrown;
    try {
      await connection.request('tools/call',
          params: <String, dynamic>{'name': 'slow'},
          timeout: const Duration(milliseconds: 60));
    } catch (e) {
      thrown = e;
    }
    _obs('超时失败', thrown);
    expect(thrown, isA<McpRequestError>());
    expect((thrown as McpRequestError).timedOut, isTrue);
    expect(thrown.toString(), contains('60'));
  });

  test('⑦ tools/list 第二页请求体里带第一页的 cursor', () async {
    script(<String, Future<void> Function(HttpRequest, Map<String, dynamic>)>{
      'server/discover': (request, body) async => _json(
          request,
          _result(body['id'], <String, dynamic>{
            'supportedVersions': <String>['2026-07-28'],
            'capabilities': <String, dynamic>{},
          })),
      'tools/list': (request, body) async {
        final params = (body['params'] as Map?) ?? const {};
        if (params['cursor'] == null) {
          await _json(
              request,
              _result(body['id'],
                  _toolsResult(['alpha', 'beta'], cursor: 'cursor-1')));
        } else {
          await _json(
              request, _result(body['id'], _toolsResult(['gamma'])));
        }
      },
    });
    final connection = build();
    await connection.open();
    final set = await discoverMcpTools(
      connection: connection,
      server: 'remote',
      transport: McpTransportKind.streamableHttp,
    );
    final listRecords = harness.records
        .where((record) => record.method == 'tools/list')
        .toList();
    _obs('两次 tools/list 的 params',
        [for (final record in listRecords) record.body['params']]);
    expect(set.tools, hasLength(3));
    expect((listRecords.last.body['params'] as Map)['cursor'], 'cursor-1');
  });

  test('⑧ Mcp-Name 含非 ASCII ⇒ =?base64?...?= 编码', () async {
    script(<String, Future<void> Function(HttpRequest, Map<String, dynamic>)>{
      'server/discover': (request, body) async => _json(
          request,
          _result(body['id'], <String, dynamic>{
            'supportedVersions': <String>['2026-07-28'],
            'capabilities': <String, dynamic>{},
          })),
      'tools/call': (request, body) async => _json(
          request,
          _result(body['id'], <String, dynamic>{
            'content': <Object>[
              <String, dynamic>{'type': 'text', 'text': 'ok'},
            ],
          })),
    });
    final connection = build();
    await connection.open();
    await connection.request('tools/call', params: <String, dynamic>{
      'name': '工具名',
      'arguments': <String, dynamic>{},
    });
    final record =
        harness.records.lastWhere((record) => record.method == 'tools/call');
    _obs('Mcp-Name 头', record.headers['mcp-name']);
    final header = record.headers['mcp-name']!;
    expect(header, startsWith('=?base64?'));
    expect(header, endsWith('?='));
    final encoded = header.substring('=?base64?'.length, header.length - 2);
    expect(utf8.decode(base64Decode(encoded)), '工具名');
  });
}
