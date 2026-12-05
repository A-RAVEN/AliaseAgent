@Timeout(Duration(minutes: 3))
library;

// Agent 装配与 `mcp__` 路由（change `add-mcp-client` 任务 10.1 / 10.3，先红后绿）。
//
// FakeSidecar + 真 `Agent` + 真 `McpManager`（指向假 stdio 服务端）。覆盖哪几件事：
//   ① 模板清单只有 `read_file` ⇒ 请求工具名含 `read_file` / `load_skill` / 全部
//      `mcp__*`，且 `ToolCatalog.nameSet` 不含 `mcp__*`；
//   ② 模板里手写 `load_skill` ⇒ 数组里只出现一次；
//   ③ 模型 `tool_use` 命中 `mcp__fixture__echo` ⇒ 假服务端收到原始名 `echo`，工具结果
//      文本等于回显，`tool.result` 事件状态 done，写回的工具调用同形；
//   ④ 不存在/已移除的名字 ⇒ 结果失败且文本含名字与服务器，不是 `Unknown tool`；
//   ⑤ 未配置 MCP ⇒ 工具名集合与改动前逐字一致（对照固定期望清单）；
//   ⑥ 子 agent（SubagentRunner 创建的 Agent）与群成员 Agent 同样含 `mcp__*`，
//      且成员覆盖层的工具子集校验不被 MCP 工具打穿。
import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:path/path.dart' as p;

import 'package:alias_agent/main.dart';
import 'package:alias_agent/models/agent_type_config.dart';
import 'package:alias_agent/models/app_config.dart';
import 'package:alias_agent/models/group_member.dart';
import 'package:alias_agent/models/instance_overrides.dart';
import 'package:alias_agent/models/mcp_config.dart';
import 'package:alias_agent/models/provider_config.dart';
import 'package:alias_agent/models/session.dart';
import 'package:alias_agent/models/tool_call_activity.dart';
import 'package:alias_agent/services/agent.dart';
import 'package:alias_agent/services/agent_factory.dart';
import 'package:alias_agent/services/agent_registry.dart';
import 'package:alias_agent/services/compaction/model_summary_provider.dart';
import 'package:alias_agent/services/group_view_loader.dart';
import 'package:alias_agent/services/mcp/mcp_manager.dart';
import 'package:alias_agent/services/provider_resolver.dart';
import 'package:alias_agent/services/skills/skill_catalog_service.dart';
import 'package:alias_agent/services/subagent_runner.dart';
import 'package:alias_agent/services/summary_node_repository.dart';
import 'package:alias_agent/services/tool_catalog.dart';

import '../widget/helpers/fakes.dart';
import 'helpers/fake_sidecar.dart';

void _obs(String label, Object? value) {
  // ignore: avoid_print
  print('[mcp 装配] $label: $value');
}

final String _fixturePath =
    p.absolute(p.join('test', 'integration', 'fixtures', 'fake_mcp_server.dart'));

void main() {
  late FakeSidecar sidecar;
  late FakeSessionRepository sessionRepo;
  late FakeMessageRepository msgRepo;
  late AgentRegistry agents;
  late List<ToolCallActivity> activities;

  Map<String, dynamic> def(String name) => <String, dynamic>{
        'name': name,
        'description': 'fake $name',
        'input_schema': <String, dynamic>{
          'type': 'object',
          'properties': <String, dynamic>{},
          'required': <String>[],
        },
      };

  Session session(String id, {String template = 'general'}) => Session(
        id: id,
        title: 'Session $id',
        agentType: template,
        createdAt: 1,
        updatedAt: 1,
      );

  void registerTemplate(List<String> tools) {
    registry.clear();
    registry.register(AgentTypeConfig(
      name: 'general',
      provider: 'test',
      model: 'test-model',
      systemPrompt: '',
      tools: tools,
      maxContextTokens: 100000,
    ));
  }

  setUp(() async {
    ToolCatalog.instance.seed(<String, Map<String, dynamic>>{
      'read_file': def('read_file'),
      'write_file': def('write_file'),
      kLoadSkillToolName: kLoadSkillToolDefinition,
    });
    registerTemplate(const ['read_file']);
    resolver = ProviderResolver(const AppConfig(
      version: 1,
      providers: <String, ProviderConfig>{
        'test': ProviderConfig(apiKey: 'sk-test', baseUrl: ''),
      },
    ));
    sidecar = FakeSidecar();
    sessionRepo = FakeSessionRepository([]);
    msgRepo = FakeMessageRepository();
    agents = AgentRegistry();
    activities = [];
    SkillCatalogService.instance.resetForTests();
    final skillsRoot = Directory.systemTemp.createTempSync('mcp_agent_skills_');
    SkillCatalogService.instance.setRootForTests(skillsRoot.path);
    addTearDown(() {
      try {
        skillsRoot.deleteSync(recursive: true);
      } catch (_) {}
    });

    await McpManager.instance.resetForTests();
    await McpManager.instance.applyConfig(McpConfig(
      servers: <String, McpServerConfig>{
        'fixture': McpServerConfig(
          name: 'fixture',
          transport: McpTransportKind.stdio,
          command: 'dart',
          args: <String>[
            _fixturePath,
            '--era', 'modern',
            '--mode', 'echo',
            '--tools', '2',
          ],
          cwd: Directory.current.path,
        ),
      },
      connectTimeoutMs: 60000,
      toolCallTimeoutMs: 60000,
      shutdownTimeoutMs: 3000,
    ));
  });

  tearDown(() async {
    await McpManager.instance.resetForTests();
    ToolCatalog.instance.reset();
    registry.clear();
    resolver = null;
    SkillCatalogService.instance.resetForTests();
    SkillCatalogService.instance.setRootForTests(null);
  });

  AgentFactory buildFactory() => AgentFactory(
        templates: registry,
        providerResolver: () => resolver,
        config: const AppConfig(version: 1),
        sidecar: sidecar,
        sessionRepo: sessionRepo,
        messageRepo: msgRepo,
        summaryNodeRepo: SummaryNodeRepository(),
        registry: agents,
        summaryProvider: FakeSummaryProvider(),
        backgroundFoldEnabled: false,
        summaryStoreOpen: () => false,
      );

  Future<Agent> buildAgent(String id) async => (await buildFactory().create(
        session(id),
        callbacks: AgentCallbacks(onToolResult: activities.add),
      )) as Agent;

  List<String> sentToolNames() {
    final tools = jsonDecode(sidecar.lastToolsJson ?? '[]') as List<dynamic>;
    return [for (final tool in tools) (tool as Map)['name'] as String];
  }

  List<String> namesOf(Agent agent) =>
      [for (final definition in agent.toolDefinitions) definition['name']];

  String toolResultText(String messagesJson, String toolUseId) {
    final messages = jsonDecode(messagesJson) as List<dynamic>;
    for (final message in messages.reversed) {
      final map = message as Map<String, dynamic>;
      if (map['role'] != 'user') continue;
      final content = map['content'];
      if (content is! List) continue;
      for (final block in content) {
        final b = block as Map<String, dynamic>;
        if (b['type'] != 'tool_result' || b['tool_use_id'] != toolUseId) continue;
        return (b['content'] as String?) ?? '';
      }
    }
    return '';
  }

  test('① 模板只有 read_file ⇒ 追加 load_skill 与全部 mcp__*，且目录不含 mcp__*', () async {
    final agent = await buildAgent('s1');
    final names = namesOf(agent);
    _obs('装配出的工具名', names);
    expect(names, contains('read_file'));
    expect(names, contains('load_skill'));
    expect(names, contains('mcp__fixture__echo'));
    expect(names, contains('mcp__fixture__echo2'));
    _obs('ToolCatalog.nameSet', ToolCatalog.instance.nameSet);
    expect(ToolCatalog.instance.nameSet.where((n) => n.startsWith('mcp__')),
        isEmpty,
        reason: 'MCP 工具不许进本地工具目录（模板校验源）');

    await agent.send('你好');
    _obs('实际发出的工具名', sentToolNames());
    expect(sentToolNames(), contains('mcp__fixture__echo'));
    await agent.dispose();
  });

  test('② 模板里手写 load_skill ⇒ 只出现一次', () async {
    registerTemplate(const ['read_file', 'load_skill']);
    final agent = await buildAgent('s2');
    final names = namesOf(agent);
    _obs('装配出的工具名', names);
    expect(names.where((n) => n == 'load_skill').length, 1);
    await agent.dispose();
  });

  test('③ 调用 mcp__fixture__echo ⇒ 服务端收到原始名、结果回喂、卡片 done', () async {
    sidecar.queueToolCall(jsonEncode(<String, dynamic>{
      'type': 'tool_use',
      'id': 'mcp-1',
      'name': 'mcp__fixture__echo',
      'input': <String, dynamic>{'text': 'hi'},
    }));
    sidecar.queueDone();
    sidecar.queueChunk('好的');
    sidecar.queueDone();

    final agent = await buildAgent('s3');
    await agent.send('用 MCP 工具回显 hi');
    await agent.waitForRounds();

    final resultText = toolResultText(sidecar.lastMessagesJson ?? '[]', 'mcp-1');
    _obs('tool_result 文本', resultText);
    expect(resultText, 'echo tool=echo text=hi',
        reason: '假服务端回显里带 params.name —— 证明线上发的是原始名 echo');
    final calls = jsonDecode(sidecar.lastMessagesJson!) as List<dynamic>;
    _obs('第二次请求里的 tool_use 名', jsonEncode(calls));
    expect(sidecar.lastMessagesJson, contains('"name":"mcp__fixture__echo"'));

    expect(activities, hasLength(1));
    final activity = activities.single;
    _obs('工具卡片', activity.toJson());
    expect(activity.toolName, 'mcp__fixture__echo');
    expect(activity.id, 'mcp-1');
    expect(activity.status, ToolCallStatus.done);
    expect(activity.result, resultText);
    await agent.dispose();
  });

  test('④ 不存在的 mcp__ 名字 ⇒ 可归因失败（不是 Unknown tool）', () async {
    sidecar.queueToolCall(jsonEncode(<String, dynamic>{
      'type': 'tool_use',
      'id': 'mcp-2',
      'name': 'mcp__fixture__missing',
      'input': <String, dynamic>{},
    }));
    sidecar.queueDone();
    sidecar.queueChunk('好的');
    sidecar.queueDone();

    final agent = await buildAgent('s4');
    await agent.send('调用一个不存在的 MCP 工具');
    await agent.waitForRounds();

    final resultText = toolResultText(sidecar.lastMessagesJson ?? '[]', 'mcp-2');
    _obs('失败文本', resultText);
    expect(resultText, contains('mcp__fixture__missing'));
    expect(resultText, contains('fixture'));
    expect(resultText, isNot(contains('Unknown tool')));
    expect(activities.single.status, ToolCallStatus.error);
    await agent.dispose();
  });

  test('⑤ 没有 MCP 配置 ⇒ 工具名集合与改动前逐字一致', () async {
    await McpManager.instance.applyConfig(null);
    final agent = await buildAgent('s5');
    final names = namesOf(agent);
    _obs('无 MCP 时的工具名', names);
    expect(names, <String>['read_file', 'load_skill']);
    await agent.send('你好');
    expect(sentToolNames(), <String>['read_file', 'load_skill']);
    await agent.dispose();
  });

  test('⑥ 子 agent 与群成员同样含 mcp__*；覆盖层子集校验不被绕过', () async {
    // 子 agent：SubagentRunner 用同一个 factory 造实例，工具装配走同一条路径。
    sidecar.queueToolCall(jsonEncode(<String, dynamic>{
      'type': 'tool_use',
      'id': 'sub-1',
      'name': 'spawn_subagent',
      'input': <String, dynamic>{'task': '子任务'},
    }));
    sidecar.queueDone();
    // 子 agent 那一轮：
    sidecar.queueChunk('子结论');
    sidecar.queueDone();
    // 父 agent 收到工具结果后的收尾：
    sidecar.queueChunk('父结论');
    sidecar.queueDone();

    final factory = buildFactory();
    final runner = SubagentRunner(factory: () => factory, sidecar: sidecar);
    final parent = (await factory.create(
      session('s6'),
      callbacks: AgentCallbacks(onToolResult: activities.add),
      child: null,
    )) as Agent;
    final subResult = await runner.run(
        parent: parent, input: <String, dynamic>{'task': '子任务'});
    _obs('子运行结果', subResult);
    await parent.dispose();

    final childRequestTools = <List<String>>[];
    for (final request in sidecar.sendRequests) {
      final tools = jsonDecode(request.toolsJson) as List<dynamic>;
      childRequestTools.add(
          [for (final tool in tools) (tool as Map)['name'] as String]);
    }
    _obs('每个请求的工具名', childRequestTools);
    expect(childRequestTools, isNotEmpty);
    for (final names in childRequestTools) {
      expect(names, contains('mcp__fixture__echo'),
          reason: '每个实例（含子 agent）都从同一个 manager 读工具');
    }

    // 群成员：覆盖层把模板工具收紧到 read_file，MCP 工具仍自动追加。
    final group = Session(
      id: 'g1',
      title: 'Group',
      agentType: 'general',
      createdAt: 1,
      updatedAt: 1,
    );
    registerTemplate(const ['read_file', 'write_file']);
    final member = await factory.createMember(
      group: group,
      member: const GroupMember(
        id: 'm1',
        groupSessionId: 'g1',
        name: '成员',
        templateName: 'general',
        overridesJson: '{"toolsSubset":["read_file"]}',
        createdAt: 1,
      ),
      workspace: Directory.current.path,
      viewLoader: GroupViewLoader(groupId: 'g1', messageRepo: msgRepo),
    );
    final memberNames = namesOf(member as Agent);
    _obs('群成员的工具名', memberNames);
    expect(memberNames, contains('read_file'));
    expect(memberNames, isNot(contains('write_file')),
        reason: '成员覆盖层仍然只按模板收紧');
    expect(memberNames, contains('mcp__fixture__echo'),
        reason: 'MCP 工具是全局追加，不该被成员覆盖层当成"模板工具"过滤');
    await member.dispose();

    // 覆盖层校验：把 mcp__ 名字写进子集必须被拒（它不在 ToolCatalog），
    // 否则 MCP 工具就成了绕过模板校验的后门。
    final overrides = AgentInstanceOverrides.parse(
        '{"toolsSubset":["mcp__fixture__echo"]}')!;
    Object? thrown;
    try {
      overrides.validateForSave(
        template: registry.lookup('general')!,
        knownTools: ToolCatalog.instance.nameSet,
      );
    } catch (e) {
      thrown = e;
    }
    _obs('覆盖层校验失败', thrown);
    expect(thrown, isNotNull);
    expect(thrown.toString(), contains('mcp__fixture__echo'));
  });
}
