// VM service 通道的**落盘发现**（change `core-health-watchdog` 任务 2.1 / 2.2）。
//
// 为什么这一层必须是子进程测试：`Service.getInfo()` 只在**真的带 --enable-vm-service 启动**
// 时才有值；进程内测试无论如何都证明不了「壳按实测形态传旗标 → 核心把 URI 落到文件 →
// 壳能从文件连上」这条链。
//
// 覆盖哪几件事（每件坏了都会红）：
//   1. `--enable-vm-service=0` 真的被入口接受（启动输出里有 VM service 监听行）；
//   2. `~/.aliasagent/core.vmuri` 在临时 USERPROFILE 下落盘（**不是** stdout 才发现它）；
//   3. 文件里的 ws URI **真的能连**，并且 `getVM` 有应答（不是写个假字符串忽悠）；
//   4. `core.health.vm_service=false` 时文件不写、且旧文件被删（不留死端口）；
//   5. 礼停后文件被清掉（下一次启动会重写）。
import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:path/path.dart' as p;

import 'core_health_support.dart';

void _obs(String label, Object? value) {
  // ignore: avoid_print
  print('[vm-service] $label: $value');
}

/// 直接用 dart:io 的 WebSocket 连 VM service 并调 `getVM`（与壳侧客户端同一口径）。
Future<Map<String, dynamic>?> _vmServiceCall(String wsUri, String method) async {
  WebSocket socket;
  try {
    socket = await WebSocket.connect(wsUri).timeout(const Duration(seconds: 10));
  } catch (e) {
    _obs('连接 VM service 失败', e);
    return null;
  }

  final completer = Completer<Map<String, dynamic>>();
  final sub = socket.listen((data) {
    if (data is! String) return;
    final decoded = jsonDecode(data) as Map<String, dynamic>;
    if (decoded['id'] == 7 && !completer.isCompleted) completer.complete(decoded);
  });
  socket.add(jsonEncode({'jsonrpc': '2.0', 'id': 7, 'method': method}));
  try {
    return await completer.future.timeout(const Duration(seconds: 10));
  } catch (e) {
    _obs('$method 没有响应', e);
    return null;
  } finally {
    await sub.cancel();
    try {
      await socket.close();
    } catch (_) {}
  }
}

void main() {
  test('真核心把 VM service URI 落到 core.vmuri，且从文件连得上', () async {
    final prerequisite = await healthSubprocessPrerequisite();
    if (prerequisite != null) {
      _obs('跳过（环境不满足）', prerequisite);
      return;
    }

    final home = healthTempHome('vmuri');
    final configPath = p.join(home.path, 'config.json');
    // vm_service 缺省 true；显式写一遍让意图清楚。
    File(configPath).writeAsStringSync(jsonEncode({
      'version': 1,
      'core': {
        'health': {'heartbeat_interval_ms': 1000, 'vm_service': true},
      },
    }));
    final port = await healthFreePort();
    final core = await HealthCoreProcess.start(
      tempHome: home.path,
      configPath: configPath,
      lockPath: p.join(home.path, 'core.lock'),
      port: port,
      withVmService: true,
    );
    try {
      final ready = await core.waitForLine(RegExp('http://127\\.0\\.0\\.1:$port'));
      _obs('就绪行', ready);
      expect(ready, isNotNull, reason: '核心没有就绪：${core.stdoutText}\n${core.stderrLines.join("\n")}');

      // ① 启动命令行里真的带上了实测过的旗标形态。
      final listening = core.stdoutLines.firstWhere(
        (line) => line.contains('The Dart VM service is listening on'),
        orElse: () => '',
      );
      _obs('VM service 监听行', listening);
      expect(listening, isNotEmpty,
          reason: '启动输出里没有 VM service 监听行：壳/入口没有传 --enable-vm-service=0');

      // ② URI 落盘（与核心同一个 ~/.aliasagent）。
      final vmUriPath = p.join(home.path, '.aliasagent', 'core.vmuri');
      final deadline = DateTime.now().add(const Duration(seconds: 20));
      while (!File(vmUriPath).existsSync() && DateTime.now().isBefore(deadline)) {
        await Future<void>.delayed(const Duration(milliseconds: 100));
      }

      _obs('core.vmuri 路径', vmUriPath);
      expect(File(vmUriPath).existsSync(), isTrue,
          reason: '缺少 core.vmuri：URI 只走了 stdout（而 stdout 本身可能就是故障点）');
      final payload = jsonDecode(File(vmUriPath).readAsStringSync()) as Map<String, dynamic>;
      _obs('core.vmuri 内容', payload);
      expect(payload['uri'], startsWith('http://127.0.0.1:'));
      expect(payload['ws'], startsWith('ws://127.0.0.1:'));
      expect(payload['ws'], endsWith('/ws'));
      expect(payload['pid'], isA<int>());

      // ③ 文件里的 ws URI 真的能连、getVM 有应答。
      final vm = await _vmServiceCall(payload['ws'] as String, 'getVM');
      _obs('getVM 响应', vm == null ? '(无)' : (vm['result'] as Map?)?.keys.toList());
      expect(vm, isNotNull, reason: 'core.vmuri 里的 ws URI 连不上或 getVM 无响应');
      expect(vm!['result'], isNotNull);
      final isolates = (vm['result'] as Map)['isolates'] as List<dynamic>?;
      _obs('isolate 数', isolates?.length);
      expect(isolates, isNotNull);

      // ④ 核心侧日志说明「不落 stdout」的理由（用户能从日志看懂为什么多了一个文件）。
      final note = core.stdoutLines.firstWhere(
        (line) => line.contains('VM service URI 已写入'),
        orElse: () => '',
      );
      _obs('落盘日志行', note);
      expect(note, contains('不落 stdout'));

      // ⑤ 礼停后清掉（下一次启动重写）。
      await core.rpc(port, 'core.shutdown');
      await core.waitForExit();
      _obs('礼停后 core.vmuri 存在', File(vmUriPath).existsSync());
      expect(File(vmUriPath).existsSync(), isFalse);
    } finally {
      await core.killAndWait();
      try {
        home.deleteSync(recursive: true);
      } catch (_) {}
    }
  }, timeout: const Timeout(Duration(minutes: 5)));

  test('vm_service=false：不写 core.vmuri（且删掉旧文件）', () async {
    final prerequisite = await healthSubprocessPrerequisite();
    if (prerequisite != null) {
      _obs('跳过（环境不满足）', prerequisite);
      return;
    }

    final home = healthTempHome('vmuri_off');
    final configPath = p.join(home.path, 'config.json');
    File(configPath).writeAsStringSync(jsonEncode({
      'version': 1,
      'core': {
        'health': {'heartbeat_interval_ms': 1000, 'vm_service': false},
      },
    }));
    // 预埋一个「上次运行留下的」URI 文件：关闭通道时必须被删。
    final vmUriPath = p.join(home.path, '.aliasagent', 'core.vmuri');
    Directory(p.dirname(vmUriPath)).createSync(recursive: true);
    File(vmUriPath).writeAsStringSync('{"ws":"ws://127.0.0.1:1/stale/ws"}');

    final port = await healthFreePort();
    final core = await HealthCoreProcess.start(
      tempHome: home.path,
      configPath: configPath,
      lockPath: p.join(home.path, 'core.lock'),
      port: port,
      withVmService: true,
    );
    try {
      final ready = await core.waitForLine(RegExp('http://127\\.0\\.0\\.1:$port'));
      expect(ready, isNotNull, reason: '核心没有就绪：${core.stdoutText}');
      final deadline = DateTime.now().add(const Duration(seconds: 20));
      while (File(vmUriPath).existsSync() && DateTime.now().isBefore(deadline)) {
        await Future<void>.delayed(const Duration(milliseconds: 50));
      }

      _obs('关闭通道后 core.vmuri 存在', File(vmUriPath).existsSync());
      expect(File(vmUriPath).existsSync(), isFalse, reason: '关闭通道时不许留旧文件（死端口）');
      final note = core.stdoutLines.firstWhere(
        (line) => line.contains('vm_service=false'),
        orElse: () => '',
      );
      _obs('关闭日志行', note);
      expect(note, isNotEmpty);
      await core.rpc(port, 'core.shutdown');
      await core.waitForExit();
    } finally {
      await core.killAndWait();
      try {
        home.deleteSync(recursive: true);
      } catch (_) {}
    }
  }, timeout: const Timeout(Duration(minutes: 5)));
}
