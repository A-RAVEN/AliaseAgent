import 'dart:io';

import 'package:flutter/foundation.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:path/path.dart' as p;

import 'package:alias_agent/models/provider_config.dart';
import 'package:alias_agent/services/external/mcp_injection.dart';
import 'package:alias_agent/services/external/process_manager.dart';
import 'package:alias_agent/services/runtime_paths.dart';

/// 向外部成员进程注入 MCP server 配置（change `add-external-harness-agent` 任务 6.4 /
/// design D5）。
///
/// 方案 A（默认）：每成员独立 `CODEX_HOME`，写 `[mcp_servers.aliasagent] url=...`；
/// 方案 B（auth 复用不可行时的备选）：`-c mcp_servers.aliasagent.url=...`。
/// 单聊不注入；日志/错误文本不含令牌。
void main() {
  late Directory dir;
  late String fixture;
  late List<Map<String, Object?>> starts;

  setUp(() {
    dir = Directory.systemTemp.createTempSync('mcp_injection_');
    fixture = p.join(Directory.current.path, 'test', 'integration', 'fixtures',
        'fake_codex_app_server.dart');
    starts = <Map<String, Object?>>[];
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

  String wrapper() {
    final file = File(p.join(dir.path, 'codex.cmd'));
    file.writeAsStringSync('@echo off\r\ndart "$fixture" %*\r\n');
    return file.path;
  }

  ProviderConfig provider() => ProviderConfig(
        apiKey: '',
        baseUrl: '',
        kind: 'codex',
        command: wrapper(),
        startupTimeoutMs: 20000,
        shutdownTimeoutMs: 2000,
      );

  Future<Process> recordingLauncher(
    String executable,
    List<String> arguments, {
    String? workingDirectory,
    Map<String, String>? environment,
  }) async {
    starts.add({
      'executable': executable,
      'arguments': List<String>.from(arguments),
      'environment': environment == null
          ? null
          : Map<String, String>.from(environment),
    });
    return Process.start(
      'cmd.exe',
      ['/c', 'dart', fixture, ...arguments],
      workingDirectory: workingDirectory,
      environment: environment,
      includeParentEnvironment: false,
    );
  }

  test('方案 A：每成员 CODEX_HOME 写 config.toml（url 含该成员令牌）', () async {
    const token = 'token-secret-abc';
    final codexHome = externalCodexHomeDirFor('member-1', baseDir: dir.path);
    final injection = ExternalMcpInjection(
      serverUrl: 'http://127.0.0.1:16705/mcp/$token',
      codexHomeDir: codexHome,
    );
    await injection.prepare();
    final configFile =
        File(p.join(codexHome, ExternalMcpInjection.configFileName));
    obs('codexHome=$codexHome');
    expect(configFile.existsSync(), isTrue);
    final text = configFile.readAsStringSync();
    expect(text, contains('[mcp_servers.aliasagent]'));
    expect(text, contains('url = "http://127.0.0.1:16705/mcp/$token"'));

    final manager = AppServerProcessManager(
      label: 'member-1',
      providerName: 'codex-local',
      provider: provider(),
      launcher: recordingLauncher,
    );
    addTearDown(manager.dispose);
    await manager.ensureStarted(
      workspace: dir.path,
      environment: injection.environment,
      extraArguments: injection.extraArguments,
    );
    final start = starts.single;
    expect(start['arguments'],
        ['app-server', '-c', 'cli_auth_credentials_store="file"']);
    expect((start['environment'] as Map)['CODEX_HOME'], codexHome);
    await manager.dispose();
  });

  test('方案 B：共用 CODEX_HOME，改用 -c mcp_servers.aliasagent.url=...', () async {
    const token = 'token-secret-def';
    final injection = ExternalMcpInjection(
      serverUrl: 'http://127.0.0.1:16705/mcp/$token',
      codexHomeDir: p.join(dir.path, 'unused-home'),
      useConfigArgs: true,
    );
    await injection.prepare();
    final manager = AppServerProcessManager(
      label: 'member-2',
      providerName: 'codex-local',
      provider: provider(),
      launcher: recordingLauncher,
    );
    addTearDown(manager.dispose);
    await manager.ensureStarted(
      workspace: dir.path,
      environment: injection.environment,
      extraArguments: injection.extraArguments,
    );
    final start = starts.single;
    expect(start['arguments'], [
      'app-server',
      '-c',
      'cli_auth_credentials_store="file"',
      '-c',
      'mcp_servers.aliasagent.url="http://127.0.0.1:16705/mcp/$token"',
    ]);
    final env = start['environment'] as Map<String, String>;
    expect(env['CODEX_HOME'], RuntimePaths.current.codexHome);
    expect(env['ALIASAGENT_DATA_ROOT'], RuntimePaths.current.dataRoot);
    // 环回 MCP 必须绕过用户代理（真实 Codex 实测：否则 initialize 被代理打回 502）。
    expect(env['NO_PROXY'], contains('127.0.0.1'));
    expect(env['NO_PROXY'], contains('localhost'));
    await manager.dispose();
  });

  test('单聊 / 非成员：不注入任何 MCP 配置', () async {
    final manager = AppServerProcessManager(
      label: 'single-session',
      providerName: 'codex-local',
      provider: provider(),
      launcher: recordingLauncher,
    );
    addTearDown(manager.dispose);
    await manager.ensureStarted(workspace: dir.path);
    final start = starts.single;
    expect(start['arguments'],
        ['app-server', '-c', 'cli_auth_credentials_store="file"']);
    expect((start['environment'] as Map)['CODEX_HOME'],
        RuntimePaths.current.codexHome);
    await manager.dispose();
  });

  test('令牌不进日志：prepare / 启动过程只暴露 server 名与目录', () async {
    const token = 'token-secret-ghi';
    final logs = <String>[];
    final original = debugPrint;
    debugPrint = (String? message, {int? wrapWidth}) {
      if (message != null) logs.add(message);
    };
    addTearDown(() => debugPrint = original);

    final injection = ExternalMcpInjection(
      serverUrl: 'http://127.0.0.1:16705/mcp/$token',
      codexHomeDir: externalCodexHomeDirFor('member-log', baseDir: dir.path),
    );
    await injection.prepare();
    final manager = AppServerProcessManager(
      label: 'member-log',
      providerName: 'codex-local',
      provider: provider(),
      launcher: recordingLauncher,
    );
    await manager.ensureStarted(
      workspace: dir.path,
      environment: injection.environment,
      extraArguments: injection.extraArguments,
    );
    await manager.dispose();
    obs('日志行=${logs.where((l) => l.contains('MCP') || l.contains('mcp')).toList()}');
    expect(logs.join('\n'), isNot(contains(token)),
        reason: 'MCP 令牌 MUST NOT 出现在日志里');
  });

  test('方案 A：prepare 同步登录态 auth.json——缺失复制 / 目标较新不覆盖 / 源较新刷新 / 源缺失不阻断（13.4）',
      () async {
    // 源 = 用户真实 Codex home 的替身。
    final sourceHome = Directory(p.join(dir.path, 'source-codex'))
      ..createSync(recursive: true);
    final sourceAuth = File(p.join(sourceHome.path, 'auth.json'))
      ..writeAsStringSync('{"token":"v1"}');
    sourceAuth.setLastModifiedSync(
        DateTime.now().subtract(const Duration(minutes: 10)));
    final codexHome = externalCodexHomeDirFor('member-auth', baseDir: dir.path);
    final injection = ExternalMcpInjection(
      serverUrl: 'http://127.0.0.1:16705/mcp/token-auth',
      codexHomeDir: codexHome,
      sourceCodexHomeDir: sourceHome.path,
    );

    // ① 目标缺失 ⇒ 复制。
    await injection.prepare();
    final copied = File(p.join(codexHome, 'auth.json'));
    obs('首次 prepare 后 auth.json='
        '${copied.existsSync() ? copied.readAsStringSync() : "(缺失)"}');
    expect(copied.existsSync(), isTrue,
        reason: '独立 CODEX_HOME 必须带登录态，否则群成员对 api.openai.com 全部 401');
    expect(copied.readAsStringSync(), '{"token":"v1"}');

    // ② 目标较新（成员进程自己刷新过 token）⇒ 不被旧源回滚。
    copied.writeAsStringSync('{"token":"member-refreshed"}');
    copied.setLastModifiedSync(DateTime.now());
    await injection.prepare();
    obs('目标较新时 prepare 后 auth.json=${copied.readAsStringSync()}');
    expect(copied.readAsStringSync(), '{"token":"member-refreshed"}',
        reason: '成员自己刷新过的较新副本不得被旧源覆盖');

    // ③ 源较新 ⇒ 刷新目标。
    sourceAuth.writeAsStringSync('{"token":"v2"}');
    sourceAuth.setLastModifiedSync(
        DateTime.now().add(const Duration(minutes: 1)));
    await injection.prepare();
    obs('源较新时 prepare 后 auth.json=${copied.readAsStringSync()}');
    expect(copied.readAsStringSync(), '{"token":"v2"}');

    // ④ 源缺失 ⇒ 不阻断、不造文件。
    final emptySource = Directory(p.join(dir.path, 'empty-codex'))
      ..createSync(recursive: true);
    final noAuthHome = externalCodexHomeDirFor('member-noauth', baseDir: dir.path);
    final injectionNoAuth = ExternalMcpInjection(
      serverUrl: 'http://127.0.0.1:16705/mcp/token-noauth',
      codexHomeDir: noAuthHome,
      sourceCodexHomeDir: emptySource.path,
    );
    await injectionNoAuth.prepare();
    expect(File(p.join(noAuthHome, 'auth.json')).existsSync(), isFalse);
    expect(
        File(p.join(noAuthHome, ExternalMcpInjection.configFileName))
            .existsSync(),
        isTrue,
        reason: '源缺失只影响登录态，config.toml 照常写');
    obs('源缺失时：config.toml 已写、auth.json 未造、prepare 未抛错');
  });

  test('系统代理注入子进程 env：有代理且未自设⇒注入；已自设⇒不覆盖；代理关⇒不注入；分协议串取 https（15.1）',
      () {
    ExternalMcpInjection build(String? proxy, Map<String, String> env) =>
        ExternalMcpInjection(
          serverUrl: 'http://127.0.0.1:16705/mcp/token-proxy',
          codexHomeDir: externalCodexHomeDirFor('member-proxy', baseDir: dir.path),
          systemProxyProvider: () => proxy,
          envProvider: () => env,
        );

    // ① 有系统代理、用户没自设 ⇒ 四个键都注入，NO_PROXY 仍含 loopback。
    final injected = build('127.0.0.1:7890', const {}).environment;
    obs('注入结果 HTTP_PROXY=${injected['HTTP_PROXY']} '
        'HTTPS_PROXY=${injected['HTTPS_PROXY']} NO_PROXY=${injected['NO_PROXY']}');
    expect(injected['HTTPS_PROXY'], 'http://127.0.0.1:7890',
        reason: 'Codex 0.173 的 WebSocket 传输只认 HTTP(S)_PROXY env，'
            '不注入则每进程首轮白等 WS 重试 ~110 秒');
    expect(injected['HTTP_PROXY'], 'http://127.0.0.1:7890');
    expect(injected['https_proxy'], 'http://127.0.0.1:7890');
    expect(injected['http_proxy'], 'http://127.0.0.1:7890');
    expect(injected['NO_PROXY'], contains('127.0.0.1'),
        reason: 'MCP 桥走 loopback，必须继续绕过代理');

    // ② 用户已自设代理 env ⇒ 一个键都不塞（子进程经父环境继承用户的值）。
    final kept =
        build('127.0.0.1:7890', const {'HTTPS_PROXY': 'http://10.0.0.1:1'})
            .environment;
    obs('已自设时 env 里的代理键='
        '${kept.keys.where((k) => k.toLowerCase().contains('proxy') && k.toUpperCase() != 'NO_PROXY').toList()}');
    expect(kept.containsKey('HTTP_PROXY'), isFalse);
    expect(kept.containsKey('HTTPS_PROXY'), isFalse);
    expect(kept.containsKey('http_proxy'), isFalse);
    expect(kept.containsKey('https_proxy'), isFalse);

    // ③ 代理关闭（读不到）⇒ 不注入。
    final off = build(null, const {}).environment;
    expect(off.containsKey('HTTPS_PROXY'), isFalse);
    expect(off.containsKey('HTTP_PROXY'), isFalse);

    // ④ 分协议形式（IE 旧式 "http=..;https=.."）⇒ 取 https 项。
    final perProtocol =
        build('http=10.0.0.1:80;https=10.0.0.2:443', const {}).environment;
    obs('分协议串注入=https=${perProtocol['HTTPS_PROXY']}');
    expect(perProtocol['HTTPS_PROXY'], 'http://10.0.0.2:443');
  });

  test('成员 CODEX_HOME 路径稳定（同一成员重启复用同一目录）', () {
    final first =
        externalCodexHomeDirFor('member-stable', baseDir: dir.path);
    final second =
        externalCodexHomeDirFor('member-stable', baseDir: dir.path);
    final other = externalCodexHomeDirFor('member-other', baseDir: dir.path);
    obs('稳定路径=$first / $second；另一个成员=$other');
    expect(first, second);
    expect(first, isNot(other));
    expect(p.basename(first), 'member-stable');
  });
}
