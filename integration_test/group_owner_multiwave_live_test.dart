@Tags(['live'])
library;

// 群主端到端多波对话 live 入口（change `persistent-group-owner` 11.7b）。
//
//   flutter test --tags live --run-skipped integration_test/group_owner_multiwave_live_test.dart -d windows
//
// 测试本体只有一份：`group_owner_live_support.dart` 的 runGroupOwnerMultiwaveLiveSuite。
import 'package:flutter_test/flutter_test.dart';

import 'group_owner_live_support.dart';

void main() => runGroupOwnerMultiwaveLiveSuite();
