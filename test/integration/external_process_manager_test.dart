import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:path/path.dart' as p;

import 'package:alias_agent/models/provider_config.dart';
import 'package:alias_agent/services/external/codex_locator.dart';
import 'package:alias_agent/services/external/process_manager.dart';

/// App Server 进程管理（change `add-external-harness-agent` 任务 3.2 / design D2、D9）。
///
/// 用真实子进程（假 App Server 夹具）验证：懒启动与「一个成员一个进程」、并发 ensure
/// 不重复拉起、销毁杀进程树不留孤儿、启动失败可归因、MSIX 路径每次现解析。
void main() {
  late Directory dir;
  late String fixture;
  late List<int> spawnedPids;

  setUp(() {
    dir = Directory.systemTemp.createTempSync('app_server_pm_');
    fixture = p.join(Directory.current.path, 'test', 'integration', 'fixtures',
        'fake_codex_app_server.dart');
    expect(File(fixture).existsSync(), isTrue);
    spawnedPids = <int>[];
  });

  tearDown(() async {
    for (final pid in spawnedPids) {
      try {
        await Process.run('taskkill', ['/PID', '$pid', '/T', '/F']);
      } catch (_) {}
    }
    try {
      if (dir.existsSync()) dir.deleteSync(recursive: true);
    } catch (_) {}
  });

  void obs(String line) {
    // ignore: avoid_print
    print('  [OBS] $line');
  }

  String makeWrapper(String name, {String? body}) {
    final wrapper = File(p.join(dir.path, name));
    wrapper.writeAsStringSync(body ??
        '@echo off\r\n'
            'dart "$fixture" %*\r\n');
    return wrapper.path;
  }

  ProviderConfig codexProvider(String command,
          {int startupTimeoutMs = 20000, int shutdownTimeoutMs = 2000}) =>
      ProviderConfig(
        apiKey: '',
        baseUrl: '',
        kind: 'codex',
        command: command,
        startupTimeoutMs: startupTimeoutMs,
        shutdownTimeoutMs: shutdownTimeoutMs,
      );

  Future<bool> isAlive(int pid) async {
    final result = await Process.run('powershell.exe', [
      '-NoProfile',
      '-NonInteractive',
      '-Command',
      '(Get-Process -Id $pid -ErrorAction SilentlyContinue) -ne \$null',
    ]);
    return '${result.stdout}'.trim().toLowerCase() == 'true';
  }

  Future<int> waitForPidFile(File file,
      {Duration timeout = const Duration(seconds: 20)}) async {
    final deadline = DateTime.now().add(timeout);
    while (DateTime.now().isBefore(deadline)) {
      if (file.existsSync()) {
        final text = file.readAsStringSync().trim();
        final pid = int.tryParse(text);
        if (pid != null && pid > 0) return pid;
      }
      await Future<void>.delayed(const Duration(milliseconds: 50));
    }
    fail('等待子进程 pid 文件超时：${file.path}');
  }

  test('懒启动 + 一个成员一个进程：重复 ensure / 并发 ensure 都复用同一进程', () async {
    final wrapper = makeWrapper('codex.cmd');
    final log = File(p.join(dir.path, 'requests.jsonl'));
    final manager = AppServerProcessManager(
      label: 'g::m',
      providerName: 'codex-local',
      provider: codexProvider(wrapper),
    );
    spawnedPids.add(manager.pid ?? 0);

    final started = DateTime.now();
    final first = await manager.ensureStarted(
      workspace: dir.path,
      environment: {'FAKE_CODEX_LOG': log.path},
    );
    final firstPid = manager.pid!;
    spawnedPids.add(firstPid);
    obs('首次启动 pid=$firstPid，耗时 ${DateTime.now().difference(started).inMilliseconds}ms');

    final second = await manager.ensureStarted(workspace: dir.path);
    expect(identical(first, second), isTrue);
    expect(manager.pid, firstPid, reason: '同一成员的第二轮必须复用同一进程');

    // 并发 ensure：两个调用同时到达时也只能起一个进程。
    final manager2 = AppServerProcessManager(
      label: 'g::m2',
      providerName: 'codex-local',
      provider: codexProvider(wrapper),
    );
    final both = await Future.wait([
      manager2.ensureStarted(
          workspace: dir.path, environment: {'FAKE_CODEX_LOG': log.path}),
      manager2.ensureStarted(
          workspace: dir.path, environment: {'FAKE_CODEX_LOG': log.path}),
    ]);
    expect(identical(both[0], both[1]), isTrue);
    spawnedPids.add(manager2.pid ?? 0);
    final initializeCount = log
        .readAsLinesSync()
        .map((line) => jsonDecode(line) as Map<String, dynamic>)
        .where((e) => e['direction'] == 'in')
        .where((e) => (e['payload'] as Map)['method'] == 'initialize')
        .length;
    obs('两个 manager 的 pid=${firstPid} / ${manager2.pid}；'
        '两个进程收到的 initialize 总次数=$initializeCount');
    expect(manager2.pid, isNot(firstPid), reason: '两个成员 = 两个独立进程');
    expect(initializeCount, 2, reason: '同一成员并发 ensure 不许重复拉起进程');

    await manager.dispose();
    await manager2.dispose();
    expect(manager.isRunning, isFalse);
    obs('dispose 后父进程存活=${await isAlive(firstPid)}');
    expect(await isAlive(firstPid), isFalse);
  });

  test('销毁杀进程树：成员进程自己起的子进程也不留孤儿', () async {
    final wrapper = makeWrapper('codex.cmd');
    final childPidFile = File(p.join(dir.path, 'child.pid'));
    final manager = AppServerProcessManager(
      label: 'g::tree',
      providerName: 'codex-local',
      provider: codexProvider(wrapper),
    );
    final client = await manager.ensureStarted(
      workspace: dir.path,
      environment: {'FAKE_CODEX_CHILD_PID_FILE': childPidFile.path},
    );
    final parentPid = manager.pid!;
    final childPid = await waitForPidFile(childPidFile);
    spawnedPids.addAll([parentPid, childPid]);
    obs('父 pid=$parentPid，子 pid=$childPid；进程树已建立');
    expect(await isAlive(parentPid), isTrue);
    expect(await isAlive(childPid), isTrue);

    final stoppedAt = DateTime.now();
    await manager.dispose();
    final elapsed = DateTime.now().difference(stoppedAt);
    obs('dispose 耗时 ${elapsed.inMilliseconds}ms；'
        '父存活=${await isAlive(parentPid)} 子存活=${await isAlive(childPid)}');
    expect(await isAlive(parentPid), isFalse, reason: '父进程必须被关闭');
    expect(await isAlive(childPid), isFalse, reason: '子进程不许留成孤儿');
    expect(elapsed.inMilliseconds, lessThan(2000 + 15000),
        reason: '关闭耗时应在上限（shutdown_timeout + 合理余量）内');
    obs('client 已关闭=${client.isClosed}');
    expect(client.isClosed, isTrue);
  });

  test('后代快照不可用：父进程仍存活时按 root pid 杀整棵树，不留孤儿', () async {
    final wrapper = makeWrapper('codex.cmd');
    final childPidFile = File(p.join(dir.path, 'child.pid'));
    var snapshotCalls = 0;
    final manager = AppServerProcessManager(
      label: 'g::tree-snapshot-unavailable',
      providerName: 'codex-local',
      provider: codexProvider(wrapper),
      // 模拟高并发下 Windows Get-CimInstance 超时：快照不可用（null）。
      descendantSnapshot: (int rootPid) async {
        snapshotCalls++;
        obs('注入快照不可用（root pid=$rootPid）');
        return null;
      },
    );
    final client = await manager.ensureStarted(
      workspace: dir.path,
      environment: {'FAKE_CODEX_CHILD_PID_FILE': childPidFile.path},
    );
    final parentPid = manager.pid!;
    final childPid = await waitForPidFile(childPidFile);
    spawnedPids.addAll([parentPid, childPid]);
    obs('父 pid=$parentPid，子 pid=$childPid；本次快照返回 null');

    final stoppedAt = DateTime.now();
    await manager.dispose();
    final elapsed = DateTime.now().difference(stoppedAt);
    final parentAlive = await isAlive(parentPid);
    final childAlive = await isAlive(childPid);
    obs('快照失败时 dispose 耗时 ${elapsed.inMilliseconds}ms；'
        '父存活=$parentAlive 子存活=$childAlive snapshotCalls=$snapshotCalls');
    expect(snapshotCalls, 1, reason: '每个实例只取一次后代快照');
    expect(parentAlive, isFalse, reason: '父进程必须被关闭');
    expect(childAlive, isFalse,
        reason: '快照失败时不得先优雅关闭父进程，必须按 root pid 杀整棵树');
    expect(elapsed.inMilliseconds, lessThan(2000 + 15000),
        reason: '关闭耗时应在上限（shutdown_timeout + 合理余量）内');
    obs('client 已关闭=${client.isClosed}');
    expect(client.isClosed, isTrue);
  });

  test('启动失败可归因：命令的 --version 失败时点名 provider / 命令 / 退出码与输出', () async {
    final bad = makeWrapper('bad-codex.cmd',
        body: '@echo off\r\n'
            'echo boom-from-codex 1>&2\r\n'
            'exit /b 3\r\n');
    final manager = AppServerProcessManager(
      label: 'g::bad',
      providerName: 'codex-broken',
      provider: codexProvider(bad, startupTimeoutMs: 2000),
    );
    Object? error;
    try {
      await manager.ensureStarted(workspace: dir.path);
    } catch (e) {
      error = e;
    }
    final text = '$error';
    obs('启动失败 ⇒ $text');
    expect(error, isA<ExternalStartupException>());
    expect(text, contains('codex-broken'));
    expect(text, contains('bad-codex'));
    expect(text, contains('boom-from-codex'));
    expect(text, contains('3'), reason: '要带 --version 的退出码');
    expect(manager.isRunning, isFalse);
  });

  test('MSIX 路径每次现解析：版本目录变化后新 manager 解析到新路径', () async {
    final windowsApps = Directory(p.join(dir.path, 'WindowsApps'))
      ..createSync(recursive: true);
    final install1 = p.join(
        windowsApps.path, 'OpenAI.Codex_1.0.0_x64__2p2nqsd0c76g0');
    final exe1 = File(p.join(install1, 'app', 'resources', 'codex.exe'));
    exe1.parent.createSync(recursive: true);
    exe1.writeAsStringSync('fake');

    final recorded = <String>[];
    Future<Process> fakeLauncher(
      String executable,
      List<String> arguments, {
      String? workingDirectory,
      Map<String, String>? environment,
    }) async {
      recorded.add(executable);
      return Process.start(
        'cmd.exe',
        ['/c', 'dart', fixture, ...arguments],
        workingDirectory: workingDirectory,
        environment: environment,
      );
    }

    CodexDiscoveryEnvironment envFor(String installLocation) =>
        CodexDiscoveryEnvironment(
          isWindows: true,
          pathDirs: const [],
          appDataDir: null,
          localAppDataDir: null,
          userProfileDir: null,
          windowsAppsDirs: [windowsApps.path],
          queryMsixInstallLocation: () async => installLocation,
          runVersion: (executable, args) async =>
              ProcessResult(0, 0, 'codex-cli 0.0.0-fake', ''),
        );

    final manager1 = AppServerProcessManager(
      label: 'g::msix-1',
      providerName: 'codex-msix',
      provider: codexProvider('', startupTimeoutMs: 20000),
      locatorFactory: () => CodexLocator(
        providerName: 'codex-msix',
        environment: envFor(install1),
      ),
      launcher: fakeLauncher,
    );
    await manager1.ensureStarted(workspace: dir.path);
    spawnedPids.add(manager1.pid ?? 0);
    await manager1.dispose();

    // 商店更新：旧版本目录消失，新版本目录出现。
    windowsApps.deleteSync(recursive: true);
    windowsApps.createSync(recursive: true);
    final install2 = p.join(
        windowsApps.path, 'OpenAI.Codex_2.0.0_x64__2p2nqsd0c76g0');
    final exe2 = File(p.join(install2, 'app', 'resources', 'codex.exe'));
    exe2.parent.createSync(recursive: true);
    exe2.writeAsStringSync('fake');

    final manager2 = AppServerProcessManager(
      label: 'g::msix-2',
      providerName: 'codex-msix',
      provider: codexProvider('', startupTimeoutMs: 20000),
      locatorFactory: () => CodexLocator(
        providerName: 'codex-msix',
        environment: envFor(install2),
      ),
      launcher: fakeLauncher,
    );
    await manager2.ensureStarted(workspace: dir.path);
    spawnedPids.add(manager2.pid ?? 0);
    await manager2.dispose();

    obs('两次启动使用的 executable=$recorded');
    expect(recorded, hasLength(2));
    expect(p.equals(recorded[0], exe1.path), isTrue);
    expect(p.equals(recorded[1], exe2.path), isTrue);
    expect(p.equals(recorded[0], recorded[1]), isFalse,
        reason: '禁止写死/缓存旧版本路径');
  });
}
