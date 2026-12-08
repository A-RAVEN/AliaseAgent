import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'package:path/path.dart' as p;
import 'package:yaml/yaml.dart';

class MobileTunnelOptions {
  MobileTunnelOptions({
    this.region = '',
    this.fixedHost = '',
    this.executable = '',
  });
  final String region, fixedHost, executable;
  factory MobileTunnelOptions.parse(Map values) {
    String field(String key) => (values[key] as String? ?? '').trim();
    final raw = field('fixedHost').toLowerCase();
    final host = raw
        .replaceFirst(RegExp(r'^https://'), '')
        .replaceFirst(RegExp(r'/$'), '');
    final region = field('region');
    if (values['mode'] == 'fixed' && host.isEmpty) {
      throw const FormatException('固定模式需要完整的预留域名');
    }
    if (host.isNotEmpty && (!validCpolarHost(host) || region.isEmpty)) {
      throw const FormatException('固定模式需要完整的 cpolar 预留域名和地区');
    }
    if (region.isNotEmpty && !RegExp(r'^[a-z0-9_]{1,30}$').hasMatch(region)) {
      throw const FormatException('cpolar 地区格式无效');
    }
    return MobileTunnelOptions(
      region: region,
      fixedHost: host,
      executable: field('executable'),
    );
  }
  Map<String, String> toJson() => {
    'region': region,
    'fixedHost': fixedHost,
    'executable': executable,
  };
}

bool validCpolarHost(String host) => RegExp(
  r'^(?:[a-z0-9][a-z0-9-]*\.)+cpolar\.(?:top|cn|io|net|com)$',
).hasMatch(host);

/// One named tunnel per process. Never use cpolar's start-all or service controls.
class MobileTunnel {
  MobileTunnel({Map<String, String>? environment, this.launch})
    : environment = environment ?? Platform.environment;
  final Map<String, String> environment;
  final Future<Process> Function(String, List<String>, String)? launch;
  Process? _child;
  File? _config;
  Future<void> start(
    Directory root,
    int port,
    MobileTunnelOptions options,
    void Function(Uri) onAddress,
    void Function(String) onFailure,
  ) async {
    final env = environment;
    final candidates = [
      if (options.executable.isNotEmpty) options.executable,
      if (options.executable.isEmpty) ...[
        for (final dir in [
          env['LOCALAPPDATA'],
          env['ProgramFiles'],
          env['ProgramFiles(x86)'],
        ].whereType<String>()) ...[
          p.join(dir, 'Programs', 'cpolar', 'cpolar.exe'),
          p.join(dir, 'cpolar', 'cpolar.exe'),
        ],
        for (final dir
            in (env['PATH'] ?? '')
                .split(Platform.isWindows ? ';' : ':')
                .where((d) => d.isNotEmpty))
          p.join(dir, Platform.isWindows ? 'cpolar.exe' : 'cpolar'),
      ],
    ];
    final exe = candidates
        .where((s) => p.isAbsolute(s) && File(s).existsSync())
        .firstOrNull;
    if (exe == null) throw StateError('找不到 cpolar，请安装客户端或指定可执行文件');
    final home = env['USERPROFILE'] ?? env['HOME'];
    final account = File(p.join(home ?? '', '.cpolar', 'cpolar.yml'));
    final yaml = account.existsSync()
        ? loadYaml(account.readAsStringSync())
        : null;
    final token = yaml is Map ? yaml['authtoken'] : null;
    if (token is! String || token.trim().isEmpty) {
      throw StateError('请先在 cpolar 客户端完成账号授权');
    }
    root.createSync(recursive: true);
    final config = File(p.join(root.path, 'cpolar.private.yml'));
    _config = config;
    config.writeAsStringSync(
      [
        'authtoken: ${jsonEncode(token)}',
        'console_ui: false',
        'web_addr: 127.0.0.1:0',
        'tunnels:',
        '  aliasagent:',
        '    proto: http',
        '    addr: 127.0.0.1:$port',
        '    bind_tls: true',
        '    inspect: false',
        '    redirect_https: true',
        if (options.region.isNotEmpty) '    region: ${options.region}',
        if (options.fixedHost.isNotEmpty)
          '    subdomain: ${options.fixedHost.split(".").first}',
      ].join('\n'),
      flush: true,
    );
    final args = [
      'start',
      '-config=${config.path}',
      '-log=stdout',
      '-log-level=INFO',
      'aliasagent',
    ];
    final child = launch == null
        ? await Process.start(exe, args, workingDirectory: root.path)
        : await launch!(exe, args, root.path);
    _child = child;
    void consume(String line) {
      if (!identical(child, _child)) return;
      final match = RegExp(
        r'Tunnel established at (https://[A-Za-z0-9.-]+)',
      ).firstMatch(line);
      if (match != null) {
        final origin = Uri.parse(match.group(1)!);
        if (!validCpolarHost(origin.host) ||
            (options.fixedHost.isNotEmpty &&
                origin.host != options.fixedHost)) {
          onFailure('实际域名与预留域名不符，请核对地区、名称和配额');
        } else {
          onAddress(origin);
        }
      } else if (line.contains('level=error') || line.contains('level=fatal')) {
        final reason = line.toLowerCase();
        if (RegExp(
          r'authtoken|authentication|unauthorized|认证|授权',
        ).hasMatch(reason)) {
          onFailure('cpolar 账号授权失败，请在本机客户端检查 Authtoken');
        } else if (RegExp(r'quota|limit|too many|配额|上限').hasMatch(reason)) {
          onFailure('cpolar 在线进程或隧道已达配额，请检查控制台中的在线列表');
        } else if (RegExp(
          r'reserved|subdomain|region|域名|地区',
        ).hasMatch(reason)) {
          onFailure('cpolar 未接受此域名，请核对预留名称和地区');
        } else {
          onFailure('cpolar 暂时连不上服务，正在重试');
        }
      }
    }

    for (final stream in [child.stdout, child.stderr]) {
      stream
          .transform(const Utf8Decoder(allowMalformed: true))
          .transform(const LineSplitter())
          .listen(consume);
    }
    unawaited(
      child.exitCode.then((_) {
        if (identical(child, _child)) onFailure('cpolar 已退出，请检查客户端授权和隧道配额');
      }),
    );
  }

  Future<void> stop() async {
    final child = _child;
    _child = null;
    if (child != null) {
      child.kill();
      await child.exitCode;
    }
    final file = _config;
    _config = null;
    if (file != null && file.existsSync()) file.deleteSync();
  }
}
