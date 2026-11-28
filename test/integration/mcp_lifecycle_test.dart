@Timeout(Duration(minutes: 3))
library;

// 管理器的生命周期（change `add-mcp-client` 任务 9.1，先红后绿）。
//
// 真子进程、临时目录、不联网。覆盖哪几件事：
//   ① `applyConfig` 首连：一个服务器连上、一个 command 不存在 ⇒ 前者 connected、
//      后者 failed 且 `lastError` 含 command 原文；
//   ② 二次 `applyConfig` 只改 A 的 args ⇒ A 重连（新 pid）、B 的 pid 不变；
//   ③ 删除 A ⇒ A 进程消失、其工具从注册表消失；
//   ④ `enabled:false` ⇒ 不启动进程、状态 `disabled`；
//   ⑤ `callTool` 在进程被杀后触发**一次**重连并成功（走原始名）；
//   ⑥ 重连失败 ⇒ 返回可归因失败（不挂起、不无限重试）；
//   ⑦ `closeAll()` ⇒ 所有进程消失、状态全部非 connected；
//   ⑧ 关闭期间在途调用以可归因失败结束；
//   ⑨ 没有配置 ⇒ 不产生任何进程。
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:path/path.dart' as p;

import 'package:alias_agent/models/mcp_config.dart';
import 'package:alias_agent/services/mcp/mcp_manager.dart';

void _obs(String label, Object? value) {
  // ignore: avoid_print
  print('[mcp 生命周期] $label: $value');
}

final String _fixturePath =
    p.absolute(p.join('test', 'integration', 'fixtures', 'fake_mcp_server.dart'));

Future<bool> _isAlive(int pid) async {
  if (Platform.isWindows) {
    final result = await Process.run('powershell', <String>[
      '-NoProfile',
      '-Command',
      "if (Get-Process -Id $pid -ErrorAction SilentlyContinue) { 'yes' }",
    ]);
    return (result.stdout as String).contains('yes');
  }
  final result = await Process.run('kill', <String>['-0', '$pid']);
  return result.exitCode == 0;
}

Future<void> _waitDead(int pid, String label) async {
  final deadline = DateTime.now().add(const Duration(seconds: 10));
  while (DateTime.now().isBefore(deadline)) {
    if (!await _isAlive(pid)) return;
    await Future<void>.delayed(const Duration(milliseconds: 80));
  }
  fail('$label（pid=$pid）仍然存活');
}

Future<void> _killTree(int pid) async {
  if (Platform.isWindows) {
    await Process.run('taskkill', <String>['/PID', '$pid', '/T', '/F']);
    return;
  }
  Process.killPid(pid, ProcessSignal.sigkill);
}

int _readPid(String path) =>
    int.parse(File(path).readAsStringSync().trim());

void main() {
  late Directory tempDir;

  setUp(() async {
    tempDir = Directory.systemTemp.createTempSync('mcp_lifecycle_');
    await McpManager.instance.resetForTests();
  });

  tearDown(() async {
    await McpManager.instance.resetForTests();
    try {
      tempDir.deleteSync(recursive: true);
    } catch (_) {
      // Windows 文件锁：删不掉不影响结果。
    }
  });

  McpServerConfig fixtureServer(
    String name, {
    String? pidFile,
    List<String> extraArgs = const <String>[],
    int tools = 2,
    bool enabled = true,
    String? scriptPath,
    String mode = 'echo',
  }) {
    return McpServerConfig(
      name: name,
      transport: McpTransportKind.stdio,
      command: 'dart',
      args: <String>[
        scriptPath ?? _fixturePath,
        '--era', 'modern',
        '--mode', mode,
        '--tools', '$tools',
        if (pidFile != null) ...<String>['--pid-file', pidFile],
        ...extraArgs,
      ],
      cwd: Directory.current.path,
      enabled: enabled,
    );
  }

  McpConfig configOf(List<McpServerConfig> servers,
          {int connectTimeoutMs = 60000}) =>
      McpConfig(
        servers: <String, McpServerConfig>{
          for (final item in servers) item.name: item,
        },
        connectTimeoutMs: connectTimeoutMs,
        toolCallTimeoutMs: 60000,
        shutdownTimeoutMs: 3000,
      );

  test('① 首连：一个连上、一个 command 不存在（可归因）', () async {
    final pidFile = p.join(tempDir.path, 'alpha.pid');
    await McpManager.instance.applyConfig(configOf([
      fixtureServer('alpha', pidFile: pidFile),
      const McpServerConfig(
        name: 'broken',
        transport: McpTransportKind.stdio,
        command: 'definitely-not-a-real-command-xyz',
      ),
    ]));
    final statuses = {
      for (final status in McpManager.instance.statuses) status.name: status,
    };
    _obs('状态', {for (final e in statuses.entries) e.key: e.value.toJson()});
    expect(statuses['alpha']!.state, McpServerState.connected);
    expect(statuses['broken']!.state, McpServerState.failed);
    expect(statuses['broken']!.lastError, isNotNull);
    expect(statuses['broken']!.lastError,
        contains('definitely-not-a-real-command-xyz'));
    final names = [
      for (final d in McpManager.instance.toolDefinitions) d['name'],
    ];
    _obs('工具', names);
    expect(names, contains('mcp__alpha__echo'));
    expect(names.where((n) => '$n'.startsWith('mcp__broken__')), isEmpty);
  });

  test('② 只改 A 的 args ⇒ A 重连（新 pid），B 不动', () async {
    final pidA = p.join(tempDir.path, 'a.pid');
    final pidB = p.join(tempDir.path, 'b.pid');
    await McpManager.instance.applyConfig(configOf([
      fixtureServer('alpha', pidFile: pidA),
      fixtureServer('beta', pidFile: pidB),
    ]));
    final aBefore = _readPid(pidA);
    final bBefore = _readPid(pidB);
    _obs('改动前 pid', 'a=$aBefore b=$bBefore');

    await McpManager.instance.applyConfig(configOf([
      fixtureServer('alpha', pidFile: pidA, extraArgs: const ['--tool-name', 'echoA']),
      fixtureServer('beta', pidFile: pidB),
    ]));
    final aAfter = _readPid(pidA);
    final bAfter = _readPid(pidB);
    _obs('改动后 pid', 'a=$aAfter b=$bAfter');
    expect(aAfter, isNot(aBefore), reason: 'A 改了就应当重连（新进程）');
    expect(bAfter, bBefore, reason: 'B 没变，不许被连带重连');
    final names = [
      for (final d in McpManager.instance.toolDefinitions) d['name'],
    ];
    _obs('A 的新工具', names.where((n) => '$n'.startsWith('mcp__alpha__')));
    expect(names, contains('mcp__alpha__echoA'));
    expect(names, isNot(contains('mcp__alpha__echo')));
  });

  test('③ 删除 A ⇒ A 进程消失、其工具消失', () async {
    final pidA = p.join(tempDir.path, 'a.pid');
    final pidB = p.join(tempDir.path, 'b.pid');
    await McpManager.instance.applyConfig(configOf([
      fixtureServer('alpha', pidFile: pidA),
      fixtureServer('beta', pidFile: pidB),
    ]));
    final aPid = _readPid(pidA);
    await McpManager.instance.applyConfig(configOf([
      fixtureServer('beta', pidFile: pidB),
    ]));
    await _waitDead(aPid, '被删除的服务器进程');
    final names = [
      for (final d in McpManager.instance.toolDefinitions) d['name'],
    ];
    _obs('删除后的工具', names);
    expect(names.where((n) => '$n'.startsWith('mcp__alpha__')), isEmpty);
    expect(McpManager.instance.statuses.map((s) => s.name), ['beta']);
  });

  test('④ enabled:false ⇒ 不启动进程、状态 disabled', () async {
    final pidFile = p.join(tempDir.path, 'off.pid');
    await McpManager.instance.applyConfig(configOf([
      fixtureServer('off', pidFile: pidFile, enabled: false),
    ]));
    final status = McpManager.instance.statuses.single;
    _obs('状态', status.toJson());
    expect(status.state, McpServerState.disabled);
    expect(status.toolCount, 0);
    expect(status.lastError, isNull);
    expect(File(pidFile).existsSync(), isFalse,
        reason: 'disabled 的服务器不许起进程');
    expect(McpManager.instance.toolDefinitions, isEmpty);
  });

  test('⑤ 进程被杀后调用 ⇒ 一次重连成功，且走原始名', () async {
    final pidFile = p.join(tempDir.path, 'a.pid');
    await McpManager.instance.applyConfig(configOf([
      fixtureServer('alpha', pidFile: pidFile),
    ]));
    final oldPid = _readPid(pidFile);
    final processPid = McpManager.instance.debugProcessPid('alpha')!;
    _obs('fixture pid / 传输 pid', '$oldPid / $processPid');
    await _killTree(processPid);
    await Future<void>.delayed(const Duration(milliseconds: 300));

    final result = await McpManager.instance
        .callTool('mcp__alpha__echo', <String, dynamic>{'text': 'after-kill'});
    _obs('调用结果', result);
    expect(result['ok'], isTrue);
    expect(result['content'], 'echo tool=echo text=after-kill',
        reason: '重连后必须按服务端原始名 echo 调用');
    final newPid = _readPid(pidFile);
    _obs('重连后的 fixture pid', newPid);
    expect(newPid, isNot(oldPid), reason: '应当是一个新进程');
  });

  test('⑥ 重连失败 ⇒ 可归因失败（不挂起）', () async {
    // 复制一份脚本，先正常连上，再把它换成一个"立刻退出"的脚本 —— 重连时进程起不来
    // （不是超时，而是子进程立即非 0 退出），因此不必缩小首次连接的超时。
    final scriptCopy = p.join(tempDir.path, 'fake_copy.dart');
    File(scriptCopy).writeAsStringSync(File(_fixturePath).readAsStringSync());
    final pidFile = p.join(tempDir.path, 'a.pid');
    await McpManager.instance.applyConfig(configOf([
      fixtureServer('alpha', pidFile: pidFile, scriptPath: scriptCopy),
    ]));
    final processPid = McpManager.instance.debugProcessPid('alpha')!;
    await _killTree(processPid);
    await Future<void>.delayed(const Duration(milliseconds: 300));
    File(scriptCopy).writeAsStringSync('void main() { exit(7); }');

    final stopwatch = Stopwatch()..start();
    final result = await McpManager.instance
        .callTool('mcp__alpha__echo', <String, dynamic>{'text': 'x'});
    stopwatch.stop();
    _obs('失败结果（${stopwatch.elapsedMilliseconds}ms）', result);
    expect(result['ok'], isFalse);
    expect(result['error'], contains('alpha'));
    expect(result['error'], contains('重连失败'));
    expect(stopwatch.elapsedMilliseconds, lessThan(20000),
        reason: '不许挂起 / 无限重试');
  });

  test('⑦ closeAll ⇒ 所有进程消失、状态全部非 connected', () async {
    final pidA = p.join(tempDir.path, 'a.pid');
    final pidB = p.join(tempDir.path, 'b.pid');
    await McpManager.instance.applyConfig(configOf([
      fixtureServer('alpha', pidFile: pidA),
      fixtureServer('beta', pidFile: pidB),
    ]));
    final aPid = _readPid(pidA);
    final bPid = _readPid(pidB);
    await McpManager.instance.closeAll();
    await _waitDead(aPid, 'alpha');
    await _waitDead(bPid, 'beta');
    final states = [
      for (final status in McpManager.instance.statuses) status.state,
    ];
    _obs('closeAll 后的状态', states);
    expect(states, isNotEmpty);
    expect(states, isNot(contains(McpServerState.connected)));
  });

  test('⑧ 关闭期间在途调用以可归因失败结束', () async {
    final pidFile = p.join(tempDir.path, 'a.pid');
    await McpManager.instance.applyConfig(configOf([
      fixtureServer('alpha', pidFile: pidFile, mode: 'silence-call'),
    ]));
    final inFlight = McpManager.instance
        .callTool('mcp__alpha__echo', <String, dynamic>{'text': 'hang'});
    await Future<void>.delayed(const Duration(milliseconds: 200));
    await McpManager.instance.closeAll();
    final result = await inFlight;
    _obs('关闭期间在途调用的结果', result);
    expect(result['ok'], isFalse);
    expect('${result['error']}', contains('alpha'));
    expect('${result['error']}', isNotEmpty);
  });

  test('⑨ 没有配置 ⇒ 不产生任何进程', () async {
    await McpManager.instance.applyConfig(null);
    expect(McpManager.instance.statuses, isEmpty);
    expect(McpManager.instance.toolDefinitions, isEmpty);
    await McpManager.instance.applyConfig(const McpConfig());
    expect(McpManager.instance.statuses, isEmpty);
    expect(McpManager.instance.toolDefinitions, isEmpty);
    _obs('无配置时的状态', McpManager.instance.statuses);
  });
}
