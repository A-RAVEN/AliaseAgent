// 向外部成员进程注入我们自己的 MCP server 配置（change `add-external-harness-agent`
// 任务 6.4 / design D5）。
//
// 方案 A（默认）：每个外部成员一个**稳定命名**的 `CODEX_HOME`（应用数据目录下按成员 id，
// 重启复用同一目录 —— 不能用随机临时目录，否则 `thread/resume` 找不到 rollout），
// 启动前写入该目录的 `config.toml`：
//     [mcp_servers.aliasagent]
//     url = "http://127.0.0.1:<corePort>/mcp/<token>"
// 方案 B（备选，auth 复用不可行时）：共用用户 `CODEX_HOME`，用
// `-c mcp_servers.aliasagent.url=...` 注入（本机 help 已核实 app-server 接受 dotted path）。
//
// 单聊 / 非成员不注入（没有群反应语义）。令牌只出现在该成员进程的配置文件/参数里：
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
    this.useConfigArgs = false,
    this.onDispose,
    String? sourceCodexHomeDir,
  }) : sourceCodexHomeDir =
            sourceCodexHomeDir ?? _defaultSourceCodexHome();

  /// `mcp_servers.<id>` 里的 id（模型看到的服务器名）。
  static const String serverName = 'aliasagent';

  static const String configFileName = 'config.toml';

  /// 该成员的 MCP 端点（含令牌；**只进配置文件/参数，不进日志**）。
  final String serverUrl;

  /// 该成员的稳定 `CODEX_HOME`。
  final String codexHomeDir;

  /// 登录态来源（用户真实 Codex home）：进程环境 `CODEX_HOME` 缺省 `~/.codex`。
  /// 测试注入替身目录；生产走缺省解析。
  final String sourceCodexHomeDir;

  static String _defaultSourceCodexHome() => RuntimePaths.current.codexHome;

  /// true = 方案 B（共用用户 CODEX_HOME，`-c` 注入）；false = 方案 A。
  final bool useConfigArgs;

  /// 实例销毁时的清理（工厂用来撤销该实例的 MCP 令牌）。
  final Future<void> Function()? onDispose;

  /// 释放注入资源（撤销令牌）。只清内存，不删用户目录 / 登录态。
  Future<void> dispose() async {
    await onDispose?.call();
  }

  /// 子进程环境：方案 A 带独立 `CODEX_HOME`；方案 B 不设（沿用用户目录）。
  /// 子进程环境：独立 CODEX_HOME（方案 A）+ **环回地址绕过代理**。
  ///
  /// 真实 Codex 的 MCP HTTP 客户端会按系统/环境代理配置走（本机实测：未设 NO_PROXY 时
  /// 连 127.0.0.1 也会被代理打回 `HTTP 502`，初始化失败、工具不可见）。MCP 只在本机
  /// loopback，必须把 127.0.0.1 / localhost / ::1 加进 NO_PROXY；沿用户已有值合并，
  /// 不覆盖其它 host。
  Map<String, String> get environment {
    final base = <String, String>{};
    if (!useConfigArgs) {
      base['CODEX_HOME'] = codexHomeDir;
    } else if (RuntimePaths.current.profile != RuntimeProfile.daily) {
      base['CODEX_HOME'] = RuntimePaths.current.codexHome;
    }
    final existing = Platform.environment['NO_PROXY'] ??
        Platform.environment['no_proxy'] ??
        '';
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
      ? ['-c', 'mcp_servers.$serverName.url="$serverUrl"']
      : const <String>[];

  /// 方案 A：写 `CODEX_HOME/config.toml`（幂等；目录不存在则创建）。
  /// 方案 B：什么都不写（配置走参数）。
  Future<void> prepare() async {
    if (useConfigArgs) return;
    final dir = Directory(codexHomeDir);
    if (!dir.existsSync()) dir.createSync(recursive: true);
    final file = File(p.join(dir.path, configFileName));
    file.writeAsStringSync(
      '[mcp_servers.$serverName]\n'
      'url = ${_tomlString(serverUrl)}\n',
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
