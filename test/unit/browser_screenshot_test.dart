// 单元测试（change `browser-headless-panel` 任务 5.5）：
//   ① 截图配置键解析：有值 / 缺块 / 超范围 / 非整数 → 缺省回落，且写回配置不丢键；
//   ② `browser.screenshot` 的 handle 构造：群成员 `G::m1`、单聊 sessionId、部分身份
//      回落 sessionId（与 spec/design D2 的构造规则逐字对应）；
//   ③ RPC 注册一致性：`kCoreRpcMethodNames` 的每个名字都在 `_registerMethods` 的
//      handlers 映射里（漏注册会在核心启动时抛 StateError —— 这条在单测层面先红）。
//
// 断言前打印实际值（TESTING.md §3.1：失败要能归因）。
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';

import 'package:alias_agent/core/headless_core.dart';
import 'package:alias_agent/models/app_config.dart';
import 'package:alias_agent/models/group_member.dart';

void _obs(String label, Object? value) {
  // ignore: avoid_print
  print('[OBS] $label: $value');
}

Map<String, dynamic> _configWithScreenshot(Map<String, dynamic> shot) => {
      'version': 1,
      'browser': {'screenshot': shot},
    };

void main() {
  setUp(AppConfig.resetBrowserScreenshotReportForTests);

  group('截图配置键解析（browser.screenshot.*）', () {
    test('缺块 ⇒ 三个缺省值（spike 实测：60 / 1280 / 1000）', () {
      final config = AppConfig.fromJson({'version': 1});
      _obs('缺省 quality/max_width/interval_ms', [
        config.browserScreenshotQuality,
        config.browserScreenshotMaxWidth,
        config.browserScreenshotIntervalMs,
      ]);
      expect(config.browserScreenshotQuality, AppConfig.kDefaultBrowserScreenshotQuality);
      expect(config.browserScreenshotMaxWidth, AppConfig.kDefaultBrowserScreenshotMaxWidth);
      expect(config.browserScreenshotIntervalMs,
          AppConfig.kDefaultBrowserScreenshotIntervalMs);
      expect(AppConfig.kDefaultBrowserScreenshotQuality, 60);
      expect(AppConfig.kDefaultBrowserScreenshotMaxWidth, 1280);
      expect(AppConfig.kDefaultBrowserScreenshotIntervalMs, 1000);
    });

    test('合法值原样生效（质量 42 / 宽 800 / 间隔 500）', () {
      final config = AppConfig.fromJson(
          _configWithScreenshot({'quality': 42, 'max_width': 800, 'interval_ms': 500}));
      _obs('解析结果', [
        config.browserScreenshotQuality,
        config.browserScreenshotMaxWidth,
        config.browserScreenshotIntervalMs,
      ]);
      expect(config.browserScreenshotQuality, 42);
      expect(config.browserScreenshotMaxWidth, 800);
      expect(config.browserScreenshotIntervalMs, 500);
    });

    test('超范围 / 非整数逐键回落缺省（quality 1–100 是 JPEG 硬限）', () {
      final config = AppConfig.fromJson(_configWithScreenshot({
        'quality': 0, // 低于 1
        'max_width': 0, // 非正整数
        'interval_ms': 10, // 低于 250ms 预览下限
      }));
      _obs('越界回落', [
        config.browserScreenshotQuality,
        config.browserScreenshotMaxWidth,
        config.browserScreenshotIntervalMs,
      ]);
      expect(config.browserScreenshotQuality, AppConfig.kDefaultBrowserScreenshotQuality);
      expect(config.browserScreenshotMaxWidth, AppConfig.kDefaultBrowserScreenshotMaxWidth);
      expect(config.browserScreenshotIntervalMs,
          AppConfig.kDefaultBrowserScreenshotIntervalMs);

      AppConfig.resetBrowserScreenshotReportForTests();
      final weird = AppConfig.fromJson(_configWithScreenshot({
        'quality': '60',
        'max_width': -3,
        'interval_ms': 250.5,
      }));
      _obs('非整数回落', [
        weird.browserScreenshotQuality,
        weird.browserScreenshotMaxWidth,
        weird.browserScreenshotIntervalMs,
      ]);
      expect(weird.browserScreenshotQuality, AppConfig.kDefaultBrowserScreenshotQuality);
      expect(weird.browserScreenshotMaxWidth, AppConfig.kDefaultBrowserScreenshotMaxWidth);
      expect(weird.browserScreenshotIntervalMs,
          AppConfig.kDefaultBrowserScreenshotIntervalMs);
    });

    test('边界值全部合法（quality 1/100、max_width 1、interval_ms 250）', () {
      final low = AppConfig.fromJson(_configWithScreenshot(
          {'quality': 1, 'max_width': 1, 'interval_ms': 250}));
      _obs('下边界', [
        low.browserScreenshotQuality,
        low.browserScreenshotMaxWidth,
        low.browserScreenshotIntervalMs,
      ]);
      expect(low.browserScreenshotQuality, 1);
      expect(low.browserScreenshotMaxWidth, 1);
      expect(low.browserScreenshotIntervalMs, 250);

      final high = AppConfig.fromJson(_configWithScreenshot({'quality': 100}));
      expect(high.browserScreenshotQuality, 100);
    });

    test('toJson 总是写回 browser.screenshot 块（config.save 整份覆盖不丢键）', () {
      final config = AppConfig.fromJson(
          _configWithScreenshot({'quality': 70, 'max_width': 900, 'interval_ms': 2000}));
      final json = config.toJson();
      _obs('写回块', json['browser']);
      expect(json['browser'], {
        'screenshot': {'quality': 70, 'max_width': 900, 'interval_ms': 2000},
      });

      // copyWith 保留（模板保存 / provider 保存走的是 copyWith + 整份 save）。
      final copied = config.copyWith(toolParallelMax: 2);
      expect(copied.browserScreenshotQuality, 70);
      expect(copied.browserScreenshotMaxWidth, 900);
      expect(copied.browserScreenshotIntervalMs, 2000);
    });
  });

  group('handle 构造（GroupMember.memberHandle 复用，不发明映射）', () {
    test('单聊：只有 sessionId ⇒ handle = sessionId', () {
      expect(browserScreenshotHandle(sessionId: 'session-1'), 'session-1');
      _obs('单聊 handle', browserScreenshotHandle(sessionId: 'session-1'));
    });

    test('群成员：groupId+memberId 齐全 ⇒ G::m1（与 memberHandle 同一函数）', () {
      final handle = browserScreenshotHandle(
          sessionId: 'G', groupId: 'G', memberId: 'm1');
      _obs('成员 handle', handle);
      expect(handle, 'G::m1');
      expect(handle, GroupMember.memberHandle('G', 'm1'));
      // MUST NOT 把组 id 当成员 context 名。
      expect(handle, isNot('G'));
    });

    test('部分身份不齐全 ⇒ 回落 sessionId（按 spec 的构造规则逐字执行）', () {
      expect(browserScreenshotHandle(sessionId: 's', groupId: 'G'), 's');
      expect(browserScreenshotHandle(sessionId: 'G', groupId: 'G', memberId: ''), 'G');
      expect(browserScreenshotHandle(sessionId: 's', memberId: 'm1'), 's');
    });

    test('两个成员句柄不同（路由不串的前提）', () {
      final m1 = browserScreenshotHandle(sessionId: 'G', groupId: 'G', memberId: 'm1');
      final m2 = browserScreenshotHandle(sessionId: 'G', groupId: 'G', memberId: 'm2');
      _obs('m1/m2 handle', [m1, m2]);
      expect(m1, isNot(m2));
    });
  });

  group('RPC 注册一致性（browser.screenshot）', () {
    test('清单含 browser.screenshot，且每个清单方法都在 _registerMethods 里注册', () {
      _obs('kCoreRpcMethodNames', kCoreRpcMethodNames);
      expect(kCoreRpcMethodNames, contains('browser.screenshot'));

      // 运行时真守：核心启动时 `_registerMethods` 对清单逐个查 handlers，缺实现抛
      // StateError（由 test/integration/web_core_rpc_test 的 core.rpcMethods 断言兜住）。
      // 单测这一层先做源码核对：清单里的每个名字都必须作为 handlers 映射的键出现。
      final source = File('lib/core/headless_core.dart').readAsStringSync();
      final start = source.indexOf('void _registerMethods() {');
      final end = source.indexOf('for (final name in kCoreRpcMethodNames)', start);
      expect(start, greaterThanOrEqualTo(0), reason: '_registerMethods 必须存在');
      expect(end, greaterThan(start), reason: '找不到注册循环起点');
      final region = source.substring(start, end);
      final missing =
          kCoreRpcMethodNames.where((name) => !region.contains("'$name':")).toList();
      _obs('清单里但 _registerMethods 未注册', missing);
      expect(missing, isEmpty,
          reason: '这些清单方法没有 handlers 实现（运行时会抛 StateError）：$missing');
    });
  });
}
