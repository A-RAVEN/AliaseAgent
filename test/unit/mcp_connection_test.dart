// MCP 会话核心（请求 id / 响应配对 / 超时 / 时代协商）的单元测试（change
// `add-mcp-client` 任务 5.1，先红后绿）。
//
// 用测试自己实现的假 `McpTransport`：不碰真进程、不碰网络，只把"收到什么、发出什么"
// 摆在明面上。覆盖哪几件事：
//   ① 请求 id 从 1 递增且不复用；
//   ② 按 id 匹配响应（乱序回来也能对上）；
//   ③ 两个并发在途请求各自拿到自己的结果；
//   ④ 超时抛可归因错误（含毫秒数）；
//   ⑤ 服务器返回 JSON-RPC error ⇒ 抛带 code/message 的错误；
//   ⑥ 收到 notification（无 id）不解析成响应、不崩；
//   ⑦ close() 让在途请求以可归因错误结束（不永远挂起）；
//   ⑧ 时代协商四条路径：supportedVersions ⇒ modern、-32022 ⇒ modern 按 data.supported、
//      其它错误 ⇒ legacy、**超时无响应 ⇒ 也回退 legacy**；
//   ⑨ legacy 路径发出 initialize 后发不带 id 的 notifications/initialized；
//   ⑩ 协商版本不在支持集 ⇒ 失败并同时点名服务端与本端版本；
//   ⑪ 探针超时且 initialize 也超时 ⇒ 失败且两段原因都在。
//
// 额外钉住 modern 的逐请求 `_meta`（design D6：每个请求都要带，不是只在 tools/call）。
import 'dart:async';

import 'package:flutter_test/flutter_test.dart';

import 'package:alias_agent/services/mcp/mcp_connection.dart';
import 'package:alias_agent/services/mcp/mcp_transport.dart';

void _obs(String label, Object? value) {
  // ignore: avoid_print
  print('[mcp 会话] $label: $value');
}

/// 脚本化的假传输：把发出去的消息记下来，按用例的安排回包。
///
/// `extends`（而不是 `implements`）是为了继承 `applyNegotiation` 的默认空实现 ——
/// 传输接口的那条默认实现只对子类生效。
class _FakeTransport extends McpTransport {
  final List<Map<String, dynamic>> sent = <Map<String, dynamic>>[];
  final StreamController<Map<String, dynamic>> _controller =
      StreamController<Map<String, dynamic>>.broadcast();
  bool started = false;
  bool closed = false;

  /// 收到一条消息时的动作（默认什么都不做 = 服务端不回包）。
  void Function(Map<String, dynamic> message)? onSend;

  @override
  Future<void> start() async {
    started = true;
  }

  @override
  void send(Map<String, dynamic> message) {
    sent.add(message);
    onSend?.call(message);
  }

  @override
  Stream<Map<String, dynamic>> get messages => _controller.stream;

  @override
  Future<void> close() async {
    closed = true;
    if (!_controller.isClosed) await _controller.close();
  }

  void emit(Map<String, dynamic> message) {
    if (!_controller.isClosed) _controller.add(message);
  }

  /// 对最后一条请求回一条 result。
  void replyLast(Map<String, dynamic> result) {
    final last = sent.last;
    emit(<String, dynamic>{
      'jsonrpc': '2.0',
      'id': last['id'],
      'result': result,
    });
  }

  List<String> get methods => [for (final m in sent) '${m['method']}'];
}

/// 一个「现代握手成功」的假服务端：对 server/discover 回 supportedVersions。
_FakeTransport _modernTransport() {
  final transport = _FakeTransport();
  transport.onSend = (message) {
    if (message['method'] == 'server/discover') {
      transport.replyLast(<String, dynamic>{
        'resultType': 'complete',
        'supportedVersions': <String>['2026-07-28'],
        'capabilities': <String, dynamic>{
          'tools': <String, dynamic>{}
        },
      });
    }
  };
  return transport;
}

void main() {
  test('① 请求 id 从 1 递增且不复用', () async {
    final transport = _modernTransport();
    final connection = McpConnection(
      server: 'fixture',
      transport: transport,
      connectTimeoutMs: 2000,
      toolCallTimeoutMs: 2000,
    );
    await connection.open();
    unawaited(connection.request('tools/list').catchError((_) => <String, dynamic>{}));
    unawaited(connection.request('tools/list').catchError((_) => <String, dynamic>{}));
    final ids = [
      for (final m in transport.sent)
        if (m.containsKey('id')) m['id'],
    ];
    _obs('发出的 id 序列', ids);
    expect(ids, [1, 2, 3]);
    expect(ids.toSet().length, ids.length, reason: 'id 不得复用');
    await connection.close();
  });

  test('② 按 id 匹配响应（乱序回来也能对上）', () async {
    final transport = _modernTransport();
    final connection = McpConnection(
      server: 'fixture',
      transport: transport,
      connectTimeoutMs: 2000,
      toolCallTimeoutMs: 2000,
    );
    await connection.open();
    final first = connection.request('tools/list', params: {'cursor': 'a'});
    final second = connection.request('tools/list', params: {'cursor': 'b'});
    final ids = [
      for (final m in transport.sent)
        if (m.containsKey('id')) m['id'] as int,
    ];
    _obs('两个在途请求的 id', ids);
    // 故意反序回包
    transport.emit(<String, dynamic>{
      'jsonrpc': '2.0',
      'id': ids[2],
      'result': <String, dynamic>{'tools': <Object>[], 'marker': 'second'},
    });
    transport.emit(<String, dynamic>{
      'jsonrpc': '2.0',
      'id': ids[1],
      'result': <String, dynamic>{'tools': <Object>[], 'marker': 'first'},
    });
    final firstResult = await first;
    final secondResult = await second;
    _obs('第一个请求拿到', firstResult['marker']);
    _obs('第二个请求拿到', secondResult['marker']);
    expect(firstResult['marker'], 'first');
    expect(secondResult['marker'], 'second');
    await connection.close();
  });

  test('③ 两个并发在途请求各自拿到自己的结果', () async {
    final transport = _FakeTransport();
    transport.onSend = (message) {
      if (message['method'] == 'server/discover') {
        transport.replyLast(<String, dynamic>{
          'resultType': 'complete',
          'supportedVersions': <String>['2026-07-28'],
          'capabilities': <String, dynamic>{},
        });
      } else if (message['method'] == 'tools/list') {
        final params =
            (message['params'] as Map<String, dynamic>?) ?? const {};
        transport.emit(<String, dynamic>{
          'jsonrpc': '2.0',
          'id': message['id'],
          'result': <String, dynamic>{'n': params['n']},
        });
      }
    };
    final connection = McpConnection(
      server: 'fixture',
      transport: transport,
      connectTimeoutMs: 2000,
      toolCallTimeoutMs: 2000,
    );
    await connection.open();
    final results = await Future.wait([
      connection.request('tools/list', params: {'n': 1}),
      connection.request('tools/list', params: {'n': 2}),
    ]);
    _obs('两个并发请求各自的 n', results.map((r) => r['n']).toList());
    expect(results[0]['n'], 1);
    expect(results[1]['n'], 2);
    await connection.close();
  });

  test('④ 超时抛可归因错误（含毫秒数）', () async {
    final transport = _modernTransport();
    final connection = McpConnection(
      server: 'fixture',
      transport: transport,
      connectTimeoutMs: 2000,
      toolCallTimeoutMs: 2000,
    );
    await connection.open();
    Object? thrown;
    try {
      await connection.request('tools/call',
          params: {'name': 'slow'}, timeout: const Duration(milliseconds: 40));
    } catch (e) {
      thrown = e;
    }
    _obs('超时错误', thrown);
    expect(thrown, isA<McpRequestError>());
    expect((thrown as McpRequestError).timedOut, isTrue);
    expect(thrown.message, contains('40'));
    await connection.close();
  });

  test('⑤ JSON-RPC error ⇒ 抛带 code/message 的错误', () async {
    final transport = _modernTransport();
    final connection = McpConnection(
      server: 'fixture',
      transport: transport,
      connectTimeoutMs: 2000,
      toolCallTimeoutMs: 2000,
    );
    await connection.open();
    final future = connection.request('tools/call', params: {'name': 'x'});
    transport.emit(<String, dynamic>{
      'jsonrpc': '2.0',
      'id': transport.sent.last['id'],
      'error': <String, dynamic>{'code': -32602, 'message': 'Unknown tool: x'},
    });
    Object? thrown;
    try {
      await future;
    } catch (e) {
      thrown = e;
    }
    _obs('协议错误', thrown);
    expect(thrown, isA<McpRequestError>());
    expect((thrown as McpRequestError).code, -32602);
    expect(thrown.message, contains('Unknown tool: x'));
    await connection.close();
  });

  test('⑥ notification（无 id）不被当成响应、不崩', () async {
    final transport = _modernTransport();
    final connection = McpConnection(
      server: 'fixture',
      transport: transport,
      connectTimeoutMs: 2000,
      toolCallTimeoutMs: 2000,
    );
    await connection.open();
    final future = connection.request('tools/list');
    transport.emit(<String, dynamic>{
      'jsonrpc': '2.0',
      'method': 'notifications/progress',
      'params': <String, dynamic>{'progress': 1},
    });
    transport.replyLast(<String, dynamic>{'tools': <Object>[], 'okMarker': true});
    final result = await future;
    _obs('通知之后仍拿到结果', result);
    expect(result['okMarker'], isTrue);
    await connection.close();
  });

  test('⑦ close() 让在途请求以可归因错误结束', () async {
    final transport = _modernTransport();
    final connection = McpConnection(
      server: 'fixture',
      transport: transport,
      connectTimeoutMs: 2000,
      toolCallTimeoutMs: 2000,
    );
    await connection.open();
    Object? thrown;
    // 先挂上错误处理再关闭：否则 close() 完成错误的瞬间会被当成未处理异步异常。
    final guarded = connection.request('tools/list').catchError((Object e) {
      thrown = e;
      return <String, dynamic>{};
    });
    await connection.close();
    await guarded;
    _obs('关闭时在途请求的错误', thrown);
    expect(thrown, isA<McpRequestError>());
    expect(thrown.toString().toLowerCase(), contains('closed'));
    expect(transport.closed, isTrue);
  });

  group('⑧ 时代协商', () {
    test('supportedVersions ⇒ modern，选 2026-07-28', () async {
      final transport = _modernTransport();
      final connection = McpConnection(
        server: 'fixture',
        transport: transport,
        connectTimeoutMs: 2000,
        toolCallTimeoutMs: 2000,
      );
      await connection.open();
      _obs('时代/版本', '${connection.era} / ${connection.protocolVersion}');
      expect(connection.era, McpEra.modern);
      expect(connection.protocolVersion, '2026-07-28');
      await connection.close();
    });

    test('-32022 ⇒ modern，按 data.supported 选版本', () async {
      final transport = _FakeTransport();
      transport.onSend = (message) {
        if (message['method'] == 'server/discover') {
          transport.emit(<String, dynamic>{
            'jsonrpc': '2.0',
            'id': message['id'],
            'error': <String, dynamic>{
              'code': -32022,
              'message': 'Unsupported protocol version',
              'data': <String, dynamic>{
                'supported': <String>['2026-07-28'],
              },
            },
          });
        }
      };
      final connection = McpConnection(
        server: 'fixture',
        transport: transport,
        connectTimeoutMs: 2000,
        toolCallTimeoutMs: 2000,
      );
      await connection.open();
      _obs('时代/版本', '${connection.era} / ${connection.protocolVersion}');
      expect(connection.era, McpEra.modern);
      expect(connection.protocolVersion, '2026-07-28');
      await connection.close();
    });

    test('其它 JSON-RPC 错误 ⇒ legacy（走 initialize）', () async {
      final transport = _FakeTransport();
      transport.onSend = (message) {
        if (message['method'] == 'server/discover') {
          transport.emit(<String, dynamic>{
            'jsonrpc': '2.0',
            'id': message['id'],
            'error': <String, dynamic>{
              'code': -32601,
              'message': 'Method not found',
            },
          });
        } else if (message['method'] == 'initialize') {
          transport.replyLast(<String, dynamic>{
            'protocolVersion': '2025-06-18',
            'capabilities': <String, dynamic>{
              'tools': <String, dynamic>{}
            },
            'serverInfo': <String, dynamic>{'name': 'fake', 'version': '1'},
          });
        }
      };
      final connection = McpConnection(
        server: 'fixture',
        transport: transport,
        connectTimeoutMs: 2000,
        toolCallTimeoutMs: 2000,
      );
      await connection.open();
      _obs('时代/版本', '${connection.era} / ${connection.protocolVersion}');
      _obs('发出的方法序列', transport.methods);
      expect(connection.era, McpEra.legacy);
      expect(connection.protocolVersion, '2025-06-18');
      await connection.close();
    });

    test('超时无响应 ⇒ 也回退 legacy（规范明文）', () async {
      final transport = _FakeTransport();
      // 探针不回包；initialize 回包。
      transport.onSend = (message) {
        if (message['method'] == 'initialize') {
          transport.replyLast(<String, dynamic>{
            'protocolVersion': '2025-06-18',
            'capabilities': <String, dynamic>{},
          });
        }
      };
      final connection = McpConnection(
        server: 'fixture',
        transport: transport,
        connectTimeoutMs: 40,
        toolCallTimeoutMs: 2000,
      );
      await connection.open();
      _obs('时代/版本', '${connection.era} / ${connection.protocolVersion}');
      _obs('发出的方法序列', transport.methods);
      expect(connection.era, McpEra.legacy,
          reason: 'legacy 服务端对未知方法可能不回包 —— 超时必须回退，不是失败');
      expect(transport.methods, contains('initialize'));
      await connection.close();
    });
  });

  test('⑨ legacy：initialize 之后发不带 id 的 notifications/initialized', () async {
    final transport = _FakeTransport();
    transport.onSend = (message) {
      if (message['method'] == 'server/discover') {
        transport.emit(<String, dynamic>{
          'jsonrpc': '2.0',
          'id': message['id'],
          'error': <String, dynamic>{'code': -32601, 'message': 'nope'},
        });
      } else if (message['method'] == 'initialize') {
        transport.replyLast(<String, dynamic>{
          'protocolVersion': '2025-11-25',
          'capabilities': <String, dynamic>{},
        });
      }
    };
    final connection = McpConnection(
      server: 'fixture',
      transport: transport,
      connectTimeoutMs: 2000,
      toolCallTimeoutMs: 2000,
    );
    await connection.open();
    _obs('发出的方法序列', transport.methods);
    final initialized = transport.sent
        .where((m) => m['method'] == 'notifications/initialized')
        .toList();
    expect(initialized, hasLength(1));
    expect(initialized.single.containsKey('id'), isFalse,
        reason: '通知 MUST NOT 带 id');
    await connection.close();
  });

  test('⑩ 协商版本不在支持集 ⇒ 失败并点名双方版本，且不发 tools/list', () async {
    final transport = _FakeTransport();
    transport.onSend = (message) {
      if (message['method'] == 'server/discover') {
        transport.emit(<String, dynamic>{
          'jsonrpc': '2.0',
          'id': message['id'],
          'error': <String, dynamic>{
            'code': -32022,
            'message': 'Unsupported protocol version',
            'data': <String, dynamic>{
              'supported': <String>['2099-01-01'],
            },
          },
        });
      }
    };
    final connection = McpConnection(
      server: 'fixture',
      transport: transport,
      connectTimeoutMs: 2000,
      toolCallTimeoutMs: 2000,
    );
    Object? thrown;
    try {
      await connection.open();
    } catch (e) {
      thrown = e;
    }
    _obs('版本不支持的失败', thrown);
    expect(thrown, isNotNull);
    expect(thrown.toString(), contains('2099-01-01'),
        reason: '必须写出服务端支持的版本');
    expect(thrown.toString(), contains('2026-07-28'),
        reason: '必须写出本端支持的版本');
    expect(transport.methods, isNot(contains('tools/list')));
    await connection.close();
  });

  test('⑪ 探针超时 + initialize 也超时 ⇒ 两段原因都在', () async {
    final transport = _FakeTransport(); // 什么都不回
    final connection = McpConnection(
      server: 'fixture',
      transport: transport,
      connectTimeoutMs: 40,
      toolCallTimeoutMs: 2000,
    );
    Object? thrown;
    try {
      await connection.open();
    } catch (e) {
      thrown = e;
    }
    _obs('双超时失败', thrown);
    expect(thrown, isNotNull);
    final text = thrown.toString();
    expect(text, contains('40'), reason: '探针超时毫秒数（来自配置）');
    expect(text, contains('initialize'), reason: 'initialize 那一段原因');
    expect(text, contains('探针'), reason: '两段原因的第一段要可辨');
    await connection.close();
  });

  test('modern 每个请求都带 _meta（不是只在 tools/call 上）', () async {
    final transport = _modernTransport();
    final connection = McpConnection(
      server: 'fixture',
      transport: transport,
      connectTimeoutMs: 2000,
      toolCallTimeoutMs: 2000,
    );
    await connection.open();
    // 探针本身也要带 modern 三件套
    final probeParams = transport.sent.first['params'] as Map<String, dynamic>;
    final probeMeta = probeParams['_meta'] as Map<String, dynamic>;
    _obs('探针的 _meta', probeMeta);
    expect(probeMeta['io.modelcontextprotocol/protocolVersion'], '2026-07-28');
    expect(probeMeta['io.modelcontextprotocol/clientCapabilities'], isA<Map>());

    unawaited(connection.request('tools/list').catchError((_) => <String, dynamic>{}));
    final listParams =
        transport.sent.last['params'] as Map<String, dynamic>? ?? const {};
    final listMeta = listParams['_meta'] as Map<String, dynamic>? ?? const {};
    _obs('tools/list 的 _meta', listMeta);
    expect(listMeta['io.modelcontextprotocol/protocolVersion'], '2026-07-28',
        reason: 'modern 的每个请求都要带版本');
    expect(listMeta['io.modelcontextprotocol/clientInfo'], isA<Map>());
    await connection.close();
  });
}
