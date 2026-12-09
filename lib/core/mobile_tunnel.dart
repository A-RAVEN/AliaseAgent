import 'dart:async';
import 'dart:convert';
import 'dart:ffi' as ffi;
import 'dart:io';
import 'package:crypto/crypto.dart';
import 'package:ffi/ffi.dart';
import 'package:path/path.dart' as p;
import 'package:yaml/yaml.dart';

class MobileTunnelOptions {
  MobileTunnelOptions({
    this.region = '',
    this.fixedHost = '',
    this.reservedSubdomain = '',
    this.executable = '',
    this.verifiedDigest,
  });
  final String region, fixedHost, reservedSubdomain, executable;
  final String? verifiedDigest;
  MobileTunnelOptions withVerifiedDigest(String? digest) => MobileTunnelOptions(
    region: region,
    fixedHost: fixedHost,
    reservedSubdomain: reservedSubdomain,
    executable: executable,
    verifiedDigest: digest,
  );
  String get subdomain =>
      fixedHost.isEmpty ? reservedSubdomain : fixedHost.split('.').first;
  factory MobileTunnelOptions.parse(Map values) {
    String field(String key) => (values[key] as String? ?? '').trim();
    final raw = field(
      values.containsKey('reservedSubdomain')
          ? 'reservedSubdomain'
          : 'fixedHost',
    ).toLowerCase();
    final host = raw
        .replaceFirst(RegExp(r'^https://'), '')
        .replaceFirst(RegExp(r'/$'), '');
    final shortName =
        values.containsKey('reservedSubdomain') &&
        RegExp(r'^[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?$').hasMatch(raw);
    final region = raw.isEmpty ? '' : field('region');
    if (values['mode'] == 'fixed' && host.isEmpty) {
      throw const FormatException('固定模式需要完整的预留域名');
    }
    if (raw.isNotEmpty &&
        ((!shortName && !validCpolarHost(host)) || region.isEmpty)) {
      throw const FormatException('请填写有效的 cpolar 预留名称及其对应地区');
    }
    if (region.isNotEmpty && !RegExp(r'^[a-z0-9_]{1,30}$').hasMatch(region)) {
      throw const FormatException('cpolar 地区格式无效');
    }
    return MobileTunnelOptions(
      region: region,
      fixedHost: shortName ? '' : host,
      reservedSubdomain: shortName ? raw : '',
      executable: field('executable'),
    );
  }
  Map<String, String> toJson() => {
    'region': region,
    'fixedHost': fixedHost,
    if (reservedSubdomain.isNotEmpty) 'reservedSubdomain': reservedSubdomain,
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
  Directory? _verifiedClient;

  String? findExecutable(String executable, {bool localOnly = false}) {
    final env = environment;
    final candidates = [
      if (executable.isNotEmpty) executable,
      if (executable.isEmpty) ...[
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
    return candidates
        .where(
          (path) =>
              p.isAbsolute(path) &&
              (!localOnly || _localPath(path)) &&
              File(path).existsSync(),
        )
        .firstOrNull;
  }

  Future<String> clientDigest(String executable) async =>
      sha256.convert(await _readLocalClient(executable)).toString();

  static bool _localPath(String path) {
    if (!Platform.isWindows)
      return p.isAbsolute(path) && !path.startsWith('//');
    if (!RegExp(r'^[A-Za-z]:[\\/]').hasMatch(path) ||
        path.substring(2).contains(':'))
      return false;
    final query = ffi.DynamicLibrary.open('kernel32.dll')
        .lookupFunction<
          ffi.Uint32 Function(ffi.Pointer<Utf16>),
          int Function(ffi.Pointer<Utf16>)
        >('GetDriveTypeW');
    final drive = '${path.substring(0, 2)}\\'.toNativeUtf16();
    try {
      if (!const {2, 3, 5, 6}.contains(query(drive))) return false;
    } finally {
      malloc.free(drive);
    }
    // Reject reparse points before opening any descendant. A mapped drive is
    // covered above; a junction or symbolic link can also refer to a share.
    final attributes = ffi.DynamicLibrary.open('kernel32.dll')
        .lookupFunction<
          ffi.Uint32 Function(ffi.Pointer<Utf16>),
          int Function(ffi.Pointer<Utf16>)
        >('GetFileAttributesW');
    final parts = p.split(path);
    var prefix = parts.first;
    for (final part in parts.skip(1)) {
      if (part == '.' ||
          part == '..' ||
          part.trimRight() != part ||
          part.endsWith('.'))
        return false;
      prefix = p.join(prefix, part);
      final native = prefix.toNativeUtf16();
      try {
        final flags = attributes(native);
        if (flags == 0xffffffff || flags & 0x400 != 0) return false;
      } finally {
        malloc.free(native);
      }
    }
    return true;
  }

  static Future<List<int>> _readLocalClient(String path) async {
    const error = '请选择本机磁盘上的 cpolar 可执行文件';
    if (!_localPath(path) ||
        (Platform.isWindows && p.extension(path).toLowerCase() != '.exe')) {
      throw StateError(error);
    }
    try {
      final canonical = await File(path).resolveSymbolicLinks();
      if (!_localPath(canonical) ||
          await FileSystemEntity.type(canonical) != FileSystemEntityType.file) {
        throw StateError(error);
      }
      final file = await File(canonical).open();
      try {
        const limit = 128 * 1024 * 1024;
        final size = await file.length();
        if (size == 0 || size > limit) throw StateError(error);
        final bytes = await file.read(size + 1);
        if (bytes.length != size) throw StateError(error);
        return bytes;
      } finally {
        await file.close();
      }
    } on FileSystemException {
      throw StateError(error);
    }
  }

  Future<String> _stageVerifiedClient(
    Directory root,
    String executable,
    String digest,
  ) async {
    final bytes = await _readLocalClient(executable);
    if (sha256.convert(bytes).toString() != digest) {
      throw StateError('cpolar 文件内容已变更，请重新选择已安装的 cpolar 客户端');
    }
    await root.create(recursive: true);
    final dir = _verifiedClient = await root.createTemp('verified-cpolar-');
    if (!Platform.isWindows) {
      final result = await Process.run('/bin/chmod', ['700', dir.path]);
      if (result.exitCode != 0) throw StateError('无法保护 cpolar 临时目录');
    }
    final binary = File(
      p.join(dir.path, Platform.isWindows ? 'cpolar.exe' : 'cpolar'),
    );
    await binary.writeAsBytes(bytes, flush: true);
    if (!Platform.isWindows) {
      final result = await Process.run('/bin/chmod', ['700', binary.path]);
      if (result.exitCode != 0) throw StateError('无法启动经过验证的 cpolar 副本');
    }
    return binary.path;
  }

  Future<void> start(
    Directory root,
    int port,
    MobileTunnelOptions options,
    void Function(Uri) onAddress,
    void Function(String) onFailure,
  ) async {
    final env = environment;
    final digest = options.verifiedDigest;
    final exe = digest == null
        ? findExecutable(options.executable)
        : await _stageVerifiedClient(root, options.executable, digest);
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
        if (options.subdomain.isNotEmpty) '    subdomain: ${options.subdomain}',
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
            (options.subdomain.isNotEmpty &&
                origin.host.split('.').first != options.subdomain) ||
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
    final verified = _verifiedClient;
    _verifiedClient = null;
    if (verified != null) await verified.delete(recursive: true);
  }
}
