@Tags(['live'])
library;

// 并行反应的真实模型 live 入口（change `group-parallel-reactions` 任务 5.1）。
//
// 规范入口：`flutter test --tags live --run-skipped integration_test/group_parallel_live_test.dart -d windows`
//
// 测试本体只有一份：`integration_test/group_parallel_live_support.dart`（suite）。
// 无窗口镜像入口：`test/live/group_parallel_live_test.dart`（同一个 suite）。
//
// 跑完必须用 `read_image` 读 `test/live_visual/group_parallel_live.png` 做视觉验收：
// 截图应在链运行期间捕获「至少两名成员同时在跑」（两张绿点 + 「正在反应…」）。
import 'package:flutter_test/flutter_test.dart';

import 'group_parallel_live_support.dart';

void main() => runGroupParallelLiveSuite();
