// 群主与发言路由的**真实模型**验收（change `group-smart-routing` 任务 5.1 / 5.2）。
//
// 形态与 `group_reaction_live_support.dart` 一致：真 sidecar DLL + 真模型 + 临时隔离
// 目录（配置副本 / 数据库 / 锁 / 工作区 / attachments 全在临时根，USERPROFILE 也被指向
// 那里），**绝不碰用户真实 `~/.aliasagent`**（运行前后指纹核对）。
//
// 两个 suite：
//   - 路由 suite（5.1）：3 人组指定群主，发一条只与单一成员分工相关的消息——断言只有群主
//     选中的成员起跑（未选中成员**零调用**）、`routingDecisions` 正确（owner/selected/
//     fallback=false/model/计量）、`@` 点名者必起跑；留截图供 `read_image`。
//   - 降级与生命周期 suite（5.2）：群主模板指向**不可达 provider** ⇒ 路由调用失败 ⇒ 可见
//     降级全员且链不阻塞；移除群主 ⇒ 级联清空、回退全员；无群主组建组行为与现状一致。
//
// 无窗口：两个入口任选
//   flutter test --tags live --run-skipped test/live/group_owner_routing_live_test.dart
//   flutter test --tags live --run-skipped test/live/group_owner_lifecycle_live_test.dart
import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:path/path.dart' as p;
import 'package:sqflite_common_ffi/sqflite_ffi.dart';

import 'package:alias_agent/core/headless_core.dart';
import 'package:alias_agent/models/agent_type_config.dart';
import 'package:alias_agent/models/app_config.dart';
import 'package:alias_agent/models/provider_config.dart';
import 'package:alias_agent/services/config_service.dart';
import 'package:alias_agent/services/database_service.dart';
import 'package:alias_agent/services/group_router.dart';
import 'package:alias_agent/services/sidecar_bridge.dart';

// 真实用户目录的运行前后指纹核对 + 无窗口 live 的基础设施（与既有 live suite 共用同一份
// 实现，不复制第二套）。
import '../test/integration/group_test_support.dart' show RealUserDirBaseline;
import 'group_reaction_live_support.dart' show LiveWs, RecordingSidecar, waitChain;

void _obs(String label, Object? value) {
  // ignore: avoid_print
  print('[OBS] $label: $value');
}

/// 一个 live 环境的全部隔离路径与运行对象。
class _LiveRig {
  _LiveRig({
    required this.root,
    required this.configPath,
    required this.workspace,
    required this.attachmentsDir,
    required this.baseline,
    required this.recorded,
    required this.core,
    required this.ws,
  });

  final Directory root;
  final String configPath;
  final String workspace;
  final String attachmentsDir;
  final RealUserDirBaseline baseline;
  final RecordingSidecar recorded;
  final HeadlessCore core;
  final LiveWs ws;

  /// 本组里「路由调用」的 handle（D2 的独立 handle）。
  String routerHandleOf(String groupId) => GroupRouter.handleFor(groupId);

  int routerRequestsOf(String groupId) => recorded.requests
      .where((request) => request.handle == routerHandleOf(groupId))
      .length;

  int memberRequestsOf(String handle) =>
      recorded.requests.where((request) => request.handle == handle).length;

  Future<void> stop({List<String> groupIds = const []}) async {
    // R.7：异步链未结束不得销毁侧车 / 删临时目录。先等终态（无进展上界 240s =
    // 产品模型请求硬超时 120s 的两倍；见 `model_gateway.cpp` 的 timeout_secs）。
    for (final groupId in groupIds) {
      try {
        await waitChain(ws, groupId, const Duration(minutes: 8),
            stallLimit: const Duration(seconds: 240));
      } catch (error) {
        // ignore: avoid_print
        print('[OBS] 清理前等链终态失败（已继续清理）：$error');
      }
    }
    try {
      await ws.close();
    } catch (_) {}
    try {
      await core.stop();
    } catch (_) {}
  }

  /// 隔离核对（真实 `~/.aliasagent` 的 db/config/core.lock 指纹不变）。
  void assertIsolation() {
    final differences = baseline.differences();
    _obs('真实用户目录差异', differences);
    if (differences.isNotEmpty) {
      // ignore: avoid_print
      print('[OBS] 临时根=${root.path} configPath=$configPath '
          'attachmentsDir=$attachmentsDir workspace=$workspace');
    }
    expect(differences, isEmpty,
        reason: 'live 用例绝不能写用户真实 ~/.aliasagent 的 db/config/core.lock');
    _obs('logs（已知副作用，只记录）', baseline.logsSummary);
  }
}

/// 起一个隔离的 live 环境；[mutateConfig] 可在保存临时配置前改配置（5.2 的坏群主模板）。
Future<_LiveRig> _startRig({
  String prefix = 'group_owner_live_',
  AppConfig Function(AppConfig config)? mutateConfig,
}) async {
  final loaded = ConfigService.load();
  final config = loaded.config;
  final complete = config != null &&
      config.providers.values
          .any((provider) => provider.apiKey.isNotEmpty && provider.baseUrl.isNotEmpty) &&
      config.agentTypes.isNotEmpty;
  if (!complete) {
    markTestSkipped(
        '用户配置不完整（api_key / base_url / agent_types）：跳过 live 群主路由用例');
    throw StateError('skip');
  }
  // `complete` 是 final 布尔且由 `config != null && …` 推出 ⇒ Dart 3 会把 config 提升
  // 为非空（不需要 `!`）。
  final effective = mutateConfig == null ? config : mutateConfig(config);

  final root = Directory.systemTemp.createTempSync(prefix);
  final configPath = p.join(root.path, 'config.json');
  ConfigService.save(effective, configPath: configPath);
  final workspace = p.join(root.path, 'workspace');
  Directory(workspace).createSync(recursive: true);
  final attachmentsDir = p.join(root.path, 'attachments');
  Directory(attachmentsDir).createSync(recursive: true);
  final baseline = RealUserDirBaseline.capture();
  // ignore: avoid_print
  print('[OBS] ${baseline.describe()}');

  sqfliteFfiInit();
  databaseFactory = databaseFactoryFfi;

  final recorded = RecordingSidecar(SidecarBridge.instance);
  final core = await HeadlessCoreRunner.start(
    configPath: configPath,
    lockPath: p.join(root.path, 'core.lock'),
    configOverride: null,
    sidecarLoader: () => recorded,
    openDatabaseOverride: () => DatabaseService.openAt(p.join(root.path, 'db')),
    attachmentsDir: attachmentsDir,
    // 路由验收不测压缩：关掉后台折叠，避免摘要调用混进请求计数。
    backgroundFoldEnabled: false,
  );
  Directory(p.join(root.path, 'db')).createSync(recursive: true);
  final ws = await LiveWs.connect(core.websocketUrl);
  _obs('核心', core.url);
  return _LiveRig(
    root: root,
    configPath: configPath,
    workspace: workspace,
    attachmentsDir: attachmentsDir,
    baseline: baseline,
    recorded: recorded,
    core: core,
    ws: ws,
  );
}

/// 真 sidecar 单例（live 必须走真实 DLL）。
// （直接用 `SidecarBridge.instance`；不在这里另造一层持有者。）

/// 建组 + 按顺序加成员（零工具：每个成员轮至多一次模型请求，耗时可控）。
Future<Map<String, dynamic>> _createGroup(
  _LiveRig rig, {
  required String title,
  required List<({String name, String template, String persona})> members,
  int maxRounds = 2,
}) async {
  final created = await rig.ws.request('group.create', {
    'title': title,
    'workspace': rig.workspace,
    'maxRounds': maxRounds,
    // 串行：live 断言围绕「谁起跑」的确定性，并行会让步骤交错（并行行为由 ⑥ 的
    // integration 用例覆盖）。
    'parallelEnabled': false,
  });
  final group = Map<String, dynamic>.from(created['result']['group'] as Map);
  final groupId = group['id'] as String;
  final out = <String, dynamic>{'group': group, 'members': <String, String>{}};
  for (final member in members) {
    final added = await rig.ws.request('group.member.add', {
      'groupId': groupId,
      'name': member.name,
      'templateName': member.template,
      'overrides': {
        'toolsSubset': <String>[],
        if (member.persona.isNotEmpty) 'systemPromptAppend': member.persona,
      },
    });
    (out['members'] as Map<String, String>)[member.name] =
        ((added['result'] as Map)['member'] as Map)['id'] as String;
  }
  return out;
}

/// 发一条消息并等链终态（异步契约：先断言 `started`，再轮询 `group.chain`）。
Future<Map<String, dynamic>> _sendAndWait(
  _LiveRig rig,
  String groupId,
  String text, {
  required Duration limit,
  required Duration stallLimit,
}) async {
  final response = await rig.ws.request('group.send', {
    'groupId': groupId,
    'text': text,
  });
  if (response['error'] != null) {
    throw StateError('group.send 失败：${response['error']}');
  }
  final started = Map<String, dynamic>.from(response['result'] as Map);
  _obs('group.send 回包', started);
  expect(started['status'], 'started',
      reason: '异步契约：group.send 必须在链结束前返回 started');
  return waitChain(rig.ws, groupId, limit, stallLimit: stallLimit);
}

void _dumpChain(String label, Map<String, dynamic> chain) {
  final steps = (chain['steps'] as List?) ?? const [];
  // ignore: avoid_print
  print('[OBS] $label status=${chain['status']} stopReason=${chain['stopReason']} '
      'rounds=${chain['rounds']} steps=${steps.length}');
  for (final raw in steps) {
    final step = raw as Map;
    // ignore: avoid_print
    print('[OBS]   trigger=${step['triggerSeq']} member=${step['memberId']} '
        'source=${step['source']} status=${step['status']} '
        'publicSeq=${step['publicSeq']}');
  }
  for (final raw in (chain['routingDecisions'] as List?) ?? const []) {
    // ignore: avoid_print
    print('[OBS]   路由决策=$raw');
  }
}

/// 一条决策在界面上的**期望渲染文本**（与 web `routingNotice` 同口径；截图脚本按它等）。
String _routingTextOf(
    Map<String, dynamic> decision, Map<String, String> memberNames) {
  if (decision['fallback'] == true) return '群主路由：全员（降级）';
  final selected =
      ((decision['selectedMemberIds'] as List?) ?? const []).cast<String>();
  if (selected.isEmpty) return '群主路由：无人需要回应';
  final byId = {for (final entry in memberNames.entries) entry.value: entry.key};
  return '群主路由：${selected.map((id) => byId[id] ?? id).join('、')}';
}

/// 驱动真实页面截图（无头 Edge），断言 PNG 非空。
Future<void> _shoot(
  _LiveRig rig, {
  required String groupTitle,
  required String ownerMemberId,
  required String expectRouting,
  required String shotName,
}) async {
  final shotPath = p.normalize(
      p.join(Directory.current.path, 'test', 'live_visual', '$shotName.png'));
  final script = p.join(Directory.current.path, 'web', 'e2e', 'group_owner_shot.mjs');
  final run = await Process.run(
    'node',
    [
      script,
      '--coreUrl=${rig.core.url.toString().replaceAll(RegExp(r'/$'), '')}',
      '--groupTitle=$groupTitle',
      '--ownerMemberId=$ownerMemberId',
      '--expectRouting=$expectRouting',
      '--shotPath=$shotPath',
    ],
    workingDirectory: p.join(Directory.current.path, 'web'),
  );
  _obs('截图脚本退出码', run.exitCode);
  _obs(
      '截图脚本 stdout 末尾',
      run.stdout
          .toString()
          .split('\n')
          .where((line) => line.trim().isNotEmpty)
          .toList()
          .reversed
          .take(6)
          .toList()
          .reversed);
  if (run.exitCode != 0) {
    // ignore: avoid_print
    print('[OBS] 截图脚本 stderr：${run.stderr}');
  }
  expect(run.exitCode, 0, reason: '真实页面驱动脚本必须成功（它同时验界面选择器）');
  final shot = File(shotPath);
  _obs('截图', {
    'path': shotPath,
    'exists': shot.existsSync(),
    'bytes': shot.existsSync() ? shot.lengthSync() : 0,
  });
  expect(shot.existsSync(), isTrue, reason: '必须生成 live 截图');
  expect(shot.lengthSync(), greaterThan(0), reason: '截图字节数不能为 0');
}

/// 5.1：群主路由收窄 + @ 点名必应（真实模型）。
void runGroupOwnerRoutingLiveSuite() {
  test('真实模型群主路由：只有选中成员起跑、routingDecisions 正确、@ 点名必起跑（隔离 + 截图）',
      () async {
    _LiveRig? rig;
    final groupIds = <String>[];
    try {
      final live = await _startRig(prefix: 'group_owner_routing_live_');
      rig = live;
      final templateName = ConfigService.load().config!.agentTypes.keys.first;
      final built = await _createGroup(
        live,
        title: '群主路由 live 组',
        members: [
          (
            name: '甲',
            template: templateName,
            persona: '你是本群群主，也是**财务与预算**负责人：只回答成本、预算、报价类问题。',
          ),
          (
            name: '乙',
            template: templateName,
            persona: '你只负责**前端界面与交互**：只回答界面、渲染、交互体验类问题。',
          ),
          (
            name: '丙',
            template: templateName,
            persona: '你只负责**数据库与存储**：只回答 SQL、索引、连接池、存储类问题。',
          ),
        ],
      );
      final group = built['group'] as Map<String, dynamic>;
      final groupId = group['id'] as String;
      groupIds.add(groupId);
      final members = built['members'] as Map<String, String>;
      final ownerId = members['甲']!;
      _obs('组 / 成员', {'groupId': groupId, 'members': members});

      final updated = await live.ws
          .request('group.update', {'groupId': groupId, 'ownerMemberId': ownerId});
      _obs('指定群主回包', (updated['result'] as Map)['group']);
      expect((updated['result'] as Map)['group']['ownerMemberId'], ownerId);

      // 等待上界（测试侧）：产品给每个模型请求设了硬超时 120s（model_gateway.cpp），
      // 本组上限 2 轮、最多 3 + 2 步 ⇒ 单步上界 240s（= 2×120s，请求超时 + 落库余量），
      // 每段总上界 = 240s × 5 步 = 20min（病态兜底；正常几分钟内结束）。
      const stallLimit = Duration(seconds: 240);
      const segmentLimit = Duration(minutes: 20);

      // 第一段：只与「数据库」分工相关的消息（不带 @ 点名）。
      //
      // 分工**写在消息里**：路由输入只有显示名（模板名 / 角色名 MUST NOT 进模型请求，
      // 身份锚口径），所以"谁负责什么"必须来自可见对话，而不是模板里。这也是本功能的
      // 真实使用前提（见用户文档的已知限制）。
      final first = await _sendAndWait(
        live,
        groupId,
        '分工先说明白：甲管财务与预算，乙管前端界面，丙管数据库与存储。'
        '现在数据库连接池经常耗尽、索引也慢——这条只跟负责数据库的同学有关，该怎么优化？',
        limit: segmentLimit,
        stallLimit: stallLimit,
      );
      _dumpChain('第一段', first);
      final firstText = jsonEncode(first);
      if (firstText.contains('402') || firstText.contains('余额不足')) {
        markTestSkipped('模型余额不足（402）：live 未验证，不伪造通过');
        return;
      }
      expect(first['status'], isNot('running'));
      final decisions = ((first['routingDecisions'] as List?) ?? const [])
          .cast<Map<String, dynamic>>();
      expect(decisions, isNotEmpty, reason: '有群主时每段触发都必须有路由决策');
      // 第一条决策 = 用户消息那条触发（后续决策是成员公开回复引发的新触发）。
      final decision = decisions.first;
      _obs('第一条路由决策（用户触发）', decision);
      expect(decision['ownerMemberId'], ownerId);
      expect(decision['fallback'], isFalse,
          reason: '正常路径不应降级（实测 $decision）');
      expect('${decision['model']}', isNotEmpty, reason: '决策必须记模型');
      expect((decision['inputTokens'] as num).toInt(), greaterThan(0),
          reason: '路由调用必须计量 input tokens');
      final selected =
          ((decision['selectedMemberIds'] as List?) ?? const []).cast<String>();
      _obs('选中的成员 id', selected);
      expect(selected, isNotEmpty, reason: '这条消息至少有一名相关成员');
      expect(selected.length, lessThan(3),
          reason: '「只与单一成员分工相关」的消息不应选中全员（实测 $selected）');
      // 路由只落在独立 handle 上（D2）：成员 handle 上的请求数就是"起跑次数"。
      expect(live.routerRequestsOf(groupId), greaterThan(0));
      final neverSelected = <String>{
        for (final entry in members.entries)
          if (!decisions.any((item) =>
              ((item['selectedMemberIds'] as List?) ?? const [])
                  .cast<String>()
                  .contains(entry.value)))
            entry.key,
      };
      _obs('全程从未被选中的成员', neverSelected);
      for (final name in neverSelected) {
        expect(live.memberRequestsOf('$groupId::${members[name]}'), 0,
            reason: '$name 从未被群主选中 ⇒ 必须零调用（无关成员零预算）');
      }
      // 选中的成员里至少有一个真的起跑（"选中 ≠ 必说"，但必须有成员真的被调用过）。
      final selectedStarted = selected.any(
          (id) => live.memberRequestsOf('$groupId::$id') > 0);
      _obs('选中成员里真的起跑过的数量',
          selected.where((id) => live.memberRequestsOf('$groupId::$id') > 0).length);
      expect(selectedStarted, isTrue, reason: '选中成员必须真的收到模型请求');
      expect((first['rounds'] as num).toInt(), lessThanOrEqualTo(2));

      // 截图：群主徽标 + 「群主路由：…」的真实页面。
      // 期望文本取**本链最后一条决策**的实际渲染（界面按最近一次决策显示；成员回复
      // 会带出新的触发与新决策，所以不能写死"丙"）。
      await _shoot(
        live,
        groupTitle: '群主路由 live 组',
        ownerMemberId: ownerId,
        expectRouting: _routingTextOf(decisions.last, members),
        shotName: 'group_owner_live',
      );

      // 第二段：@ 点名乙 ⇒ 无论路由选中谁，乙必须起跑（mention 强制）。
      final beforeMentionRouter = live.routerRequestsOf(groupId);
      final second = await _sendAndWait(
        live,
        groupId,
        '@乙 前端那边加载体验也说说，这个必须由乙回答。',
        limit: segmentLimit,
        stallLimit: stallLimit,
      );
      _dumpChain('第二段', second);
      final mentionSteps = ((second['steps'] as List?) ?? const [])
          .cast<Map<String, dynamic>>()
          .where((step) => step['memberId'] == members['乙'])
          .toList();
      _obs('乙的步骤', mentionSteps);
      expect(mentionSteps, isNotEmpty, reason: '@乙 必须让乙起跑');
      expect(mentionSteps.first['source'], 'mention',
          reason: '首个反应轮的 @ 点名必须是 mention 强制（实测 ${mentionSteps.first}）');
      expect(
          ['replied', 'forced_pass', 'forced_empty', 'failed'],
          contains(mentionSteps.first['status']),
          reason: '被点名的成员必须真的跑过（status 实测 ${mentionSteps.first['status']}）');
      _obs('第二段新增路由调用数', live.routerRequestsOf(groupId) - beforeMentionRouter);
      expect(live.routerRequestsOf(groupId), greaterThan(beforeMentionRouter),
          reason: '开启态下 @ 点名的触发仍是反应轮：路由照跑（mention 只保证必应）');

      live.assertIsolation();
    } finally {
      if (rig != null) await rig.stop(groupIds: groupIds);
    }
  }, timeout: Timeout.none);
}

/// 5.2：路由失败降级 + 群主移除级联 + 无群主回归（真实模型）。
void runGroupOwnerLifecycleLiveSuite() {
  test('真实模型：路由失败降级全员不阻塞、移除群主级联清空回退全员、无群主组建组与现状一致',
      () async {
    _LiveRig? rig;
    final groupIds = <String>[];
    try {
      // 坏群主模板：provider 指向必然连不上的地址（只影响**路由调用**，成员用真模板）。
      // 这是**临时配置副本**里的一处改动，用户真实配置不动。
      rig = await _startRig(
        prefix: 'group_owner_lifecycle_live_',
        mutateConfig: (config) {
          final base = config.agentTypes.values.first;
          final deadProvider = const ProviderConfig(
            apiKey: 'dead-key',
            baseUrl: 'http://127.0.0.1:1',
          );
          final deadTemplate = AgentTypeConfig(
            name: 'owner_dead',
            provider: 'dead-provider',
            model: base.model,
            systemPrompt: base.systemPrompt,
            tools: const [],
            maxContextTokens: base.maxContextTokens,
          );
          return config.copyWith(
            providers: {
              ...config.providers,
              'dead-provider': deadProvider,
            },
            agentTypes: {
              ...config.agentTypes,
              'owner_dead': deadTemplate,
            },
          );
        },
      );
      final live = rig;
      final templateName = ConfigService.load().config!.agentTypes.keys.first;
      // 顺序钉死：乙、丙（真模型）先，甲（坏群主模板）最后——降级后串行跑完全员时，
      // 前两位的发言能证明"降级真的让全员起跑"，第三位失败只是坏 provider 的预期结果。
      final built = await _createGroup(
        live,
        title: '群主降级 live 组',
        members: [
          (name: '乙', template: templateName, persona: '你只负责前端界面：简短回答。'),
          (name: '丙', template: templateName, persona: '你只负责数据库：简短回答。'),
          (name: '甲', template: 'owner_dead', persona: ''),
        ],
      );
      final groupId = (built['group'] as Map)['id'] as String;
      groupIds.add(groupId);
      final members = built['members'] as Map<String, String>;
      final ownerId = members['甲']!;
      _obs('组 / 成员', {'groupId': groupId, 'members': members});
      await live.ws.request('group.update', {'groupId': groupId, 'ownerMemberId': ownerId});

      const stallLimit = Duration(seconds: 240);
      const segmentLimit = Duration(minutes: 20);

      // ① 路由调用失败 ⇒ 可见降级全员，链不阻塞（能进终态）。
      final degraded = await _sendAndWait(
        rig,
        groupId,
        '帮我看一下这条消息该怎么处理。',
        limit: segmentLimit,
        stallLimit: stallLimit,
      );
      _dumpChain('降级段', degraded);
      expect(degraded['status'], isNot('running'), reason: '链必须进入终态（不阻塞）');
      final decisions = ((degraded['routingDecisions'] as List?) ?? const [])
          .cast<Map<String, dynamic>>();
      expect(decisions, isNotEmpty);
      final decision = decisions.last;
      _obs('降级决策', decision);
      expect(decision['fallback'], isTrue,
          reason: '群主 provider 不可达 ⇒ 必须可见降级（实测 $decision）');
      expect('${decision['reason']}', isNotEmpty, reason: '降级必须带原因');
      expect((decision['selectedMemberIds'] as List).toSet(),
          {members['乙'], members['丙'], members['甲']},
          reason: '降级 = 全员可反应');
      final steps = ((degraded['steps'] as List?) ?? const [])
          .cast<Map<String, dynamic>>();
      final ranNames = {
        for (final step in steps)
          if (step['status'] != 'failed')
            members.entries
                .firstWhere((entry) => entry.value == step['memberId'],
                    orElse: () => const MapEntry('?', '?'))
                .key,
      };
      _obs('降级段真正跑过的成员', ranNames);
      expect(ranNames, containsAll(['乙', '丙']),
          reason: '降级后真模型成员必须真的起跑（否则"全员"只是记录）');

      // 截图：页面显示「群主路由：全员（降级）」。
      await _shoot(
        rig,
        groupTitle: '群主降级 live 组',
        ownerMemberId: ownerId,
        expectRouting: '全员（降级）',
        shotName: 'group_owner_live_degraded',
      );

      // ② 移除群主 ⇒ ownerMemberId 级联清空；再发一条 ⇒ 回退全员、无路由记录。
      await live.ws.request('group.member.remove', {
        'groupId': groupId,
        'memberId': ownerId,
      });
      final list = await live.ws.request('group.list');
      final groupRow = ((list['result'] as Map)['groups'] as List)
          .singleWhere((entry) => (entry as Map)['id'] == groupId) as Map;
      _obs('移除群主后的 group.list.ownerMemberId', groupRow['ownerMemberId']);
      expect(groupRow['ownerMemberId'], isNull,
          reason: '移除群主成员 ⇒ owner_member_id 同事务清空');
      final routerBefore = live.routerRequestsOf(groupId);
      final afterRemove = await _sendAndWait(
        rig,
        groupId,
        '群主已经被移除，这条应该回退到全员可反应。',
        limit: segmentLimit,
        stallLimit: stallLimit,
      );
      _dumpChain('移除群主后', afterRemove);
      expect(((afterRemove['routingDecisions'] as List?) ?? const []), isEmpty,
          reason: '无群主 ⇒ 不记录任何路由决策');
      expect(live.routerRequestsOf(groupId), routerBefore,
          reason: '无群主 ⇒ 零路由调用');
      final afterSteps = ((afterRemove['steps'] as List?) ?? const []).length;
      _obs('移除群主后本段步骤数', afterSteps);
      expect(afterSteps, greaterThan(0), reason: '回退全员：仍应有成员起跑');
      expect(afterRemove['status'], isNot('running'));

      // ③ 无群主组建组行为与现状一致（回归）：另一组、不设群主、两名成员。
      final plain = await _createGroup(
        rig,
        title: '无群主回归 live 组',
        members: [
          (name: '乙', template: templateName, persona: '你只负责前端：一句话回答。'),
          (name: '丙', template: templateName, persona: '你只负责数据库：一句话回答。'),
        ],
        maxRounds: 1,
      );
      final plainGroupId = (plain['group'] as Map)['id'] as String;
      groupIds.add(plainGroupId);
      final plainRouterBefore = live.routerRequestsOf(plainGroupId);
      final plainChain = await _sendAndWait(
        rig,
        plainGroupId,
        '无群主的一条普通消息。',
        limit: segmentLimit,
        stallLimit: stallLimit,
      );
      _dumpChain('无群主回归', plainChain);
      expect(((plainChain['routingDecisions'] as List?) ?? const []), isEmpty);
      expect(live.routerRequestsOf(plainGroupId), plainRouterBefore,
          reason: '无群主 ⇒ 零路由调用（既有路径逐字不变）');
      expect((plainChain['steps'] as List).length, greaterThanOrEqualTo(2),
          reason: '既有全员规则：两名成员都应进入反应轮');

      live.assertIsolation();
    } finally {
      if (rig != null) await rig.stop(groupIds: groupIds);
    }
  }, timeout: Timeout.none);
}
