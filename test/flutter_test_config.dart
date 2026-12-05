import 'dart:async';
import 'dart:io';

import 'package:alias_agent/services/database_service.dart';
import 'package:alias_agent/services/runtime_paths.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:path/path.dart' as p;

Future<void> testExecutable(FutureOr<void> Function() testMain) async {
  final runtime = RuntimePaths.resolve(
    profile: 'test',
    testParent:
        Platform.environment['ALIASAGENT_TEST_PARENT'] ??
        Directory.systemTemp.path,
  );
  try {
    runtime.activate(testToolDirectory: _flutterDartDirectory());
    final dailyCanary = Directory(p.join(runtime.dataRoot, 'daily-canary'))
      ..createSync();
    for (final name in ['config.json', 'aliasagent.db', 'core.lock']) {
      File(p.join(dailyCanary.path, name)).writeAsStringSync('fixture $name');
    }
    final liveSource = Platform.environment['ALIASAGENT_LIVE_CONFIG'];
    if (liveSource != null) {
      final path = RuntimePaths.canonicalPath(liveSource);
      for (final name in ['.aliasagent', '.aliasagent-dev']) {
        RuntimePaths.rejectOverlap(
          path,
          RuntimePaths.canonicalPath(p.join(runtime.userHome, name)),
          'live provider configuration',
        );
      }
      File(path).copySync(p.join(runtime.dataRoot, 'config.json'));
    }
    final codexSource = Platform.environment['ALIASAGENT_LIVE_CODEX_HOME'];
    if (codexSource != null) {
      final path =
          RuntimePaths.canonicalPath(p.join(codexSource, 'auth.json'));
      for (final daily in [
        p.join(runtime.userHome, '.codex'),
        p.join(runtime.userHome, '.aliasagent'),
        Platform.environment['CODEX_HOME'],
      ]) {
        if (daily == null || daily.trim().isEmpty) continue;
        RuntimePaths.rejectOverlap(
          path,
          RuntimePaths.canonicalPath(daily),
          'live Codex credential source',
        );
      }
      Directory(runtime.codexHome).createSync(recursive: true);
      File(path).copySync(p.join(runtime.codexHome, 'auth.json'));
    }
    tearDownAll(() async {
      await DatabaseService.close();
      runtime.dispose();
    });
    await testMain();
  } catch (_) {
    runtime.dispose();
    rethrow;
  }
}

String? _flutterDartDirectory() {
  if (p.basenameWithoutExtension(Platform.resolvedExecutable) != 'flutter_tester') {
    return null;
  }
  var directory = p.dirname(Platform.resolvedExecutable);
  while (true) {
    final sdkBin = p.join(directory, 'dart-sdk', 'bin');
    if (File(p.join(sdkBin, Platform.isWindows ? 'dart.exe' : 'dart')).existsSync()) {
      return sdkBin;
    }
    final parent = p.dirname(directory);
    if (parent == directory) return null;
    directory = parent;
  }
}
