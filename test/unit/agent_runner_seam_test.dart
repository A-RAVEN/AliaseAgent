import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:path/path.dart' as p;

/// 执行缝的静态类型守卫（change `add-external-harness-agent` 任务 7.1 / design D10）。
///
/// 抽接口本身不改变行为：这里用源码扫描钉住"上层只依赖接口"，其余由全量回归证明
/// 行为逐字不变。扫描点都是**声明**，注释里出现 Agent 不会命中。
void main() {
  late String lib;

  setUp(() {
    lib = p.join(Directory.current.path, 'lib');
  });

  void obs(String line) {
    // ignore: avoid_print
    print('  [OBS] $line');
  }

  String read(String relative) => File(p.join(lib, relative)).readAsStringSync();

  test('AgentRunner 接口存在且覆盖三类方法', () {
    final source = read('services/agent_runner.dart');
    obs('接口文件长度=${source.length}');
    expect(source, contains('abstract interface class AgentRunner'));
    for (final member in <String>[
      'String get handle',
      'AgentCallbacks get callbacks',
      'bool get isStreaming',
      'ContextSnapshot? get contextSnapshot',
      'Future<bool> ensureContext(',
      'Future<void> restore()',
      'Future<void> assembleMemberView()',
      'Future<List<Message>> memberViewForRound()',
      'Future<void> waitForRounds()',
      'void cancel()',
      'Future<void> dispose()',
      'Future<AgentRunResult> send(',
      'bool groupRoute = false',
    ]) {
      expect(source, contains(member), reason: '接口缺少 $member');
    }
  });

  test('Agent 实现接口（且行为代码没有第二份）', () {
    final source = read('services/agent.dart');
    obs('Agent 声明=${source.split('\n').firstWhere((l) => l.contains('class Agent '), orElse: () => '(未找到)')}');
    expect(source, contains('class Agent implements AgentRunner'));
    expect(source, contains('String get modelName => config.model;'));
  });

  test('注册表 / 控制器 / 组服务 / 核心只依赖接口', () {
    final registry = read('services/agent_registry.dart');
    final controller = read('services/agent_session_controller.dart');
    final groups = read('services/group_service.dart');
    final core = read('core/headless_core.dart');
    obs('registry lookup=${registry.contains('AgentRunner? lookup')} '
        'controller switch=${controller.contains('Future<AgentRunner> switchTemplate')} '
        'group ensure=${groups.contains('Future<AgentRunner> ensureMemberAgent')} '
        'core local=${core.contains('final AgentRunner agent;')}');

    expect(registry, contains('Map<String, AgentRunner> _agents'));
    expect(registry, isNot(contains('Map<String, Agent> _agents')));

    expect(controller, contains('Future<AgentRunner> switchTemplate'));
    expect(controller, contains('Function(AgentRunner agent)'));
    expect(controller, isNot(contains('Future<Agent> switchTemplate')));

    expect(groups, contains('Future<AgentRunner> ensureMemberAgent'));
    expect(groups, contains('Map<String, AgentRunner> runningAgents'));
    expect(groups, contains('AgentRunner? currentAgent'));
    expect(groups, isNot(contains('Map<String, Agent> runningAgents')));

    expect(core, contains('final AgentRunner agent;'));
    expect(core, contains('List<AgentRunner>.from(agents.instances)'));
    expect(core, isNot(contains('final Agent agent;')));
  });
}
