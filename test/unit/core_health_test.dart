// 核心心跳与 VM service URI 落盘（change `core-health-watchdog` 任务 3.1 / 2.1）。
//
// 覆盖哪几件事（每件坏了都会红）：
//   1. `start()` **立刻**写第一拍（就绪即新鲜，没有「刚就绪还没文件」的窗口）；
//   2. 内容含时间戳与递增序号（shell 读 mtime 判新鲜度，序号给人核对推进）；
//   3. 周期由 Dart `Timer` 驱动（真实等待两拍 ⇒ 序号推进）——
//      事件循环停摆则停更的机制就是这一条；
//   4. `stop()` 删掉文件（停机后没有心跳文件是正常状态，残留只会误导事后阅读）；
//   5. 写失败只记日志、不抛（磁盘满 / 权限问题不许影响核心）；
//   6. `core.vmuri`：`vm_service=false` 不写**且删掉旧文件**；启用时写 http + ws 两个
//      URI（ws 由 http 派生，实测形态 `.../TOKEN=/` ⇒ `.../TOKEN=/ws`）；
//   7. `CoreHealthServices.stop()` 两样都收干净（停心跳 + 删 URI 文件）。
import 'package:alias_agent/services/config_service.dart';
import 'dart:convert';
import 'dart:io';

import 'package:flutter/foundation.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:path/path.dart' as p;

import 'package:alias_agent/core/core_health.dart';
import 'package:alias_agent/models/app_config.dart';

void _obs(String label, Object? value) {
  // ignore: avoid_print
  print('[health] $label: $value');
}

/// 一个临时根目录（`~/.aliasagent` 的替身）。**绝不**用 `ConfigService.configDir`。
Directory _tempRoot() =>
    Directory.systemTemp.createTempSync('aliasagent_health_unit_');

Future<bool> _waitUntil(bool Function() predicate,
    {Duration timeout = const Duration(seconds: 3)}) async {
  final deadline = DateTime.now().add(timeout);
  while (DateTime.now().isBefore(deadline)) {
    if (predicate()) return true;
    await Future<void>.delayed(const Duration(milliseconds: 10));
  }
  return predicate();
}

void main() {
  test('start 立刻写第一拍；Timer 推进序号', () async {
    final root = _tempRoot();
    final path = coreHeartbeatPathIn(root.path);
    final writer = CoreHeartbeatWriter(
      path: path,
      interval: const Duration(milliseconds: 60),
    );
    try {
      expect(File(path).existsSync(), isFalse);
      writer.start();
      _obs('start 后立刻存在', File(path).existsSync());
      expect(File(path).existsSync(), isTrue, reason: '就绪前就要有第一拍');

      final first = jsonDecode(File(path).readAsStringSync()) as Map<String, dynamic>;
      _obs('第一拍', first);
      expect(first['seq'], 1);
      expect(first['pid'], pid);
      expect(first['interval_ms'], 60);
      expect(DateTime.tryParse(first['at'] as String), isNotNull,
          reason: '内容要含时间戳');

      final advanced = await _waitUntil(() => writer.sequence >= 3);
      final latest = jsonDecode(File(path).readAsStringSync()) as Map<String, dynamic>;
      _obs('等待后序号', '${writer.sequence} / 文件 seq=${latest['seq']}');
      expect(advanced, isTrue, reason: 'Timer 必须持续推进（事件循环活着才写心跳）');
      expect(latest['seq'], writer.sequence);
      expect(latest['seq'] as int, greaterThan(1));
    } finally {
      await writer.stop();
      try {
        root.deleteSync(recursive: true);
      } catch (_) {}
    }
  });

  test('stop 删掉心跳文件（停机后没有文件是正常状态）', () async {
    final root = _tempRoot();
    final path = coreHeartbeatPathIn(root.path);
    final writer = CoreHeartbeatWriter(
      path: path,
      interval: const Duration(milliseconds: 100),
    );
    try {
      writer.start();
      expect(File(path).existsSync(), isTrue);
      await writer.stop();
      _obs('stop 后存在', File(path).existsSync());
      expect(writer.isRunning, isFalse);
      expect(File(path).existsSync(), isFalse);
    } finally {
      try {
        root.deleteSync(recursive: true);
      } catch (_) {}
    }
  });

  test('写失败只记日志、不抛（把心跳路径指到一个文件的子路径）', () async {
    final root = _tempRoot();
    // 让父路径是一个**文件**：创建目录必然失败 ⇒ 每次写都抛。
    final blocker = File(p.join(root.path, 'blocked'));
    blocker.writeAsStringSync('x');
    final path = p.join(blocker.path, kCoreHeartbeatFileName);

    final captured = <String>[];
    final original = debugPrint;
    debugPrint = (String? message, {int? wrapWidth}) {
      if (message != null) captured.add(message);
    };
    final writer = CoreHeartbeatWriter(
      path: path,
      interval: const Duration(milliseconds: 30),
    );
    try {
      writer.start();
      await Future<void>.delayed(const Duration(milliseconds: 150));
    } finally {
      await writer.stop();
      debugPrint = original;
      try {
        root.deleteSync(recursive: true);
      } catch (_) {}
    }

    _obs('写失败日志', captured);
    expect(File(path).existsSync(), isFalse);
    expect(captured, isNotEmpty);
    expect(captured.first, contains('心跳写入失败'));
    expect(captured.where((line) => line.contains('心跳写入失败')).length, 1,
        reason: '连续失败只喊一次（不让磁盘满每 5 秒刷一行）');
  });

  test('http URI ⇒ ws URI（实测形态：<base>/ws）', () {
    expect(CoreVmServiceUri.toWebSocketUri('http://127.0.0.1:49311/fFMl5KUbVwg=/'),
        'ws://127.0.0.1:49311/fFMl5KUbVwg=/ws');
    expect(CoreVmServiceUri.toWebSocketUri('http://127.0.0.1:49311/fFMl5KUbVwg='),
        'ws://127.0.0.1:49311/fFMl5KUbVwg=/ws');
    expect(CoreVmServiceUri.toWebSocketUri('https://127.0.0.1:1/x/'), isNull,
        reason: 'VM service 只绑回环 http；https 视为形状异常而不是硬猜');
    expect(CoreVmServiceUri.toWebSocketUri('不是 URI'), isNull);
  });

  test('vm_service=false：不写 core.vmuri，且删掉旧文件', () async {
    final root = _tempRoot();
    final path = coreVmUriPathIn(root.path);
    File(path).writeAsStringSync('{"stale": true}');
    final logs = <String>[];
    try {
      final services = await CoreHealthServices.start(
        rootDir: root.path,
        settings: const CoreHealthSettings(vmService: false, heartbeatIntervalMs: 1000),
        log: logs.add,
      );
      try {
        _obs('禁用后的 vmuri 存在', File(path).existsSync());
        _obs('禁用日志', logs);
        expect(File(path).existsSync(), isFalse, reason: '关闭通道时不许留旧文件（死端口）');
        expect(services.vmWebSocketUri, isNull);
        expect(File(coreHeartbeatPathIn(root.path)).existsSync(), isTrue,
            reason: '心跳与 VM service 是两件事：关后者不影响前者');
        expect(logs.join('\n'), contains('vm_service=false'));
      } finally {
        await services.stop();
      }
    } finally {
      try {
        root.deleteSync(recursive: true);
      } catch (_) {}
    }
  });

  test('vm_service=true：写入 http + ws（ws 由 http 派生），stop 收干净', () async {
    final root = _tempRoot();
    final path = coreVmUriPathIn(root.path);
    final logs = <String>[];
    final fake = Uri.parse('http://127.0.0.1:49311/AbCdEf123=/');
    try {
      final services = await CoreHealthServices.start(
        rootDir: root.path,
        settings: const CoreHealthSettings(heartbeatIntervalMs: 1000),
        log: logs.add,
        resolveVmUri: () async => fake,
      );
      final content = jsonDecode(File(path).readAsStringSync()) as Map<String, dynamic>;
      _obs('core.vmuri 内容', content);
      _obs('写 URI 日志', logs);
      expect(content['uri'], 'http://127.0.0.1:49311/AbCdEf123=/');
      expect(content['ws'], 'ws://127.0.0.1:49311/AbCdEf123=/ws');
      expect(content['pid'], pid);
      expect(services.vmWebSocketUri, 'ws://127.0.0.1:49311/AbCdEf123=/ws');
      expect(logs.join('\n'), contains('不落 stdout'),
          reason: '落文件而不是 stdout 的理由要留在日志里');

      await services.stop();
      _obs('stop 后 vmuri / heartbeat 存在',
          '${File(path).existsSync()} / ${File(coreHeartbeatPathIn(root.path)).existsSync()}');
      expect(File(path).existsSync(), isFalse);
      expect(File(coreHeartbeatPathIn(root.path)).existsSync(), isFalse);
    } finally {
      try {
        root.deleteSync(recursive: true);
      } catch (_) {}
    }
  });

  test('取不到 VM service URI（未启用）⇒ 不写文件并点名原因', () async {
    final root = _tempRoot();
    final path = coreVmUriPathIn(root.path);
    File(path).writeAsStringSync('{"stale": true}');
    final logs = <String>[];
    try {
      final services = await CoreHealthServices.start(
        rootDir: root.path,
        settings: const CoreHealthSettings(heartbeatIntervalMs: 1000),
        log: logs.add,
        resolveVmUri: () async => null,
      );
      _obs('未启用 VM service 时的 vmuri 存在', File(path).existsSync());
      _obs('日志', logs);
      expect(File(path).existsSync(), isFalse);
      expect(services.vmWebSocketUri, isNull);
      expect(logs.join('\n'), contains('没有 VM service'));
      await services.stop();
    } finally {
      try {
        root.deleteSync(recursive: true);
      } catch (_) {}
    }
  });

  test('路径常量：心跳 / URI 都在给定根目录下（生产根 = ConfigService.configDir）', () {
    final root = p.join(Directory.systemTemp.path, 'aliasagent_const_probe');
    _obs('coreHeartbeatPathIn', coreHeartbeatPathIn(root));
    _obs('coreVmUriPathIn', coreVmUriPathIn(root));
    expect(coreHeartbeatPathIn(root), p.join(root, 'core.heartbeat'));
    expect(coreVmUriPathIn(root), p.join(root, 'core.vmuri'));
    expect(defaultCoreHeartbeatPath, p.join(ConfigService.configDir, 'core.heartbeat'));
    expect(defaultCoreVmUriPath, p.join(ConfigService.configDir, 'core.vmuri'));
  });
}
