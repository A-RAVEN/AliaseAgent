@Tags(['live'])
library;

// change `browser-headless-panel` 任务 8.1 / 8.2 的**无窗口** live 入口。
//
// 与 `test/live/web_core_shim_live_test.dart` 同一理由：`flutter test` 会把
// `integration_test/` 下的文件按设备测试处理（要求 `-d`、会拉起应用窗口），而本用例
// 是纯无头核心（真 sidecar + 真模型 + headless Edge），不需要也不该开窗。测试本体
// 只有一份：`integration_test/browser_headless_live_support.dart`。
//
//   flutter test --tags live --run-skipped test/live/browser_headless_live_test.dart
import 'package:flutter_test/flutter_test.dart';

import '../../integration_test/browser_headless_live_support.dart';

void main() => runBrowserHeadlessLiveSuite();
