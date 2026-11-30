// 模型流停滞归因（change `core-health-watchdog` D6 / 任务 4.1）。
//
// 现象（2026-11-29 同一晚的另一类）：上游网关收了请求却既不回数据也不断连，客户端
// 侧只看到「一直在转圈」。这一层只做**归因**：给每个在途模型请求记 last-byte 时间，
// 超过 `core.health.model_stall_ms` 没有新字节就写一行 WARN（provider / model /
// 用途 / 已等待 / 已收字节），**不中止、不重试**（中止语义另案）。
//
// 与假死探测的分工（D6）：事件循环活着 ⇒ 这行 WARN 打得出，D 类归它；事件循环死了
// ⇒ 打不出，由壳的双信号探测接管 B 类。两者不重叠、不遗漏。
import 'dart:async';

import '../models/app_config.dart';
import '../services/logging.dart';

/// 请求用途标签（WARN 行里原样写出，测试与文档都读这几个词）。
const String kModelStallPurposeMain = '主轮';
const String kModelStallPurposeSummary = '摘要';
const String kModelStallPurposeReaction = '反应轮';

/// 一次在途模型请求的停滞读数（一次扫描的结果）。
class ModelStallReport {
  const ModelStallReport({
    required this.requestId,
    required this.provider,
    required this.model,
    required this.purpose,
    required this.waited,
    required this.bytes,
  });

  final int requestId;
  final String provider;
  final String model;
  final String purpose;
  final Duration waited;
  final int bytes;

  /// WARN 行（点名全部归因字段；v1 明确「只归因」）。
  String describe() => '[AliasAgent][WARN] 模型流停滞：provider=$provider model=$model '
      '用途=$purpose 已等待=${waited.inMilliseconds}ms 已收字节=$bytes '
      '（请求 #$requestId；v1 只归因，不中止）';
}

/// 一个在途请求的句柄：模型回调里 `noteBytes`，请求结束时 `end`。
class ModelStallTicket {
  ModelStallTicket._(this._watch, this.requestId, this.provider, this.model, this.purpose);

  final ModelStallWatch _watch;
  final int requestId;
  final String provider;
  final String model;
  final String purpose;
  bool _ended = false;

  /// 收到多少字节（chunk / tool_call / thinking 都算「有数据」）。
  void noteBytes(int bytes) {
    if (_ended) return;
    _watch._noteBytes(requestId, bytes);
  }

  /// 请求结束（done / 异常）：从在途表里摘掉。幂等。
  void end() {
    if (_ended) return;
    _ended = true;
    _watch._end(requestId);
  }
}

class _InFlight {
  _InFlight({
    required this.id,
    required this.provider,
    required this.model,
    required this.purpose,
    required this.startedAt,
    required this.lastByteAt,
  });

  final int id;
  final String provider;
  final String model;
  final String purpose;
  final DateTime startedAt;
  DateTime lastByteAt;
  int bytes = 0;

  /// 是否已经为「这一段停滞」喊过一次（收到新字节后重置，避免每 5 秒刷一行）。
  bool reported = false;
}

/// 在途模型请求表（进程内单例：模型请求路径在 `Agent` 与摘要 provider 里）。
///
/// 纯记录 + 扫描，没有任何定时器：周期扫描由无头核心的 health 循环驱动
/// （`HeadlessCore` 复用心跳周期），这样 Flutter 应用侧完全不产生新行为。
class ModelStallWatch {
  ModelStallWatch({DateTime Function()? clock}) : _clock = clock ?? DateTime.now;

  static final ModelStallWatch instance = ModelStallWatch();

  final DateTime Function() _clock;
  final Map<int, _InFlight> _inflight = <int, _InFlight>{};
  int _nextId = 1;

  /// 当前在途请求数（测试与诊断用）。
  int get inFlightCount => _inflight.length;

  /// 登记一次在途请求。
  ModelStallTicket begin({
    required String provider,
    required String model,
    required String purpose,
  }) {
    final now = _clock();
    final id = _nextId++;
    _inflight[id] = _InFlight(
      id: id,
      provider: provider,
      model: model,
      purpose: purpose,
      startedAt: now,
      lastByteAt: now,
    );
    return ModelStallTicket._(this, id, provider, model, purpose);
  }

  void _noteBytes(int id, int bytes) {
    final entry = _inflight[id];
    if (entry == null) return;
    entry.lastByteAt = _clock();
    entry.bytes += bytes < 0 ? 0 : bytes;
    entry.reported = false;
  }

  void _end(int id) => _inflight.remove(id);

  /// 扫一遍：返回「超过 [threshold] 没有新字节且还没报过」的请求，并标记已报。
  ///
  /// 只在**这一次**跨过阈值时返回（收到新字节后重新计时），所以调用方按周期扫也不会
  /// 刷屏；「一直停滞」这种情况仍然每跨一次阈值报一次，不会被吞掉。
  List<ModelStallReport> scan({required Duration threshold}) {
    final now = _clock();
    final out = <ModelStallReport>[];
    for (final entry in _inflight.values) {
      final idle = now.difference(entry.lastByteAt);
      if (idle < threshold || entry.reported) continue;
      entry.reported = true;
      out.add(ModelStallReport(
        requestId: entry.id,
        provider: entry.provider,
        model: entry.model,
        purpose: entry.purpose,
        waited: idle,
        bytes: entry.bytes,
      ));
    }
    return out;
  }

  /// 扫描并把每一行 WARN 打出去（核心的周期任务调它）。
  ///
  /// 返回本次报出的条数（测试可观察「到底报没报」而不是靠日志猜）。
  int scanAndLog({required Duration threshold}) {
    final reports = scan(threshold: threshold);
    for (final report in reports) {
      debugPrint(report.describe());
    }
    return reports.length;
  }

  /// 仅测试用：清空在途表（用例之间不串味）。
  void resetForTests() => _inflight.clear();
}

/// 无头核心的周期任务：按 `core.health.model_stall_ms` 扫在途请求。
///
/// 周期**复用心跳周期**（D6：不另造第二个周期数）。
class ModelStallScanner {
  ModelStallScanner({
    required CoreHealthSettings settings,
    ModelStallWatch? watch,
  })  : _settings = settings,
        _watch = watch ?? ModelStallWatch.instance;

  final CoreHealthSettings _settings;
  final ModelStallWatch _watch;
  Timer? _timer;

  bool get isRunning => _timer != null;

  void start() {
    if (_timer != null) return;
    _timer = Timer.periodic(Duration(milliseconds: _settings.heartbeatIntervalMs), (_) {
      _watch.scanAndLog(threshold: Duration(milliseconds: _settings.modelStallMs));
    });
  }

  void stop() {
    _timer?.cancel();
    _timer = null;
  }
}
