// Codex App Server 的 stdio JSON-RPC 2.0 客户端（change `add-external-harness-agent`
// 任务 3.1 / design D2）。
//
// 协议事实（本地文档快照 + 本机 v2 schema）：
//   - 传输：stdio 上 newline-delimited JSON，**线上省略 `"jsonrpc":"2.0"` 头**；
//   - 连接后必须先发 `initialize` 请求、再发 `initialized` 通知，否则其它方法被拒；
//   - 每个请求有唯一 id，响应必须与请求配对；
//   - stdout 只当 JSONL：非 JSON 行记一行日志后继续（**不因一行坏数据判死**）；
//   - stderr 逐行进日志，但**不是**失败信号；
//   - 进程退出时，在途请求必须以可归因错误结束，不能悬挂。
//
// 本类不负责启动/关闭进程（那是 `process_manager.dart` 的职责），只包装一个已启动的
// [Process]：这样测试可以用假 App Server 脚本，生产用 locator 找到的 codex。
import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:uuid/uuid.dart';

import '../logging.dart';
import 'rust_codex_process.dart';

// The same capability URL can appear as endpoint_path and inside a nested
// transport error. Keep the host, port and diagnostic context for support.
final _memberEndpoint = RegExp(r'/mcp/[A-Za-z0-9_-]+');

String _redactMemberEndpoint(String value) =>
    value.replaceAll(_memberEndpoint, '/mcp/[redacted]');

/// 客户端协议错误（与服务端 RPC 错误区分开）。
class AppServerException implements Exception {
  const AppServerException(this.message);

  final String message;

  @override
  String toString() => message;
}

/// 服务端返回的 JSON-RPC error（可归因：方法、code、message）。
class AppServerRpcException extends AppServerException {
  const AppServerRpcException({
    required this.method,
    required this.code,
    required this.rpcMessage,
    this.data,
  }) : super('App Server 拒绝了 "$method"：code=$code，message=$rpcMessage'
            '${data == null ? '' : '，data=$data'}');

  final String method;
  final int code;
  final String rpcMessage;
  final Object? data;
}

/// 等待响应超时（握手 / 显式给出超时的请求）。
class AppServerTimeoutException extends AppServerException {
  AppServerTimeoutException({
    required this.method,
    required this.timeout,
  }) : super('App Server 的 "$method" 在 ${timeout.inMilliseconds}ms 内没有响应'
            '（超时）');

  final String method;
  final Duration timeout;
}

/// 进程退出导致在途请求失败。
class AppServerExitedException extends AppServerException {
  AppServerExitedException({
    required this.pid,
    required this.exitCode,
    this.stderrTail,
  }) : super('App Server 进程已退出（pid=$pid，exitCode=$exitCode）'
            '${stderrTail == null || stderrTail.isEmpty ? '' : '；stderr 尾部：$stderrTail'}');

  final int pid;
  final int exitCode;

  /// 最后一行 stderr（日志通道的"尾部"；没有则 null）。
  final String? stderrTail;
}

/// App Server 连接的最小面（runner 依赖它；测试可注入进程内假实现）。
abstract interface class AppServerConnection {
  Stream<Map<String, dynamic>> get notifications;
  Future<Map<String, dynamic>> request(
    String method, {
    Map<String, dynamic>? params,
    Duration? timeout,
  });
  void notify(String method, [Map<String, dynamic>? params]);
  Future<void> closeInput();
  Future<int> get exitCode;
  bool get isClosed;
  int? get observedExitCode;
  void dispose();
}

/// 一条带唯一 id 的 JSON-RPC 请求的响应载荷（`result` 或 `error`）。
class AppServerClient implements AppServerConnection {
  AppServerClient.attach(
    Process process, {
    required String label,
    required Duration startupTimeout,
  }) : this._(
      pid: process.pid,
      stdout: process.stdout.transform(utf8.decoder).transform(const LineSplitter()),
      stderr: process.stderr.transform(utf8.decoder).transform(const LineSplitter()),
      exit: process.exitCode,
      send: (payload) => process.stdin.writeln(jsonEncode(payload)),
      closeInput: () async { await process.stdin.close(); },
      label: label,
      startupTimeout: startupTimeout,
    );

  AppServerClient.attachHost(
    RustCodexProcess process, {
    required String label,
    required Duration startupTimeout,
  }) : this._(
      pid: process.pid,
      stdout: process.stdout,
      stderr: process.stderr,
      exit: process.exitCode,
      send: process.write,
      closeInput: process.closeInput,
      label: label,
      startupTimeout: startupTimeout,
      handshaken: true,
    );

  AppServerClient._({
    required int pid,
    required Stream<String> stdout,
    required Stream<String> stderr,
    required Future<int> exit,
    required void Function(Map<String, dynamic>) send,
    required Future<void> Function() closeInput,
    required this.label,
    required this.startupTimeout,
    bool handshaken = false,
  }) : _pid = pid, _exit = exit, _send = send, _closeInput = closeInput,
      _handshaken = handshaken {
    _stdoutSub = stdout.listen(_onStdoutLine, onError: (Object error) {
      debugPrint('[AliasAgent] app-server($label) stdout 读取错误：$error');
    });
    _stderrSub = stderr.listen(_onStderrLine, onError: (Object error) {
      debugPrint('[AliasAgent] app-server($label) stderr 读取错误：$error');
    });
    unawaited(exit.then(_onExit));
  }

  final int _pid;
  final Future<int> _exit;
  final void Function(Map<String, dynamic>) _send;
  final Future<void> Function() _closeInput;

  /// 日志/错误文本里的实例标识（成员句柄或会话 id；**不是**令牌）。
  final String label;

  /// 启动/握手超时（= provider 的 `startup_timeout_ms`）。
  final Duration startupTimeout;

  final Map<int, Completer<Map<String, dynamic>>> _pending =
      <int, Completer<Map<String, dynamic>>>{};
  final Map<int, String> _pendingMethods = <int, String>{};
  final StreamController<Map<String, dynamic>> _notifications =
      StreamController<Map<String, dynamic>>.broadcast();
  StreamSubscription<String>? _stdoutSub;
  StreamSubscription<String>? _stderrSub;

  int _nextId = 1;
  bool _handshakeStarted = false;
  bool _handshaken;
  bool _closed = false;
  bool _disposed = false;
  int? _exitCode;
  String? _stderrTail;
  int _stderrLineCount = 0;
  String? _failedEndpointId;
  int _initFailures = 0;

  /// Only final handshake failures naming this member's endpoint count.
  int memberMcpInitFailureCount(String endpoint) =>
      _failedEndpointId == const Uuid().v5(Namespace.url.value, endpoint)
          ? _initFailures
          : 0;

  /// 服务端通知（`method` + `params`，无 `id`）。
  @override
  Stream<Map<String, dynamic>> get notifications => _notifications.stream;

  /// 是否已完成 `initialize` + `initialized`。
  bool get handshaken => _handshaken;

  /// 进程是否已退出 / 客户端是否已因退出而关闭。
  @override
  bool get isClosed => _closed;

  /// 进程退出码（Future：进程退出后完成；未退出时等待）。
  @override
  Future<int> get exitCode => _exit;

  /// 已经观测到的退出码（未退出时为 null）。
  @override
  int? get observedExitCode => _exitCode;

  /// 最后一行 stderr（诊断用）。
  String? get stderrTail => _stderrTail;

  /// stderr 行数（诊断用；行内容只保留最后一行）。
  int get stderrLineCount => _stderrLineCount;

  /// 先 `initialize`（带超时），再发 `initialized` 通知。重复调用幂等。
  Future<void> handshake() async {
    if (_handshaken) return;
    if (_handshakeStarted) {
      throw const AppServerException(
          'App Server 握手已开始但尚未完成：拒绝重复发送 initialize');
    }
    _handshakeStarted = true;
    await request(
      'initialize',
      params: {
        'capabilities': {'experimentalApi': true},
        'clientInfo': {
          'name': 'aliasagent',
          'title': 'AliasAgent',
          'version': '1.0.0',
        },
      },
      timeout: startupTimeout,
    );
    _write({'method': 'initialized'});
    _handshaken = true;
    debugPrint('[AliasAgent] app-server($label) 握手完成');
  }

  /// 发一个请求并等它的响应。默认**不设超时**（turn 没有超时：长任务是外部 agent
  /// 的本职，用户可随时取消）；握手与需要显式等待的调用传 [timeout]。
  @override
  Future<Map<String, dynamic>> request(
    String method, {
    Map<String, dynamic>? params,
    Duration? timeout,
  }) {
    if (_closed) {
      throw AppServerExitedException(
        pid: _pid,
        exitCode: _exitCode ?? -1,
        stderrTail: _stderrTail,
      );
    }
    final id = _nextId++;
    final completer = Completer<Map<String, dynamic>>();
    // 预挂一个空监听：进程可能在调用方 await 之前就退出，Dart 会把"没有监听者的
    // 错误 Future"报成 unhandled async error（测试里直接红）。真正的错误仍会交付给
    // 调用方的 await —— 这里只是不让一个合法的在途请求变成进程级异常。
    unawaited(completer.future.then<void>((_) {}, onError: (Object _) {}));
    _pending[id] = completer;
    _pendingMethods[id] = method;
    final payload = <String, dynamic>{
      'id': id,
      'method': method,
      'params': ?params,
    };
    try {
      _write(payload);
    } catch (_) {
      _pending.remove(id);
      _pendingMethods.remove(id);
      rethrow;
    }
    if (timeout == null) return completer.future;
    return completer.future.timeout(timeout, onTimeout: () {
      _pending.remove(id);
      _pendingMethods.remove(id);
      throw AppServerTimeoutException(method: method, timeout: timeout);
    });
  }

  /// 发一个通知（无 id、不回包）。
  @override
  void notify(String method, [Map<String, dynamic>? params]) {
    if (_closed) {
      throw AppServerExitedException(
        pid: _pid,
        exitCode: _exitCode ?? -1,
        stderrTail: _stderrTail,
      );
    }
    _write({
      'method': method,
      'params': ?params,
    });
  }

  /// 只关 stdin（关闭序列的第一步：让 App Server 自行退出）。
  @override
  Future<void> closeInput() async {
    try {
      await _closeInput();
    } catch (e) {
      debugPrint('[AliasAgent] app-server($label) 关闭 stdin 失败：$e');
    }
  }

  /// 取消订阅并关闭通知流。**不**杀进程（进程归 process manager 管）。
  @override
  void dispose() {
    if (_disposed) return;
    _disposed = true;
    unawaited(_stdoutSub?.cancel());
    _stdoutSub = null;
    unawaited(_stderrSub?.cancel());
    _stderrSub = null;
    if (!_notifications.isClosed) {
      unawaited(_notifications.close());
    }
  }

  // ---------------------------------------------------------------------------
  // 内部
  // ---------------------------------------------------------------------------

  void _write(Map<String, dynamic> payload) {
    try {
      // 线上不带 `"jsonrpc":"2.0"`（App Server 协议省略该头）；writeln 的换行是分帧。
      _send(payload);
    } catch (e) {
      throw AppServerException(
          'App Server($label) 写入 stdin 失败：$e（进程可能已退出）');
    }
  }

  void _onStdoutLine(String line) {
    final trimmed = line.trim();
    if (trimmed.isEmpty) return;
    Object? decoded;
    try {
      decoded = jsonDecode(trimmed);
    } catch (_) {
      // design D2：非 JSON 行记一行日志后继续，不因一行坏数据把整轮判死。
      debugPrint('[AliasAgent] app-server($label) 丢弃非 JSON 的 stdout 行：${_redactMemberEndpoint(trimmed)}');
      return;
    }
    if (decoded is! Map) {
      debugPrint('[AliasAgent] app-server($label) 丢弃非对象消息：${_redactMemberEndpoint(trimmed)}');
      return;
    }
    final message = Map<String, dynamic>.from(decoded);
    final id = message['id'];
    final hasMethod = message['method'] is String;
    if (!hasMethod && id is int) {
      final completer = _pending.remove(id);
      final method = _pendingMethods.remove(id) ?? 'id=$id';
      if (completer == null) {
        debugPrint('[AliasAgent] app-server($label) 收到未知 id=$id 的响应，已忽略');
        return;
      }
      final error = message['error'];
      if (error is Map) {
        completer.completeError(AppServerRpcException(
          method: method,
          code: error['code'] is int ? error['code'] as int : -1,
          rpcMessage: _redactMemberEndpoint('${error['message']}'),
          data: jsonDecode(_redactMemberEndpoint(jsonEncode(error['data']))),
        ));
      } else {
        final result = message['result'];
        completer.complete(result is Map
            ? Map<String, dynamic>.from(result)
            : <String, dynamic>{'value': result});
      }
      return;
    }
    if (hasMethod) {
      if (id != null) {
        // 服务端发起的请求（v1 没有）：记一行可归因日志，不回包（不让它悬挂成错误）。
        debugPrint('[AliasAgent] app-server($label) 收到服务端请求 '
            '${message['method']}（id=$id）：v1 不支持，已忽略');
        return;
      }
      if (!_notifications.isClosed) _notifications.add(message);
      return;
    }
    debugPrint('[AliasAgent] app-server($label) 收到无法分类的消息：${_redactMemberEndpoint(trimmed)}');
  }

  void _onStderrLine(String line) {
    // design D2：stderr 逐行进日志，**不是**失败信号。行内容不驻留（只留最后一行做
    // 退出原因的"尾部"），避免长跑进程把内存吃光。
    _stderrLineCount++;
    if (line.contains('MCP server startup failed')) {
      _recordMcpInitFailure(line);
    }
    _stderrTail = _redactMemberEndpoint(line);
    debugPrint('[AliasAgent] app-server($label) stderr: $_stderrTail');
  }

  void _recordMcpInitFailure(String line) {
    Object? event;
    try {
      event = jsonDecode(line);
    } on FormatException {
      return;
    }
    if (event is! Map || event['fields'] is! Map) return;
    final fields = event['fields'] as Map;
    final error = fields['error'];
    if (fields['server_name'] != 'aliasagent' ||
        fields['message'] != 'MCP server startup failed' ||
        error is! String ||
        !error.contains('handshaking with MCP server failed') ||
        !error.contains('error sending request for url')) {
      return;
    }
    final endpoint = RegExp(r'http://127\.0\.0\.1:\d+/mcp/[A-Za-z0-9_-]+')
        .firstMatch(error)?.group(0);
    if (endpoint == null) return;
    final key = const Uuid().v5(Namespace.url.value, endpoint);
    _initFailures = _failedEndpointId == key ? _initFailures + 1 : 1;
    _failedEndpointId = key;
  }

  void _onExit(int code) {
    if (_closed) return;
    _closed = true;
    _exitCode = code;
    debugPrint('[AliasAgent] app-server($label) 进程退出（pid=$_pid，'
        'exitCode=$code）');
    final error = AppServerExitedException(
      pid: _pid,
      exitCode: code,
      stderrTail: _stderrTail,
    );
    for (final completer in _pending.values) {
      if (!completer.isCompleted) completer.completeError(error);
    }
    _pending.clear();
    _pendingMethods.clear();
    if (!_notifications.isClosed) {
      unawaited(_notifications.close());
    }
  }
}
