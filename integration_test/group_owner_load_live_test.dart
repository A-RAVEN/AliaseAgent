@Tags(['live'])
library;

// 群主负载遵循率 live 入口（change `persistent-group-owner` 11.7）。
//
// 设备态入口（live 自带临时窗口）：
//   flutter test --tags live --run-skipped integration_test/group_owner_load_live_test.dart -d windows
//
// 测试本体只有一份：`group_owner_live_support.dart` 的 runGroupOwnerLoadLiveSuite。
import 'package:flutter_test/flutter_test.dart';

import 'group_owner_live_support.dart';

void main() => runGroupOwnerLoadLiveSuite();
