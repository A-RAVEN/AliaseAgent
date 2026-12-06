import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:sqflite_common_ffi/sqflite_ffi.dart';

import 'package:alias_agent/models/agent_type_config.dart';
import 'package:alias_agent/models/app_config.dart';
import 'package:alias_agent/models/session.dart';
import 'package:alias_agent/services/agent.dart';
import 'package:alias_agent/services/agent_config_resolver.dart';
import 'package:alias_agent/services/agent_factory.dart';
import 'package:alias_agent/services/agent_registry.dart';
import 'package:alias_agent/services/agent_runner.dart';
import 'package:alias_agent/services/agent_type_registry.dart';
import 'package:alias_agent/services/database_service.dart';
import 'package:alias_agent/services/external/external_runner.dart';
import 'package:alias_agent/services/group_member_repository.dart';
import 'package:alias_agent/services/message_repository.dart';
import 'package:alias_agent/services/provider_resolver.dart';
import 'package:alias_agent/services/session_repository.dart';
import 'package:alias_agent/services/summary_node_repository.dart';
import 'package:alias_agent/services/tool_catalog.dart';

import '../integration/helpers/fake_sidecar.dart';

/// 工厂按 provider kind 分流（change `add-external-harness-agent` 任务 7.3 / design D10）。
void main() {
  sqfliteFfiInit();
  databaseFactory = databaseFactoryFfi;

  late Directory dir;
  late AppConfig config;
  late AgentTypeRegistry templates;
  late AgentRegistry agents;
  late FakeSidecar sidecar;
  late AgentFactory factory;

  setUp(() async {
    dir = Directory.systemTemp.createTempSync('factory_kind_');
    await DatabaseService.openAt(dir.path);
    // 工具目录由组合根播种；这里只给本文件用到的 read_file 一份最小定义。
    ToolCatalog.instance.seed({
      'read_file': {'name': 'read_file'},
    });
    config = AppConfig.fromJson({
      'version': 1,
      'providers': {
        'http-one': {
          'api_key': 'sk-x',
          'base_url': 'https://api.example.test',
        },
        'codex-local': {
          'kind': 'codex',
          'command': r'C:\tools\codex.exe',
        },
        'bad-kind': {'kind': 'gemini'},
      },
      'agent_types': {
        'http-template': {
          'provider': 'http-one',
          'model': 'claude-x',
          'system_prompt': '你是 HTTP 助手',
          'tools': <String>[],
          'max_context_tokens': 200000,
        },
        'codex-template': {
          'provider': 'codex-local',
          'model': 'gpt-6.2-sol',
          'system_prompt': '你是 Codex 助手',
          // tools 与内置同语义（2026-12-05 裁定）：名字照常校验；窗口/压缩阈值
          // 仍是不适用的键（原样保留、不参与执行）。
          'tools': ['read_file'],
          'max_context_tokens': 123456,
          'thinking_effort': 'ultra',
        },
        'bad-template': {
          'provider': 'bad-kind',
          'model': 'm',
        },
        'ghost-template': {
          'provider': 'no-such-provider',
          'model': 'm',
        },
      },
    });
    templates = AgentTypeRegistry();
    for (final template in config.agentTypes.values) {
      templates.register(template);
    }
    agents = AgentRegistry();
    sidecar = FakeSidecar();
    factory = AgentFactory(
      templates: templates,
      providerResolver: () => ProviderResolver(config),
      config: config,
      sidecar: sidecar,
      sessionRepo: SessionRepository(),
      messageRepo: MessageRepository(),
      summaryNodeRepo: SummaryNodeRepository(),
      registry: agents,
      memberRepo: GroupMemberRepository(),
      backgroundFoldEnabled: false,
      summaryStoreOpen: () => false,
    );
  });

  tearDown(() async {
    ToolCatalog.instance.reset();
    await DatabaseService.close();
    try {
      if (dir.existsSync()) dir.deleteSync(recursive: true);
    } catch (_) {}
  });

  void obs(String line) {
    // ignore: avoid_print
    print('  [OBS] $line');
  }

  Session sessionFor(String templateName) => Session(
        id: 's-$templateName',
        title: templateName,
        agentType: templateName,
        createdAt: 1,
        updatedAt: 1,
      );

  test('HTTP provider 仍创建内置 Agent（同一条 HTTP 路径）', () async {
    final agent = await factory.create(sessionFor('http-template'));
    obs('HTTP ⇒ ${agent.runtimeType} model=${agent.modelName}');
    expect(agent, isA<Agent>());
    expect(agent, isNot(isA<ExternalHarnessRunner>()));
    expect(agent.modelName, 'claude-x');
    expect(agents.lookup('s-http-template'), same(agent));
  });

  test('无 Provider 配置的本地模板用 Codex 默认模型创建实例', () async {
    config = config.copyWith(providers: {});
    factory.config = config;
    templates.register(AgentTypeConfig.fromJson('local', {
      'provider': localCodexTarget, 'model': '', 'tools': ['read_file'],
    }));
    final runner = await factory.create(sessionFor('local')) as ExternalHarnessRunner;
    expect(runner.modelName, isEmpty);
    expect(runner.toolBridge?.toolNames, ['read_file']);
    expect(config.providers, isEmpty);
  });

  test('Codex provider 创建外部 runner：不要求密钥、工具勾选进入工具桥', () async {
    final candidate = factory.resolveCandidate('codex-template');
    obs('codex 候选类型=${candidate.runtimeType}');
    expect(candidate, isA<ExternalCandidate>());
    final externalCandidate = candidate as ExternalCandidate;
    expect(externalCandidate.provider.isCodex, isTrue);

    sidecar.ensureContextCalls.clear();
    final runner = await factory.create(sessionFor('codex-template'));
    obs('Codex ⇒ ${runner.runtimeType} model=${runner.modelName} '
        'sidecar ensure=${sidecar.ensureContextCalls}');
    expect(runner, isA<ExternalHarnessRunner>(), reason: 'Codex provider 必须走外部 runner');
    expect(runner, isA<AgentRunner>());
    expect(runner.modelName, 'gpt-6.2-sol');
    // 14.2：只有**工具执行专用** sidecar 上下文（不建投影/压缩语义的上下文）。
    expect(sidecar.ensureContextCalls, contains('s-codex-template'));
    final external = runner as ExternalHarnessRunner;
    expect(external.member, isNull, reason: '单聊不是群成员');
    expect(external.toolBridge?.toolNames, ['read_file'],
        reason: '模板勾选的工具必须进入桥的工具面');
  });

  test('外部模板的未知工具被可归因拒绝（工具会经桥真实暴露）', () async {
    final invalid = AgentTypeConfig(
      name: 'codex-bad-tools',
      provider: 'codex-local',
      model: 'gpt-6.2-sol',
      systemPrompt: '',
      tools: const ['rm_rf'],
    );
    templates.register(invalid);
    Object? error;
    try {
      factory.resolveCandidate('codex-bad-tools');
    } catch (e) {
      error = e;
    }
    obs('未知工具 ⇒ $error');
    expect(error, isNotNull);
    expect('$error', contains('rm_rf'));
  });

  test('未知 provider kind 被可归因拒绝（不静默当 HTTP）', () async {
    Object? error;
    try {
      factory.resolveCandidate('bad-template');
    } catch (e) {
      error = e;
    }
    obs('未知 kind ⇒ $error');
    expect(error, isA<AgentConfigException>());
    expect('$error', contains('gemini'));
    expect('$error', contains('codex'));
  });

  test('模板引用未定义 provider 仍报错（不变量对两种 kind 都不变）', () async {
    Object? error;
    try {
      factory.resolveCandidate('ghost-template');
    } catch (e) {
      error = e;
    }
    obs('未定义 provider ⇒ $error');
    expect(error, isA<MissingAgentProviderException>());
    expect('$error', contains('no-such-provider'));
  });

  test('外部模板的窗口 / 档位不参与校验（保存侧已允许），工具照常创建', () async {
    final agent = await factory.create(sessionFor('codex-template'));
    obs('超档位 + 窗口 仍创建成功：${agent.runtimeType}');
    expect(agent, isA<ExternalHarnessRunner>());
  });
}
