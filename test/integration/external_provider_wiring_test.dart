import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:path/path.dart' as p;

import 'package:alias_agent/models/provider_config.dart';
import 'package:alias_agent/services/external/app_server_client.dart';
import 'package:alias_agent/services/external/process_manager.dart';

/// provider 条目的 `command` / `startup_timeout_ms` / `shutdown_timeout_ms` 接到
/// 进程管理器（change `add-external-harness-agent` 任务 3.5 / design D12）。
///
/// 真子进程；不依赖真实 Codex。
void main() {
  late Directory dir;
  late String fixture;

  setUp(() {
    dir = Directory.systemTemp.createTempSync('provider_wiring_');
    fixture = p.join(Directory.current.path, 'test', 'integration', 'fixtures',
        'fake_codex_app_server.dart');
    expect(File(fixture).existsSync(), isTrue);
  });

  tearDown(() async {
    try {
      if (dir.existsSync()) dir.deleteSync(recursive: true);
    } catch (_) {}
  });

  void obs(String line) {
    // ignore: avoid_print
    print('  [OBS] $line');
  }

  String wrapper({String name = 'codex.cmd', String? body}) {
    final file = File(p.join(dir.path, name));
    file.writeAsStringSync(body ?? '@echo off\r\ndart "$fixture" %*\r\n');
    return file.path;
  }

  ProviderConfig codex({
    required String command,
    int startupTimeoutMs = 20000,
    int shutdownTimeoutMs = 2000,
  }) =>
      ProviderConfig(
        apiKey: '',
        baseUrl: '',
        kind: 'codex',
        command: command,
        startupTimeoutMs: startupTimeoutMs,
        shutdownTimeoutMs: shutdownTimeoutMs,
      );

  test('provider 的 command 指向假脚本：能启动并握手', () async {
    final manager = AppServerProcessManager(
      label: 'wiring-ok',
      providerName: 'codex-local',
      provider: codex(command: wrapper()),
    );
    final client = await manager.ensureStarted(workspace: dir.path);
    obs('启动成功 pid=${manager.pid} handshaken=${(client as AppServerClient).handshaken}');
    expect(manager.isRunning, isTrue);
    expect(client.handshaken, isTrue);
    await manager.dispose();
    expect(manager.isRunning, isFalse);
  });

  test('provider 的 command 指向不存在路径：可归因失败（点名 provider 与命令）', () async {
    final missing = p.join(dir.path, 'no-such-dir', 'codex.exe');
    final manager = AppServerProcessManager(
      label: 'wiring-missing',
      providerName: 'codex-missing',
      provider: codex(command: missing),
    );
    Object? error;
    try {
      await manager.ensureStarted(workspace: dir.path);
    } catch (e) {
      error = e;
    }
    obs('→ $error');
    expect(error, isA<ExternalStartupException>());
    expect('$error', contains('codex-missing'));
    expect('$error', contains('no-such-dir'));
    expect(manager.isRunning, isFalse);
  });

  test('startup_timeout_ms 生效：握手等待随该配置变化', () async {
    final manager = AppServerProcessManager(
      label: 'wiring-timeout',
      providerName: 'codex-slow',
      provider: codex(command: wrapper(), startupTimeoutMs: 700),
    );
    final started = DateTime.now();
    Object? error;
    try {
      await manager.ensureStarted(
        workspace: dir.path,
        environment: {'FAKE_CODEX_IGNORE_INITIALIZE': '1'},
      );
    } catch (e) {
      error = e;
    }
    final elapsed = DateTime.now().difference(started);
    obs('握手超时（配置 700ms）耗时 ${elapsed.inMilliseconds}ms；错误=$error');
    expect(error, isA<ExternalStartupException>());
    final text = '$error';
    expect(text, contains('700'), reason: '错误必须点名 startup_timeout_ms 的生效值');
    expect(elapsed.inMilliseconds, greaterThanOrEqualTo(600));
    expect(elapsed.inMilliseconds, lessThan(5000),
        reason: '等待上界必须跟随 startup_timeout_ms，不能退回一个更长的默认值');
  });

  test('shutdown_timeout_ms 生效：stdin 关闭后不退出的进程被超时强杀', () async {
    final manager = AppServerProcessManager(
      label: 'wiring-shutdown',
      providerName: 'codex-stubborn',
      provider: codex(command: wrapper(), shutdownTimeoutMs: 600),
    );
    await manager.ensureStarted(
      workspace: dir.path,
      environment: {'FAKE_CODEX_IGNORE_STDIN_CLOSE': '1'},
    );
    final pid = manager.pid!;
    final started = DateTime.now();
    await manager.dispose();
    final elapsed = DateTime.now().difference(started);
    obs('关闭耗时 ${elapsed.inMilliseconds}ms（配置 shutdown_timeout_ms=600）');
    expect(elapsed.inMilliseconds, greaterThanOrEqualTo(500),
        reason: '必须先等 shutdown_timeout_ms，不能立刻强杀');
    expect(elapsed.inMilliseconds, lessThan(15000));
    final alive = await Process.run('powershell.exe', [
      '-NoProfile',
      '-Command',
      '(Get-Process -Id $pid -ErrorAction SilentlyContinue) -ne \$null',
    ]);
    expect('${alive.stdout}'.trim().toLowerCase(), 'false',
        reason: '超过 shutdown_timeout_ms 后必须强杀，不留进程');
  });
}
