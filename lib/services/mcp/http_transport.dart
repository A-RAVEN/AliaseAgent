// Streamable HTTP 传输（change `add-mcp-client` 任务 7.2 / design D7）。
//
// 规范 §3.2（modern）与 §3.3（legacy 回退）：
//   - 单端点、每个请求一条 POST；`Accept: application/json, text/event-stream`；
//   - 响应可以是单个 JSON，也可以是该请求作用域的 SSE 流（客户端 MUST 两种都支持）；
//   - modern 请求头：`MCP-Protocol-Version`、`Mcp-Method`、`tools/call` 另带 `Mcp-Name`；
//     值不能安全放进 ASCII 头时用 `=?base64?<base64>?=` 哨兵；
//   - legacy：`initialize` 响应里的 `Mcp-Session-Id` 记下来并带到后续每个请求；
//   - 不做 GET 独立流、不做 DELETE 会话终止、不做 `Last-Event-ID` 恢复（都是 MAY/可选）。
import 'dart:async';
import 'dart:convert';
import 'dart:io';

import '../logging.dart';
import 'mcp_transport.dart';

/// `Mcp-Name` 值的哨兵编码（规范 §3.2 Value Encoding）。
String encodeMcpHeaderValue(String value) {
  final isAsciiPrintable =
      value.codeUnits.every((unit) => unit >= 0x20 && unit <= 0x7e);
  final looksLikeSentinel = RegExp(r'^=\?base64\?.+\?=$').hasMatch(value);
  if (isAsciiPrintable && !looksLikeSentinel) return value;
  return '=?base64?${base64Encode(utf8.encode(value))}?=';
}

class StreamableHttpMcpTransport extends McpTransport {
  StreamableHttpMcpTransport({
    required this.serverName,
    required this.url,
    this.headers = const <String, String>{},
    required this.connectTimeoutMs,
  });

  final String serverName;
  final String url;

  /// 配置里的用户请求头（与必需头同名时以必需头为准，并记一行日志）。
  final Map<String, String> headers;

  final int connectTimeoutMs;

  final StreamController<Map<String, dynamic>> _controller =
      StreamController<Map<String, dynamic>>();
  HttpClient? _client;
  Uri? _uri;
  bool _modern = false;
  String? _protocolVersion;
  String? _sessionId;
  bool _closed = false;
  bool _controllerClosed = false;

  @override
  Future<void> start() async {
    _uri = Uri.parse(url);
    _client = HttpClient()
      ..connectionTimeout = Duration(milliseconds: connectTimeoutMs);
    debugPrint('[MCP] $serverName connecting streamable-http: $url');
  }

  @override
  void applyNegotiation({
    required bool modern,
    required String? protocolVersion,
    String? sessionId,
  }) {
    _modern = modern;
    _protocolVersion = protocolVersion;
    if (sessionId != null && sessionId.isNotEmpty) _sessionId = sessionId;
  }

  @override
  void send(Map<String, dynamic> message) {
    final client = _client;
    final uri = _uri;
    if (client == null || uri == null || _closed) {
      throw StateError('MCP $serverName: HTTP 传输已关闭，无法发送消息');
    }
    unawaited(_post(client, uri, message));
  }

  @override
  Stream<Map<String, dynamic>> get messages => _controller.stream;

  @override
  Future<void> close() async {
    if (_closed) return;
    _closed = true;
    _client?.close(force: true);
    _client = null;
    if (!_controllerClosed) {
      _controllerClosed = true;
      await _controller.close();
    }
    debugPrint('[MCP] $serverName closed');
  }

  // ---------------------------------------------------------------------------
  // 内部
  // ---------------------------------------------------------------------------

  Future<void> _post(
      HttpClient client, Uri uri, Map<String, dynamic> message) async {
    final requestId = message['id'];
    final method = '${message['method']}';
    try {
      final request = await client.postUrl(uri);
      final required = <String, String>{
        'accept': 'application/json, text/event-stream',
        'content-type': 'application/json',
        if (_protocolVersion != null && _protocolVersion!.isNotEmpty)
          'mcp-protocol-version': _protocolVersion!,
        if (_modern) 'mcp-method': method,
        if (_modern) ..._nameHeaders(message),
        if (!_modern && _sessionId != null) 'mcp-session-id': _sessionId!,
      };
      final requiredLower = <String>{
        for (final key in required.keys) key.toLowerCase(),
      };
      // 先写用户头，再写必需头（同名以必需头为准，并留一行日志）。
      for (final entry in headers.entries) {
        if (requiredLower.contains(entry.key.toLowerCase())) {
          debugPrint('[MCP] $serverName header conflict: "${entry.key}" 与必需头'
              '同名，使用必需头的值');
          continue;
        }
        request.headers.set(entry.key, entry.value);
      }
      for (final entry in required.entries) {
        request.headers.set(entry.key, entry.value);
      }
      // 用字节写：`write(String)` 会按请求的默认编码（latin1）转换，中文参数名会抛
      // "Contains invalid characters"。
      request.add(utf8.encode(jsonEncode(message)));

      final response = await request.close();
      final session = response.headers.value('mcp-session-id');
      if (session != null && session.isNotEmpty) {
        _sessionId = session;
      }

      if (response.statusCode == 202) {
        // 通知被接受的形态：没有 body。
        await response.drain<void>();
        return;
      }

      final mime = response.headers.contentType?.mimeType;
      if (response.statusCode < 200 || response.statusCode >= 300) {
        final body = await utf8.decodeStream(response);
        final parsed = _tryJson(body);
        if (parsed is Map && parsed['error'] is Map) {
          // 可识别的 modern JSON-RPC 错误：交给连接按 code 处理（-32022 等）。
          _emit(<String, dynamic>{
            ...Map<String, dynamic>.from(parsed),
            'id': parsed['id'] ?? requestId,
          });
        } else {
          _emit(_failureEvent(
            'HTTP ${response.statusCode}${body.isEmpty ? '' : '：$body'}',
            requestId,
            status: response.statusCode,
            body: body,
          ));
        }
        return;
      }

      if (mime == 'text/event-stream') {
        await _consumeSse(response);
        return;
      }
      final body = await utf8.decodeStream(response);
      final parsed = _tryJson(body);
      if (parsed is Map) {
        _emit(Map<String, dynamic>.from(parsed));
      } else {
        _emit(_failureEvent(
            'HTTP 响应不是 JSON 对象：$body', requestId));
      }
    } catch (e) {
      if (_closed) return; // 关闭导致的取消不当作协议失败。
      _emit(_failureEvent('HTTP 请求失败：$e', requestId));
    }
  }

  /// 传输层失败的合成事件（见 `mcp_transport.dart` 的常量说明）。
  Map<String, dynamic> _failureEvent(
    String message,
    Object? requestId, {
    int? status,
    String? body,
  }) {
    final event = <String, dynamic>{
      kMcpTransportEvent: 'http',
      kMcpTransportError: message,
    };
    if (requestId != null) event[kMcpTransportRequestId] = requestId;
    if (status != null) event[kMcpTransportHttpStatus] = status;
    if (body != null) event[kMcpTransportBody] = body;
    return event;
  }

  /// modern 的 `Mcp-Name` 头：`tools/call` 用 `params.name`，资源/提示用 `params.uri`。
  Map<String, String> _nameHeaders(Map<String, dynamic> message) {
    final params = message['params'];
    if (params is! Map) return const <String, String>{};
    final method = '${message['method']}';
    final Object? raw = switch (method) {
      'tools/call' => params['name'],
      'resources/read' || 'prompts/get' => params['uri'] ?? params['name'],
      _ => null,
    };
    if (raw is! String || raw.isEmpty) return const <String, String>{};
    return <String, String>{'mcp-name': encodeMcpHeaderValue(raw)};
  }

  /// 最小 SSE 解析：`data:` 累积、空行成一条消息、`:` 注释忽略；其它字段不看。
  Future<void> _consumeSse(HttpClientResponse response) async {
    final buffer = StringBuffer();
    await for (final line
        in response.transform(utf8.decoder).transform(const LineSplitter())) {
      if (line.startsWith(':')) continue; // 保活注释
      if (line.isEmpty) {
        final data = buffer.toString().trimRight();
        buffer.clear();
        if (data.isEmpty) continue;
        final parsed = _tryJson(data);
        if (parsed is Map) {
          _emit(Map<String, dynamic>.from(parsed));
        } else {
          debugPrint('[MCP] $serverName 丢弃无法解析的 SSE data：$data');
        }
        continue;
      }
      if (line.startsWith('data:')) {
        var value = line.substring(5);
        if (value.startsWith(' ')) value = value.substring(1);
        buffer.write(value);
        buffer.write('\n');
      }
      // event: / id: / retry: 字段本版不需要。
    }
  }

  void _emit(Map<String, dynamic> message) {
    if (_controllerClosed || _closed) return;
    _controller.add(message);
  }

  static Object? _tryJson(String text) {
    if (text.trim().isEmpty) return null;
    try {
      return jsonDecode(text);
    } catch (_) {
      return null;
    }
  }
}
