// 核心健康监控的集成测试夹具（change `core-health-watchdog` 任务 2.2 / 3.2 / 4.2 / 5.2）。
//
// 起**真核心**（`cmd /c dart run bin/alias_agent_core.dart`），并把隔离做到位：
//   - `USERPROFILE` / `HOME` 指向临时目录 ⇒ 心跳、`core.vmuri`、数据库、单实例锁全在临时目录；
//   - 显式 `--config <临时>/config.json`、`--lock <临时>/core.lock`；
//   - 端口用「绑 0 再释放」取的空闲端口（不抢用户正在用的 16705）。
//
// **绝不**碰用户真实 `~/.aliasagent`：本文件里任何路径都由 [tempHome] 拼出来。
import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:path/path.dart' as p;

/// 一个真核心子进程 + 它的 stdout/stderr 读数。
class HealthCoreProcess {
  HealthCoreProcess(this.process, this.stdoutLines, this.stderrLines) {
    _stdoutSub = process.stdout
        .transform(utf8.decoder)
        .transform(const LineSplitter())
        .listen((line) => stdoutLines.add(line));
    _stderrSub = process.stderr
        .transform(utf8.decoder)
        .transform(const LineSplitter())
        .listen((line) => stderrLines.add(line));
    _exitFuture = process.exitCode;
  }

  final Process process;
  final List<String> stdoutLines;
  final List<String> stderrLines;
  late final StreamSubscription<String> _stdoutSub;
  late final StreamSubscription<String> _stderrSub;
  late final Future<int> _exitFuture;

  /// 起真核心。[extraArgs] 追加在核心自己的参数之后（例如 `--web-root`）。
  static Future<HealthCoreProcess> start({
    required String tempHome,
    required String configPath,
    required String lockPath,
    required int port,
    bool withVmService = false,
  }) async {
    final args = <String>[
      'run',
      if (withVmService) '--enable-vm-service=0',
      'bin/alias_agent_core.dart',
      '--port',
      '$port',
      '--config',
      configPath,
      '--lock',
      lockPath,
    ];
    // 本机 `dart` 只是 `dart.bat`：`Process.start` 不能直执行批处理，必须经 `cmd /C`。
    final process = await Process.start(
      'cmd',
      ['/c', 'dart', ...args],
      workingDirectory: Directory.current.path,
      environment: {
        'ALIASAGENT_PROFILE': 'test',
        'ALIASAGENT_DATA_ROOT': tempHome,
      },
    );
    return HealthCoreProcess(process, <String>[], <String>[]);
  }

  /// 等启动输出里的 `http://127.0.0.1:<port>`，返回端口（超时返回 null）。
  Future<int?> waitForUrlPort({Duration timeout = const Duration(seconds: 180)}) async {
    final pattern = RegExp(r'http://127\.0\.0\.1:(\d+)');
    final line = await waitForLine(pattern, timeout: timeout);
    if (line == null) return null;
    return int.parse(pattern.firstMatch(line)!.group(1)!);
  }

  /// 等 stdout 里出现匹配 [pattern] 的行（超时返回 null，同时打印已收输出便于归因）。
  Future<String?> waitForLine(
    Pattern pattern, {
    Duration timeout = const Duration(seconds: 120),
  }) async {
    final deadline = DateTime.now().add(timeout);
    while (DateTime.now().isBefore(deadline)) {
      for (final line in List<String>.from(stdoutLines)) {
        if (line.contains(pattern)) return line;
      }

      final settled = await Future.any<Object?>([
        _exitFuture,
        Future<void>.delayed(const Duration(milliseconds: 50)),
      ]);
      if (settled is int) {
        await Future<void>.delayed(const Duration(milliseconds: 200));
        for (final line in List<String>.from(stdoutLines)) {
          if (line.contains(pattern)) return line;
        }

        return null;
      }
    }

    return null;
  }

  /// 调一次 RPC（每次一条新连接；不并发）。超时返回 null。
  Future<Map<String, dynamic>?> rpc(
    int port,
    String method, [
    Map<String, dynamic>? params,
    Duration timeout = const Duration(seconds: 20),
  ]) async {
    WebSocket socket;
    try {
      socket = await WebSocket.connect('ws://127.0.0.1:$port/ws').timeout(timeout);
    } catch (_) {
      return null;
    }

    final completer = Completer<Map<String, dynamic>>();
    final sub = socket.listen(
      (data) {
        if (data is! String) return;
        final decoded = jsonDecode(data) as Map<String, dynamic>;
        if (decoded['id'] == 1 && !completer.isCompleted) completer.complete(decoded);
      },
      onError: (Object e) {
        if (!completer.isCompleted) completer.completeError(e);
      },
    );
    socket.add(jsonEncode({
      'jsonrpc': '2.0',
      'id': 1,
      'method': method,
      'params': params ?? const <String, dynamic>{},
    }));
    try {
      return await completer.future.timeout(timeout);
    } catch (_) {
      return null;
    } finally {
      await sub.cancel();
      try {
        await socket.close();
      } catch (_) {
        // 已断开。
      }
    }
  }

  /// 发一条不等待响应的请求（`debug.stall` 在阻塞期间不会回包）。
  Future<WebSocket?> fireAndForget(int port, String method, Map<String, dynamic> params) async {
    try {
      final socket = await WebSocket.connect('ws://127.0.0.1:$port/ws')
          .timeout(const Duration(seconds: 10));
      socket.add(jsonEncode({
        'jsonrpc': '2.0',
        'id': 1,
        'method': method,
        'params': params,
      }));
      return socket;
    } catch (_) {
      return null;
    }
  }

  Future<int> waitForExit({Duration timeout = const Duration(seconds: 60)}) =>
      _exitFuture.timeout(timeout);

  /// 杀掉整个进程树（`cmd /C` 是双层进程，只 kill cmd 会留 dart.exe 孤儿）。
  Future<void> killAndWait() async {
    try {
      await Process.run('taskkill', ['/PID', '${process.pid}', '/T', '/F'])
          .timeout(const Duration(seconds: 30));
    } catch (_) {}
    try {
      process.kill();
    } catch (_) {}
    try {
      await _exitFuture.timeout(const Duration(seconds: 20));
    } catch (_) {}
    await _stdoutSub.cancel();
    await _stderrSub.cancel();
  }

  String get stdoutText => stdoutLines.join('\n');
}

/// 本机前置：仓库根有 sidecar.dll 且 `dart` 可解析。
Future<String?> healthSubprocessPrerequisite() async {
  if (!File(p.join(Directory.current.path, 'build', 'dev-native', 'current.txt')).existsSync()) {
    return '未同步开发 sidecar；先运行 scripts/sync_sidecar_dll.ps1';
  }
  try {
    final probe = await Process.run('cmd', ['/c', 'dart', '--version'])
        .timeout(const Duration(seconds: 60));
    if (probe.exitCode != 0) return 'dart --version 退出码 ${probe.exitCode}';
    return null;
  } catch (e) {
    return 'dart 不可解析：$e';
  }
}

/// 取一个空闲端口（绑 0 再释放）。
Future<int> healthFreePort() async {
  final socket = await ServerSocket.bind(InternetAddress.loopbackIPv4, 0);
  final port = socket.port;
  await socket.close();
  return port;
}

/// 临时「用户主目录」：核心的 `~/.aliasagent` 就是 `<tempHome>/.aliasagent`。
Directory healthTempHome(String tag) =>
    Directory.systemTemp.createTempSync('aliasagent_health_it_${tag}_');
