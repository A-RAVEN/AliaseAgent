@Tags(['live'])
library;

// 真实事故群状态回放 live 入口（change `persistent-group-owner` 11.7a）。
//
// 夹具：E:\Temp\fddfb996-replay\aliasagent.db（用户事故群库副本；先 Copy-Item）。
//   flutter test --tags live --run-skipped integration_test/group_owner_replay_live_test.dart -d windows
//
// 测试本体只有一份：`group_owner_live_support.dart` 的 runGroupOwnerReplayLiveSuite。
import 'package:flutter_test/flutter_test.dart';

import 'group_owner_live_support.dart';

void main() => runGroupOwnerReplayLiveSuite();
