// MCP 服务器的进程级管理器（change `add-mcp-client` 任务 8.2 / 9.2 / design D3、D8）。
//
// 一个进程一份实例：`Agent.toolDefinitions` 只读投影工具定义、`Agent._dispatchToolCall`
// 调 `callTool`。管理器负责：
//   - 按配置 diff 连接 / 关闭（逐字段相同 ⇒ 保留连接，绝不因为一项变化重连全部）；
//   - 每个服务器的当前工具代（发现失败/冲突 ⇒ 保留上一代，整代或全无）；
//   - 按需重连（`tools/call` 前最多一次，受 `connect_timeout_ms` 约束；不后台重试、
//     不重发可能非幂等的调用）；
//   - 状态（`disabled | connecting | connected | failed`）与 `mcp.status` 的数据源。
import 'dart:async';

import '../../models/mcp_config.dart';
import '../logging.dart';
import 'mcp_connection.dart';
import 'mcp_result.dart';
import 'mcp_tools.dart';
import 'mcp_transport.dart';
import 'http_transport.dart';
import 'stdio_transport.dart';

/// 服务器状态（闭集，`mcp.status` 原样输出这四个词）。
enum McpServerState {
  disabled,
  connecting,
  connected,
  failed;

  String get wireName => name;
}

/// 一条 `公开名 → (server, raw)` 路由。
class McpToolRoute {
  const McpToolRoute({required this.server, required this.raw});

  final String server;

  /// 服务端原始名（`tools/call` 的 `params.name`）。
  final String raw;
}

/// 一个服务器的可读状态（`mcp.status` 的行）。
class McpServerStatus {
  const McpServerStatus({
    required this.name,
    required this.transport,
    required this.state,
    this.era,
    this.protocolVersion,
    this.toolCount = 0,
    this.lastError,
    this.lastConnectedAt,
  });

  final String name;
  final McpTransportKind? transport;
  final McpServerState state;
  final McpEra? era;
  final String? protocolVersion;
  final int toolCount;
  final String? lastError;

  /// 最近一次成功连接的 ISO-8601 时间（UTC）；从没连上过为 null。
  final String? lastConnectedAt;

  Map<String, dynamic> toJson() => <String, dynamic>{
        'name': name,
        'transport': transport?.wireName,
        'state': state.wireName,
        'era': era?.wireName,
        'protocolVersion': protocolVersion,
        'toolCount': toolCount,
        'lastError': lastError,
        'lastConnectedAt': lastConnectedAt,
      };
}

/// 单个服务器的运行期：连接 + 当前工具代 + 状态。
class McpServerRuntime {
  McpServerRuntime({
    required this.config,
    required this.connectTimeoutMs,
    required this.toolCallTimeoutMs,
    required this.shutdownTimeoutMs,
  });

  final McpServerConfig config;
  final int connectTimeoutMs;
  final int toolCallTimeoutMs;
  final int shutdownTimeoutMs;

  McpServerState state = McpServerState.connecting;
  McpEra? era;
  String? protocolVersion;
  int toolCount = 0;
  String? lastError;
  String? lastConnectedAt;

  McpConnection? _connection;
  McpToolSet? _toolSet;
  Future<void>? _connecting;
  bool _needsReconnect = false;

  /// 当前这一代的工具（发现失败时仍是上一代；从没成功过则为空）。
  List<McpToolSpec> get tools => _toolSet?.tools ?? const <McpToolSpec>[];

  /// 当前连接（测试用来读传输层 pid / 行为；产品路径不直接用）。
  McpConnection? get connection => _connection;

  /// 首次连接（`applyConfig` 用）。失败只影响该服务器。
  Future<void> connect() async {
    state = McpServerState.connecting;
    lastError = null;
    final transport = _createTransport();
    final connection = McpConnection(
      server: config.name,
      transport: transport,
      connectTimeoutMs: connectTimeoutMs,
      toolCallTimeoutMs: toolCallTimeoutMs,
    );
    _connection = connection;
    try {
      await connection.open();
      final set = await discoverMcpTools(
        connection: connection,
        server: config.name,
        transport: config.transport,
      );
      _toolSet = set;
      toolCount = set.tools.length;
      era = connection.era;
      protocolVersion = connection.protocolVersion;
      state = McpServerState.connected;
      _needsReconnect = false;
      lastConnectedAt = DateTime.now().toUtc().toIso8601String();
      debugPrint('[MCP] ${config.name} connected (era=${era?.wireName} '
          'version=$protocolVersion tools=$toolCount)');
    } catch (e) {
      state = McpServerState.failed;
      lastError = '$e';
      debugPrint('[MCP] ${config.name} failed: $e');
      _connection = null;
      await connection.close();
    }
  }

  /// 供 `mcp.status` 用的状态快照。
  ///
  /// 连接已被对端关闭（子进程退出 / 传输结束）时**如实报告 failed**，不继续谎报
  /// connected —— 但状态本身是只读的，不因此触发任何重连。
  McpServerStatus get status {
    var effectiveState = state;
    var effectiveError = lastError;
    var effectiveToolCount = toolCount;
    if (state == McpServerState.connected &&
        !(_connection?.isOpen ?? false)) {
      effectiveState = McpServerState.failed;
      effectiveError ??= '连接已断开（等待按需重连）';
      effectiveToolCount = 0;
    }
    return McpServerStatus(
      name: config.name,
      transport: config.transport,
      state: effectiveState,
      era: era,
      protocolVersion: protocolVersion,
      toolCount: effectiveToolCount,
      lastError: effectiveError,
      lastConnectedAt: lastConnectedAt,
    );
  }

  /// 调用前确保可用：不可用则**重连一次**（受 `connect_timeout_ms` 约束）。
  ///
  /// 返回 `null` = 可用；返回字符串 = 可归因失败原因。并发调用共享同一次重连。
  Future<String?> ensureConnected() async {
    if (state == McpServerState.connected &&
        _connection != null &&
        _connection!.isOpen &&
        !_needsReconnect) {
      return null;
    }
    final inFlight = _connecting;
    if (inFlight != null) {
      await inFlight;
    } else {
      final future = _reconnect();
      _connecting = future;
      try {
        await future;
      } finally {
        _connecting = null;
      }
    }
    if (state == McpServerState.connected) return null;
    return lastError ?? '连接不可用（未知原因）';
  }

  Future<void> _reconnect() async {
    await _closeConnection();
    debugPrint('[MCP] ${config.name} reconnecting');
    await connect();
    if (state == McpServerState.connected) {
      debugPrint('[MCP] ${config.name} reconnected');
    }
  }

  /// 重新发现工具（整代替换；失败保留上一代并把原因写进状态，然后 rethrow）。
  Future<void> refreshTools() async {
    final connection = _connection;
    if (connection == null || !connection.isOpen) {
      await _reconnect();
      if (state != McpServerState.connected) {
        throw McpDiscoveryError(
            '服务器 "${config.name}" 的工具刷新失败：连接不可用（${lastError ?? '未知原因'}）');
      }
    }
    final active = _connection;
    if (active == null) return;
    try {
      final set = await discoverMcpTools(
        connection: active,
        server: config.name,
        transport: config.transport,
      );
      _toolSet = set;
      toolCount = set.tools.length;
      lastError = null;
      debugPrint('[MCP] ${config.name} tools refreshed (tools=$toolCount)');
    } catch (e) {
      lastError = '$e';
      debugPrint('[MCP] ${config.name} tools refresh failed: $e（保留上一代）');
      rethrow;
    }
  }

  /// 发一次 `tools/call`（`raw` 是服务端原始名）。
  Future<Map<String, dynamic>> callTool(
      String raw, Map<String, dynamic> arguments) async {
    final connection = _connection;
    if (connection == null || !connection.isOpen) {
      return <String, dynamic>{
        'ok': false,
        'error': 'MCP ${config.name}: 未连接（${lastError ?? '连接不可用'}）',
      };
    }
    try {
      final result = await connection.request(
        'tools/call',
        params: <String, dynamic>{'name': raw, 'arguments': arguments},
        timeout: Duration(milliseconds: toolCallTimeoutMs),
      );
      return mapMcpCallResult(server: config.name, raw: raw, result: result);
    } on McpRequestError catch (e) {
      if (e.httpStatus == 404) {
        _needsReconnect = true;
        lastError = '会话已失效（HTTP 404），需要重连';
        return <String, dynamic>{
          'ok': false,
          'error': 'MCP ${config.name}: 会话已失效（HTTP 404），'
              '下一次调用会重连；本次调用失败',
        };
      }
      if (e.timedOut) {
        return <String, dynamic>{
          'ok': false,
          'error':
              mcpCallTimeoutMessage(server: config.name, raw: raw, timeoutMs: toolCallTimeoutMs),
        };
      }
      _needsReconnect = true;
      lastError = e.message;
      return <String, dynamic>{'ok': false, 'error': e.message};
    }
  }

  Future<void> close() async {
    await _closeConnection();
    // 显式关闭（删除服务器 / 管理器关闭）不保留工具代：之后没人会再调用它们。
    // 注意 `_closeConnection` 自己不清 —— 按需重连要保留上一代直到刷新成功。
    _toolSet = null;
    toolCount = 0;
    state = McpServerState.failed;
    lastError = 'closed';
    debugPrint('[MCP] ${config.name} closed');
  }

  void markDisabled() {
    state = McpServerState.disabled;
    debugPrint('[MCP] ${config.name} disabled（配置 enabled=false，不连接）');
  }

  Future<void> _closeConnection() async {
    final connection = _connection;
    _connection = null;
    if (connection != null) {
      try {
        await connection.close();
      } catch (e) {
        debugPrint('[MCP] ${config.name} 关闭连接出错：$e');
      }
    }
  }

  McpTransport _createTransport() {
    switch (config.transport) {
      case McpTransportKind.stdio:
        return StdioMcpTransport(
          serverName: config.name,
          command: config.command!,
          args: config.args,
          env: config.env,
          cwd: config.cwd,
          shutdownTimeoutMs: shutdownTimeoutMs,
        );
      case McpTransportKind.streamableHttp:
        return StreamableHttpMcpTransport(
          serverName: config.name,
          url: config.url!,
          headers: config.headers,
          connectTimeoutMs: connectTimeoutMs,
        );
    }
  }
}

/// 进程级 MCP 管理器（单例，理由见 design D3：与 `ToolCatalog` 同层）。
class McpManager {
  McpManager._();

  static final McpManager instance = McpManager._();

  McpConfig? _config;
  final Map<String, McpServerRuntime> _runtimes =
      <String, McpServerRuntime>{};
  Future<void> _applyQueue = Future<void>.value();

  /// 当前已发现工具的定义（按 `(server, raw)` 排序；只读投影）。
  ///
  /// 包含"连接失败但保留上一代"的工具 —— 那是 spec 要求的"保留上一代"可见性。
  List<Map<String, dynamic>> get toolDefinitions {
    final specs = <McpToolSpec>[
      for (final runtime in _runtimes.values) ...runtime.tools,
    ];
    specs.sort(_compareSpecs);
    return List<Map<String, dynamic>>.unmodifiable(
        <Map<String, dynamic>>[for (final spec in specs) spec.definition]);
  }

  /// `公开名 → (server, raw)` 路由（不提供反向解析）。
  Map<String, McpToolRoute> get routes {
    final out = <String, McpToolRoute>{};
    for (final runtime in _runtimes.values) {
      for (final spec in runtime.tools) {
        out[spec.publicName] =
            McpToolRoute(server: runtime.config.name, raw: spec.rawName);
      }
    }
    return Map<String, McpToolRoute>.unmodifiable(out);
  }

  /// 每个配置的服务器状态（按名字排序；未配置 = 空表）。
  List<McpServerStatus> get statuses {
    final out = <McpServerStatus>[];
    for (final runtime in _runtimes.values) {
      out.add(runtime.status);
    }
    final invalid = _config?.invalid ?? const <String, String>{};
    for (final entry in invalid.entries) {
      out.add(McpServerStatus(
        name: entry.key,
        transport: _inferTransport(_config?.invalidRaw[entry.key]),
        state: McpServerState.failed,
        lastError: entry.value,
      ));
    }
    out.sort((a, b) => a.name.compareTo(b.name));
    return List<McpServerStatus>.unmodifiable(out);
  }

  /// 按配置应用（并发首连；逐字段相同 ⇒ 保留现有连接）。
  ///
  /// 组合根用 `unawaited(...)` 调它（启动不阻塞门禁）；测试 `await` 它拿确定性。
  Future<void> applyConfig(McpConfig? next) {
    final run = _applyQueue.then((_) => _applyConfig(next));
    _applyQueue = run.then((_) {}, onError: (Object error, StackTrace stackTrace) {
      debugPrint('[MCP] applyConfig 失败：$error');
    });
    return run;
  }

  Future<void> _applyConfig(McpConfig? next) async {
    _config = next;
    final nextServers = next?.servers ?? const <String, McpServerConfig>{};

    // 删除 / 改动 / 关掉的：先关旧连接。
    final closing = <Future<void>>[];
    for (final name in _runtimes.keys.toList()) {
      final existing = _runtimes[name]!;
      final nextConfig = nextServers[name];
      final keep = nextConfig != null && existing.config.sameAs(nextConfig);
      if (keep) continue;
      _runtimes.remove(name);
      closing.add(existing.close());
    }
    if (closing.isNotEmpty) await Future.wait(closing);

    // 新增 / 改动的：并发连接。`enabled:false` 的保留为 disabled 状态。
    final starting = <Future<void>>[];
    for (final entry in nextServers.entries) {
      if (_runtimes.containsKey(entry.key)) continue;
      final runtime = McpServerRuntime(
        config: entry.value,
        connectTimeoutMs: next?.connectTimeoutMs ?? kMcpDefaultConnectTimeoutMs,
        toolCallTimeoutMs:
            next?.toolCallTimeoutMs ?? kMcpDefaultToolCallTimeoutMs,
        shutdownTimeoutMs:
            next?.shutdownTimeoutMs ?? kMcpDefaultShutdownTimeoutMs,
      );
      _runtimes[entry.key] = runtime;
      if (!entry.value.enabled) {
        runtime.markDisabled();
        continue;
      }
      starting.add(runtime.connect());
    }
    if (starting.isNotEmpty) await Future.wait(starting);
  }

  /// 重新发现单个服务器的工具（失败保留上一代并 rethrow）。
  Future<void> refreshTools(String server) async {
    final runtime = _runtimes[server];
    if (runtime == null) {
      throw StateError('MCP 服务器 "$server" 未配置（或已被移除）');
    }
    await runtime.refreshTools();
  }

  /// 路由一次 `mcp__` 工具调用。永远返回 `{ok, content}` / `{ok:false, error}`。
  Future<Map<String, dynamic>> callTool(
      String publicName, Map<String, dynamic> arguments) async {
    final route = routes[publicName];
    if (route == null) {
      final owner = _serverOwning(publicName);
      if (owner != null) {
        return <String, dynamic>{
          'ok': false,
          'error': mcpToolUnavailableMessage(
            server: owner,
            publicName: publicName,
            reason: '该服务器已连接、但当前工具集里没有这个名字'
                '（工具可能已从服务端移除；下一次发现成功后才会出现）',
          ),
        };
      }
      return <String, dynamic>{
        'ok': false,
        'error': 'MCP: tool "$publicName" is not available: '
            '没有任何已配置的 MCP 服务器提供这个名字',
      };
    }

    final runtime = _runtimes[route.server];
    if (runtime == null) {
      return <String, dynamic>{
        'ok': false,
        'error': mcpToolUnavailableMessage(
          server: route.server,
          publicName: publicName,
          reason: '该服务器已从配置里移除',
        ),
      };
    }
    if (runtime.state == McpServerState.disabled) {
      return <String, dynamic>{
        'ok': false,
        'error': mcpToolUnavailableMessage(
          server: route.server,
          publicName: publicName,
          reason: '该服务器在配置里是 enabled=false',
        ),
      };
    }

    // 断线/失效 ⇒ 最多重连一次（不后台重试、不重发上一次调用）。
    final failure = await runtime.ensureConnected();
    if (failure != null) {
      return <String, dynamic>{
        'ok': false,
        'error': mcpToolUnavailableMessage(
          server: route.server,
          publicName: publicName,
          reason: '重连失败：$failure',
        ),
      };
    }
    return runtime.callTool(route.raw, arguments);
  }

  /// 关闭所有连接（无头核心停机 / Flutter 退出）。之后状态不再是 connected。
  Future<void> closeAll() async {
    final runtimes = _runtimes.values.toList();
    await Future.wait(<Future<void>>[for (final r in runtimes) r.close()]);
  }

  /// 仅测试用：关闭并清空全部状态（含配置快照），保证用例之间互不影响。
  Future<void> resetForTests() async {
    await closeAll();
    _runtimes.clear();
    _config = null;
    _applyQueue = Future<void>.value();
  }

  /// 仅测试用：某个服务器 stdio 子进程的 pid（kill / 断言存活用）。
  int? debugProcessPid(String server) {
    final transport = _runtimes[server]?.connection?.transport;
    return transport is StdioMcpTransport ? transport.processPid : null;
  }

  /// 这个名字前缀上属于哪个已配置的服务器（只用于**失败归因**，不用于反解原始名）。
  String? _serverOwning(String publicName) {
    final candidates = <String>{
      ...?_config?.invalid.keys,
    };
    for (final runtime in _runtimes.values) {
      candidates.add(runtime.config.name);
    }
    for (final name in candidates) {
      if (publicName.startsWith('mcp__${name}__')) return name;
    }
    return null;
  }

  McpTransportKind? _inferTransport(Object? raw) {
    if (raw is! Map) return null;
    if (raw['url'] != null) return McpTransportKind.streamableHttp;
    if (raw['command'] != null) return McpTransportKind.stdio;
    return null;
  }

  static int _compareSpecs(McpToolSpec a, McpToolSpec b) {
    final byServer = a.server.compareTo(b.server);
    if (byServer != 0) return byServer;
    return a.rawName.compareTo(b.rawName);
  }
}
