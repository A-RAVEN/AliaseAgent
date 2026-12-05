@Timeout(Duration(minutes: 3))
library;

// 组合根接线（change `add-mcp-client` 任务 11.1，先红后绿）。
//
// `buildHeadlessCore` + FakeSidecar + 临时配置 + 假 stdio 服务端。覆盖哪几件事：
//   ① 门禁不被阻塞 —— 工具就绪 Completer 在 MCP 服务器仍未连上时已完成；
//   ② 第一轮请求的工具名不含 `mcp__*`，发现完成后再装配一轮 ⇒ 含；
//   ③ `core.stop()` 后假服务端的 pid 不再存活；
//   ④ `applyConfig`（相当于 `config.save` 落盘后同步）改一个服务器 ⇒ 该服务器重连、
//      其它不动；
//   ⑤ 无 `mcp` 块 ⇒ 不产生进程。
import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:path/path.dart' as p;
import 'package:sqflite_common_ffi/sqflite_ffi.dart';

import 'package:alias_agent/core/headless_core.dart';
import 'package:alias_agent/models/agent_type_config.dart';
import 'package:alias_agent/models/app_config.dart';
import 'package:alias_agent/models/mcp_config.dart';
import 'package:alias_agent/models/provider_config.dart';
import 'package:alias_agent/models/session.dart';
import 'package:alias_agent/services/agent.dart';
import 'package:alias_agent/services/database_service.dart';
import 'package:alias_agent/services/mcp/mcp_manager.dart';
import 'package:alias_agent/services/skills/skill_catalog_service.dart';

import '../widget/helpers/fakes.dart';
import 'helpers/fake_sidecar.dart';

void _obs(String label, Object? value) {
  // ignore: avoid_print
  print('[mcp 组合根] $label: $value');
}

final String _fixturePath =
    p.absolute(p.join('test', 'integration', 'fixtures', 'fake_mcp_server.dart'));

const AgentTypeConfig _template = AgentTypeConfig(
  name: 'general',
  provider: 'p',
  model: 'm',
  systemPrompt: '',
  tools: ['read_file'],
  maxContextTokens: 100000,
);

AppConfig _config({McpConfig? mcp}) => AppConfig(
      version: 1,
      providers: const <String, ProviderConfig>{
        'p': ProviderConfig(apiKey: 'k', baseUrl: 'http://127.0.0.1:1'),
      },
      agentTypes: const <String, AgentTypeConfig>{'general': _template},
      mcp: mcp,
    );

McpConfig _mcpConfig(List<McpServerConfig> servers,
        {int connectTimeoutMs = 60000}) =>
    McpConfig(
      servers: <String, McpServerConfig>{
        for (final server in servers) server.name: server,
      },
      connectTimeoutMs: connectTimeoutMs,
      toolCallTimeoutMs: 60000,
      shutdownTimeoutMs: 3000,
    );

McpServerConfig _fixture(String name,
        {String? pidFile,
        String mode = 'echo',
        List<String> extraArgs = const <String>[],
        int tools = 2}) =>
    McpServerConfig(
      name: name,
      transport: McpTransportKind.stdio,
      command: 'dart',
      args: <String>[
        _fixturePath,
        '--era', 'modern',
        '--mode', mode,
        '--tools', '$tools',
        if (pidFile != null) ...<String>['--pid-file', pidFile],
        ...extraArgs,
      ],
      cwd: Directory.current.path,
    );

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

int _readPid(String path) =>
    int.parse(File(path).readAsStringSync().trim());

void main() {
  // 全部是 `test()` + 真 sqlite / 真子进程：不要初始化 TestWidgetsFlutterBinding。
  late Directory tempDir;

  setUp(() async {
    tempDir = Directory.systemTemp.createTempSync('mcp_bootstrap_');
    sqfliteFfiInit();
    databaseFactory = databaseFactoryFfi;
    await McpManager.instance.resetForTests();
    SkillCatalogService.instance.resetForTests();
    final skillsRoot = Directory.systemTemp.createTempSync('mcp_bootstrap_skills_');
    SkillCatalogService.instance.setRootForTests(skillsRoot.path);
    addTearDown(() {
      SkillCatalogService.instance.resetForTests();
      SkillCatalogService.instance.setRootForTests(null);
      try {
        skillsRoot.deleteSync(recursive: true);
      } catch (_) {}
    });
  });

  tearDown(() async {
    await McpManager.instance.resetForTests();
    try {
      tempDir.deleteSync(recursive: true);
    } catch (_) {
      // Windows 文件锁：删不掉不影响结果。
    }
  });

  Future<HeadlessCore> buildCore(AppConfig config, {FakeSidecar? sidecar}) async {
    final session = Session(
      id: 's1',
      title: 'S1',
      agentType: 'general',
      createdAt: 1,
      updatedAt: 1,
    );
    return buildHeadlessCore(
      config: config,
      sidecar: sidecar ?? FakeSidecar(),
      openDatabase: () => DatabaseService.openAt(tempDir.path),
      sessionRepository: FakeSessionRepository([session]),
      messageRepository: FakeMessageRepository(),
      configPath: p.join(tempDir.path, 'config.json'),
      attachmentsDir: p.join(tempDir.path, 'attachments'),
    );
  }

  Future<void> waitUntil(bool Function() predicate, String what,
      {Duration timeout = const Duration(seconds: 90)}) async {
    final deadline = DateTime.now().add(timeout);
    while (DateTime.now().isBefore(deadline)) {
      if (predicate()) return;
      await Future<void>.delayed(const Duration(milliseconds: 50));
    }
    fail('等待「$what」超时');
  }

  Session session(String id, {String template = 'general'}) => Session(
        id: id,
        title: 'Session $id',
        agentType: template,
        createdAt: 1,
        updatedAt: 1,
      );

  test('① 门禁不被阻塞：MCP 仍 connecting 时发送已能完成', () async {
    await McpManager.instance.applyConfig(null);
    final sidecar = FakeSidecar()..queueChunk('好的')..queueDone();
    final core = await buildCore(
      _config(
        mcp: _mcpConfig([
          // 永不回包的服务端：连接会一直停在 connecting（超时 60s）。
          _fixture('slowpoke', mode: 'never'),
        ], connectTimeoutMs: 60000),
      ),
      sidecar: sidecar,
    );
    final stopwatch = Stopwatch()..start();
    // 发送路径内部 await 工具就绪门禁（`_ready`）—— 它完成得越快，越说明门禁没等 MCP。
    final agent = await core.factory.create(session('s1'));
    await agent.send('你好').timeout(const Duration(seconds: 20));
    stopwatch.stop();
    final status = McpManager.instance.statuses.single;
    _obs('发送耗时(ms)', stopwatch.elapsedMilliseconds);
    _obs('MCP 状态', status.toJson());
    expect(status.state, McpServerState.connecting,
        reason: '发送完成那一刻 MCP 还没连上 —— 正是要证明"不阻塞"');
    expect(stopwatch.elapsedMilliseconds, lessThan(20000));

    // ② 第一轮：不含 mcp__*
    final tools = jsonDecode(sidecar.lastToolsJson ?? '[]') as List<dynamic>;
    final firstNameList = [
      for (final tool in tools) (tool as Map)['name'] as String,
    ];
    _obs('第一轮请求的工具名', firstNameList);
    expect(firstNameList, contains('read_file'));
    expect(firstNameList.where((n) => n.startsWith('mcp__')), isEmpty);
    await agent.dispose();

    await core.stop();
  });

  test('② 发现完成后的下一轮装配含 mcp__*', () async {
    final core = await buildCore(_config(
      mcp: _mcpConfig([_fixture('fast')]),
    ));
    // 启动是非阻塞的：轮询等发现完成（这不是"门禁"，只是测试同步点）。
    await waitUntil(
      () =>
          McpManager.instance.statuses.isNotEmpty &&
          McpManager.instance.statuses.single.state ==
              McpServerState.connected,
      'MCP 发现完成',
    );
    _obs('MCP 状态', McpManager.instance.statuses.map((s) => s.toJson()).toList());
    final agent = (await core.factory.create(session('s2'))) as Agent;
    final names = [
      for (final definition in agent.toolDefinitions) definition['name'],
    ];
    _obs('发现完成后的工具名', names);
    expect(names, contains('mcp__fast__echo'));
    await agent.dispose();
    await core.stop();
  });

  test('③ core.stop() 后假服务端的 pid 不再存活', () async {
    final pidFile = p.join(tempDir.path, 'fast.pid');
    final core = await buildCore(_config(
      mcp: _mcpConfig([_fixture('fast', pidFile: pidFile)]),
    ));
    await waitUntil(() => File(pidFile).existsSync(), '假服务端写出 pid');
    final serverPid = _readPid(pidFile);
    expect(await _isAlive(serverPid), isTrue);
    await core.stop();
    final deadBy = DateTime.now().add(const Duration(seconds: 10));
    while (DateTime.now().isBefore(deadBy)) {
      if (!await _isAlive(serverPid)) break;
      await Future<void>.delayed(const Duration(milliseconds: 80));
    }
    _obs('stop 后服务器存活', await _isAlive(serverPid));
    expect(await _isAlive(serverPid), isFalse,
        reason: 'core.stop() 必须回收 MCP 子进程');
  });

  test('④ applyConfig 只重连被改的服务器', () async {
    final pidA = p.join(tempDir.path, 'a.pid');
    final pidB = p.join(tempDir.path, 'b.pid');
    final core = await buildCore(_config(
      mcp: _mcpConfig([
        _fixture('alpha', pidFile: pidA),
        _fixture('beta', pidFile: pidB),
      ]),
    ));
    await waitUntil(
        () =>
            McpManager.instance.statuses.length == 2 &&
            McpManager.instance.statuses
                .every((s) => s.state == McpServerState.connected),
        '两个服务器连上');
    final aBefore = _readPid(pidA);
    final bBefore = _readPid(pidB);
    _obs('改动前 pid', 'a=$aBefore b=$bBefore');

    core.applyConfig(_config(
      mcp: _mcpConfig([
        _fixture('alpha', pidFile: pidA, extraArgs: const ['--tool-name', 'echoA']),
        _fixture('beta', pidFile: pidB),
      ]),
    ));
    // applyConfig 是 unawaited 的：轮询等新进程写 pid 文件。
    final changedBy = DateTime.now().add(const Duration(seconds: 60));
    var aAfter = aBefore;
    while (DateTime.now().isBefore(changedBy)) {
      aAfter = _readPid(pidA);
      if (aAfter != aBefore) break;
      await Future<void>.delayed(const Duration(milliseconds: 100));
    }
    final bAfter = _readPid(pidB);
    _obs('改动后 pid', 'a=$aAfter b=$bAfter');
    expect(aAfter, isNot(aBefore), reason: 'A 改了就必须重连');
    expect(bAfter, bBefore, reason: 'B 没变，不许被连带重连');
    await core.stop();
  });

  test('⑤ 无 mcp 块 ⇒ 不产生进程', () async {
    final core = await buildCore(_config());
    await Future<void>.delayed(const Duration(milliseconds: 500));
    _obs('无 mcp 时的状态', McpManager.instance.statuses);
    expect(McpManager.instance.statuses, isEmpty);
    expect(McpManager.instance.toolDefinitions, isEmpty);
    await core.stop();
  });
}
