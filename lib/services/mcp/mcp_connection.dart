// 单服务器 MCP 会话：请求 id、响应配对、超时、`_meta` 注入、时代判定（change
// `add-mcp-client` 任务 5.2 / design D6）。
//
// 时代判定依据 `Docs/MCPDoc.md` §3.1 / §3.2 / §4：
//   1. 先发 `server/discover`（带 modern 三件套 `_meta`）；
//   2. result 带 `supportedVersions` ⇒ modern；`-32022` ⇒ modern 并按
//      `data.supported` 选版本；其它错误 / HTTP 4xx 不可识别 / **超时无响应** ⇒ legacy；
//   3. legacy 发 `initialize`（首选 `2025-06-18`），版本属于支持集才继续，随后发
//      `notifications/initialized`；
//   4. 时代结论缓存在连接对象上（时代是服务端属性）。
import 'dart:async';

import '../logging.dart';
import 'mcp_transport.dart';

/// 时代（规范 §1）：modern 无握手、逐请求 `_meta`；legacy 走 `initialize`。
enum McpEra {
  modern,
  legacy;

  String get wireName => this == McpEra.modern ? 'modern' : 'legacy';
}

/// 本端支持 / 首选的 modern 版本（规范最新修订）。
const String kMcpPreferredModernVersion = '2026-07-28';

/// 本端支持的 modern 版本集合（只有一版；以后扩展时只改这里）。
const Set<String> kMcpSupportedModernVersions = <String>{'2026-07-28'};

/// legacy 的首选版本（`initialize` 的 `protocolVersion`）。
const String kMcpPreferredLegacyVersion = '2025-06-18';

/// 本端支持的 legacy 版本集合。
const Set<String> kMcpSupportedLegacyVersions = <String>{
  '2025-06-18',
  '2025-11-25',
};

/// 客户端身份（`_meta` 的 `io.modelcontextprotocol/clientInfo` 与 `initialize` 的
/// `clientInfo`）。
const String kMcpClientName = 'AliasAgent';
const String kMcpClientVersion = '1.0.0';

const String kMcpMetaProtocolVersionKey =
    'io.modelcontextprotocol/protocolVersion';
const String kMcpMetaClientCapabilitiesKey =
    'io.modelcontextprotocol/clientCapabilities';
const String kMcpMetaClientInfoKey = 'io.modelcontextprotocol/clientInfo';

/// 版本不匹配的规范错误码（`Docs/MCPDoc.md` §2.2）。
const int kMcpUnsupportedProtocolVersionCode = -32022;

/// 一次请求的失败（协议错误 / 超时 / 传输失败），全部可归因。
class McpRequestError implements Exception {
  const McpRequestError(
    this.message, {
    this.code,
    this.data,
    this.httpStatus,
    this.httpBody,
    this.timedOut = false,
  });

  final String message;
  final int? code;
  final Object? data;
  final int? httpStatus;
  final String? httpBody;
  final bool timedOut;

  @override
  String toString() => message;
}

class McpConnection {
  McpConnection({
    required this.server,
    required this.transport,
    required this.connectTimeoutMs,
    required this.toolCallTimeoutMs,
  });

  final String server;
  final McpTransport transport;

  /// 连接 / 探针 / `initialize` / `tools/list` 的超时（`connect_timeout_ms`）。
  final int connectTimeoutMs;

  /// `tools/call` 的超时（`tool_call_timeout_ms`）。
  final int toolCallTimeoutMs;

  McpEra? _era;
  String? _protocolVersion;
  int _nextId = 1;
  final Map<int, Completer<Map<String, dynamic>>> _pending = {};
  final Map<int, Timer> _timers = {};
  StreamSubscription<Map<String, dynamic>>? _subscription;
  bool _started = false;
  bool _closed = false;
  bool _transportEnded = false;
  String? _closeReason;

  McpEra? get era => _era;
  String? get protocolVersion => _protocolVersion;

  /// 传输还活着、连接也没被显式关闭。对端进程退出（流结束）后即为 false ——
  /// 管理器据此触发"按需重连"，不再往已经死掉的 stdin 写请求。
  bool get isOpen => _started && !_closed && !_transportEnded;

  /// 支持的 modern 版本（给错误信息用）。
  static String get supportedModernVersionsLabel =>
      kMcpSupportedModernVersions.join(', ');

  /// 启动传输并完成时代协商。失败抛 [McpRequestError]（可归因）。
  Future<void> open() async {
    if (_started) return;
    await transport.start();
    _started = true;
    _subscription = transport.messages.listen(
      _onMessage,
      onError: (Object error) {
        _transportEnded = true;
        _closeReason = '传输错误：$error';
        _failAllPending('MCP $server: $_closeReason');
      },
      onDone: () {
        _transportEnded = true;
        final reason = _closeReason ?? '连接已关闭';
        _failAllPending('MCP $server: $reason');
      },
    );
    await negotiate();
  }

  /// 时代判定（见文件头 4 条规则）。失败时错误信息带足两段原因。
  Future<void> negotiate() async {
    if (!isOpen) {
      throw McpRequestError('MCP $server: 连接尚未建立，无法协商协议版本');
    }
    final probeTimeoutMs = connectTimeoutMs;
    var probeFailureReason = '';
    try {
      final result = await request(
        'server/discover',
        assumeModernMeta: true,
        timeout: Duration(milliseconds: connectTimeoutMs),
      );
      final supported = result['supportedVersions'];
      final chosen = _chooseModernVersion(supported);
      if (chosen == null) {
        throw McpRequestError(
          'MCP $server: 协议版本不兼容：服务端支持 ${_label(supported)}，'
          '本端支持 $supportedModernVersionsLabel',
        );
      }
      _setModern(chosen);
      return;
    } on McpRequestError catch (e) {
      if (e.code == kMcpUnsupportedProtocolVersionCode) {
        final supported = e.data is Map ? (e.data as Map)['supported'] : null;
        final chosen = _chooseModernVersion(supported);
        if (chosen == null) {
          throw McpRequestError(
            'MCP $server: 协议版本不兼容：服务端支持 ${_label(supported)}，'
            '本端支持 $supportedModernVersionsLabel',
            code: e.code,
            data: e.data,
          );
        }
        _setModern(chosen);
        return;
      }
      // 其它错误 / 超时 ⇒ 按 legacy 回退（规范：判据 MUST NOT 绑定具体错误码）。
      // 探针失败原因必须留住：回退后 initialize 再失败时，两段原因都要写出。
      probeFailureReason = e.timedOut
          ? '探针超时 $probeTimeoutMs ms'
          : '时代探针失败：${e.message}';
    }

    try {
      final result = await request(
        'initialize',
        params: <String, dynamic>{
          'protocolVersion': kMcpPreferredLegacyVersion,
          'capabilities': <String, dynamic>{},
          'clientInfo': <String, dynamic>{
            'name': kMcpClientName,
            'version': kMcpClientVersion,
          },
        },
        timeout: Duration(milliseconds: connectTimeoutMs),
      );
      final rawVersion = result['protocolVersion'];
      final version = rawVersion is String ? rawVersion : null;
      if (version == null || !kMcpSupportedLegacyVersions.contains(version)) {
        throw McpRequestError(
          'MCP $server: 协议版本不兼容：服务端选择 "${version ?? '(缺失)'}"，'
          '本端支持 ${kMcpSupportedLegacyVersions.join(', ')}',
        );
      }
      _era = McpEra.legacy;
      _protocolVersion = version;
      transport.applyNegotiation(modern: false, protocolVersion: version);
      notify('notifications/initialized');
      // 回退原因一并写出来：出现"服务端明明是 modern 却走了 legacy"时，这行是唯一线索。
      debugPrint('[MCP] $server era=legacy version=$version'
          '${probeFailureReason.isEmpty ? '' : ' (probe: $probeFailureReason)'}');
    } on McpRequestError catch (e) {
      final prefix = probeFailureReason.isEmpty ? '' : '$probeFailureReason；';
      throw McpRequestError('MCP $server: ${prefix}initialize 失败：${e.message}');
    }
  }

  void _setModern(String version) {
    _era = McpEra.modern;
    _protocolVersion = version;
    transport.applyNegotiation(modern: true, protocolVersion: version);
    debugPrint('[MCP] $server era=modern version=$version');
  }

  /// 发一个请求并等它自己的结果。
  ///
  /// [assumeModernMeta] 只给时代探针用：那时还不知时代，但探针本身必须带 modern 的
  /// `_meta`（否则 modern 服务端会判请求畸形）。
  Future<Map<String, dynamic>> request(
    String method, {
    Map<String, dynamic>? params,
    Duration? timeout,
    bool assumeModernMeta = false,
  }) {
    if (!isOpen) {
      throw McpRequestError('MCP $server: 连接已关闭，无法发送 $method');
    }
    final id = _nextId++;
    final effective = timeout ?? Duration(milliseconds: connectTimeoutMs);
    final completer = Completer<Map<String, dynamic>>();
    _pending[id] = completer;

    final modernMeta = _era == McpEra.modern || assumeModernMeta;
    var effectiveParams = params == null
        ? <String, dynamic>{}
        : Map<String, dynamic>.from(params);
    if (modernMeta) {
      final version = _era == McpEra.modern
          ? _protocolVersion
          : kMcpPreferredModernVersion;
      effectiveParams[_kMcpMetaKey] = <String, dynamic>{
        kMcpMetaProtocolVersionKey: version,
        kMcpMetaClientCapabilitiesKey: <String, dynamic>{},
        kMcpMetaClientInfoKey: <String, dynamic>{
          'name': kMcpClientName,
          'version': kMcpClientVersion,
        },
      };
    }

    final message = <String, dynamic>{
      'jsonrpc': '2.0',
      'id': id,
      'method': method,
      if (effectiveParams.isNotEmpty) 'params': effectiveParams,
    };

    _timers[id] = Timer(effective, () {
      final pending = _pending.remove(id);
      if (pending == null || pending.isCompleted) return;
      pending.completeError(McpRequestError(
        'MCP $server: $method 请求在 ${effective.inMilliseconds} ms 内没有响应',
        timedOut: true,
      ));
    });

    try {
      transport.send(message);
    } catch (e) {
      _pending.remove(id);
      _timers.remove(id)?.cancel();
      return Future<Map<String, dynamic>>.error(
        McpRequestError('MCP $server: 发送 $method 失败：$e'),
      );
    }
    return completer.future;
  }

  /// 发一条通知（无 id，不期待响应）。
  void notify(String method, {Map<String, dynamic>? params}) {
    if (!isOpen) return;
    final message = <String, dynamic>{'jsonrpc': '2.0', 'method': method};
    if (params != null) message['params'] = params;
    transport.send(message);
  }

  Future<void> close() async {
    if (_closed) return;
    _closed = true;
    await _subscription?.cancel();
    _subscription = null;
    _failAllPending('MCP $server: connection closed before a response arrived');
    await transport.close();
  }

  // ---------------------------------------------------------------------------
  // 内部
  // ---------------------------------------------------------------------------

  /// `_meta` 在协议里是 params 的保留键（普通 `_meta` 不是 `io.modelcontextprotocol/`
  /// 前缀的键；这里单列常量避免手写字符串漂移）。
  static const String _kMcpMetaKey = '_meta';

  void _onMessage(Map<String, dynamic> message) {
    if (message.containsKey(kMcpTransportEvent)) {
      final reason = message[kMcpTransportError];
      final requestId = message[kMcpTransportRequestId];
      final text = reason is String && reason.isNotEmpty ? reason : '传输失败';
      if (requestId is int) {
        final pending = _pending.remove(requestId);
        final timer = _timers.remove(requestId);
        timer?.cancel();
        if (pending != null && !pending.isCompleted) {
          final status = message[kMcpTransportHttpStatus];
          final body = message[kMcpTransportBody];
          pending.completeError(McpRequestError(
            'MCP $server: $text',
            httpStatus: status is int ? status : null,
            httpBody: body is String ? body : null,
          ));
        }
        return;
      }
      _closeReason = text;
      _failAllPending('MCP $server: $text');
      return;
    }

    final id = message['id'];
    if (id is! int) {
      // 通知（规范：服务端可发进度等通知；本版不订阅，只忽略）。
      return;
    }
    final pending = _pending.remove(id);
    final timer = _timers.remove(id);
    timer?.cancel();
    if (pending == null || pending.isCompleted) return;

    final error = message['error'];
    if (error is Map) {
      final code = error['code'];
      final text = error['message'];
      pending.completeError(McpRequestError(
        'MCP $server: ${code is int ? code : '?'} '
        '${text is String ? text : '(no message)'}',
        code: code is int ? code : null,
        data: error['data'],
      ));
      return;
    }
    final result = message['result'];
    if (result is Map) {
      pending.complete(Map<String, dynamic>.from(result));
      return;
    }
    pending.completeError(McpRequestError(
        'MCP $server: 收到没有 result 也没有 error 的响应（id=$id）'));
  }

  void _failAllPending(String reason) {
    final pending = Map<int, Completer<Map<String, dynamic>>>.from(_pending);
    _pending.clear();
    for (final timer in _timers.values) {
      timer.cancel();
    }
    _timers.clear();
    for (final entry in pending.entries) {
      if (entry.value.isCompleted) continue;
      entry.value.completeError(McpRequestError(reason));
    }
  }

  bool _isIgnorable(Object? supported) =>
      supported == null || supported is! List;

  String? _chooseModernVersion(Object? supported) {
    if (_isIgnorable(supported)) return kMcpPreferredModernVersion;
    final strings = <String>[
      for (final item in supported as List)
        if (item is String) item,
    ];
    for (final candidate in kMcpSupportedModernVersions) {
      if (strings.contains(candidate)) return candidate;
    }
    return null;
  }

  String _label(Object? supported) {
    if (supported is List) {
      return '[${supported.map((e) => '$e').join(', ')}]';
    }
    return '${supported ?? '(未声明)'}';
  }
}
