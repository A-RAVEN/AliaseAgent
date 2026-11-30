// 模型流停滞探测器（change `core-health-watchdog` 任务 4.1 / D6）。
//
// 覆盖哪几件事（每件坏了都会红）：
//   1. 未到阈值**不报**（正常流式不误报）；
//   2. 超过阈值报一次，字段齐全：provider / model / 用途 / 已等待 / 已收字节；
//   3. 一直停滞不刷屏（每次跨阈值只报一次），但**收到新字节后重新计时**，再停住会再报；
//   4. 请求结束（onDone / 异常）后从在途表消失，永远不会被报成停滞；
//   5. WARN 行是「只归因、不中止」的措辞（v1 口径）；
//   6. 周期扫描器复用心跳周期（不另造第二个周期数），并能真的把 WARN 打出来。
import 'package:flutter/foundation.dart';
import 'package:flutter_test/flutter_test.dart';

import 'package:alias_agent/core/model_stall_watch.dart';
import 'package:alias_agent/models/app_config.dart';

void _obs(String label, Object? value) {
  // ignore: avoid_print
  print('[stall] $label: $value');
}

/// 可拨动的钟：探测器的时间全部走它（不用 sleep，测试稳定）。
class _Clock {
  _Clock(this.now);

  DateTime now;

  DateTime call() => now;

  void advance(int ms) => now = now.add(Duration(milliseconds: ms));
}

void main() {
  test('未到阈值不报（正常流式不误报）', () {
    final clock = _Clock(DateTime(2026, 11, 29, 22, 0, 0));
    final watch = ModelStallWatch(clock: clock.call);
    final ticket = watch.begin(
      provider: 'magpie',
      model: 'deepseek/deepseek-flash',
      purpose: kModelStallPurposeMain,
    );
    _obs('登记后在途数', watch.inFlightCount);
    expect(watch.inFlightCount, 1);

    // 每个 token 间隔 100ms，持续 5 秒：任何一次扫描都不该报。
    var reported = 0;
    for (var i = 0; i < 50; i++) {
      clock.advance(100);
      ticket.noteBytes(7);
      reported += watch.scan(threshold: const Duration(seconds: 60)).length;
    }

    _obs('正常流式期间报出次数', reported);
    expect(reported, 0, reason: 'token 间隔远低于阈值，不许误报');
    ticket.end();
  });

  test('超过阈值报一次，字段齐全（provider/model/用途/已等待/已收字节）', () {
    final clock = _Clock(DateTime(2026, 11, 29, 22, 0, 0));
    final watch = ModelStallWatch(clock: clock.call);
    final ticket = watch.begin(
      provider: 'magpie',
      model: 'deepseek-v4-flash',
      purpose: kModelStallPurposeMain,
    );
    ticket.noteBytes(120);

    // 阈值 60s：先走 59s（不报），再走 2s（报）。
    clock.advance(59000);
    _obs('59s 时报出', watch.scan(threshold: const Duration(seconds: 60)).length);
    expect(watch.scan(threshold: const Duration(seconds: 60)), isEmpty);

    clock.advance(2000);
    final reports = watch.scan(threshold: const Duration(seconds: 60));
    _obs('61s 时报出条数', reports.length);
    expect(reports, hasLength(1));
    final report = reports.single;
    _obs('报告字段', {
      'provider': report.provider,
      'model': report.model,
      'purpose': report.purpose,
      'waitedMs': report.waited.inMilliseconds,
      'bytes': report.bytes,
    });
    expect(report.provider, 'magpie');
    expect(report.model, 'deepseek-v4-flash');
    expect(report.purpose, kModelStallPurposeMain);
    expect(report.waited, const Duration(milliseconds: 61000));
    expect(report.bytes, 120);

    final line = report.describe();
    _obs('WARN 行', line);
    for (final anchor in const ['magpie', 'deepseek-v4-flash', kModelStallPurposeMain, '61000', '120']) {
      expect(line, contains(anchor), reason: 'WARN 行必须点名 $anchor');
    }
    expect(line, contains('WARN'));
    expect(line, contains('只归因'),
        reason: 'v1 口径：只归因、不中止，措辞要写出来');
    ticket.end();
  });

  test('一直停滞不刷屏；收到新字节后重新计时（再停住会再报）', () {
    final clock = _Clock(DateTime(2026, 11, 29, 22, 0, 0));
    final watch = ModelStallWatch(clock: clock.call);
    final ticket = watch.begin(
      provider: 'p',
      model: 'm',
      purpose: kModelStallPurposeMain,
    );

    clock.advance(61000);
    expect(watch.scan(threshold: const Duration(seconds: 60)), hasLength(1));
    // 同一个停滞段再扫三次：一条都不许多报（否则每 5 秒刷一行）。
    final spam = <int>[];
    for (var i = 0; i < 3; i++) {
      clock.advance(5000);
      spam.add(watch.scan(threshold: const Duration(seconds: 60)).length);
    }
    _obs('同一停滞段的额外报出', spam);
    expect(spam, everyElement(0), reason: '同一段停滞只报一次');

    // 来了新字节 ⇒ 重新计时：再走 61s 应该再报一次。
    ticket.noteBytes(3);
    clock.advance(61000);
    final again = watch.scan(threshold: const Duration(seconds: 60));
    _obs('恢复后再次停滞的报出条数', again.length);
    expect(again, hasLength(1));
    expect(again.single.bytes, 3);
    ticket.end();
  });

  test('请求结束后永远不会被报成停滞（含异常路径 end）', () {
    final clock = _Clock(DateTime(2026, 11, 29, 22, 0, 0));
    final watch = ModelStallWatch(clock: clock.call);
    final ticket = watch.begin(
      provider: 'p',
      model: 'm',
      purpose: kModelStallPurposeSummary,
    );
    ticket.end();
    // 幂等：重复 end 不出错、也不复活。
    ticket.end();
    clock.advance(120000);
    _obs('结束后在途数', watch.inFlightCount);
    expect(watch.inFlightCount, 0);
    expect(watch.scan(threshold: const Duration(seconds: 60)), isEmpty);
  });

  test('scanAndLog 把 WARN 打出来并返回条数（观察通道不是靠猜）', () {
    final clock = _Clock(DateTime(2026, 11, 29, 22, 0, 0));
    final watch = ModelStallWatch(clock: clock.call);
    final ticket = watch.begin(
      provider: 'magpie',
      model: 'deepseek/deepseek-flash',
      purpose: kModelStallPurposeReaction,
    );
    clock.advance(90000);

    final captured = <String>[];
    final original = debugPrint;
    debugPrint = (String? message, {int? wrapWidth}) {
      if (message != null) captured.add(message);
    };
    var count = 0;
    try {
      count = watch.scanAndLog(threshold: const Duration(seconds: 60));
    } finally {
      debugPrint = original;
    }

    _obs('scanAndLog 返回', count);
    _obs('打出的日志', captured);
    expect(count, 1);
    expect(captured, hasLength(1));
    expect(captured.single, contains(kModelStallPurposeReaction));
    ticket.end();
  });

  test('周期扫描器复用心跳周期，并在有界时间内打出 WARN', () async {
    // 心跳周期 40ms（真实计时，不引入 fake_async 依赖）：停滞阈值 60ms。
    const settings = CoreHealthSettings(heartbeatIntervalMs: 40, modelStallMs: 60);
    expect(settings.heartbeatIntervalMs, 40);
    final watch = ModelStallWatch();
    final ticket = watch.begin(
      provider: 'magpie',
      model: 'm',
      purpose: kModelStallPurposeMain,
    );

    final captured = <String>[];
    final original = debugPrint;
    debugPrint = (String? message, {int? wrapWidth}) {
      if (message != null) captured.add(message);
    };
    final scanner = ModelStallScanner(settings: settings, watch: watch);
    try {
      expect(scanner.isRunning, isFalse);
      scanner.start();
      expect(scanner.isRunning, isTrue);
      final deadline = DateTime.now().add(const Duration(seconds: 3));
      while (captured.isEmpty && DateTime.now().isBefore(deadline)) {
        await Future<void>.delayed(const Duration(milliseconds: 20));
      }
    } finally {
      scanner.stop();
      debugPrint = original;
      ticket.end();
    }

    _obs('周期扫描打出的 WARN', captured);
    expect(captured, isNotEmpty, reason: '有界时间内必须打出停滞 WARN');
    expect(captured.first, contains('模型流停滞'));
    expect(scanner.isRunning, isFalse);
  });
}
