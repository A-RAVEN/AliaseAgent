// 心跳与 `debug.stall` 门控的集成测试（change `core-health-watchdog` 任务 3.2 / 5.2）。
//
// 覆盖哪几件事（每件坏了都会红）：
//   ① 真核心的心跳持续推进（临时 USERPROFILE 下的 `~/.aliasagent/core.heartbeat` 序号在涨）；
//   ② `core.debug_hooks=true` 时 `debug.stall` 让主 isolate 同步阻塞 ⇒ **心跳停更**
//      （这就是 FI-B1 能复现假死现场的前提）；
//   ③ 阻塞结束后心跳恢复推进（不是进程死了、也不是永久停摆）；
//   ④ `core.debug_hooks` 未开（默认）时 `debug.stall` 返回**可归因错误**（点名要开的键），
//      且核心心跳不受影响。
import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:path/path.dart' as p;

import 'core_health_support.dart';

void _obs(String label, Object? value) {
  // ignore: avoid_print
  print('[heartbeat-it] $label: $value');
}

/// 读心跳文件的序号（文件不存在 / 内容坏 ⇒ null）。
int? _heartbeatSeq(String path) {
  try {
    final file = File(path);
    if (!file.existsSync()) return null;
    final payload = jsonDecode(file.readAsStringSync()) as Map<String, dynamic>;
    return payload['seq'] as int?;
  } catch (_) {
    return null;
  }
}

String _configJson({required bool debugHooks}) => jsonEncode({
      'version': 1,
      'core': {
        'health': {
          'ping_interval_ms': 300,
          'ping_timeout_ms': 200,
          'ping_failures': 2,
          'heartbeat_interval_ms': 1000,
          'vm_service': false,
        },
        if (debugHooks) 'debug_hooks': true,
      },
    });

void main() {
  test('真核心心跳推进；debug.stall 期间停更、结束后恢复', () async {
    final prerequisite = await healthSubprocessPrerequisite();
    if (prerequisite != null) {
      _obs('跳过（环境不满足）', prerequisite);
      return;
    }

    final home = healthTempHome('heartbeat');
    final configPath = p.join(home.path, 'config.json');
    File(configPath).writeAsStringSync(_configJson(debugHooks: true));
    final heartbeatPath = p.join(home.path, '.aliasagent', 'core.heartbeat');
    final port = await healthFreePort();
    final core = await HealthCoreProcess.start(
      tempHome: home.path,
      configPath: configPath,
      lockPath: p.join(home.path, 'core.lock'),
      port: port,
    );
    try {
      final ready = await core.waitForLine(RegExp('http://127\\.0\\.0\\.1:$port'));
      _obs('就绪行', ready);
      expect(ready, isNotNull, reason: '核心没有就绪：${core.stdoutText}');

      // ① 心跳推进。
      final firstSeq = _heartbeatSeq(heartbeatPath);
      await Future<void>.delayed(const Duration(seconds: 3));
      final secondSeq = _heartbeatSeq(heartbeatPath);
      _obs('心跳序号（3s 前 / 现在）', '$firstSeq / $secondSeq');
      expect(firstSeq, isNotNull, reason: '心跳文件不存在：$heartbeatPath');
      expect(secondSeq, isNotNull);
      expect(secondSeq! > firstSeq!, isTrue, reason: '3 秒内心跳序号没有推进（Timer 没接上？）');

      // ② debug.stall：主 isolate 同步阻塞 5 秒（不 await 响应：阻塞期间它回不来）。
      final socket = await core.fireAndForget(port, 'debug.stall', {'seconds': 5});
      expect(socket, isNotNull, reason: 'debug.stall 请求发不出去');
      await Future<void>.delayed(const Duration(milliseconds: 1500));
      final blockedStart = _heartbeatSeq(heartbeatPath);
      await Future<void>.delayed(const Duration(milliseconds: 2200));
      final blockedEnd = _heartbeatSeq(heartbeatPath);
      _obs('阻塞期间心跳序号（两个时刻）', '$blockedStart / $blockedEnd');
      expect(blockedStart, isNotNull);
      expect(blockedEnd, blockedStart,
          reason: '主 isolate 被同步阻塞期间心跳仍在推进 ⇒ 心跳不是事件循环驱动的（3.1 的机制不成立）');

      // ③ 阻塞结束（5s）后恢复：再等 3.5 秒，序号必须超过阻塞期的读数。
      await Future<void>.delayed(const Duration(milliseconds: 3500));
      final stallEndLine = await core.waitForLine('debug.stall 结束',
          timeout: const Duration(seconds: 15));
      _obs('阻塞结束日志', stallEndLine);
      expect(stallEndLine, isNotNull, reason: 'debug.stall 结束后没有恢复日志');
      await Future<void>.delayed(const Duration(seconds: 2));
      final resumedSeq = _heartbeatSeq(heartbeatPath);
      _obs('恢复后的心跳序号', resumedSeq);
      expect(resumedSeq, isNotNull);
      expect(resumedSeq! > blockedEnd!, isTrue,
          reason: '阻塞结束后心跳没有恢复推进（$blockedEnd → $resumedSeq）');

      // 收尾：礼停。
      await core.rpc(port, 'core.shutdown', null, const Duration(seconds: 15));
      await core.waitForExit();
    } finally {
      await core.killAndWait();
      try {
        home.deleteSync(recursive: true);
      } catch (_) {}
    }
  }, timeout: const Timeout(Duration(minutes: 5)));

  test('debug_hooks 未开：debug.stall 返回可归因错误，心跳不受影响', () async {
    final prerequisite = await healthSubprocessPrerequisite();
    if (prerequisite != null) {
      _obs('跳过（环境不满足）', prerequisite);
      return;
    }

    final home = healthTempHome('hooks_off');
    final configPath = p.join(home.path, 'config.json');
    File(configPath).writeAsStringSync(_configJson(debugHooks: false));
    final heartbeatPath = p.join(home.path, '.aliasagent', 'core.heartbeat');
    final port = await healthFreePort();
    final core = await HealthCoreProcess.start(
      tempHome: home.path,
      configPath: configPath,
      lockPath: p.join(home.path, 'core.lock'),
      port: port,
    );
    try {
      final ready = await core.waitForLine(RegExp('http://127\\.0\\.0\\.1:$port'));
      expect(ready, isNotNull, reason: '核心没有就绪：${core.stdoutText}');

      final response = await core.rpc(port, 'debug.stall', {'seconds': 3});
      _obs('默认关闭时的响应', response);
      expect(response, isNotNull, reason: '默认关闭时 debug.stall 没有回包（不许静默阻塞）');
      final error = response!['error'] as Map<String, dynamic>?;
      expect(error, isNotNull, reason: '默认关闭时必须返回 JSON-RPC 错误');
      final message = '${error!['message']}';
      _obs('错误消息', message);
      expect(message, contains('core.debug_hooks'), reason: '错误要点名需要打开的配置键');
      expect(message, contains('debug.stall'));

      // 心跳不受影响（核心没有被阻塞）。
      final firstSeq = _heartbeatSeq(heartbeatPath);
      await Future<void>.delayed(const Duration(seconds: 3));
      final secondSeq = _heartbeatSeq(heartbeatPath);
      _obs('心跳序号（拒绝调用前后）', '$firstSeq / $secondSeq');
      expect(secondSeq! > firstSeq!, isTrue, reason: '被拒绝的 debug.stall 不应影响心跳');

      final ping = await core.rpc(port, 'core.ping');
      expect((ping!['result'] as Map)['ok'], isTrue);
      await core.rpc(port, 'core.shutdown', null, const Duration(seconds: 15));
      await core.waitForExit();
    } finally {
      await core.killAndWait();
      try {
        home.deleteSync(recursive: true);
      } catch (_) {}
    }
  }, timeout: const Timeout(Duration(minutes: 5)));
}
