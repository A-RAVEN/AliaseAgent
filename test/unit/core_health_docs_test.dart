// 核心健康监控的文档守卫（change `core-health-watchdog` 任务 12.0 / 12.1 / 12.3 / 12.4）。
//
// 覆盖哪几件事（每条都能在有人改一处忘另一处时变红）：
//   (a) **现场路径三方一致（文档 → 代码）**：`CLAUDE.md` 的「异常现场地图」与
//       `Docs/user-guide/troubleshooting.md` 的假死条目里写到的每个 `~/.aliasagent/…`
//       路径，都必须在 `ShellPaths` 的常量里存在（信号文件 `core.heartbeat` /
//       `core.vmuri` 允许只出现在 troubleshooting —— CLAUDE.md 由主循环维护，不许本 change 改）；
//   (b) **现场路径三方一致（代码 → 文档）**：`ShellPaths.EvidenceRelativePaths` 里的每个
//       证据位置都必须同时出现在两份文档里；
//   (c) `core.health.*` / `core.debug_hooks` 十个键都在 `configuration.md` 的键表里、
//       且在 Dart 的解析路径里（双向）；
//   (d) 托盘气泡文案与 `CoreHealthText` 常量逐字一致（12.4 的 grep 级核对）；
//   (e) VM service 的 localhost 无鉴权攻击面写进了用户文档（12.3）。
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:path/path.dart' as p;

void _obs(String label, Object? value) {
  // ignore: avoid_print
  print('[健康文档] $label: $value');
}

/// 解析 markdown 表格行（只认 `|…|`；表头分隔行跳过）。
List<List<String>> _tableRows(String markdown) {
  final rows = <List<String>>[];
  for (final line in markdown.split('\n')) {
    final trimmed = line.trim();
    if (!trimmed.startsWith('|') || !trimmed.endsWith('|')) continue;
    final cells = trimmed
        .substring(1, trimmed.length - 1)
        .split('|')
        .map((cell) => cell.trim())
        .toList();
    if (cells.every((cell) => RegExp(r'^:?-{2,}:?$').hasMatch(cell))) continue;
    rows.add(cells);
  }
  return rows;
}

String _stripCode(String cell) => cell.replaceAll('`', '').trim();

/// 文档里写出的 `~/.aliasagent/...` 路径（统一成 `logs/incidents` 这种相对记号）。
///
/// 只收「文档当成现场位置写出来」的形态：`~/.aliasagent/xxx` 或 `%USERPROFILE%\.aliasagent\xxx`。
Set<String> _documentedRelativePaths(String markdown) {
  final out = <String>{};
  final patterns = [
    RegExp(r'~[/\\]\.aliasagent[/\\]([^\s`)\]]+)'),
    RegExp(r'%USERPROFILE%[/\\]\.aliasagent[/\\]([^\s`)\]]+)'),
  ];
  for (final pattern in patterns) {
    for (final match in pattern.allMatches(markdown)) {
      var rest = match.group(1)!;
      // 去掉尾部标点与时间戳占位符（`<时间戳>` / `<timestamp>`）。
      rest = rest.replaceAll(RegExp(r'<[^>]*>'), '');
      rest = rest.replaceAll(RegExp(r'[，。；、,;:）)】\]`]+$'), '');
      rest = rest.replaceAll(RegExp(r'^[/\\]+'), '');
      rest = rest.replaceAll('\\', '/');
      rest = rest.replaceAll(RegExp(r'/+$'), '');
      // 只保留路径字段（去掉可能跟着的说明文字，例如 `尾部`）。
      final segments = rest.split('/');
      final kept = <String>[];
      for (final segment in segments) {
        if (segment.isEmpty) continue;
        if (!RegExp(r'^[A-Za-z0-9_.\-*<>]+$').hasMatch(segment)) break;
        kept.add(segment);
      }

      if (kept.isEmpty) continue;
      out.add(kept.join('/'));
    }
  }

  return out;
}

/// 从 C# `ShellPaths` 里读证据位置常量（用相对配置目录的记号表示）。
Set<String> _codeEvidencePaths(String shellPathsSource) {
  final out = <String>{};
  // EvidenceRelativePaths 里的四个记号：IncidentsRoot + "/"、LogPath、SidecarLogPath、CrashDumpDir + "/"
  final block = RegExp(
          r'EvidenceRelativePaths\s*\{[^=]*\}\s*=\s*new\[\]\s*\{(.*?)\s*\};',
          dotAll: true)
      .firstMatch(shellPathsSource);
  final body = block?.group(1) ?? '';
  final known = <String, String>{
    'IncidentsRoot': 'logs/incidents',
    'LogPath': 'logs/desktop-shell.log',
    'SidecarLogPath': 'logs/sidecar.log',
    'CrashDumpDir': 'crashes',
    'CoreHeartbeatPath': 'core.heartbeat',
    'CoreVmUriPath': 'core.vmuri',
    // 配置文件也是壳的路径常量（`ShellPaths.ConfigPath`）；文档正文里会写到它，
    // 它不在证据地图里，但「文档里写的 ~/.aliasagent/… 路径都必须是代码常量」这条对它同样成立。
    'ConfigPath': 'config.json',
  };
  for (final entry in known.entries) {
    if (body.contains(entry.key)) out.add(entry.value);
  }

  return out;
}

/// 从 C# `ShellPaths` 里读信号文件常量（心跳 / vmuri）。
Set<String> _codeSignalPaths(String shellPathsSource) {
  final out = <String>{};
  final block = RegExp(
          r'SignalRelativePaths\s*\{[^=]*\}\s*=\s*new\[\]\s*\{(.*?)\s*\};',
          dotAll: true)
      .firstMatch(shellPathsSource);
  final body = block?.group(1) ?? '';
  if (body.contains('CoreHeartbeatPath')) out.add('core.heartbeat');
  if (body.contains('CoreVmUriPath')) out.add('core.vmuri');
  return out;
}

/// 文档里出现的键表名（第一列去掉反引号）。
Set<String> _documentedKeys(String markdown) {
  final out = <String>{};
  for (final row in _tableRows(markdown)) {
    if (row.isEmpty) continue;
    out.add(_stripCode(row.first));
  }

  return out;
}

void main() {
  final claudeMd = File('CLAUDE.md');
  final troubleshooting = File('Docs/user-guide/troubleshooting.md');
  final configuration = File('Docs/user-guide/configuration.md');
  final webCoreShim = File('Docs/user-guide/web-core-shim.md');
  final desktopShell = File('Docs/user-guide/desktop-shell.md');
  final shellPaths = File('shell/AliasAgent.Desktop/ShellLogger.cs');
  final coreHealthText = File('shell/AliasAgent.Desktop/CoreHealthText.cs');
  final appConfig = File('lib/models/app_config.dart');

  test('现场路径：文档写到的每个路径都在代码常量里（文档 → 代码）', () {
    for (final file in [claudeMd, troubleshooting]) {
      _obs('存在性', '${file.path} → ${file.existsSync()}');
      expect(file.existsSync(), isTrue, reason: '缺少 ${file.path}');
    }

    final source = shellPaths.readAsStringSync();
    final code = _codeEvidencePaths(source);
    final signals = _codeSignalPaths(source);
    final known = {...code, ...signals};
    // 配置文件也是壳的路径常量（`ShellPaths.ConfigPath`）：文档正文会写到它，
    // 它不在证据地图的四个位置里，但「文档里的 ~/.aliasagent/… 路径必须是代码常量」对它同样成立。
    if (source.contains('string ConfigPath')) known.add('config.json');
    _obs('代码里的证据位置', code.toList()..sort());
    _obs('代码里的信号文件', signals.toList()..sort());
    _obs('文档→代码 允许的代码常量', known.toList()..sort());
    expect(code, isNotEmpty, reason: 'ShellPaths.EvidenceRelativePaths 里一个证据位置都没读到');
    expect(signals, isNotEmpty, reason: 'ShellPaths.SignalRelativePaths 里一个信号文件都没读到');

    // CLAUDE.md 的异常现场地图（**只读参考**：本 change 不许改它）。
    final claudePaths = _documentedRelativePaths(claudeMd.readAsStringSync());
    _obs('CLAUDE.md 里的路径', claudePaths.toList()..sort());
    // 地图必须写到这四个证据位置（否则「异常现场地图」缺了证据包）。
    for (final anchor in const ['logs/incidents', 'logs/desktop-shell.log', 'logs/sidecar.log', 'crashes']) {
      expect(claudePaths.any((path) => path == anchor || path.startsWith('$anchor/')), isTrue,
          reason: 'CLAUDE.md 的异常现场地图缺少证据位置「$anchor」（实测集合：$claudePaths）');
    }

    final troubleshootingPaths = _documentedRelativePaths(troubleshooting.readAsStringSync());
    _obs('troubleshooting 里的路径', troubleshootingPaths.toList()..sort());
    final unknown = <String>[];
    for (final path in {...claudePaths, ...troubleshootingPaths}) {
      final matched = known.any((token) => path == token || path.startsWith('$token/'));
      if (!matched) unknown.add(path);
    }

    _obs('文档里写了、代码里没有的路径', unknown);
    expect(unknown, isEmpty,
        reason: '这些现场路径在文档里写了但代码常量里没有（改路径忘了改常量 / 或文档写错）：$unknown');
  });

  test('现场路径：代码里的证据位置都在两份文档里（代码 → 文档）', () {
    final code = _codeEvidencePaths(shellPaths.readAsStringSync());
    final claudeText = claudeMd.readAsStringSync();
    final troubleshootingText = troubleshooting.readAsStringSync();
    for (final token in code) {
      final inClaude = claudeText.contains(token);
      final inTroubleshooting = troubleshootingText.contains(token);
      _obs('证据位置 $token', 'CLAUDE.md=$inClaude troubleshooting=$inTroubleshooting');
      expect(inClaude, isTrue,
          reason: '代码定义了证据位置 $token，但 CLAUDE.md 的异常现场地图没写它');
      expect(inTroubleshooting, isTrue,
          reason: '代码定义了证据位置 $token，但 troubleshooting 的假死条目没写它');
    }

    // 信号文件只需要 troubleshooting 写（CLAUDE.md 不列内部信号文件）。
    for (final token in _codeSignalPaths(shellPaths.readAsStringSync())) {
      _obs('信号文件 $token', 'troubleshooting=${troubleshootingText.contains(token)}');
      expect(troubleshootingText, contains(token),
          reason: '代码写了信号文件 $token，troubleshooting 必须解释它是什么');
    }

    // 有序查找顺序与「先查完再问」的契约：两份文档都要有。
    for (final text in [claudeMd.readAsStringSync(), troubleshootingText]) {
      expect(text, contains('logs/incidents'));
      expect(text.contains('先查完') || text.contains('禁止反问') || text.contains('不用反问'),
          isTrue,
          reason: '现场地图必须写明「先查完再开口、不要反问用户」的契约');
    }
  });

  test('十个健康配置键：文档键表 ↔ 代码解析路径双向一致', () {
    const keys = <String>[
      'core.health.ping_interval_ms',
      'core.health.ping_timeout_ms',
      'core.health.ping_failures',
      'core.health.heartbeat_interval_ms',
      'core.health.model_stall_ms',
      'core.health.incident_keep',
      'core.health.auto_restart',
      'core.health.auto_restart_cooldown_ms',
      'core.health.vm_service',
      'core.debug_hooks',
    ];
    final documented = _documentedKeys(configuration.readAsStringSync());
    _obs('配置文档键表（前 20）', (documented.toList()..sort()).take(20).toList());
    final source = appConfig.readAsStringSync();
    for (final key in keys) {
      final inDoc = documented.contains(key);
      final short = key.split('.').last;
      final inCode = source.contains("['$short']");
      _obs('键 $key', '文档=$inDoc 代码=$inCode');
      expect(inDoc, isTrue, reason: 'configuration.md 的键表缺少 $key');
      expect(inCode, isTrue, reason: 'app_config.dart 的解析路径里没有 $key（键名漂移？）');
    }

    // JSON 示例里也要看得见（用户照抄才拿得到这些键）。
    final configText = configuration.readAsStringSync();
    for (final short in const [
      'ping_interval_ms',
      'ping_timeout_ms',
      'ping_failures',
      'heartbeat_interval_ms',
      'model_stall_ms',
      'incident_keep',
      'auto_restart',
      'auto_restart_cooldown_ms',
      'vm_service',
      'debug_hooks',
    ]) {
      expect(configText, contains('"$short"'),
          reason: 'configuration.md 的 JSON 示例里缺少 "$short"（用户照抄拿不到）');
    }
  });

  test('托盘气泡与日志文案与代码常量逐字一致（12.4）', () {
    final text = coreHealthText.readAsStringSync();
    final docs = [
      desktopShell.readAsStringSync(),
      troubleshooting.readAsStringSync(),
    ].join('\n');
    const anchors = <String>[
      '检测到核心无响应，已抓现场并重启',
      '检测到核心无响应，已抓现场（自动重启已关闭）',
      '再次检测到核心无响应，已抓现场（冷却窗内不自动重启）',
      '检测到核心无响应，已抓现场，但自动重启失败',
      '排水丢弃计数',
      'WebView2 渲染进程失败',
    ];
    for (final anchor in anchors) {
      final inCode = text.contains(anchor);
      final inDoc = docs.contains(anchor);
      _obs('文案 $anchor', '代码=$inCode 文档=$inDoc');
      expect(inCode, isTrue, reason: 'CoreHealthText 里缺少文案常量「$anchor」');
      expect(inDoc, isTrue, reason: '用户文档没有写「$anchor」（用户看到的字与文档不一致）');
    }
  });

  test('VM service 的 localhost 无鉴权攻击面写进了用户文档（12.3）', () {
    final configText = configuration.readAsStringSync();
    final troubleText = troubleshooting.readAsStringSync();
    final shimText = webCoreShim.readAsStringSync();
    final joined = '$configText\n$troubleText\n$shimText';
    _obs('出现「无鉴权」', joined.contains('无鉴权'));
    expect(configText, contains('无鉴权'),
        reason: 'configuration.md 的 core.health 一节必须披露 VM service 的 localhost 无鉴权攻击面');
    expect(configText, contains('vm_service'),
        reason: '攻击面说明要在 vm_service 键附近（用户关掉它的入口）');
    _obs('debug.stall 是否进 RPC 表', shimText.contains('debug.stall'));
    expect(shimText, contains('debug.stall'),
        reason: 'web-core-shim 的 RPC 表必须列出 debug.stall（kCoreRpcMethodNames 的守卫要求）');
    expect(shimText, contains('core.debug_hooks'),
        reason: 'debug.stall 行要写明它由 core.debug_hooks 门控');
  });

  test('诚实边界：断电/蓝屏不在覆盖范围（spec「诚实边界写明」）', () {
    final troubleText = troubleshooting.readAsStringSync();
    for (final anchor in const ['断电', '蓝屏']) {
      _obs('边界锚点', '$anchor → ${troubleText.contains(anchor)}');
      expect(troubleText, contains(anchor),
          reason: '假死条目必须写明整机断电 / 蓝屏不在应用内监控覆盖范围');
    }
  });

  test('目录名格式与实现一致（yyyyMMdd-HHmmss，用户能看到的就是它）', () {
    final recorder = File(p.join('shell', 'AliasAgent.Desktop', 'IncidentRecorder.cs'));
    final source = recorder.readAsStringSync();
    _obs('时间戳格式', source.contains('yyyyMMdd-HHmmss'));
    expect(source, contains('yyyyMMdd-HHmmss'),
        reason: '事件包目录名格式必须与文档写的 <yyyyMMdd-HHmmss> 一致');
    final troubleText = troubleshooting.readAsStringSync();
    expect(troubleText, contains('yyyyMMdd-HHmmss'));
  });
}
