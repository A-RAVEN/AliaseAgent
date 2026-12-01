@Tags(['live'])
library;

// 群主路由的**真实模型** live 入口（change `group-smart-routing` 任务 5.1）。
//
// 设备态入口（会拉窗口，受「不许擅自开应用窗口」约束，默认不用）：
//   flutter test --tags live --run-skipped integration_test/group_owner_routing_live_test.dart -d windows
//
// 无窗口跑法（本仓库推荐）：
//   flutter test --tags live --run-skipped test/live/group_owner_routing_live_test.dart
//
// 测试本体只有一份：`group_owner_live_support.dart` 的 runGroupOwnerRoutingLiveSuite。
import 'package:flutter_test/flutter_test.dart';

import 'group_owner_live_support.dart';

void main() => runGroupOwnerRoutingLiveSuite();
