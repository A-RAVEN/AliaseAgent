// 核心侧的健康监控输出（change `core-health-watchdog` D2 / D3 / D6 / D8）。
//
// 这个文件是「事件循环死了也能从进程外看见」的那半条链：
//   - 心跳文件 `core.heartbeat`（Dart `Timer` 驱动 ⇒ 事件循环停摆则停更）；
//   - VM service 的 URI 落盘 `core.vmuri`（**落文件不落 stdout**：stdout 本身可能就是
//     2026-11-29 那次假死的故障点）；
//   - 两者与 `core.lock` 同一个目录（`~/.aliasagent/`），路径来自常量而不是散落的
//     字符串拼接（D8：异常现场的唯一规范位置）。
//
// 注入：所有路径都由调用方给出根目录（生产 = `ConfigService.configDir`；测试 = 临时
// 目录）。**测试绝不允许拿到真实 `~/.aliasagent` 的路径** —— 那会把心跳写进用户目录。
import 'dart:async';
import 'dart:convert';
import 'dart:developer' as developer;
import 'dart:io';

import 'package:path/path.dart' as p;

import '../models/app_config.dart';
import '../services/config_service.dart';
import '../services/logging.dart';

/// 心跳文件名（与配置同目录）。文档里写作 `~/.aliasagent/core.heartbeat`。
const String kCoreHeartbeatFileName = 'core.heartbeat';

/// VM service URI 文件名（与配置同目录）。文档里写作 `~/.aliasagent/core.vmuri`。
const String kCoreVmUriFileName = 'core.vmuri';

/// 在给定根目录下的心跳文件路径（生产根 = `ConfigService.configDir`）。
String coreHeartbeatPathIn(String rootDir) => p.join(rootDir, kCoreHeartbeatFileName);

/// 在给定根目录下的 VM service URI 文件路径。
String coreVmUriPathIn(String rootDir) => p.join(rootDir, kCoreVmUriFileName);

/// 产品默认心跳路径（`~/.aliasagent/core.heartbeat`）。
String get defaultCoreHeartbeatPath => coreHeartbeatPathIn(ConfigService.configDir);

/// 产品默认 VM service URI 路径（`~/.aliasagent/core.vmuri`）。
String get defaultCoreVmUriPath => coreVmUriPathIn(ConfigService.configDir);

/// 心跳文件的内容（shell 侧用 mtime 判新鲜度，内容用于人工核对与序号推进）。
class HeartbeatSnapshot {
  const HeartbeatSnapshot({
    required this.sequence,
    required this.pid,
    required this.at,
    required this.intervalMs,
  });

  final int sequence;
  final int pid;
  final DateTime at;
  final int intervalMs;

  Map<String, dynamic> toJson() => {
        'seq': sequence,
        'pid': pid,
        'at': at.toIso8601String(),
        'interval_ms': intervalMs,
      };
}

/// 心跳写入器（D3 的第一路信号）。
///
/// 语义（实现口径，也写进 design D3）：
///   - **就绪前就开始写**：核心一启动就写第一拍，所以 shell 就绪后立刻能读到新鲜心跳，
///     不存在「刚就绪 → 文件还没有 → 被误判停更」的窗口；
///   - **事件循环停摆则停更**：写入由 `Timer.periodic` 驱动，主 isolate 被同步阻塞
///     （`debug.stall` / FFI 等锁）时 Timer 不再触发；
///   - **正常停机时删文件**：停机后没有心跳文件是正常状态（shell 在发起停机时也停止
///     探测），残留一个「看似停更」的文件只会误导事后阅读；
///   - **写失败只记日志**：磁盘满 / 权限问题不许影响核心其它功能。
class CoreHeartbeatWriter {
  CoreHeartbeatWriter({
    required this.path,
    required this.interval,
    DateTime Function()? clock,
  })  : _clock = clock ?? DateTime.now;

  final String path;
  final Duration interval;
  final DateTime Function() _clock;

  Timer? _timer;
  int _sequence = 0;
  bool _failing = false;

  /// 已写出的拍数（测试可观察推进）。
  int get sequence => _sequence;

  /// 是否正在运行。
  bool get isRunning => _timer != null;

  /// 最近一拍（失败时为上一拍；从未成功为 null）。
  HeartbeatSnapshot? get lastSnapshot => _last;
  HeartbeatSnapshot? _last;

  /// 写第一拍并启动周期写入（重复调用是 no-op）。
  void start() {
    if (_timer != null) return;
    _writeOnce();
    _timer = Timer.periodic(interval, (_) => _writeOnce());
  }

  /// 停止（默认删掉文件：停机后没有心跳文件是正常状态）。
  Future<void> stop({bool deleteFile = true}) async {
    _timer?.cancel();
    _timer = null;
    if (!deleteFile) return;
    try {
      final file = File(path);
      if (file.existsSync()) await file.delete();
    } catch (e) {
      debugPrint('[AliasAgent] 删除心跳文件失败（不影响停机）：$e');
    }
  }

  void _writeOnce() {
    final snapshot = HeartbeatSnapshot(
      sequence: ++_sequence,
      pid: pid,
      at: _clock(),
      intervalMs: interval.inMilliseconds,
    );
    try {
      final file = File(path);
      file.parent.createSync(recursive: true);
      file.writeAsStringSync(jsonEncode(snapshot.toJson()), flush: true);
      if (_failing) {
        _failing = false;
        debugPrint('[AliasAgent] 心跳恢复正常写入：$path');
      }
      _last = snapshot;
    } catch (e) {
      // 每次故障只喊一次（不让「磁盘满」每 5 秒刷一行），恢复时再喊一次。
      if (!_failing) {
        _failing = true;
        debugPrint('[AliasAgent] 心跳写入失败（核心其它功能不受影响）：$e');
      }
    }
  }
}

/// VM service URI 的解析 / 落盘（D2 第 3 级证据的**发现通道**）。
///
/// 为什么落文件而不是靠 stdout：2026-11-29 的假死里 stdout 管道本身的背压就是候选
/// 机制之一；把 URI 只打在 stdout 上等于把发现通道建在故障点上。
class CoreVmServiceUri {
  /// 把 VM service 的 http URI 换成 WebSocket 端点（`<base>/ws`）。
  ///
  /// VM service 的 http URI 形如 `http://127.0.0.1:<port>/<auth token>=/`，
  /// WS 端点就是它后面拼 `ws`（实测：`dart run --enable-vm-service=0`）。
  static String? toWebSocketUri(String httpUri) {
    final uri = Uri.tryParse(httpUri);
    if (uri == null || uri.scheme != 'http') return null;
    final basePath = uri.path.endsWith('/') ? uri.path : '${uri.path}/';
    return uri.replace(scheme: 'ws', path: '${basePath}ws').toString();
  }

  /// 取本进程的 VM service URI。
  ///
  /// 返回 null 表示「VM service 未启用」（启动时没带 `--enable-vm-service`）或取不到；
  /// 两种情况都要让调用方**删掉旧文件**，否则壳会去连一个已经死掉的端口。
  static Future<Uri?> resolve({
    required Duration timeout,
    void Function(String line)? log,
  }) async {
    try {
      final info = await developer.Service.getInfo().timeout(timeout);
      return info.serverUri;
    } catch (e) {
      log?.call('[AliasAgent] 读取 VM service URI 失败：${e.runtimeType}');
      return null;
    }
  }

  /// 按配置决定写 / 删 `core.vmuri`，返回写下的 ws URI（未启用时 null）。
  ///
  /// [enabled] = `core.health.vm_service`：false 时**不写且不留旧文件**（spec
  /// 「VM service 带外诊断通道」）。取不到 URI 时同样删旧文件并记日志（可归因）。
  ///
  /// [resolveUri] 是测试接缝：默认走真实的 [resolve]（`Service.getInfo()`）；
  /// 单测注入假 URI，避免断言依赖「测试进程自己有没有开 VM service」。
  static Future<String?> writeIfEnabled({
    required String path,
    required bool enabled,
    required Duration timeout,
    void Function(String line)? log,
    Future<Uri?> Function()? resolveUri,
  }) async {
    if (!enabled) {
      await removeStale(path);
      log?.call('[AliasAgent] core.health.vm_service=false：不写 core.vmuri（证据阶梯从 MiniDump 起）');
      return null;
    }

    final uri = await (resolveUri ??
        () => resolve(timeout: timeout, log: log))();
    if (uri == null) {
      await removeStale(path);
      log?.call('[AliasAgent] 核心没有 VM service 可供诊断：'
          'core.vmuri 不写，证据阶梯从 MiniDump 起');
      return null;
    }

    final httpText = uri.toString();
    final wsText = toWebSocketUri(httpText);
    if (wsText == null) {
      await removeStale(path);
      log?.call('[AliasAgent] VM service URI 形状异常：core.vmuri 不写');
      return null;
    }

    try {
      final file = File(path);
      file.parent.createSync(recursive: true);
      file.writeAsStringSync(
        jsonEncode({
          'uri': httpText,
          'ws': wsText,
          'pid': pid,
          'at': DateTime.now().toIso8601String(),
        }),
        flush: true,
      );
      log?.call('[AliasAgent] VM service URI 已写入 $path（不落 stdout）');
    } catch (e) {
      log?.call('[AliasAgent] 写 core.vmuri 失败（诊断通道降级，不影响核心）：$e');
      return null;
    }

    return wsText;
  }

  /// 删掉上一次运行留下的 URI 文件（不留死端口）。
  static Future<void> removeStale(String path) async {
    try {
      final file = File(path);
      if (file.existsSync()) await file.delete();
    } catch (e) {
      debugPrint('[AliasAgent] 删除旧 core.vmuri 失败：$e');
    }
  }
}

/// 核心启动期要拉起的两件健康输出（心跳 + URI 落盘），以及它们的收尾。
///
/// 只有**生产入口**（`bin/alias_agent_core.dart`）会构造它：测试进程若也默认开始
/// 写心跳，就会写进用户真实的 `~/.aliasagent`（铁律：测试必须隔离）。
class CoreHealthServices {
  CoreHealthServices._(this.heartbeat, this.vmUriPath, this.vmWebSocketUri,
      this._managedVmServiceTimeout);

  final CoreHeartbeatWriter heartbeat;

  /// URI 文件路径（未启用时也保留路径，便于日志与测试断言「文件不存在」）。
  final String vmUriPath;

  /// 写下的 ws URI（未启用 / 取不到时为 null）。
  final String? vmWebSocketUri;
  final Duration? _managedVmServiceTimeout;

  static Future<void> _stopVmService(Duration timeout) async {
    try {
      await developer.Service.controlWebServer(silenceOutput: true)
          .timeout(timeout);
    } catch (e) {
      debugPrint('[AliasAgent] 关闭 VM service 失败：${e.runtimeType}');
    }
  }

  static Future<Uri?> _startVmService(
      Duration timeout, void Function(String line)? log) async {
    final start = developer.Service.controlWebServer(
        enable: true, silenceOutput: true);
    try {
      final uri = (await start.timeout(timeout)).serverUri;
      if (uri != null &&
          (uri.host == '127.0.0.1' || uri.host == '::1') &&
          uri.pathSegments.any((segment) => segment.isNotEmpty)) {
        return uri;
      }
    } catch (e) {
      log?.call('[AliasAgent] 静默打开 VM service 失败：${e.runtimeType}');
      // A timed-out control request may still finish on the service isolate.
      // Close it after that request finishes so it cannot outlive the failure.
      unawaited(start.then<void>((_) => _stopVmService(timeout),
          onError: (Object _) => _stopVmService(timeout)));
    }
    return null;
  }

  /// 起心跳 + 写 URI 文件。
  ///
  /// [rootDir] 是 `~/.aliasagent` 的等价物（测试传临时目录）。
  static Future<CoreHealthServices> start({
    required String rootDir,
    required CoreHealthSettings settings,
    void Function(String line)? log,
    Future<Uri?> Function()? resolveVmUri,
    bool manageVmService = false,
  }) async {
    final heartbeat = CoreHeartbeatWriter(
      path: coreHeartbeatPathIn(rootDir),
      interval: Duration(milliseconds: settings.heartbeatIntervalMs),
    )..start();

    final vmUriPath = coreVmUriPathIn(rootDir);
    final timeout = Duration(milliseconds: settings.pingTimeoutMs);
    final ws = await CoreVmServiceUri.writeIfEnabled(
      path: vmUriPath,
      enabled: settings.vmService,
      // 取 URI 的上限复用一个**已配置**的超时（ping 超时），不另造数。
      timeout: timeout,
      log: log,
      resolveUri: manageVmService
          ? () => _startVmService(timeout, log)
          : resolveVmUri,
    );
    if (manageVmService && settings.vmService && ws == null) {
      await _stopVmService(timeout);
    }
    return CoreHealthServices._(
        heartbeat, vmUriPath, ws, manageVmService && ws != null ? timeout : null);
  }

  /// 停机收尾：停心跳（删文件）+ 删 URI 文件（下一次启动会重写）。
  Future<void> stop() async {
    await heartbeat.stop();
    await CoreVmServiceUri.removeStale(vmUriPath);
    if (_managedVmServiceTimeout case final timeout?) {
      await _stopVmService(timeout);
    }
  }
}
