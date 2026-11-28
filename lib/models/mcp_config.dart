// MCP 服务器配置块（change `add-mcp-client` 任务 2.2）。
//
// **这个文件只放配置键**：`config.json` 里的 `mcp` 块（`servers` 与三个超时）。
// JSON-RPC / 协议字段（`jsonrpc` / `method` / `params` / `_meta` …）一律住在
// `lib/services/mcp/` —— 否则用户文档守卫会把协议字段也当成配置键，要求写进
// `Docs/user-guide/configuration.md` 的键表。
//
// 解析口径（design D2）：
//   - 传输由字段推断：有 `url` ⇒ Streamable HTTP；有 `command` ⇒ stdio；两者都有或
//     都没有 ⇒ 该项非法（点名服务器与原因），**其它服务器照常解析**；
//   - 非法项不静默丢弃：进 [McpConfig.invalid]（名字 → 「键 + 原因」），由调用方写日志
//     并让 `mcp.status` 显示为 failed；
//   - 超时是配置键：缺席 ⇒ 缺省；写成非整数或越界 ⇒ 回落缺省 + 一行日志（与
//     `core.port` / `tool.parallel_max` 的回落口径一致）。
import '../services/logging.dart';
import 'agent_type_config.dart';

/// 传输种类。`wireName` 是 `mcp.status` 与日志里出现的名字。
enum McpTransportKind {
  stdio,
  streamableHttp;

  String get wireName => switch (this) {
        McpTransportKind.stdio => 'stdio',
        McpTransportKind.streamableHttp => 'streamable-http',
      };
}

/// `connect_timeout_ms` 的缺省值。
///
/// 出处：参照实现 `@deepseek-ai/dsh-mcp-client` 把启动 / 发现请求交给 SDK 的
/// 「60-second request default」，其 `toolCallTimeoutMs` 缺省同样是 60000。
const int kMcpDefaultConnectTimeoutMs = 60000;
const int kMcpMinConnectTimeoutMs = 1000;
const int kMcpMaxConnectTimeoutMs = 600000;

/// `tool_call_timeout_ms` 的缺省值与上限。
///
/// **直接复用产品既有常量**（`AgentTypeConfig.kDefaultCommandTimeoutMs` = 120000、
/// `kDefaultCommandMaxTimeoutMs` = 600000，即 `run_command` 的两个既有取值），
/// 不是另编一个数。
const int kMcpDefaultToolCallTimeoutMs =
    AgentTypeConfig.kDefaultCommandTimeoutMs;
const int kMcpMinToolCallTimeoutMs = 1000;
const int kMcpMaxToolCallTimeoutMs =
    AgentTypeConfig.kDefaultCommandMaxTimeoutMs;

/// `shutdown_timeout_ms` 的缺省值。规范只说「等待合理时间」不给数字
/// （`Docs/MCPDoc.md` §3.1），因此按配置项处理并在用户文档给默认值与范围。
const int kMcpDefaultShutdownTimeoutMs = 5000;
const int kMcpMinShutdownTimeoutMs = 100;
const int kMcpMaxShutdownTimeoutMs = 60000;

/// 服务器名的合法形状：`[A-Za-z0-9_-]{1,32}`。
///
/// 32 是算术推论：公开名硬限 128（`Docs/AnthropicAPIDoc.md` 的
/// `^[a-zA-Z0-9_-]{1,128}$`），`mcp__`(5) + server(32) + `__`(2) + raw(64) +
/// `__h`(3) + hash(12) = 118 ≤ 128。
final RegExp kMcpServerNamePattern = RegExp(r'^[A-Za-z0-9_-]{1,32}$');

/// 一条合法的 MCP 服务器配置。
class McpServerConfig {
  const McpServerConfig({
    required this.name,
    required this.transport,
    this.command,
    this.args = const <String>[],
    this.env = const <String, String>{},
    this.cwd,
    this.url,
    this.headers = const <String, String>{},
    this.enabled = true,
  });

  /// 配置里的键名（也是日志 / 状态 / 公开名里的服务器标识）。
  final String name;

  final McpTransportKind transport;

  /// stdio 的可执行文件（含参数前的命令本身）。
  final String? command;
  final List<String> args;
  final Map<String, String> env;
  final String? cwd;

  /// Streamable HTTP 的单端点地址。
  final String? url;
  final Map<String, String> headers;

  final bool enabled;

  /// 逐字段比较（`applyConfig` 的差量依据：全同 ⇒ 保留现有连接）。
  bool sameAs(McpServerConfig other) {
    if (name != other.name) return false;
    if (transport != other.transport) return false;
    if (command != other.command) return false;
    if (!_sameStrings(args, other.args)) return false;
    if (!_sameStringMap(env, other.env)) return false;
    if (cwd != other.cwd) return false;
    if (url != other.url) return false;
    if (!_sameStringMap(headers, other.headers)) return false;
    if (enabled != other.enabled) return false;
    return true;
  }

  Map<String, dynamic> toJson() {
    final map = <String, dynamic>{};
    switch (transport) {
      case McpTransportKind.stdio:
        map['command'] = command;
        if (args.isNotEmpty) map['args'] = List<String>.from(args);
        if (env.isNotEmpty) map['env'] = Map<String, String>.from(env);
        if (cwd != null) map['cwd'] = cwd;
      case McpTransportKind.streamableHttp:
        map['url'] = url;
        if (headers.isNotEmpty) {
          map['headers'] = Map<String, String>.from(headers);
        }
    }
    // 总是写回：缺省 true 是合法值，写出来让配置文件自解释。
    map['enabled'] = enabled;
    return map;
  }

  @override
  String toString() => 'McpServerConfig($name, ${transport.wireName}, '
      'enabled=$enabled)';
}

/// `config.json` 的顶层可选 `mcp` 块。
class McpConfig {
  const McpConfig({
    this.servers = const <String, McpServerConfig>{},
    this.invalid = const <String, String>{},
    this.invalidRaw = const <String, Object?>{},
    this.connectTimeoutMs = kMcpDefaultConnectTimeoutMs,
    this.toolCallTimeoutMs = kMcpDefaultToolCallTimeoutMs,
    this.shutdownTimeoutMs = kMcpDefaultShutdownTimeoutMs,
  });

  /// 解析成功的服务器（键 = 配置里的名字）。
  final Map<String, McpServerConfig> servers;

  /// 解析失败的服务器：名字 → 「键 + 原因」。它们不连接，但**不静默丢弃**：
  /// 调用方逐条写日志，`mcp.status` 把它们显示成 `failed`。
  final Map<String, String> invalid;

  /// 非法项的原始 JSON（原样写回，避免「保存一次配置就悄悄删掉用户的坏项」）。
  final Map<String, Object?> invalidRaw;

  final int connectTimeoutMs;
  final int toolCallTimeoutMs;
  final int shutdownTimeoutMs;

  /// 没有可连接的服务器、也没有非法项 ⇒ 等价于「没有 MCP」。
  bool get isEmpty => servers.isEmpty && invalid.isEmpty;

  /// 全部配置的服务器名（含非法项），排序后返回（状态列表稳定）。
  List<String> get allServerNames {
    final names = <String>{...servers.keys, ...invalid.keys}.toList()..sort();
    return names;
  }

  /// 解析 `mcp` 块。`null` / 非对象 / 空对象都得到 [isEmpty] 为真的结果
  /// （不是错误：缺省就是「没有 MCP」）。
  static McpConfig fromJson(Object? raw) {
    if (raw == null) return const McpConfig();
    if (raw is! Map) {
      _logOnce('mcp:block',
          '[AliasAgent] mcp=$raw is not an object — treating it as "no MCP"');
      return const McpConfig();
    }

    final servers = <String, McpServerConfig>{};
    final invalid = <String, String>{};
    final invalidRaw = <String, Object?>{};

    final rawServers = raw['servers'];
    if (rawServers != null && rawServers is! Map) {
      _logOnce('mcp.servers',
          '[AliasAgent] mcp.servers is not an object ($rawServers) — read as empty');
    } else if (rawServers is Map) {
      for (final entry in rawServers.entries) {
        final name = '${entry.key}';
        final problem = _readServer(name, entry.value, servers);
        if (problem != null) {
          invalid[name] = problem;
          invalidRaw[name] = entry.value;
          _logOnce('mcp.server:$name',
              '[MCP] 配置项 "$name" 被拒绝：$problem');
        }
      }
    }

    return McpConfig(
      servers: servers,
      invalid: invalid,
      invalidRaw: invalidRaw,
      connectTimeoutMs: _parseTimeout(raw['connect_timeout_ms'],
          'connect_timeout_ms', kMcpDefaultConnectTimeoutMs,
          kMcpMinConnectTimeoutMs, kMcpMaxConnectTimeoutMs),
      toolCallTimeoutMs: _parseTimeout(raw['tool_call_timeout_ms'],
          'tool_call_timeout_ms', kMcpDefaultToolCallTimeoutMs,
          kMcpMinToolCallTimeoutMs, kMcpMaxToolCallTimeoutMs),
      shutdownTimeoutMs: _parseTimeout(raw['shutdown_timeout_ms'],
          'shutdown_timeout_ms', kMcpDefaultShutdownTimeoutMs,
          kMcpMinShutdownTimeoutMs, kMcpMaxShutdownTimeoutMs),
    );
  }

  Map<String, dynamic> toJson() {
    final out = <String, dynamic>{};
    final rawServers = <String, dynamic>{};
    for (final entry in servers.entries) {
      rawServers[entry.key] = entry.value.toJson();
    }
    // 非法项原样写回：用户写错的那一项不该因为「保存一次 provider」消失。
    for (final entry in invalidRaw.entries) {
      rawServers[entry.key] = entry.value;
    }
    if (rawServers.isNotEmpty) out['servers'] = rawServers;
    out['connect_timeout_ms'] = connectTimeoutMs;
    out['tool_call_timeout_ms'] = toolCallTimeoutMs;
    out['shutdown_timeout_ms'] = shutdownTimeoutMs;
    return out;
  }

  // ---------------------------------------------------------------------------
  // 解析与校验
  // ---------------------------------------------------------------------------

  /// 解析单项。成功时写进 [out] 并返回 `null`；失败时返回「服务器名 + 键 + 原因」。
  static String? _readServer(
      String name, Object? raw, Map<String, McpServerConfig> out) {
    if (!kMcpServerNamePattern.hasMatch(name)) {
      return '服务器名 "$name" 不合法：只允许 A-Za-z0-9_- 的 1..32 个字符';
    }
    if (raw is! Map) {
      return '服务器名 "$name"：值必须是对象（实际 ${raw.runtimeType}）';
    }
    final command = raw['command'];
    final url = raw['url'];
    if (command != null && url != null) {
      return '服务器名 "$name"：键 "command" 与 "url" 同时给出 —— '
          'stdio 用 command、Streamable HTTP 用 url，二者只能选一个';
    }
    if (command == null && url == null) {
      return '服务器名 "$name"：必须给出 "command"（stdio）或 "url" '
          '（Streamable HTTP）之一，两者都缺';
    }

    final enabled = raw['enabled'];
    if (enabled != null && enabled is! bool) {
      return '服务器名 "$name"：键 "enabled" 必须是布尔（实际 ${enabled.runtimeType}）';
    }

    if (command != null) {
      if (command is! String || command.trim().isEmpty) {
        return '服务器名 "$name"：键 "command" 必须是非空字符串（实际 $command）';
      }
      final argsError = _readStringList(name, raw['args'], 'args');
      if (argsError != null) return argsError;
      final envError = _readStringMap(name, raw['env'], 'env');
      if (envError != null) return envError;
      final cwd = raw['cwd'];
      if (cwd != null && cwd is! String) {
        return '服务器名 "$name"：键 "cwd" 必须是字符串（实际 ${cwd.runtimeType}）';
      }
      final args = <String>[
        for (final item in (raw['args'] as List? ?? const <Object?>[])) item as String,
      ];
      out[name] = McpServerConfig(
        name: name,
        transport: McpTransportKind.stdio,
        command: command,
        args: List<String>.unmodifiable(args),
        env: Map<String, String>.unmodifiable(
            (raw['env'] as Map? ?? const <String, String>{}).cast<String, String>()),
        cwd: cwd as String?,
        enabled: (enabled as bool?) ?? true,
      );
      return null;
    }

    if (url is! String || url.trim().isEmpty) {
      return '服务器名 "$name"：键 "url" 必须是非空字符串（实际 $url）';
    }
    final headersError = _readStringMap(name, raw['headers'], 'headers');
    if (headersError != null) return headersError;
    out[name] = McpServerConfig(
      name: name,
      transport: McpTransportKind.streamableHttp,
      url: url,
      headers: Map<String, String>.unmodifiable(
          (raw['headers'] as Map? ?? const <String, String>{})
              .cast<String, String>()),
      enabled: (enabled as bool?) ?? true,
    );
    return null;
  }

  static String? _readStringList(String name, Object? raw, String key) {
    if (raw == null) return null;
    if (raw is! List) {
      return '服务器名 "$name"：键 "$key" 必须是字符串数组（实际 ${raw.runtimeType}）';
    }
    for (final item in raw) {
      if (item is! String) {
        return '服务器名 "$name"：键 "$key" 必须是字符串数组（第 ${raw.indexOf(item) + 1} '
            '项是 ${item.runtimeType}）';
      }
    }
    return null;
  }

  static String? _readStringMap(String name, Object? raw, String key) {
    if (raw == null) return null;
    if (raw is! Map) {
      return '服务器名 "$name"：键 "$key" 必须是字符串映射（实际 ${raw.runtimeType}）';
    }
    for (final entry in raw.entries) {
      if (entry.value is! String) {
        return '服务器名 "$name"：键 "$key" 必须是字符串映射'
            '（"${entry.key}" 的值是 ${entry.value.runtimeType}）';
      }
    }
    return null;
  }

  static int _parseTimeout(Object? raw, String key, int fallback, int min, int max) {
    if (raw == null) return fallback;
    if (raw is int && raw >= min && raw <= max) return raw;
    _logOnce('mcp.timeout:$key',
        '[AliasAgent] $key=$raw is absent or not an integer in $min..$max — '
        'using the default $fallback');
    return fallback;
  }

  /// 只报一次（同一进程里重复读配置不刷屏）。
  static final Set<String> _reported = <String>{};

  static void _logOnce(String key, String line) {
    if (!_reported.add(key)) return;
    debugPrint(line);
  }

  /// 仅测试用：清掉「已报过一次」的标记。
  static void resetLogReportsForTests() => _reported.clear();
}

// -----------------------------------------------------------------------------
// 比较小工具（不能用 `package:flutter/foundation.dart`：无头核心是纯 Dart 进程）
// -----------------------------------------------------------------------------

bool _sameStrings(List<String> a, List<String> b) {
  if (a.length != b.length) return false;
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) return false;
  }
  return true;
}

bool _sameStringMap(Map<String, String> a, Map<String, String> b) {
  if (a.length != b.length) return false;
  for (final entry in a.entries) {
    if (b[entry.key] != entry.value) return false;
  }
  return true;
}
