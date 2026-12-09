// Codex CLI 自动发现链（change `add-external-harness-agent` 任务 1.6 / design D12）。
//
// 候选顺序：显式 `command`（优先且**失败即失败**，不偷偷回落）→ PATH → MSIX 商店包
// （`Get-AppxPackage`，再用 `WindowsApps\OpenAI.Codex_*` glob 兜底；每次启动现解析，
// 不写死版本目录）→ npm 全局（`%APPDATA%\npm` 与 `node_modules\@openai\codex`）→
// 版本管理器 shim（volta / fnm / scoop）。每个候选都必须 `--version` 成功才采纳。
//
// 发现逻辑的目录、文件判定与 `--version` 执行器全部可注入：单元测试用假目录布局，
// **不依赖真实安装**。
import 'dart:io';

import 'package:path/path.dart' as p;

import '../runtime_paths.dart';

/// 一次 `--version` 探测用什么执行（可注入；生产走 [Process.run]）。
typedef CodexVersionRunner = Future<ProcessResult> Function(
    String executable, List<String> arguments);

/// 列目录里有哪些条目名（可注入；默认读真实文件系统）。
typedef CodexDirectoryLister = Future<List<String>> Function(String directory);

/// 文件存在判定（可注入；默认 `File(path).existsSync()`）。
typedef CodexFileChecker = bool Function(String path);

/// MSIX 商店包的 `InstallLocation` 查询（可注入；生产走 `Get-AppxPackage`）。
typedef CodexMsixInstallLocationQuery = Future<String?> Function();

/// 找到的可执行文件 + 它来自哪条候选（日志与错误文本用）+ 实际版本输出。
class CodexExecutable {
  const CodexExecutable({
    required this.path,
    required this.source,
    required this.version,
  });

  final String path;

  /// `explicit` / `path` / `msix` / `npm` / `version-manager`。
  final String source;

  /// `--version` 的原始输出（记录实际版本，不因版本不同判失败）。
  final String version;

  @override
  String toString() => 'CodexExecutable($path, source=$source, version=$version)';
}

/// 一个候选的 `--version` 探测记录（全部落空时进错误文本）。
class CodexProbeAttempt {
  const CodexProbeAttempt({
    required this.path,
    required this.source,
    required this.ok,
    required this.detail,
  });

  final String path;
  final String source;
  final bool ok;
  final String detail;

  @override
  String toString() => '$path（来源 $source）：$detail';
}

/// 自动发现全部落空：点名 provider、试过的位置与每个候选的 `--version` 结果。
class CodexLocatorException implements Exception {
  const CodexLocatorException({
    required this.providerName,
    required this.summary,
    required this.searched,
    required this.attempts,
  });

  final String providerName;
  final String summary;
  final List<String> searched;
  final List<CodexProbeAttempt> attempts;

  @override
  String toString() {
    final lines = <String>[
      '没有找到可用的 Codex CLI（provider "$providerName"）：$summary',
      '试过的位置：',
      for (final item in searched) '  - $item',
      if (attempts.isNotEmpty) '候选与 --version 结果：',
      for (final attempt in attempts) '  - $attempt',
      '可以在该 Codex provider 的 command 里显式指定 codex 可执行文件路径。',
    ];
    return lines.join('\n');
  }
}

/// 发现链的可注入环境。生产用 [CodexDiscoveryEnvironment.system]。
class CodexDiscoveryEnvironment {
  CodexDiscoveryEnvironment({
    required this.isWindows,
    required this.pathDirs,
    required this.appDataDir,
    required this.localAppDataDir,
    required this.userProfileDir,
    required this.windowsAppsDirs,
    required this.queryMsixInstallLocation,
    CodexVersionRunner? runVersion,
    CodexDirectoryLister? listDir,
    CodexFileChecker? isFile,
  })  : runVersion = runVersion ?? _defaultRunVersion,
        listDir = listDir ?? _defaultListDir,
        isFile = isFile ?? _defaultIsFile;

  final bool isWindows;
  final List<String> pathDirs;
  final String? appDataDir;
  final String? localAppDataDir;
  final String? userProfileDir;
  final List<String> windowsAppsDirs;
  final CodexMsixInstallLocationQuery queryMsixInstallLocation;
  final CodexVersionRunner runVersion;
  final CodexDirectoryLister listDir;
  final CodexFileChecker isFile;

  /// 生产环境：真实 PATH / APPDATA / LOCALAPPDATA / USERPROFILE / WindowsApps +
  /// `Get-AppxPackage` + `Process.run`。
  factory CodexDiscoveryEnvironment.system() {
    final env = Platform.environment;
    final isWindows = Platform.isWindows;
    final pathSep = isWindows ? ';' : ':';
    final pathDirs = (env['PATH'] ?? '')
        .split(pathSep)
        .map((d) => d.trim())
        .where((d) => d.isNotEmpty)
        .toList(growable: false);
    return CodexDiscoveryEnvironment(
      isWindows: isWindows,
      pathDirs: pathDirs,
      appDataDir: env['APPDATA'],
      localAppDataDir: env['LOCALAPPDATA'],
      userProfileDir: env['USERPROFILE'] ?? env['HOME'],
      windowsAppsDirs: isWindows
          ? const [r'C:\Program Files\WindowsApps']
          : const <String>[],
      queryMsixInstallLocation: _queryMsixInstallLocation,
    );
  }

  /// Windows 的 `.cmd` / `.bat` 必须经 `cmd.exe /c` 启动（参数仍按列表传，不拼 shell
  /// 字符串）；其它形态直接起进程。
  static Future<ProcessResult> _defaultRunVersion(
      String executable, List<String> arguments) {
    final runtime = RuntimePaths.current;
    final inherit = runtime.profile == RuntimeProfile.daily;
    final environment = runtime.subprocessEnvironment;
    if (Platform.isWindows &&
        (executable.toLowerCase().endsWith('.cmd') ||
            executable.toLowerCase().endsWith('.bat'))) {
      return Process.run('cmd.exe', ['/c', executable, ...arguments],
          environment: environment, includeParentEnvironment: inherit);
    }
    return Process.run(executable, arguments,
        environment: environment, includeParentEnvironment: inherit);
  }

  static Future<List<String>> _defaultListDir(String directory) async {
    try {
      final entries = await Directory(directory).list().toList();
      return [
        for (final entry in entries) p.basename(entry.path),
      ];
    } catch (_) {
      // 目录不存在 / 无权限：当作没有候选（不因一处不可读中断整条链）。
      return const <String>[];
    }
  }

  static bool _defaultIsFile(String path) => File(path).existsSync();

  static Future<String?> _queryMsixInstallLocation() async {
    if (!Platform.isWindows) return null;
    try {
      final result = await Process.run(
        'powershell.exe',
        [
          '-NoProfile',
          '-NonInteractive',
          '-Command',
          'Get-AppxPackage -Name OpenAI.Codex | '
              'Select-Object -First 1 -ExpandProperty InstallLocation',
        ],
      );
      if (result.exitCode != 0) return null;
      final text = '${result.stdout}'.trim();
      return text.isEmpty ? null : text;
    } catch (_) {
      return null;
    }
  }
}

/// 按 design D12 的发现链定位 Codex CLI。
class CodexLocator {
  CodexLocator({
    required this.providerName,
    this.command,
    this.environment,
  });

  /// 这个 Codex provider 在配置里的名字（只用于日志与错误文本）。
  final String providerName;

  /// provider 条目的 `command`。`null` / 空串 / `codex` = 走自动发现链。
  final String? command;

  /// 可注入的发现环境；`null` = 生产环境。
  final CodexDiscoveryEnvironment? environment;

  Future<CodexExecutable> locate({String? installedPath}) async {
    final env = environment ?? CodexDiscoveryEnvironment.system();
    final explicit = command?.trim();
    if (explicit != null && explicit.isNotEmpty && explicit != 'codex') {
      // 显式配置优先。失败**不回落**发现链：静默换一个可执行文件会让用户以为
      // 自己的配置生效了。
      final ok = await _probe(env, explicit, 'explicit');
      if (ok != null) return ok;
      final detail = _lastFailure ?? '--version 失败';
      throw CodexLocatorException(
        providerName: providerName,
        summary: '显式配置的 command "$explicit" 未通过 --version 验证：$detail',
        searched: const ['显式 command（优先于自动发现链）'],
        attempts: _attempts,
      );
    }

    final searched = <String>[];
    final candidates = <(String, String)>[]; // (source, path)
    final seen = <String>{};

    void add(String source, String path) {
      final normalized = p.normalize(path);
      if (seen.add(normalized)) candidates.add((source, normalized));
    }

    // ① PATH
    final pathCandidates = <String>[];
    for (final dir in env.pathDirs) {
      for (final name in _executableNames(env.isWindows)) {
        final candidate = p.join(dir, name);
        pathCandidates.add(candidate);
        add('path', candidate);
      }
    }
    searched.add('PATH：${env.pathDirs.length} 个目录'
        '${pathCandidates.isEmpty ? '' : '（候选 ${pathCandidates.length} 个）'}');

    // ② MSIX 商店包：先问 Get-AppxPackage（路径每次现解析），再 glob WindowsApps。
    String? msixDetail;
    try {
      final installLocation = await env.queryMsixInstallLocation();
      if (installLocation != null && installLocation.trim().isNotEmpty) {
        final resources =
            p.join(installLocation.trim(), 'app', 'resources', 'codex.exe');
        add('msix', resources);
        msixDetail = 'Get-AppxPackage ⇒ $installLocation';
      } else {
        msixDetail = 'Get-AppxPackage 无结果';
      }
    } catch (e) {
      msixDetail = 'Get-AppxPackage 失败：$e';
    }
    final globDirs = <String>[];
    for (final root in env.windowsAppsDirs) {
      final entries = await env.listDir(root);
      for (final entry in entries) {
        if (!entry.startsWith('OpenAI.Codex_')) continue;
        final resources = p.join(root, entry, 'app', 'resources', 'codex.exe');
        globDirs.add(resources);
        add('msix', resources);
      }
    }
    searched.add('MSIX：$msixDetail；glob '
        '${env.windowsAppsDirs.isEmpty ? '(非 Windows，无可扫描目录)' : env.windowsAppsDirs.join("、")}'
        '${globDirs.isEmpty ? ' 无 OpenAI.Codex_* 候选' : ' 找到 ${globDirs.length} 个候选'}');

    // ③ npm 全局
    final appData = env.appDataDir;
    final npmPaths = <String>[];
    if (appData != null && appData.trim().isNotEmpty) {
      for (final name in _executableNames(env.isWindows)) {
        npmPaths.add(p.join(appData, 'npm', name));
      }
      for (final name in _executableNames(env.isWindows)) {
        npmPaths.add(
            p.join(appData, 'npm', 'node_modules', '@openai', 'codex', 'bin', name));
      }
    }
    for (final candidate in npmPaths) {
      add('npm', candidate);
    }
    searched.add('npm：${appData == null ? '没有 APPDATA' : p.join(appData, 'npm')}'
        '（候选 ${npmPaths.length} 个）');

    // ④ 版本管理器 shim
    final shimDirs = <String>[
      if (env.localAppDataDir != null)
        p.join(env.localAppDataDir!, 'Volta', 'bin'),
      if (env.userProfileDir != null)
        p.join(env.userProfileDir!, 'scoop', 'shims'),
      if (env.userProfileDir != null)
        p.join(env.userProfileDir!, '.volta', 'bin'),
      if (env.appDataDir != null)
        p.join(env.appDataDir!, 'fnm', 'aliases', 'default'),
    ];
    for (final dir in shimDirs) {
      for (final name in _executableNames(env.isWindows)) {
        add('version-manager', p.join(dir, name));
      }
    }
    searched.add('版本管理器：${shimDirs.isEmpty ? '(没有可探测的 shim 目录)' : shimDirs.join("、")}');

    for (final candidate in candidates) {
      if (installedPath != null &&
          (!p.isAbsolute(candidate.$2) ||
              !p.equals(installedPath, candidate.$2))) continue;
      final ok = await _probe(env, candidate.$2, candidate.$1);
      if (ok != null) return ok;
    }

    throw CodexLocatorException(
      providerName: providerName,
      summary: '自动发现链按 PATH → MSIX 商店包 → npm 全局 → 版本管理器顺序探测，'
          '全部候选都未通过 --version 验证',
      searched: searched,
      attempts: List<CodexProbeAttempt>.unmodifiable(_attempts),
    );
  }

  final List<CodexProbeAttempt> _attempts = <CodexProbeAttempt>[];
  String? _lastFailure;

  /// 探测一个候选：文件存在 + `--version` 退出码 0 + 有非空输出才采纳。
  /// 返回 null 表示不可用（失败原因记进 [_lastFailure] / [_attempts]）。
  Future<CodexExecutable?> _probe(
      CodexDiscoveryEnvironment env, String path, String source) async {
    if (!env.isFile(path)) return null;
    try {
      final result = await env.runVersion(path, const ['--version']);
      final stdoutText = '${result.stdout}'.trim();
      final stderrText = '${result.stderr}'.trim();
      final output = [if (stdoutText.isNotEmpty) stdoutText,
        if (stderrText.isNotEmpty) stderrText].join('\n');
      final ok = result.exitCode == 0 && output.isNotEmpty;
      _attempts.add(CodexProbeAttempt(
        path: path,
        source: source,
        ok: ok,
        detail: ok
            ? '退出码 0：$output'
            : '退出码 ${result.exitCode}：${output.isEmpty ? '(无输出)' : output}',
      ));
      if (!ok) {
        _lastFailure = '退出码 ${result.exitCode}：${output.isEmpty ? '(无输出)' : output}';
        return null;
      }
      return CodexExecutable(path: path, source: source, version: output);
    } catch (e) {
      _attempts.add(CodexProbeAttempt(
        path: path,
        source: source,
        ok: false,
        detail: '无法执行：$e',
      ));
      _lastFailure = '无法执行：$e';
      return null;
    }
  }

  static List<String> _executableNames(bool isWindows) => isWindows
      ? const ['codex.exe', 'codex.cmd', 'codex.bat']
      : const ['codex'];
}
