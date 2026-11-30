@Tags(['live'])
library;

// change `browser-headless-panel` 任务 8.1 / 8.2 的 live 入口（无头核心形态）。
//
// 本用例**不需要窗口**：真 HeadlessCore + 真 sidecar.dll + 真模型 + 真 headless Edge，
// 通过 `agent.send` RPC 驱动多步浏览。所以它不像旧 `browser_live_test.dart` 那样依赖
// `-d windows` 与 Flutter 界面。
//
// 跑法（窗口版规范位置；设备态运行不涉及本 change 的行为）：
//   flutter test --tags live --run-skipped integration_test/browser_headless_live_test.dart -d windows
// 无窗口跑法（推荐，测试本体不带任何 Flutter UI）：
//   flutter test --tags live --run-skipped test/live/browser_headless_live_test.dart
//
// 测试本体只有一份：`integration_test/browser_headless_live_support.dart`。
import 'package:flutter_test/flutter_test.dart';

import 'browser_headless_live_support.dart';

void main() => runBrowserHeadlessLiveSuite();
