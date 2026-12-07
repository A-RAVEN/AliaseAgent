// 向外部成员进程注入我们自己的 MCP server 配置（change `add-external-harness-agent`
// 任务 6.4 / design D5）。
//
// 日常和开发环境由本机 Codex 管理登录，成员的 MCP 端点仅作为进程参数传入，
// SQLite 索引保存在成员自己的目录。自动化测试默认使用隔离的 CODEX_HOME。
// 日志与错误文本只写 server 名与目录，不写 URL/令牌。
import 'dart:io';

import 'package:path/path.dart' as p;

import '../config_service.dart';
import '../logging.dart';
import '../runtime_paths.dart';

/// 外部成员的 `CODEX_HOME` 稳定目录（默认在应用数据目录的 `external/<memberId>`）。
String externalCodexHomeDirFor(String memberId, {String? baseDir}) {
  final root = baseDir ?? p.join(ConfigService.configDir, 'external');
  return p.join(root, memberId);
}

class ExternalMcpInjection {
  ExternalMcpInjection({
    required this.serverUrl,
    required this.codexHomeDir,
    bool? useConfigArgs,
    this.onDispose,
    this.imageToolTimeout,
    String? sourceCodexHomeDir,
    String? Function()? systemProxyProvider,
    Map<String, String> Function()? envProvider,
  })  : useConfigArgs = useConfigArgs ??
            (RuntimePaths.current.profile != RuntimeProfile.test),
        sourceCodexHomeDir =
            sourceCodexHomeDir ?? _defaultSourceCodexHome(),
        systemProxyProvider = systemProxyProvider ?? _readWindowsSystemProxy,
        envProvider = envProvider ?? (() => Platform.environment);

  /// `mcp_servers.<id>` 里的 id（模型看到的服务器名）。
  static const String serverName = 'aliasagent';

  static const String configFileName = 'config.toml';

  /// 该成员的 MCP 端点（含令牌；**只进配置文件/参数，不进日志**）。
  final String serverUrl;
  final Duration? imageToolTimeout;

  int? get _toolTimeoutSeconds => imageToolTimeout == null
      ? null
      : (imageToolTimeout!.inMilliseconds / 1000).ceil();

  /// 该成员的稳定 `CODEX_HOME`。
  final String codexHomeDir;

  /// 登录态来源（用户真实 Codex home）：进程环境 `CODEX_HOME` 缺省 `~/.codex`。
  /// 测试注入替身目录；生产走缺省解析。
  final String sourceCodexHomeDir;

  static String _defaultSourceCodexHome() => RuntimePaths.current.codexHome;

  /// 系统代理来源（15.1）：返回注册表 `ProxyServer` 原串（`127.0.0.1:7890` 或
  /// IE 旧式 `http=..;https=..`）；代理关闭 / 非 Windows / 读取失败 ⇒ null。
  /// 测试注入假值；生产每次启动进程现读注册表（不缓存——换了代理端口，下一个
  /// 新进程就拿到新值；已在跑的进程 env 启动时定死，改不了）。
  final String? Function() systemProxyProvider;

  /// 父进程环境（判「用户是否已自设代理 env」用）；测试注入假 map。
  final Map<String, String> Function() envProvider;

  static String? _readWindowsSystemProxy() {
    if (!Platform.isWindows) return null;
    const key =
        r'HKCU\Software\Microsoft\Windows\CurrentVersion\Internet Settings';
    try {
      final enabled = Process.runSync('reg', ['query', key, '/v', 'ProxyEnable']);
      if (enabled.exitCode != 0 ||
          !RegExp(r'ProxyEnable\s+REG_DWORD\s+0x0*1\b')
              .hasMatch('${enabled.stdout}')) {
        return null; // 代理关着 / 读不到：不注入。
      }
      final server = Process.runSync('reg', ['query', key, '/v', 'ProxyServer']);
      if (server.exitCode != 0) return null;
      final match =
          RegExp(r'ProxyServer\s+REG_SZ\s+(\S+)').firstMatch('${server.stdout}');
      final value = match?.group(1)?.trim();
      return (value == null || value.isEmpty) ? null : value;
    } catch (_) {
      return null; // 读失败当没有代理，不阻断启动。
    }
  }

  /// `ProxyServer` 原串 → `http://host:port`；IE 旧式分协议串取 `https`（缺了
  /// 回退 `http`）。解析不出 ⇒ null（不注入，不瞎猜）。
  static String? _normalizeProxy(String raw) {
    final value = raw.trim();
    if (value.isEmpty) return null;
    if (value.contains('=')) {
      final entries = <String, String>{};
      for (final segment in value.split(';')) {
        final eq = segment.indexOf('=');
        if (eq > 0) {
          entries[segment.substring(0, eq).trim().toLowerCase()] =
              segment.substring(eq + 1).trim();
        }
      }
      final picked = entries['https'] ?? entries['http'];
      return (picked == null || picked.isEmpty) ? null : 'http://$picked';
    }
    return 'http://$value';
  }

  /// true = 方案 B（共用用户 CODEX_HOME，`-c` 注入）；false = 方案 A。
  final bool useConfigArgs;

  /// 实例销毁时的清理（工厂用来撤销该实例的 MCP 令牌）。
  final Future<void> Function()? onDispose;

  /// 释放注入资源（撤销令牌）。只清内存，不删用户目录 / 登录态。
  Future<void> dispose() async {
    await onDispose?.call();
  }

  /// 选择当前环境的 Codex 目录，保证本机 MCP 地址绕过代理。
  ///
  /// 真实 Codex 的 MCP HTTP 客户端会按系统/环境代理配置走（本机实测：未设 NO_PROXY 时
  /// 连 127.0.0.1 也会被代理打回 `HTTP 502`，初始化失败、工具不可见）。MCP 只在本机
  /// loopback，必须把 127.0.0.1 / localhost / ::1 加进 NO_PROXY；沿用户已有值合并，
  /// 不覆盖其它 host。
  Map<String, String> get environment {
    final base = <String, String>{};
    if (!useConfigArgs) {
      base['CODEX_HOME'] = codexHomeDir;
    } else {
      final runtime = RuntimePaths.current;
      base['CODEX_HOME'] = runtime.codexAccountHome;
      if (runtime.profile != RuntimeProfile.test) {
        base['CODEX_SQLITE_HOME'] = codexHomeDir;
      }
    }
    final parentEnv = envProvider();
    // 15.1：Codex 0.173 起默认的 Responses WebSocket 传输**不读 Windows 系统
    // 代理**、只认 HTTP(S)_PROXY 环境变量——不注入则每个新进程首轮白等 ~110 秒
    // WS 重试再回退 HTTPS（2026-12-05 真实用户「你好」两分钟才回）。系统代理
    // 启用中且用户没自设代理 env 时注入；只写这一个子进程，不碰全局。
    final systemProxy = systemProxyProvider();
    if (systemProxy != null) {
      final userHasProxy = parentEnv.keys.any((key) {
        final lower = key.toLowerCase();
        return lower == 'http_proxy' || lower == 'https_proxy';
      });
      final normalized = _normalizeProxy(systemProxy);
      if (!userHasProxy && normalized != null) {
        base['HTTP_PROXY'] = normalized;
        base['HTTPS_PROXY'] = normalized;
        base['http_proxy'] = normalized;
        base['https_proxy'] = normalized;
        // 只点名「注入了代理」这个事实与来源，不打印地址以外的任何环境内容。
        debugPrint('[AliasAgent] 已为外部进程注入系统代理（'
            '来源=Windows 系统设置；MCP loopback 走 NO_PROXY 绕过）');
      }
    }
    final existing = parentEnv['NO_PROXY'] ?? parentEnv['no_proxy'] ?? '';
    final entries = existing
        .split(',')
        .map((value) => value.trim())
        .where((value) => value.isNotEmpty)
        .toList();
    for (final loopback in const ['127.0.0.1', 'localhost', '::1']) {
      if (!entries.contains(loopback)) entries.add(loopback);
    }
    final merged = entries.join(',');
    base['NO_PROXY'] = merged;
    base['no_proxy'] = merged;
    return base;
  }

  /// 追加在 `app-server` 之后的参数：方案 B 是 `-c mcp_servers.aliasagent.url=...`。
  List<String> get extraArguments => useConfigArgs
      ? [
          '-c', 'mcp_servers.$serverName.url="$serverUrl"',
          if (_toolTimeoutSeconds != null) ...[
            '-c', 'mcp_servers.$serverName.tool_timeout_sec=$_toolTimeoutSeconds',
          ],
        ]
      : const <String>[];

  /// 方案 A：写 `CODEX_HOME/config.toml`（幂等；目录不存在则创建）。
  /// 方案 B：只准备索引目录，MCP 配置通过进程参数传入。
  Future<void> prepare() async {
    if (useConfigArgs) {
      if (RuntimePaths.current.profile != RuntimeProfile.test) {
        await Directory(codexHomeDir).create(recursive: true);
      }
      return;
    }
    final dir = Directory(codexHomeDir);
    if (!dir.existsSync()) dir.createSync(recursive: true);
    final file = File(p.join(dir.path, configFileName));
    file.writeAsStringSync(
      '[mcp_servers.$serverName]\n'
      'url = ${_tomlString(serverUrl)}\n'
      '${_toolTimeoutSeconds == null ? "" : "tool_timeout_sec = $_toolTimeoutSeconds\n"}',
      flush: true,
    );
    // 只点名 server 与目录：URL 里有令牌，绝不打印。
    debugPrint('[AliasAgent] 已为外部成员写 MCP 配置'
        '（server=$serverName，CODEX_HOME=$codexHomeDir）');
    _syncAuthState();
  }

  /// 独立 `CODEX_HOME` 不共享用户登录态：不同步 `auth.json`，成员进程对
  /// api.openai.com 一律 401（13.4，2026-12-05 真实 GUI 验收抓到——单聊不注入
  /// MCP、走用户真实 home 所以能过；live 测试是测试代码自己复制的，产品缺口
  /// 被掩盖）。同步规则：源存在且（目标缺失或源较新）才覆盖 —— 成员进程自己
  /// 刷新过的较新副本不被旧源回滚；源缺失打一行可归因日志、不阻断（用户可能
  /// 用环境变量等其它方式认证）。内容绝不进日志。
  void _syncAuthState() {
    final source = File(p.join(sourceCodexHomeDir, 'auth.json'));
    final dest = File(p.join(codexHomeDir, 'auth.json'));
    if (!source.existsSync()) {
      debugPrint('[AliasAgent] 未找到 Codex 登录态（source=${RuntimePaths.current.profile.name} 不存在）：'
          '外部成员进程可能未认证（若用环境变量认证可忽略）');
      return;
    }
    if (dest.existsSync() &&
        !source.lastModifiedSync().isAfter(dest.lastModifiedSync())) {
      return; // 目标不旧于源：保留（可能是成员进程自己刷新过的）。
    }
    source.copySync(dest.path);
    debugPrint('[AliasAgent] 已同步 Codex 登录态 auth.json 到成员 CODEX_HOME'
        '(source=${RuntimePaths.current.profile.name})');
  }

  /// TOML 基本字符串：与 JSON 字符串转义兼容（URL 里不会出现需特殊处理的字符）。
  static String _tomlString(String value) {
    final escaped = value
        .replaceAll('\\', r'\\')
        .replaceAll('"', r'\"')
        .replaceAll('\n', r'\n');
    return '"$escaped"';
  }
}
