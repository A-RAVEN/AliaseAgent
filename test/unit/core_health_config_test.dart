// `core.health.*` / `core.debug_hooks` 的配置解析（change `core-health-watchdog` 任务 1.1）。
//
// 覆盖哪几件事（每条在实现坏掉时都会红）：
//   1. 整块**缺席** ⇒ 全缺省，且**不刷日志**（没配健康监控是合法状态）；
//   2. 块里合法的值被读入（缺省值本身就是 spec 表里那张表）；
//   3. 块里每个键缺失 / 非整数 / 越界 ⇒ 回落缺省并**逐键留一行日志**（回落可见）；
//   4. `core.debug_hooks` 缺省 false、真布尔生效、非布尔回落并留日志；
//   5. `toJson` 总是写回整块（保存一次 provider 不丢健康配置）；
//   6. `copyWith` 保留健康配置；
//   7. **Dart ↔ C# 同键同缺省同范围**：逐条对照
//      `shell/AliasAgent.Desktop/CoreHealthConfig.cs` 里的常量（改一处忘另一处即红）。
import 'dart:io';

import 'package:flutter/foundation.dart';
import 'package:flutter_test/flutter_test.dart';

import 'package:alias_agent/models/app_config.dart';

void _obs(String label, Object? value) {
  // ignore: avoid_print
  print('[core.health] $label: $value');
}

/// 抓一段同步代码里的 `debugPrint` 输出（之后一定恢复原函数）。
List<String> _captureLogs(void Function() body) {
  final captured = <String>[];
  final original = debugPrint;
  debugPrint = (String? message, {int? wrapWidth}) {
    if (message != null) captured.add(message);
  };
  try {
    body();
  } finally {
    debugPrint = original;
  }
  return captured;
}

Map<String, dynamic> _json({Object? core}) {
  final map = <String, dynamic>{
    'version': 1,
    'providers': <String, dynamic>{},
    'agent_types': <String, dynamic>{},
  };
  if (core != null) map['core'] = core;
  return map;
}

void main() {
  setUp(() {
    // 「已报过一次」的静态标志必须逐用例清零，否则后面的用例抓不到日志。
    AppConfig.resetHealthReportForTests();
  });

  test('整块缺席 ⇒ 全缺省，且不打印回落日志', () {
    AppConfig? config;
    final logs = _captureLogs(() {
      config = AppConfig.fromJson(_json());
    });
    final health = config!.coreHealth;
    _obs('缺省健康配置', health.toJson());
    // 只关心健康配置自己的回落日志：同一份 fromJson 里别的可选块也会各喊一句
    // （tool / core.port / browser.screenshot），与本任务无关。
    final healthLogs = logs
        .where((line) =>
            line.contains('core.health') || line.contains('core.debug_hooks'))
        .toList();
    _obs('与健康配置有关的日志', healthLogs);
    expect(healthLogs, isEmpty,
        reason: '没配健康监控是合法状态，不该在每次启动刷九行回落日志');
    expect(health.pingIntervalMs, kDefaultHealthPingIntervalMs);
    expect(health.pingTimeoutMs, kDefaultHealthPingTimeoutMs);
    expect(health.pingFailures, kDefaultHealthPingFailures);
    expect(health.heartbeatIntervalMs, kDefaultHealthHeartbeatIntervalMs);
    expect(health.modelStallMs, kDefaultHealthModelStallMs);
    expect(health.incidentKeep, kDefaultHealthIncidentKeep);
    expect(health.autoRestart, kDefaultHealthAutoRestart);
    expect(health.autoRestartCooldownMs, kDefaultHealthAutoRestartCooldownMs);
    expect(health.vmService, kDefaultHealthVmService);
    expect(config!.debugHooks, kDefaultDebugHooks);
  });

  test('块里的合法值全部读入（含 bool 与边界值）', () {
    final config = AppConfig.fromJson(_json(core: {
      'port': 16705,
      'health': {
        'ping_interval_ms': 700,
        'ping_timeout_ms': 900,
        'ping_failures': 5,
        'heartbeat_interval_ms': 1500,
        'model_stall_ms': 12000,
        'incident_keep': 7,
        'auto_restart': false,
        'auto_restart_cooldown_ms': 120000,
        'vm_service': false,
      },
      'debug_hooks': true,
    }));
    final health = config.coreHealth;
    _obs('读入的值', health.toJson());
    expect(health.pingIntervalMs, 700);
    expect(health.pingTimeoutMs, 900);
    expect(health.pingFailures, 5);
    expect(health.heartbeatIntervalMs, 1500);
    expect(health.modelStallMs, 12000);
    expect(health.incidentKeep, 7);
    expect(health.autoRestart, isFalse);
    expect(health.autoRestartCooldownMs, 120000);
    expect(health.vmService, isFalse);
    expect(config.debugHooks, isTrue);
    // 心跳停更阈值是派生值（3 × 心跳周期），不是第二个可配项。
    _obs('停更阈值（派生）', health.heartbeatStaleAfter);
    expect(health.heartbeatStaleAfter,
        const Duration(milliseconds: 1500 * kHeartbeatStaleFactor));
  });

  test('每个非法整数键都回落缺省，并逐键留一行日志', () {
    AppConfig? config;
    final logs = _captureLogs(() {
      config = AppConfig.fromJson(_json(core: {
        'health': {
          'ping_interval_ms': '不是数字', // 非整数
          'ping_timeout_ms': 0, // 非正
          'ping_failures': 11, // 越界上界
          'heartbeat_interval_ms': 999, // 越界下界
          'model_stall_ms': 600001, // 越界上界
          'incident_keep': 0, // 越界下界
          'auto_restart': 'yes', // 非布尔
          'auto_restart_cooldown_ms': 59999, // 越界下界
          'vm_service': 1, // 非布尔
        },
      }));
    });
    final health = config!.coreHealth;
    _obs('回落后的值', health.toJson());
    _obs('回落日志', logs);
    expect(health.pingIntervalMs, kDefaultHealthPingIntervalMs);
    expect(health.pingTimeoutMs, kDefaultHealthPingTimeoutMs);
    expect(health.pingFailures, kDefaultHealthPingFailures);
    expect(health.heartbeatIntervalMs, kDefaultHealthHeartbeatIntervalMs);
    expect(health.modelStallMs, kDefaultHealthModelStallMs);
    expect(health.incidentKeep, kDefaultHealthIncidentKeep);
    expect(health.autoRestart, kDefaultHealthAutoRestart);
    expect(health.autoRestartCooldownMs, kDefaultHealthAutoRestartCooldownMs);
    expect(health.vmService, kDefaultHealthVmService);

    final joined = logs.join('\n');
    for (final key in const [
      'ping_interval_ms',
      'ping_timeout_ms',
      'ping_failures',
      'heartbeat_interval_ms',
      'model_stall_ms',
      'incident_keep',
      'auto_restart',
      'auto_restart_cooldown_ms',
      'vm_service',
    ]) {
      _obs('日志是否点名 $key', joined.contains(key));
      expect(joined, contains(key), reason: '回落必须可见：日志要点名 $key');
    }

    expect(logs.length, 9,
        reason: '九个非法键各喊一次（同键不重复喊）；实际 ${logs.length} 行');
  });

  test('块里缺某些键 ⇒ 缺的回落并留日志（块存在说明用户在配它）', () {
    AppConfig? config;
    final logs = _captureLogs(() {
      config = AppConfig.fromJson(_json(core: {
        'health': {'ping_failures': 4},
      }));
    });
    _obs('只配了 ping_failures ⇒ 值', config!.coreHealth.pingFailures);
    final healthLogs = logs
        .where((line) =>
            line.contains('core.health') || line.contains('core.debug_hooks'))
        .toList();
    _obs('缺键日志', healthLogs);
    expect(config!.coreHealth.pingFailures, 4);
    expect(config!.coreHealth.pingIntervalMs, kDefaultHealthPingIntervalMs);
    expect(healthLogs, isNotEmpty, reason: '块存在但缺键 ⇒ 回落要可见');
    expect(healthLogs.join('\n'), contains('ping_interval_ms'));
  });

  test('core.debug_hooks：缺席不刷日志，非布尔回落并留日志', () {
    List<String> silentLogs = const [];
    AppConfig? silent;
    silentLogs = _captureLogs(() {
      silent = AppConfig.fromJson(_json(core: {'port': 16705}));
    });
    _obs('debug_hooks 缺席 ⇒ 日志', silentLogs);
    expect(silent!.debugHooks, kDefaultDebugHooks);
    expect(silentLogs.where((line) => line.contains('core.debug_hooks')), isEmpty);

    AppConfig? broken;
    final logs = _captureLogs(() {
      broken = AppConfig.fromJson(_json(core: {'debug_hooks': 'true'}));
    });
    _obs('debug_hooks 非布尔 ⇒ 日志', logs);
    expect(broken!.debugHooks, kDefaultDebugHooks);
    expect(logs.join('\n'), contains('core.debug_hooks'));
  });

  test('toJson 总是写回整块（保存一次 provider 不丢健康配置）', () {
    const custom = CoreHealthSettings(
      pingIntervalMs: 1234,
      pingTimeoutMs: 2345,
      pingFailures: 4,
      heartbeatIntervalMs: 2000,
      modelStallMs: 9000,
      incidentKeep: 9,
      autoRestart: false,
      autoRestartCooldownMs: 90000,
      vmService: false,
    );
    final config = AppConfig(version: 1, coreHealth: custom, debugHooks: true);
    final json = config.toJson();
    _obs('toJson core 块', json['core']);
    final core = json['core'] as Map<String, dynamic>;
    expect(core['debug_hooks'], isTrue);
    final health = core['health'] as Map<String, dynamic>;
    expect(health['ping_interval_ms'], 1234);
    expect(health['ping_timeout_ms'], 2345);
    expect(health['ping_failures'], 4);
    expect(health['heartbeat_interval_ms'], 2000);
    expect(health['model_stall_ms'], 9000);
    expect(health['incident_keep'], 9);
    expect(health['auto_restart'], isFalse);
    expect(health['auto_restart_cooldown_ms'], 90000);
    expect(health['vm_service'], isFalse);

    // 写回再读回：同一套值（往返一致）。
    final roundTrip = AppConfig.fromJson(json);
    expect(roundTrip.coreHealth.toJson(), custom.toJson());
    expect(roundTrip.debugHooks, isTrue);
  });

  test('copyWith 保留健康配置（改 provider 不会把阈值丢了）', () {
    const custom = CoreHealthSettings(pingFailures: 7);
    final config = AppConfig(
      version: 1,
      coreHealth: custom,
      debugHooks: true,
    );
    final next = config.copyWith(providers: const {});
    _obs('copyWith 后 pingFailures', next.coreHealth.pingFailures);
    expect(next.coreHealth.pingFailures, 7);
    expect(next.debugHooks, isTrue);
    // 也能显式替换。
    final replaced = config.copyWith(
      coreHealth: const CoreHealthSettings(pingFailures: 2),
      debugHooks: false,
    );
    expect(replaced.coreHealth.pingFailures, 2);
    expect(replaced.debugHooks, isFalse);
  });

  test('Dart ↔ C# 同键同缺省同范围（两侧常量逐条一致）', () {
    final file = File('shell/AliasAgent.Desktop/CoreHealthConfig.cs');
    _obs('壳侧配置文件', file.path);
    expect(file.existsSync(), isTrue,
        reason: '壳侧必须有 CoreHealthConfig.cs（与 Dart 同键同缺省）');
    final source = file.readAsStringSync();

    int csInt(String name) {
      final match =
          RegExp('const int $name = (-?\\d+);').firstMatch(source);
      expect(match, isNotNull, reason: '壳侧缺少常量 $name');
      return int.parse(match!.group(1)!);
    }

    bool csBool(String name) {
      final match =
          RegExp('const bool $name = (true|false);').firstMatch(source);
      expect(match, isNotNull, reason: '壳侧缺少常量 $name');
      return match!.group(1) == 'true';
    }

    final pairs = <String, int>{
      'DefaultPingIntervalMs': kDefaultHealthPingIntervalMs,
      'DefaultPingTimeoutMs': kDefaultHealthPingTimeoutMs,
      'DefaultPingFailures': kDefaultHealthPingFailures,
      'MinPingFailures': kMinHealthPingFailures,
      'MaxPingFailures': kMaxHealthPingFailures,
      'DefaultHeartbeatIntervalMs': kDefaultHealthHeartbeatIntervalMs,
      'MinHeartbeatIntervalMs': kMinHealthHeartbeatIntervalMs,
      'MaxHeartbeatIntervalMs': kMaxHealthHeartbeatIntervalMs,
      'DefaultModelStallMs': kDefaultHealthModelStallMs,
      'MinModelStallMs': kMinHealthModelStallMs,
      'MaxModelStallMs': kMaxHealthModelStallMs,
      'DefaultIncidentKeep': kDefaultHealthIncidentKeep,
      'MinIncidentKeep': kMinHealthIncidentKeep,
      'MaxIncidentKeep': kMaxHealthIncidentKeep,
      'DefaultAutoRestartCooldownMs': kDefaultHealthAutoRestartCooldownMs,
      'MinAutoRestartCooldownMs': kMinHealthAutoRestartCooldownMs,
      'MaxAutoRestartCooldownMs': kMaxHealthAutoRestartCooldownMs,
    };
    for (final entry in pairs.entries) {
      final cs = csInt(entry.key);
      _obs('${entry.key}（C# / Dart）', '$cs / ${entry.value}');
      expect(cs, entry.value,
          reason: '壳侧 ${entry.key}=$cs 与 Dart 侧 ${entry.value} 不一致');
    }

    expect(csBool('DefaultAutoRestart'), kDefaultHealthAutoRestart);
    expect(csBool('DefaultVmService'), kDefaultHealthVmService);
    expect(csBool('DefaultDebugHooks'), kDefaultDebugHooks);
  });
}
