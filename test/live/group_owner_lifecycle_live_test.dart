@Tags(['live'])
library;

// 群主降级与生命周期 live 的**无窗口**入口（change `group-smart-routing` 任务 5.2）。
//
// 无窗口跑法：
//   flutter test --tags live --run-skipped test/live/group_owner_lifecycle_live_test.dart
//
// 测试本体只有一份：`integration_test/group_owner_live_support.dart`。
import 'package:flutter_test/flutter_test.dart';

import '../../integration_test/group_owner_live_support.dart';

void main() => runGroupOwnerLifecycleLiveSuite();
