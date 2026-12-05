import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:sqflite_common_ffi/sqflite_ffi.dart';

import 'package:alias_agent/models/app_config.dart';
import 'package:alias_agent/models/session.dart';
import 'package:alias_agent/services/agent.dart';
import 'package:alias_agent/services/agent_factory.dart';
import 'package:alias_agent/services/agent_registry.dart';
import 'package:alias_agent/services/agent_type_registry.dart';
import 'package:alias_agent/services/database_service.dart';
import 'package:alias_agent/services/group_member_repository.dart';
import 'package:alias_agent/services/group_service.dart';
import 'package:alias_agent/services/message_repository.dart';
import 'package:alias_agent/services/provider_resolver.dart';
import 'package:alias_agent/services/session_repository.dart';
import 'package:alias_agent/services/summary_node_repository.dart';

import '../integration/helpers/fake_sidecar.dart';

/// `describeMembers` 的 Codex 分支（change `add-external-harness-agent` 任务 8.4）。
///
/// 不按 HTTP 路径解析 api_key / 窗口（这些字段对 Codex provider 不存在），但 provider
/// 仍必须存在/可解析；不抛错，effective 给 providerKind/model/thinkingEffort。
void main() {
  sqfliteFfiInit();
  databaseFactory = databaseFactoryFfi;

  late Directory dir;
  late SessionRepository sessions;
  late GroupMemberRepository members;
  late GroupService groups;

  setUp(() async {
    dir = Directory.systemTemp.createTempSync('group_effective_unit_');
    await DatabaseService.openAt(dir.path);
    sessions = SessionRepository();
    members = GroupMemberRepository();
    final config = AppConfig.fromJson({
      'version': 1,
      'providers': {
        'codex-local': {'kind': 'codex'},
      },
      'agent_types': {
        'external': {
          'provider': 'codex-local',
          'model': 'gpt-6.2-sol',
          'system_prompt': '你是外部成员。',
          'thinking_effort': 'high',
        },
      },
    });
    final templates = AgentTypeRegistry();
    for (final template in config.agentTypes.values) {
      templates.register(template);
    }
    final factory = AgentFactory(
      templates: templates,
      providerResolver: () => ProviderResolver(config),
      config: config,
      sidecar: FakeSidecar(),
      sessionRepo: sessions,
      messageRepo: MessageRepository(),
      summaryNodeRepo: SummaryNodeRepository(),
      registry: AgentRegistry(),
      memberRepo: members,
      backgroundFoldEnabled: false,
      summaryStoreOpen: () => false,
    );
    groups = GroupService(
      sidecar: FakeSidecar(),
      sessionRepo: sessions,
      memberRepo: members,
      messageRepo: MessageRepository(),
      summaryNodeRepo: SummaryNodeRepository(),
      agents: AgentRegistry(),
      factory: factory,
      templates: templates,
      callbacksForMember: (_) => const AgentCallbacks(),
    );
  });

  tearDown(() async {
    await DatabaseService.close();
    try {
      if (dir.existsSync()) dir.deleteSync(recursive: true);
    } catch (_) {}
  });

  void obs(String line) {
    // ignore: avoid_print
    print('  [OBS] $line');
  }

  test('Codex 成员：effective 可读、不报错、不声称工具/窗口', () async {
    final group = await sessions.create(title: '组', kind: Session.kindGroup);
    await members.add(
        groupId: group.id, name: '外部', templateName: 'external');
    final described = await groups.describeMembers(group.id);
    obs('describeMembers=$described');
    expect(described, hasLength(1));
    final effective = described.single['effective'] as Map;
    expect(effective['providerKind'], 'codex');
    expect(effective['model'], 'gpt-6.2-sol');
    expect(effective['thinkingEffort'], 'high');
    expect(effective.containsKey('tools'), isFalse);
    expect(effective.containsKey('maxContextTokens'), isFalse);
    expect(described.single.containsKey('error'), isFalse,
        reason: '不得按 HTTP 路径解析 api_key/窗口而报错');
  });
}
