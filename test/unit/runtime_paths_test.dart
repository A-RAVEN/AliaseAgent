import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:alias_agent/core/core_cli.dart';
import 'package:alias_agent/core/headless_core.dart';
import 'package:alias_agent/models/app_config.dart';
import 'package:alias_agent/services/config_service.dart';
import 'package:alias_agent/services/runtime_paths.dart';
import 'package:alias_agent/services/sidecar_bridge.dart';
import 'package:alias_agent/services/tool_bootstrap.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:path/path.dart' as p;

import '../integration/helpers/fake_sidecar.dart';

void main() {
  late Directory fixture;
  late String home;
  late Map<String, String> env;

  setUp(() {
    fixture = Directory(
      RuntimePaths.current.workspace,
    ).createTempSync('paths-');
    home = p.join(fixture.path, 'home');
    Directory(home).createSync();
    env = {'USERPROFILE': home, 'HOME': home};
  });

  test('source dev and packaged daily resolve separate data and ports', () {
    final program = Directory(p.join(fixture.path, 'program'))..createSync();
    final oldConfig = File(p.join(home, '.aliasagent', 'config.json'));
    oldConfig.parent.createSync();
    oldConfig.writeAsStringSync('{"version":1}');
    final daily = RuntimePaths.resolve(
      environment: {...env, 'ALIASAGENT_PROGRAM_ROOT': program.path},
    );
    final dev = RuntimePaths.resolve(
      defaultProfile: RuntimeProfile.dev,
      environment: env,
    );
    expect(daily.dataRoot, oldConfig.parent.path);
    expect(daily.defaultPort, 16705);
    expect(
      ConfigService.load(configPath: oldConfig.path).status,
      ConfigStatus.ok,
    );
    expect(dev.dataRoot, p.join(home, '.aliasagent-dev'));
    expect(dev.workspace, p.join(dev.dataRoot, 'workspace'));
    expect(dev.defaultPort, 16706);
    expect(dev.codexHome, p.join(dev.dataRoot, 'codex'));
    expect(dev.codexAccountHome, p.join(home, '.codex'));
    expect(daily.codexAccountHome, dev.codexAccountHome);
  });

  test('only interactive Codex uses the configured native home', () {
    final native = p.join(home, 'custom-codex');
    final environment = {...env, 'CODEX_HOME': native};
    final parent = Directory(p.join(fixture.path, 'test-parent'))..createSync();
    for (final profile in ['daily', 'dev', 'test']) {
      final runtime = RuntimePaths.resolve(
        profile: profile,
        environment: environment,
        testParent: profile == 'test' ? parent.path : null,
      );
      try {
        expect(
          runtime.codexAccountHome,
          profile == 'test' ? runtime.codexHome : native,
        );
        if (profile != 'daily') {
          expect(runtime.subprocessEnvironment['CODEX_HOME'], isNot(native));
        }
      } finally {
        runtime.dispose();
      }
    }
  });

  test('invalid profile and paths fail before a database can be created', () {
    expect(() => parseCoreArgs(['--profile', 'staging']), throwsException);
    expect(
      () => RuntimePaths.resolve(
        profile: 'test',
        testParent: '.',
        environment: env,
      ),
      throwsFormatException,
    );
    expect(
      () => RuntimePaths.resolve(
        profile: 'dev',
        environment: {
          ...env,
          'ALIASAGENT_PROFILE': 'dev',
          'ALIASAGENT_DATA_ROOT': p.join(home, 'missing', '..', '.aliasagent'),
        },
      ),
      throwsFormatException,
    );
    expect(Directory(p.join(home, '.aliasagent')).existsSync(), isFalse);
  });

  test(
    'daily Flutter finds its runner-adjacent DLL from another directory',
    () {
      final runner = Directory(p.join(fixture.path, 'flutter-runner'))
        ..createSync();
      final dll = File(p.join(runner.path, 'sidecar.dll'))..createSync();
      final daily = RuntimePaths.resolve(environment: env);
      expect(
        SidecarBridge.windowsLibraryPath(
          daily,
          workingDirectory: fixture.path,
          executable: p.join(runner.path, 'alias_agent.exe'),
        ),
        dll.path,
      );
      expect(
        SidecarBridge.windowsLibraryPath(
          daily,
          workingDirectory: fixture.path,
          executable: p.join(runner.path, 'dart.exe'),
        ),
        p.join(fixture.path, 'sidecar.dll'),
      );
    final pointer = File(p.join(fixture.path, 'build', 'dev-native', 'current.txt'));
    pointer.parent.createSync(recursive: true);
    final revision = 'a' * 64;
    pointer.writeAsStringSync(revision);
    expect(
      SidecarBridge.windowsLibraryPath(
        daily,
        workingDirectory: fixture.path,
        executable: p.join(runner.path, 'dart.exe'),
      ),
      p.join(pointer.parent.path, revision, 'sidecar.dll'),
    );
    },
    skip: !Platform.isWindows,
  );

  test('junction to the daily data root is rejected', () {
    final daily = Directory(p.join(home, '.aliasagent'))..createSync();
    final alias = p.join(fixture.path, 'daily-alias');
    final junction = Process.runSync('cmd', [
      '/c',
      'mklink',
      '/J',
      alias,
      daily.path,
    ]);
    expect(junction.exitCode, 0, reason: '${junction.stderr}');
    try {
      expect(
        () => RuntimePaths.resolve(
          profile: 'test',
          testParent: alias,
          environment: env,
        ),
        throwsFormatException,
      );
      expect(daily.listSync(), isEmpty);
    } finally {
      Directory(alias).deleteSync();
    }
  }, skip: !Platform.isWindows);

  test('test roots under a shared parent only clean their own state', () {
    final parent = Directory(p.join(fixture.path, 'parent'))..createSync();
    final marker = File(p.join(parent.path, 'parent-marker'))
      ..writeAsStringSync('parent');
    final one = RuntimePaths.resolve(
      profile: 'test',
      testParent: parent.path,
      environment: env,
    );
    final two = RuntimePaths.resolve(
      profile: 'test',
      testParent: parent.path,
      environment: env,
    );
    final first = File(p.join(one.dataRoot, 'marker'))
      ..writeAsStringSync('one');
    final second = File(p.join(two.dataRoot, 'marker'))
      ..writeAsStringSync('two');
    expect(one.dataRoot, isNot(two.dataRoot));
    one.dispose();
    expect(first.existsSync(), isFalse);
    second.writeAsStringSync('-continues', mode: FileMode.append);
    expect(second.readAsStringSync(), 'two-continues');
    expect(marker.readAsStringSync(), 'parent');
    two.dispose();
    expect(second.existsSync(), isFalse);
    expect(marker.existsSync(), isTrue);
  });

  test(
    'a database hardlink cannot share a daily data file',
    () {
      final daily = Directory(p.join(home, '.aliasagent'))..createSync();
      final dev = Directory(p.join(home, '.aliasagent-dev'))..createSync();
      final database = File(p.join(daily.path, 'aliasagent.db'));
      database.writeAsStringSync('daily database marker');
      final link = p.join(dev.path, 'aliasagent.db');
      final linked = Process.runSync('cmd', [
        '/c',
        'mklink',
        '/H',
        link,
        database.path,
      ]);
      expect(linked.exitCode, 0, reason: '${linked.stderr}');
      final runtime = RuntimePaths.resolve(profile: 'dev', environment: env);
      expect(runtime.activate, throwsFormatException);
      expect(database.readAsStringSync(), 'daily database marker');
    },
    skip: !Platform.isWindows,
  );

  test('core responds while optional tool discovery is pending', () async {
    final pending = Completer<ToolBootstrapResult>();
    final core = await buildHeadlessCore(
      config: const AppConfig(version: 1),
      sidecar: FakeSidecar(),
      bootstrapTools: () => pending.future,
      deferToolBootstrap: true,
    ).timeout(const Duration(seconds: 5));
    try {
      await core.start();
      final ws = await WebSocket.connect(core.websocketUrl.toString());
      try {
        ws.add('{"jsonrpc":"2.0","id":1,"method":"core.ping"}');
        final reply = jsonDecode(
          await ws.first.timeout(const Duration(seconds: 5)) as String,
        );
        expect(reply['result']['ok'], isTrue);
        expect(pending.isCompleted, isFalse);
      } finally {
        await ws.close();
      }
    } finally {
      pending.complete(
        const ToolBootstrapResult(
          browserAvailable: false,
          searchProviderNames: [],
          skillNoticeLines: [],
          skillFailureNotice: null,
        ),
      );
      await core.stop();
    }
  });

  test(
    'first failing FFI call initializes logging in the test profile',
    () async {
      final log = File(p.join(ConfigService.configDir, 'logs', 'sidecar.log'));
      expect(log.existsSync(), isFalse);
      await expectLater(
        SidecarBridge.instance.ensureContext('no-session'),
        throwsA(isA<StateError>()),
      );
      expect(log.existsSync(), isTrue);
      expect(
        log.readAsLinesSync().first,
        contains('create_context: reserved context name'),
      );
      expect(RuntimePaths.current.profile, RuntimeProfile.test);
    },
    skip: !Platform.isWindows,
  );
}
