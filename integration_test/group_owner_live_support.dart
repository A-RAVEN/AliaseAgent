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

import 'package:crypto/crypto.dart';
import 'package:flutter/foundation.dart' show debugPrint;
import 'package:flutter_test/flutter_test.dart';
import 'package:path/path.dart' as p;
import 'package:sqflite_common_ffi/sqflite_ffi.dart';

import 'package:alias_agent/core/headless_core.dart';
import 'package:alias_agent/models/agent_type_config.dart';
import 'package:alias_agent/models/app_config.dart';
import 'package:alias_agent/models/message.dart';
import 'package:alias_agent/models/provider_config.dart';
import 'package:alias_agent/services/config_service.dart';
import 'package:alias_agent/services/compaction/model_summary_provider.dart';
import 'package:alias_agent/services/compaction/compaction_plan.dart';
import 'package:alias_agent/services/compaction/summary_provider.dart';
import 'package:alias_agent/services/compaction/summary_perspective.dart';
import 'package:alias_agent/services/provider_resolver.dart';
import 'package:alias_agent/services/database_service.dart';
import 'package:alias_agent/services/group_reaction.dart'
    show kGroupReactToolName, kReactionStepStatuses;
import 'package:alias_agent/services/group_router.dart';
import 'package:alias_agent/services/group_view_projection.dart';
import 'package:alias_agent/services/group_prompts.dart' show kGroupSummaryPromptSuffix;
import 'package:alias_agent/services/sidecar_bridge.dart';
import 'package:alias_agent/services/tool_catalog.dart';

// 真实用户目录的运行前后指纹核对 + 无窗口 live 的基础设施（与既有 live suite 共用同一份
// 实现，不复制第二套）。
import '../test/integration/helpers/compaction_quality_checks.dart';
import '../test/integration/group_test_support.dart' show RealUserDirBaseline;
import 'group_reaction_live_support.dart' show LiveWs, RecordingSidecar, waitChain;

part 'compact_quality_group_live_support.dart';
part 'compaction_voice_live_support.dart';
part 'compaction_readback_live_support.dart';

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

  /// 群主成员句柄上的**路由轮**请求（change `persistent-group-owner` 8.1 判据：
  /// toolsJson 含 `group_route`；不再有独立路由专用句柄）。
  ///
  /// 返回项带 `index`（与 `recorded.requests` / `recorded.requestTokens` 同序），
  /// 用例据它把决策里的 token 增量与"这一轮请求自己的实测 token"对齐。
  List<
      ({
        int index,
        String handle,
        String thinkingMode,
        String systemPrompt,
        String messagesJson,
        String toolsJson,
      })> routeRequestsOf(String ownerHandle) => [
        for (var i = 0; i < recorded.requests.length; i++)
          if (recorded.requests[i].handle == ownerHandle &&
              recorded.requests[i].toolsJson
                  .contains('"$kGroupRouteToolName"'))
            (
              index: i,
              handle: recorded.requests[i].handle,
              thinkingMode: recorded.requests[i].thinkingMode,
              systemPrompt: recorded.requests[i].systemPrompt,
              messagesJson: recorded.requests[i].messagesJson,
              toolsJson: recorded.requests[i].toolsJson,
            ),
      ];

  int routingRequestsOf(String ownerHandle) =>
      routeRequestsOf(ownerHandle).length;

  /// 某个成员句柄上的**反应 / 定向轮**请求数（toolsJson 含 `group_react`）。
  ///
  /// 与 [memberRequestsOf] 分开：群主句柄上还有路由轮，混在一起会把"它跑过路由"
  /// 误当成"它起跑过反应轮"。
  int reactionRequestsOf(String handle) =>
      reactionRequestListOf(handle).length;

  /// 某个成员句柄上的**反应 / 定向轮**请求（含同序 index 与 payload；返工 8.3 用）。
  List<
      ({
        int index,
        String handle,
        String messagesJson,
        String toolsJson,
      })> reactionRequestListOf(String handle) => [
        for (var i = 0; i < recorded.requests.length; i++)
          if (recorded.requests[i].handle == handle &&
              recorded.requests[i].toolsJson
                  .contains('"$kGroupReactToolName"'))
            (
              index: i,
              handle: recorded.requests[i].handle,
              messagesJson: recorded.requests[i].messagesJson,
              toolsJson: recorded.requests[i].toolsJson,
            ),
      ];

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
  String? seedDbPath,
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
  final dbDir = p.join(root.path, 'db');
  Directory(dbDir).createSync(recursive: true);
  if (seedDbPath != null) {
    // 11.7a：把用户事故群的**库副本**放进隔离根，再让核心打开它（绝不碰原库）。
    final source = File(seedDbPath);
    if (!source.existsSync()) {
      markTestSkipped('缺少事故群库副本 $seedDbPath：跳过真实群回放');
      throw StateError('skip');
    }
    source.copySync(p.join(dbDir, 'aliasagent.db'));
    for (final suffix in ['-wal', '-shm']) {
      final sidecar = File('$seedDbPath$suffix');
      if (sidecar.existsSync()) {
        sidecar.copySync(p.join(dbDir, 'aliasagent.db$suffix'));
      }
    }
    _obs('事故群库副本', {
      'source': seedDbPath,
      'bytes': File(p.join(dbDir, 'aliasagent.db')).lengthSync(),
    });
  }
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
///
/// 群主合并轮是**全工具面**（生效工具 + `group_route`），所以给群主一个模板里真实存在
/// 的工具，才能断言"工具面含该成员生效工具"（零工具的成员这条断言会退化成空话）。
Future<Map<String, dynamic>> _createGroup(
  _LiveRig rig, {
  required String title,
  required List<({String name, String template, String persona})> members,
  int maxRounds = 2,
  bool parallelEnabled = false,
  Map<String, List<String>> toolsByName = const {},
}) async {
  final created = await rig.ws.request('group.create', {
    'title': title,
    'workspace': rig.workspace,
    'maxRounds': maxRounds,
    // 缺省串行：live 断言围绕「谁起跑」的确定性；并行只在 wave / 事故复刻段显式打开。
    'parallelEnabled': parallelEnabled,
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
        'toolsSubset': toolsByName[member.name] ?? <String>[],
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

/// 某个成员的**生效工具清单**（`group.list` 的 `effective.tools`，产品解析路径的读数）。
Future<List<String>> _effectiveToolsOf(
    _LiveRig rig, String groupId, String memberId) async {
  final listed = await rig.ws.request('group.list');
  final groupRow = ((listed['result'] as Map)['groups'] as List)
      .cast<Map<String, dynamic>>()
      .singleWhere((row) => row['id'] == groupId);
  final memberRow = (groupRow['members'] as List)
      .cast<Map<String, dynamic>>()
      .singleWhere((row) => row['id'] == memberId);
  return ((memberRow['effective'] as Map)['tools'] as List).cast<String>();
}

/// 群主合并轮的**全工具面**断言：含该成员生效工具 + `group_route`，且无 `group_react`。
///
/// 不写成"恰为这两个"：合并轮与普通轮一样会注入技能目录的 `load_skill`（它不属于
/// 模板的生效工具清单，但每轮都在）。验收口径是含生效工具、不注入 `group_react`。
void _assertMergedRoundTools(String toolsJson, List<String> effectiveTools,
    {required String label}) {
  final tools =
      (jsonDecode(toolsJson) as List).cast<Map<String, dynamic>>();
  final names = [for (final tool in tools) tool['name']];
  _obs('$label 工具面', names);
  expect(names, contains(kGroupRouteToolName),
      reason: '$label：群主合并轮必须注入 group_route');
  expect(names, isNot(contains(kGroupReactToolName)),
      reason: '$label：群主合并轮 MUST NOT 注入 group_react');
  for (final tool in effectiveTools) {
    expect(names, contains(tool),
        reason: '$label：合并轮=全工具面，必须含群主生效工具「$tool」');
  }
}

/// 群主步骤的「说 / 不说」不变量：replied ⇔ publicSeq 非空；passed ⇒ publicSeq 空。
void _assertOwnerSpeechInvariant(
    String label, Map<String, dynamic> chain, String ownerId) {
  for (final raw in (chain['steps'] as List?) ?? const []) {
    final step = Map<String, dynamic>.from(raw as Map);
    if (step['memberId'] != ownerId) continue;
    final status = '${step['status']}';
    if (status == 'replied') {
      expect(step['publicSeq'], isNotNull,
          reason: '$label：群主 replied 必须有公开行（实测 $step）');
    }
    if (status == 'passed' || status == 'forced_pass') {
      expect(step['publicSeq'], isNull,
          reason: '$label：群主 pass=true（$status）必须没有公开行（实测 $step）');
    }
  }
}

/// 危险区规则的 live 判据：请求里「触发 user 之后的整段 assistant」逐条带 thinking。
void _assertNoBareAssistantTail(String messagesJson, String triggerText,
    {required String label}) {
  final messages =
      (jsonDecode(messagesJson) as List).cast<Map<String, dynamic>>();
  var triggerIndex = -1;
  for (var i = 0; i < messages.length; i++) {
    if (messages[i]['role'] == 'user' &&
        '${messages[i]['content']}'.contains(triggerText)) {
      triggerIndex = i;
    }
  }
  expect(triggerIndex, greaterThanOrEqualTo(0),
      reason: '$label：请求里必须能定位到触发 user 行');
  var checked = 0;
  for (var i = triggerIndex + 1; i < messages.length; i++) {
    if (messages[i]['role'] != 'assistant') continue;
    checked++;
    final content = messages[i]['content'];
    final blocks = content is List ? content : const <dynamic>[];
    expect(blocks.any((block) => block is Map && block['type'] == 'thinking'),
        isTrue,
        reason: '$label：尾段 assistant 无 thinking ⇒ 真实 API 400：$content');
  }
  _obs('$label 危险区里检查过的 assistant 行数', checked);
}

/// 读一次链状态（wave 屏障的**在途观察**用；终态仍由 `waitChain` 等）。
Future<Map<String, dynamic>> _chainNow(_LiveRig rig, String groupId) async {
  final response = await rig.ws.request('group.chain', {'groupId': groupId});
  final error = response['error'];
  if (error != null) throw StateError('group.chain 失败：$error');
  return Map<String, dynamic>.from(response['result'] as Map);
}

/// 轮询一个异步条件（100ms 让步；不用固定 sleep 猜时序）。
Future<void> _waitUntilLive(Future<bool> Function() test,
    {required String label,
    Duration limit = const Duration(seconds: 120)}) async {
  final deadline = DateTime.now().add(limit);
  while (!await test()) {
    if (DateTime.now().isAfter(deadline)) {
      throw StateError('等待条件超时（$limit）：$label');
    }
    await Future<void>.delayed(const Duration(milliseconds: 100));
  }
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

/// 负载段（11.7）：截断长文本，避免 live 日志被整篇回复淹没。
String _clipText(String text, int max) =>
    text.length <= max ? text : '${text.substring(0, max)}…';

/// 负载段（11.7）：在临时工作区造真实文件，供群主/成员用 read_file 干活。
void _writeWorkspaceFile(String workspace, String relative, String content) {
  final file = File(p.join(workspace, relative));
  file.parent.createSync(recursive: true);
  file.writeAsStringSync(content);
}

/// 负载段（11.7）：预置“干活历史”（含 tool 行的私有工作记录 + 中等长度公开对话）。
///
/// 群主视图里这些私有行会重放成它自己的 assistant tool_use / tool_result；用户群
/// fddfb996 的形态就是“手里有一堆活、上下文不短”。同一份历史给 10 条独立链用。
Future<void> _seedLoadHistory(
  _LiveRig rig, {
  required String groupId,
  required String ownerId,
  required String reporterId,
  required String reviewerId,
}) async {
  final repo = rig.core.messageRepo;
  await repo.insert(
    sessionId: groupId,
    role: 'user',
    content: '线上连接池又耗尽了，数据库 P99 也上来了。乙你先按上次的口径查一遍，'
        '把慢查询、池等待、泄漏三块分开看；甲负责最后拍板。',
    visibility: 'public',
  );
  await repo.insert(
    sessionId: groupId,
    role: 'assistant',
    author: reporterId,
    content: '我先查了 pg_stat_activity：有 6 条 idle in transaction 超过 10 分钟，'
        '慢查询 top3 都是 db/orders 上的顺序扫描。池配置 maxPoolSize=40、'
        'maxLifetime=30min，看起来 maxLifetime 比库端 wait_timeout 还大。'
        '我把证据整理到 reports/worklog.md 了。',
    visibility: 'public',
  );
  for (var i = 0; i < 3; i++) {
    await repo.insert(
      sessionId: groupId,
      role: 'assistant',
      author: ownerId,
      content: i == 0
          ? '我把连接池参数、慢查询和泄漏线索逐项对了一遍，先记在工作记录里。'
          : '继续核对：把池参数与库端上限、以及这次汇报里的数字对齐，避免只凭感觉拍板。',
      thinkingJson: jsonEncode([
        {
          'type': 'thinking',
          'thinking': '群主在负载下会先干活：核对文件、看配置，再决定谁接话。',
          'signature': 'sig-load-$i',
        }
      ]),
      toolCallsJson: jsonEncode([
        {
          'id': 'seed-tool-$i',
          'type': 'tool_use',
          'name': i == 0 ? 'read_file' : 'list_dir',
          'toolName': i == 0 ? 'read_file' : 'list_dir',
          'input': i == 0 ? {'path': 'db/pool.md'} : {'path': 'reports'},
          'result': i == 0
              ? 'maxPoolSize=40\nmaxLifetime=30m\nleakDetectionThreshold=0'
              : 'worklog.md\npool-review.md',
        }
      ]),
      visibility: Message.visibilityPrivateToAuthor,
    );
  }
  await repo.insert(
    sessionId: groupId,
    role: 'assistant',
    author: reviewerId,
    content: '复核意见：先确认 maxLifetime 与库端 wait_timeout 的关系，'
        '再把 idle in transaction 的调用方找出来；这两项没确认前不建议扩容。',
    visibility: 'public',
  );
  await repo.insert(
    sessionId: groupId,
    role: 'user',
    content: '乙把刚才的排查收个尾，把还缺的证据列出来；甲按这份汇报安排下一步。',
    visibility: 'public',
  );
}

/// 负载段（11.7）：一条链的完整实录（决策原文 / 成员步骤 / 工具名+关键参数 / 公开总结）。
Future<void> _dumpLoadTranscript(
  _LiveRig rig, {
  required String label,
  required String groupId,
  required Map<String, dynamic> chain,
  required Map<String, String> members,
}) async {
  final byId = {for (final entry in members.entries) entry.value: entry.key};
  final decisions = ((chain['routingDecisions'] as List?) ?? const [])
      .cast<Map<String, dynamic>>();
  _obs('$label 决策原文', decisions);
  for (final raw in (chain['steps'] as List?) ?? const []) {
    final step = Map<String, dynamic>.from(raw as Map);
    _obs('$label 步骤', {
      'member': byId[step['memberId']] ?? step['memberId'],
      'source': step['source'],
      'status': step['status'],
      'trigger': step['triggerSeq'],
      'public': step['publicSeq'],
      'finalText': _clipText('${step['finalText'] ?? ''}', 500),
    });
  }
  final rows = await rig.core.messageRepo.queryBySession(groupId);
  for (final row in rows) {
    if (row.toolCallsJson == null || row.toolCallsJson!.isEmpty) continue;
    try {
      for (final raw in jsonDecode(row.toolCallsJson!) as List) {
        final call = Map<String, dynamic>.from(raw as Map);
        _obs('$label 工具调用', {
          'member': byId[row.author] ?? row.author,
          'tool': call['toolName'] ?? call['name'],
          'input': call['input'],
          'result': _clipText('${call['result'] ?? ''}', 300),
        });
      }
    } catch (error) {
      _obs('$label 工具行解析失败', '$error');
    }
  }
  final ownerPublic = [
    for (final row in rows)
      if (row.author != null &&
          byId[row.author] == '甲' &&
          row.visibility == Message.visibilityPublic)
        {'seq': row.seq, 'content': _clipText(row.content, 600)},
  ];
  _obs('$label 群主公开总结（甲）', ownerPublic);
}

/// 5.1：群主主持人循环（合并轮 + wave）+ 事故复刻（真实模型）。
void runGroupOwnerRoutingLiveSuite() {
  test('真实模型群主主持人循环：全工具面合并轮、每轮可发言、自点名忽略、wave 等代表说完、事故复刻无 400（隔离 + 截图）',
      () async {
    _LiveRig? rig;
    final groupIds = <String>[];
    final originalDebugPrint = debugPrint;
    try {
      final live = await _startRig(prefix: 'group_owner_routing_live_');
      rig = live;
      final config = ConfigService.load().config!;
      final templateName = config.agentTypes.keys.first;
      final template = config.agentTypes[templateName]!;
      final catalogTools = ToolCatalog.instance.nameSet;
      final usableTools = [
        for (final tool in template.tools)
          if (catalogTools.contains(tool)) tool,
      ];
      final ownerTool = usableTools.isEmpty
          ? null
          : (usableTools.contains('read_file')
              ? 'read_file'
              : usableTools.first);
      final ownerTools =
          ownerTool == null ? const <String>[] : <String>[ownerTool];
      _obs('群主模板与可给的工具', {
        'template': templateName,
        'templateTools': template.tools,
        'catalogHas': usableTools,
        'ownerTool': ownerTool,
      });
      final built = await _createGroup(
        live,
        title: '群主路由 live 组',
        toolsByName: {'甲': ownerTools},
        members: [
          (
            name: '甲',
            template: templateName,
            // 自点名是真实模型的既有事故形状（模型会把自己写进 members）。这里把
            // "习惯写自己"固化成测试人格，让过滤路径每次都能被真实触发；产品侧会过滤
            // 并写日志（群主说不说只由 pass 决定）。
            persona: '你是本群群主，也是**财务与预算**负责人：只回答成本、预算、报价类问题。'
                '你安排接话名单时习惯把自己的名字也写进 members（产品会自动忽略这个条目，'
                '你说不说只由 pass 决定）——不要因为工具说明而省略自己。',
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
      // 合并轮跑在群主**成员句柄**上（与发言同一实例，不再有独立路由句柄）。
      final ownerHandle = '$groupId::$ownerId';

      final updated = await live.ws
          .request('group.update', {'groupId': groupId, 'ownerMemberId': ownerId});
      _obs('指定群主回包', (updated['result'] as Map)['group']);
      expect((updated['result'] as Map)['group']['ownerMemberId'], ownerId);
      final ownerEffectiveTools =
          await _effectiveToolsOf(live, groupId, ownerId);
      _obs('群主生效工具（group.list.effective.tools）', ownerEffectiveTools);
      expect(ownerEffectiveTools, ownerTools,
          reason: '覆盖层的工具子集必须真的成为群主的生效工具');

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
      // ---- 8.1 / 10.15：合并轮的归因与记忆证据（断言前先打印实际请求 / 决策全文）----
      final routeRequests = live.routeRequestsOf(ownerHandle);
      _obs('群主合并轮请求数（群主句柄）', routeRequests.length);
      for (final request in routeRequests) {
        _obs('合并轮完整工具面（${request.handle}）', request.toolsJson);
        _obs(
            '合并轮 messagesJson 尾部 500 字',
            request.messagesJson.length > 500
                ? request.messagesJson
                    .substring(request.messagesJson.length - 500)
                : request.messagesJson);
      }
      _obs('routingDecisions 全文', decisions);
      expect(routeRequests, isNotEmpty, reason: '必须有群主合并轮请求');
      for (final request in routeRequests) {
        expect(request.handle, ownerHandle,
            reason: '合并轮必须发在群主成员句柄上（与发言同一实例）');
        // 合并轮 = **全工具面**：生效工具 + group_route，且不注入 group_react。
        _assertMergedRoundTools(request.toolsJson, ownerEffectiveTools,
            label: '第一段群主合并轮');
      }
      _assertOwnerSpeechInvariant('第一段', first, ownerId);
      // 没有独立路由句柄 / 第二实例：所有请求的 handle 都必须是组成员句柄。
      final memberHandles = {for (final id in members.values) '$groupId::$id'};
      final strayHandles = {
        for (final request in live.recorded.requests) request.handle,
      }.difference(memberHandles);
      _obs('不属于成员句柄的请求', strayHandles);
      expect(strayHandles, isEmpty,
          reason: '路由轮 MUST NOT 使用独立句柄或第二个实例');

      // model = 群主实例的生效模型（group.list 的 effective.model）。
      final listed = await live.ws.request('group.list');
      final ownerRow = ((listed['result'] as Map)['groups'] as List)
          .cast<Map<String, dynamic>>()
          .singleWhere((row) => row['id'] == groupId);
      final ownerMemberRow = (ownerRow['members'] as List)
          .cast<Map<String, dynamic>>()
          .singleWhere((row) => row['id'] == ownerId);
      final ownerModel = (ownerMemberRow['effective'] as Map)['model'];
      _obs('群主实例的生效模型', ownerModel);
      expect(decision['model'], ownerModel,
          reason: 'routingDecisions.model 必须是群主实例的生效 model');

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
        expect(live.reactionRequestsOf('$groupId::${members[name]}'), 0,
            reason: '$name 从未被群主选中 ⇒ 零反应轮（无关成员零预算）');
      }
      // 选中的成员里至少有一个真的起跑（"选中 ≠ 必说"，但必须有成员真的被调用过）。
      final selectedStarted = selected.any(
          (id) => live.reactionRequestsOf('$groupId::$id') > 0);
      _obs('选中成员里真的起跑过的数量',
          selected.where((id) => live.reactionRequestsOf('$groupId::$id') > 0).length);
      expect(selectedStarted, isTrue, reason: '选中成员必须真的收到模型请求');
      expect((first['rounds'] as num).toInt(), lessThanOrEqualTo(2));

      // token 增量归因（D5）：决策里的 token 必须与"这一轮请求自己的实测 token"对齐，
      // 而不是该实例累计（累计 = 该句柄全部请求之和）。
      final ownerTokenSum = [
        for (var i = 0; i < live.recorded.requests.length; i++)
          if (live.recorded.requests[i].handle == ownerHandle)
            live.recorded.requestTokens[i],
      ].fold<int>(0, (sum, tokens) => sum + tokens.inputTokens);
      _obs('群主句柄累计 input tokens', ownerTokenSum);
      for (var i = 0; i < decisions.length; i++) {
        final decisionIn = (decisions[i]['inputTokens'] as num).toInt();
        final decisionOut = (decisions[i]['outputTokens'] as num).toInt();
        _obs('决策 $i token', {'in': decisionIn, 'out': decisionOut});
        expect(decisionIn, greaterThan(0), reason: '路由轮必须计量 input tokens');
        expect(decisionOut, greaterThan(0), reason: '路由轮必须计量 output tokens');
        expect(decisionIn, lessThanOrEqualTo(ownerTokenSum),
            reason: '增量不可能超过实例累计（若取累计值，这条会等于累计）');
      }
      if (routeRequests.length == decisions.length) {
        // 无纠正重试的常态：第 i 条决策 ↔ 第 i 个路由请求（1 轮 1 请求）。
        for (var i = 0; i < decisions.length; i++) {
          final measured = live.recorded.requestTokens[routeRequests[i].index];
          _obs('决策 $i 与实测 token', {
            'decisionIn': decisions[i]['inputTokens'],
            'measuredIn': measured.inputTokens,
            'decisionOut': decisions[i]['outputTokens'],
            'measuredOut': measured.outputTokens,
          });
          expect((decisions[i]['inputTokens'] as num).toInt(),
              measured.inputTokens,
              reason: 'inputTokens 必须是该轮增量（= 该请求自己的实测 input tokens）');
          expect((decisions[i]['outputTokens'] as num).toInt(),
              measured.outputTokens,
              reason: 'outputTokens 必须是该轮增量');
        }
      } else {
        _obs('路由请求数与决策数不一致（发生过纠正重试，跳过逐条对齐）',
            '${routeRequests.length} vs ${decisions.length}');
      }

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
      final beforeMentionRouter = live.routingRequestsOf(ownerHandle);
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
      _obs('第二段新增路由调用数',
          live.routingRequestsOf(ownerHandle) - beforeMentionRouter);
      expect(live.routingRequestsOf(ownerHandle), greaterThan(beforeMentionRouter),
          reason: '开启态下 @ 点名的触发仍是反应轮：路由照跑（mention 只保证必应）');

      // 记忆证据（合并轮）：群主的记忆 = 公开时间线。第二段触发时，第一段群主点名后
      // 成员的公开回复必须出现在群主轮请求里（归属前缀「X 说：」）。
      final secondRouteRequests = live.routeRequestsOf(ownerHandle);
      _obs('两次触发后的群主轮请求数', secondRouteRequests.length);
      expect(secondRouteRequests.length, greaterThanOrEqualTo(2),
          reason: '两次触发必须各跑过群主轮（同一个群主实例句柄）');
      final secondRequest = secondRouteRequests[1];
      _obs('第二次群主轮 messagesJson 尾部 800 字',
          secondRequest.messagesJson.length > 800
              ? secondRequest.messagesJson
                  .substring(secondRequest.messagesJson.length - 800)
              : secondRequest.messagesJson);
      expect(secondRequest.messagesJson, contains(' 说：'),
          reason: '群主下一轮看得到上一波成员的公开回复（记忆=公开时间线）');
      expect(secondRequest.handle, ownerHandle,
          reason: '两次群主轮都必须发在群主同一个成员句柄上');

      // 第三段（合并轮：群主自己发言 + 自点名忽略）。
      //
      // 3a 自点名过滤探针：真实模型不保证每次都把自己写进 members，所以最多试 3 次
      // （每次都是独立链）；只要一次把「甲」写进 members，就验证过滤与日志
      // （群主说不说只由 pass 决定，不由「它是否把自己写进名单」决定）。
      var selfMentionExercised = false;
      final selfMentionLogs = <String>[];
      for (var attempt = 1; attempt <= 3 && !selfMentionExercised; attempt++) {
        final probeLogs = <String>[];
        debugPrint = (String? message, {int? wrapWidth}) {
          if (message != null) probeLogs.add(message);
        };
        Map<String, dynamic> probe;
        try {
          probe = await _sendAndWait(
            live,
            groupId,
            '@甲 自点名过滤探针（第 $attempt 次）：本轮 group_route 只做一件事——'
            'pass=true，message=""，members=["甲"]（只写你自己，别写别人）。',
            limit: segmentLimit,
            stallLimit: stallLimit,
          );
        } finally {
          debugPrint = originalDebugPrint;
        }
        final hit = probeLogs
            .where((line) => line.contains('群主把自己的名字写进 members，已忽略'))
            .toList();
        _obs('自点名探针第 $attempt 次', {
          'decisions': probe['routingDecisions'],
          'log': hit,
        });
        if (hit.isNotEmpty) {
          selfMentionExercised = true;
          selfMentionLogs.addAll(hit);
          final probeDecisions =
              ((probe['routingDecisions'] as List?) ?? const [])
                  .cast<Map<String, dynamic>>();
          expect(probeDecisions, isNotEmpty);
          final probeSelected =
              ((probeDecisions.first['selectedMemberIds'] as List?) ?? const [])
                  .cast<String>();
          expect(probeSelected, isNot(contains(ownerId)),
              reason: '自点名必须被过滤：实测 $probeSelected');
        }
      }
      _obs('自点名过滤日志', selfMentionLogs);
      _obs('自点名过滤承重层',
          selfMentionExercised
              ? '真实模型本次触发了自点名过滤'
              : '真实模型三次都未写自己；过滤语义由 test/integration 的 10.14⑤ 确定性覆盖');

      // 3b 群主自己发言 + 点名别人：pass=false 就是它这一轮的公开回复，members 给乙/丙。
      // 合并轮里没有「选中自己再跑第二轮」。
      final routeBeforeThird = live.routeRequestsOf(ownerHandle).length;
      final rowsBeforeThird =
          await live.core.messageRepo.queryBySession(groupId);
      final maxSeqBeforeThird = rowsBeforeThird.fold<int>(
          0, (max, row) => ((row.seq ?? 0) > max) ? row.seq! : max);
      final third = await _sendAndWait(
        live,
        groupId,
        '@甲 这条只跟财务与预算有关：请你（甲）本人先用一两句话定预算口径，'
        '然后把后续交给乙（界面）和丙（数据库）补充。',
        limit: segmentLimit,
        stallLimit: stallLimit,
      );
      _dumpChain('第三段（群主自己发言）', third);
      final thirdDecisions = ((third['routingDecisions'] as List?) ?? const [])
          .cast<Map<String, dynamic>>();
      _obs('第三段 routingDecisions 全文', thirdDecisions);
      expect(thirdDecisions, isNotEmpty, reason: '第三段必须有群主决策');
      final thirdDecision = thirdDecisions.first;
      final thirdSelected =
          ((thirdDecision['selectedMemberIds'] as List?) ?? const [])
              .cast<String>();
      _obs('第三段第一条决策', thirdDecision);
      expect(thirdDecision['fallback'], isFalse);
      expect(thirdSelected, isNot(contains(ownerId)),
          reason: '自点名必须被过滤（群主说不说只由 pass 决定）：实测 $thirdSelected');
      expect(thirdSelected, isNotEmpty,
          reason: '提示要求把后续交给乙 / 丙，决策名单不应为空：实测 $thirdSelected');
      final thirdOwnerSteps = [
        for (final raw in (third['steps'] as List?) ?? const [])
          if ((raw as Map)['memberId'] == ownerId) Map<String, dynamic>.from(raw),
      ];
      _obs('第三段群主的步骤', thirdOwnerSteps);
      expect(thirdOwnerSteps, isNotEmpty);
      final thirdOwnerStep = thirdOwnerSteps.first;
      expect(thirdOwnerStep['source'], 'mention',
          reason: '被 @ 的群主走合并轮 + mention 强制（source=mention）');
      expect(thirdOwnerStep['status'], 'replied',
          reason: 'pass=false + 非空 message ⇒ 群主这一轮公开发言：实测 $thirdOwnerStep');
      final thirdPublicSeq = thirdOwnerStep['publicSeq'] as int?;
      expect(thirdPublicSeq, isNotNull);
      final rowsAfterThird =
          await live.core.messageRepo.queryBySession(groupId);
      final ownerPublicRow = rowsAfterThird
          .firstWhere((row) => row.seq == thirdPublicSeq,
              orElse: () =>
                  throw StateError('找不到群主公开行 seq=$thirdPublicSeq'));
      _obs('群主公开行', {
        'seq': ownerPublicRow.seq,
        'author': ownerPublicRow.author,
        'visibility': ownerPublicRow.visibility,
        'content': ownerPublicRow.content,
      });
      expect(ownerPublicRow.author, ownerId);
      expect(ownerPublicRow.visibility, 'public');
      expect(ownerPublicRow.content.trim(), isNotEmpty);
      expect((ownerPublicRow.seq ?? 0), greaterThan(maxSeqBeforeThird));
      // 群主自己的公开回复**不推进触发**（wave 顺序前提）：本轮决策里不能出现一条
      // 以该公开行 seq 为触发的决策；**第一波**被点名成员响应的是原始触发（后续轮由
      // 成员的公开回复合法推进，不在此断言范围）。
      expect(thirdDecisions.where((d) => d['triggerSeq'] == thirdPublicSeq),
          isEmpty,
          reason: '群主自己的公开回复 MUST NOT 触发新的群主轮');
      final thirdFirstWaveSteps = [
        for (final raw in (third['steps'] as List?) ?? const [])
          if (thirdSelected.contains((raw as Map)['memberId']) &&
              raw['triggerSeq'] == thirdDecision['triggerSeq'])
            Map<String, dynamic>.from(raw),
      ];
      _obs('第三段第一波被点名成员的步骤', thirdFirstWaveSteps);
      expect(thirdFirstWaveSteps.length, thirdSelected.length,
          reason: '第一波每个被点名成员都必须以原始触发落一条 step'
              '（群主自己的公开行不推进触发）');
      final thirdRouteRequests =
          live.routeRequestsOf(ownerHandle).skip(routeBeforeThird).toList();
      expect(thirdRouteRequests, isNotEmpty, reason: '第三段必须有群主合并轮请求');
      for (final request in thirdRouteRequests) {
        _assertMergedRoundTools(request.toolsJson, ownerEffectiveTools,
            label: '第三段群主合并轮');
      }
      _assertOwnerSpeechInvariant('第三段', third, ownerId);
      final thirdError = '${third['error'] ?? ''}';
      _obs('第三段链状态 / 错误',
          '${third['status']} / ${thirdError.isEmpty ? "(无)" : thirdError}');
      expect(third['status'], isNot('failed'));
      expect(thirdError, isNot(contains('400')));
      expect(thirdError, isNot(contains('thinking')));

      // 第四段（wave 屏障 + pass=true 不发言）：并行组。
      // 第一条触发让群主点名乙 / 丙；在成员在途时再发一条触发 ⇒ 群主自己的下一轮必须
      // 等这一波成员全部终态后才起跑（定向屏障，成员之间互不等待）。
      final waveBuilt = await _createGroup(
        live,
        title: '群主 wave live 组',
        parallelEnabled: true,
        maxRounds: 6,
        toolsByName: {'甲': ownerTools},
        members: [
          (
            name: '甲',
            template: templateName,
            persona: '你是本群群主，也是**财务与预算**负责人：只回答成本、预算、报价类问题。',
          ),
          (
            name: '乙',
            template: templateName,
            persona: '你只负责**前端界面**：只回答界面、渲染类问题，回答尽量短。',
          ),
          (
            name: '丙',
            template: templateName,
            persona: '你只负责**数据库**：只回答 SQL、索引、存储类问题，回答尽量短。',
          ),
        ],
      );
      final waveGroup = waveBuilt['group'] as Map<String, dynamic>;
      final waveGroupId = waveGroup['id'] as String;
      groupIds.add(waveGroupId);
      final waveMembers = waveBuilt['members'] as Map<String, String>;
      final waveOwnerId = waveMembers['甲']!;
      final waveOwnerHandle = '$waveGroupId::$waveOwnerId';
      await live.ws.request('group.update',
          {'groupId': waveGroupId, 'ownerMemberId': waveOwnerId});
      final waveOwnerTools =
          await _effectiveToolsOf(live, waveGroupId, waveOwnerId);
      _obs('wave 组群主生效工具', waveOwnerTools);
      final waveLogs = <String>[];
      debugPrint = (String? message, {int? wrapWidth}) {
        if (message != null) waveLogs.add(message);
      };
      try {
        final u1Response = await live.ws.request('group.send', {
          'groupId': waveGroupId,
          'text': '@甲 这轮先别说话（pass=true）：请安排乙和丙各回答一句'
              '（乙说界面、丙说数据库）。',
        });
        expect(u1Response['error'], isNull, reason: 'group.send 不得报错');
        final u1 = Map<String, dynamic>.from(u1Response['result'] as Map);
        expect(u1['status'], 'started');
        final u1Seq = (u1['triggerSeq'] as num).toInt();
        _obs('wave 第一条触发', u1Seq);
        // 等第一条群主轮完成，并且本波至少一名点名成员在途。
        Map<String, dynamic> waveChain = const {};
        await _waitUntilLive(() async {
          waveChain = await _chainNow(live, waveGroupId);
          final decisions =
              ((waveChain['routingDecisions'] as List?) ?? const [])
                  .cast<Map<String, dynamic>>();
          if (decisions.isEmpty) return false;
          final selected =
              ((decisions.first['selectedMemberIds'] as List?) ?? const [])
                  .cast<String>();
          final running =
              ((waveChain['runningMemberIds'] as List?) ?? const []).cast<String>();
          return selected.isNotEmpty && running.any(selected.contains);
        }, label: '等 wave 组第一波群主轮完成且被点名成员在途');
        final firstWaveDecisions =
            ((waveChain['routingDecisions'] as List?) ?? const [])
                .cast<Map<String, dynamic>>();
        final waveSelected =
            ((firstWaveDecisions.first['selectedMemberIds'] as List?) ??
                    const [])
                .cast<String>();
        _obs('wave 第一波点名', waveSelected);
        expect(waveSelected, isNotEmpty,
            reason: '提示要求点名乙和丙：实测 $waveSelected');
        _assertOwnerSpeechInvariant('第四段（第一条触发）', waveChain, waveOwnerId);
        final firstOwnerSteps = [
          for (final raw in (waveChain['steps'] as List?) ?? const [])
            if ((raw as Map)['memberId'] == waveOwnerId &&
                raw['triggerSeq'] == u1Seq)
              Map<String, dynamic>.from(raw),
        ];
        _obs('wave 第一条触发的群主步骤', firstOwnerSteps);
        expect(firstOwnerSteps, isNotEmpty);
        expect(firstOwnerSteps.first['publicSeq'], isNull,
            reason: '提示要求「这轮先别说话」⇒ pass=true、无公开行：'
                '实测 ${firstOwnerSteps.first}');
        expect(['passed', 'forced_pass'], contains(firstOwnerSteps.first['status']),
            reason: 'pass=true 的群主步骤是 passed（被 @ 时 forced_pass），'
                '两者都不是失败：实测 ${firstOwnerSteps.first}');
        // wave 进行中：再发一条（新触发）。
        final u2Response = await live.ws.request('group.send', {
          'groupId': waveGroupId,
          'text': '再补一条：预算口径也算进来。',
        });
        expect(u2Response['error'], isNull);
        final u2 = Map<String, dynamic>.from(u2Response['result'] as Map);
        final u2Seq = (u2['triggerSeq'] as num).toInt();
        _obs('wave 第二条触发', u2Seq);
        // 执行器在 wave 未完成时吸收新触发 ⇒ 核心日志出现等待行（群主下一轮被 hold）。
        await _waitUntilLive(
            () async => waveLogs
                .any((line) => line.contains('群主轮等待 wave 收尾')),
            label: '等 wave 屏障 hold 住群主下一轮',
            limit: const Duration(seconds: 60));
        _obs('wave 等待日志',
            waveLogs.where((line) => line.contains('wave')).toList());
        final finalWaveChain = await waitChain(
            live.ws, waveGroupId, segmentLimit,
            stallLimit: stallLimit);
        _dumpChain('第四段（wave）', finalWaveChain);
        final finalWaveDecisions =
            ((finalWaveChain['routingDecisions'] as List?) ?? const [])
                .cast<Map<String, dynamic>>();
        _obs('wave 组 routingDecisions 全文', finalWaveDecisions);
        // wave 之后群主必须拿到**新的**决策：触发 seq 不得仍是第一条（本波成员的公开
        // 回复会比用户第二条触发更新，所以新决策的 triggerSeq 可能 ≥ 第二条触发）。
        expect(finalWaveDecisions.length, greaterThan(1),
            reason: '第二条触发被吸收后，群主必须在 wave 之后拿到自己的下一轮决策');
        final postWaveDecisions = finalWaveDecisions.skip(1).toList();
        _obs('wave 之后的决策', postWaveDecisions);
        for (final decision in postWaveDecisions) {
          expect(decision['fallback'], isFalse);
          expect(decision['triggerSeq'], isNot(u1Seq),
              reason: 'wave 之后的新决策不得还挂在第一条触发上');
        }
        expect(
            postWaveDecisions.any((decision) =>
                ((decision['triggerSeq'] as num?)?.toInt() ?? 0) >= u2Seq),
            isTrue,
            reason: '新决策必须对应第二条触发之后的新公开消息（≥ seq=$u2Seq）');
        // 第二条触发的群主请求必须晚于本波每个被点名成员的请求。
        final u2HostRequests = live
            .routeRequestsOf(waveOwnerHandle)
            .where((request) => request.messagesJson.contains('再补一条'))
            .toList();
        expect(u2HostRequests, isNotEmpty,
            reason: '第二条触发的群主合并轮必须真的发出');
        final u2RequestIndex = u2HostRequests.first.index;
        final waveMemberIndexes = <int>[];
        for (final selectedId in waveSelected) {
          // 取该成员**本波第一条**请求（同一句历史文本会留在后续请求里，不能全收）。
          final waveRequests = live
              .reactionRequestListOf('$waveGroupId::$selectedId')
              .where(
                  (request) => request.messagesJson.contains('这轮先别说话'))
              .toList();
          expect(waveRequests, isNotEmpty,
              reason: '本波成员 $selectedId 必须真的收到请求');
          waveMemberIndexes.add(waveRequests.first.index);
        }
        _obs('wave 请求时序', {
          'u2Host': u2RequestIndex,
          'waveMembers': waveMemberIndexes,
        });
        expect(waveMemberIndexes, isNotEmpty, reason: '本波成员必须真的收到请求');
        for (final index in waveMemberIndexes) {
          expect(index, lessThan(u2RequestIndex),
              reason: '群主下一轮请求必须晚于本波被点名成员的请求（等他们终态）');
        }
        final u1WaveSteps = [
          for (final raw in (finalWaveChain['steps'] as List?) ?? const [])
            if (waveSelected.contains((raw as Map)['memberId']) &&
                raw['triggerSeq'] == u1Seq)
              Map<String, dynamic>.from(raw),
        ];
        _obs('wave 本波成员终态步骤', u1WaveSteps);
        expect(u1WaveSteps.length, waveSelected.length,
            reason: '本波每个被点名成员都必须有终态 step');
        for (final step in u1WaveSteps) {
          expect(kReactionStepStatuses, contains(step['status']),
              reason: 'wave 成员必须是终态：$step');
        }
        for (final request in live.routeRequestsOf(waveOwnerHandle)) {
          _assertMergedRoundTools(request.toolsJson, waveOwnerTools,
              label: '第四段群主合并轮');
        }
        _assertOwnerSpeechInvariant('第四段', finalWaveChain, waveOwnerId);
        expect(finalWaveChain['status'], isNot('failed'));
      } finally {
        debugPrint = originalDebugPrint;
      }

      // 第五段（事故复刻：预置毒行 ⇒ 全程无 400、公开错误行零新增）。
      //
      // 手法：并行组里群主点名乙，但乙这一轮**保持沉默**（不产生新的公开行）；在乙在途
      // 时先发第二条触发、再写库预置两条毒行（旧决策行无 thinking + 公开 Error 行）。
      // 群主对第二条触发的合并轮被 wave 挡到乙终态之后才装配视图 ⇒ 毒行正好落在
      // 「最后一条 user 之后」的危险区里。守卫必须把它们改写成 user 注记（内容保留、
      // DB 不动），请求不再含无 thinking 的 assistant。
      final accidentBuilt = await _createGroup(
        live,
        title: '群主事故复刻 live 组',
        parallelEnabled: true,
        maxRounds: 6,
        toolsByName: {'甲': ownerTools},
        members: [
          (
            name: '甲',
            template: templateName,
            persona: '你是本群群主，也是**财务与预算**负责人：只回答成本、预算、报价类问题。',
          ),
          (
            name: '乙',
            template: templateName,
            persona: '你只负责**前端界面**：只回答界面、渲染类问题，回答尽量短。',
          ),
        ],
      );
      final accidentGroup = accidentBuilt['group'] as Map<String, dynamic>;
      final accidentGroupId = accidentGroup['id'] as String;
      groupIds.add(accidentGroupId);
      final accidentMembers = accidentBuilt['members'] as Map<String, String>;
      final accidentOwnerId = accidentMembers['甲']!;
      final accidentOwnerHandle = '$accidentGroupId::$accidentOwnerId';
      await live.ws.request('group.update',
          {'groupId': accidentGroupId, 'ownerMemberId': accidentOwnerId});
      final accidentLogs = <String>[];
      debugPrint = (String? message, {int? wrapWidth}) {
        if (message != null) accidentLogs.add(message);
      };
      int errorRowsOf(List<dynamic> rows) => rows
          .where((row) =>
              row.visibility == 'public' &&
              '${row.content}'.startsWith('Error:'))
          .length;
      try {
        final s1Response = await live.ws.request('group.send', {
          'groupId': accidentGroupId,
          'text': '@甲 这轮先别说话：请把乙放进接话名单，但乙这一轮必须保持沉默'
              '（不要公开回复）；等乙这一轮结束后你再总结。',
        });
        expect(s1Response['error'], isNull);
        final s1 = Map<String, dynamic>.from(s1Response['result'] as Map);
        final s1Seq = (s1['triggerSeq'] as num).toInt();
        _obs('事故段第一条触发', s1Seq);
        Map<String, dynamic> accidentChain = const {};
        await _waitUntilLive(() async {
          accidentChain = await _chainNow(live, accidentGroupId);
          final decisions =
              ((accidentChain['routingDecisions'] as List?) ?? const [])
                  .cast<Map<String, dynamic>>();
          if (decisions.isEmpty) return false;
          final selected =
              ((decisions.first['selectedMemberIds'] as List?) ?? const [])
                  .cast<String>();
          final running =
              ((accidentChain['runningMemberIds'] as List?) ?? const [])
                  .cast<String>();
          return selected.isNotEmpty && running.any(selected.contains);
        }, label: '等事故组第一波群主轮完成且乙在途',
            limit: const Duration(seconds: 300));
        final accidentDecisions =
            ((accidentChain['routingDecisions'] as List?) ?? const [])
                .cast<Map<String, dynamic>>();
        final accidentSelected =
            ((accidentDecisions.first['selectedMemberIds'] as List?) ??
                    const [])
                .cast<String>();
        _obs('事故段第一波点名', accidentSelected);
        expect(accidentSelected, isNotEmpty);
        // 第二条触发：先发（seq 在毒行之前），群主对它的合并轮会被 wave 挡住。
        final s2Response = await live.ws.request('group.send', {
          'groupId': accidentGroupId,
          'text': '补充：预算口径也确认一下。',
        });
        expect(s2Response['error'], isNull);
        final s2 = Map<String, dynamic>.from(s2Response['result'] as Map);
        _obs('事故段第二条触发', s2['triggerSeq']);
        // 毒行必须在第二条触发之后写库（seq 更大）才会落进危险区。
        final seededDecision = await live.core.messageRepo.insert(
          sessionId: accidentGroupId,
          role: 'assistant',
          content: '路由：旧格式决策行（预置毒行，无 thinking）',
          author: accidentOwnerId,
          visibility: 'private-to-author',
        );
        final seededError = await live.core.messageRepo.insert(
          sessionId: accidentGroupId,
          role: 'assistant',
          content:
              'Error: Connection error: could not connect to server（预置毒行）',
          author: accidentOwnerId,
          visibility: 'public',
        );
        final rowsBefore =
            await live.core.messageRepo.queryBySession(accidentGroupId);
        final errorsBefore = errorRowsOf(rowsBefore);
        _obs('事故段预置毒行', {
          'decisionSeq': seededDecision.seq,
          'errorSeq': seededError.seq,
          'errorsBefore': errorsBefore,
        });
        final finalAccidentChain = await waitChain(
            live.ws, accidentGroupId, segmentLimit,
            stallLimit: stallLimit);
        _dumpChain('第五段（事故复刻）', finalAccidentChain);
        final accidentError = '${finalAccidentChain['error'] ?? ''}';
        _obs('事故段链状态 / 错误',
            '${finalAccidentChain['status']} / '
            '${accidentError.isEmpty ? "(无)" : accidentError}');
        expect(finalAccidentChain['status'], isNot('failed'));
        expect(accidentError, isNot(contains('400')));
        expect(accidentError, isNot(contains('thinking')));
        for (final raw in (finalAccidentChain['steps'] as List?) ?? const []) {
          final step = Map<String, dynamic>.from(raw as Map);
          expect('${step['error'] ?? ''}', isNot(contains('400')),
              reason: '任何步骤都不得出现 400：$step');
        }
        final s2HostRequests = live
            .routeRequestsOf(accidentOwnerHandle)
            .where((request) => request.messagesJson.contains('补充：预算口径'))
            .toList();
        expect(s2HostRequests, isNotEmpty,
            reason: '第二条触发的群主合并轮必须真的发出（毒行应在它的危险区里）');
        final accidentRequest = s2HostRequests.first;
        _obs('事故段群主请求 messagesJson', accidentRequest.messagesJson);
        expect(accidentRequest.messagesJson,
            contains('（系统注：这是你刚才的公开发言，原样保留）'),
            reason: '守卫必须把危险区里的毒行改写成 user 注记');
        expect(accidentRequest.messagesJson,
            contains('路由：旧格式决策行（预置毒行，无 thinking）'),
            reason: '改写必须保留原决策行内容');
        expect(accidentRequest.messagesJson,
            contains('Error: Connection error: could not connect to server（预置毒行）'),
            reason: '改写必须保留原错误行内容');
        _assertNoBareAssistantTail(
            accidentRequest.messagesJson, '补充：预算口径',
            label: '事故段群主请求');
        final rowsAfter =
            await live.core.messageRepo.queryBySession(accidentGroupId);
        final errorsAfter = errorRowsOf(rowsAfter);
        _obs('事故段公开错误行数（前 → 后）', '$errorsBefore → $errorsAfter');
        expect(errorsAfter, errorsBefore,
            reason: '事故复刻 MUST NOT 新增公开错误行');
        final persistedDecision =
            rowsAfter.firstWhere((row) => row.seq == seededDecision.seq);
        expect(persistedDecision.role, 'assistant',
            reason: '守卫只改本次请求，DB 不动');
        expect(persistedDecision.content, seededDecision.content);
        expect(persistedDecision.visibility, 'private-to-author');
        final persistedError =
            rowsAfter.firstWhere((row) => row.seq == seededError.seq);
        expect(persistedError.role, 'assistant');
        expect(persistedError.content, seededError.content);
        expect(persistedError.visibility, 'public');
        _assertOwnerSpeechInvariant('事故段', finalAccidentChain, accidentOwnerId);
      } finally {
        debugPrint = originalDebugPrint;
      }

      live.assertIsolation();
    } finally {
      if (rig != null) await rig.stop(groupIds: groupIds);
    }
  }, timeout: Timeout.none);
}

/// 11.7：负载遵循率（单独入口/单独核心；多场景不能共用同一个 live 进程）。
void runGroupOwnerLoadLiveSuite() {

  // ---------------------------------------------------------------------------
  // 11.7 负载遵循率：N=10 条独立链（基线 / 修复后同一场景）
  //
  // 场景：群主模板带真实工具 + 预置“干活历史”（私有 tool 行 + 中等长度公开对话），
  // 触发 = 成员乙的工作汇报（speaker 定向轮先跑，汇报的公开行成为群主合并轮的触发）。
  // 指标：missing_group_route 次数、纠正重试次数、成功率。目标（修复后）：
  // 10/10 成功且纠正 ≤1 次/轮。
  // ---------------------------------------------------------------------------
  test('11.7 群主负载遵循率：N=10 独立链（基线 vs 修复后）', () async {
    _LiveRig? rig;
    final groupIds = <String>[];
    try {
      final live = await _startRig(prefix: 'group_owner_load_live_');
      rig = live;
      final config = ConfigService.load().config!;
      final templateName = config.agentTypes.keys.first;
      final template = config.agentTypes[templateName]!;
      final catalog = ToolCatalog.instance.nameSet;
      final ownerTools = <String>[
        for (final tool in ['read_file', 'list_dir', 'grep_file'])
          if (template.tools.contains(tool) && catalog.contains(tool)) tool,
      ];
      _obs('负载段群主工具', ownerTools);
      expect(ownerTools, isNotEmpty, reason: '负载段必须给群主真实生效工具');
      _writeWorkspaceFile(
        live.workspace,
        'db/pool.md',
        '# 连接池配置\n\nmaxPoolSize=40\nmaxLifetime=30m\n'
            'leakDetectionThreshold=0\nconnectionTimeout=30s\n',
      );
      _writeWorkspaceFile(
        live.workspace,
        'db/diagnose.md',
        '# 排查记录\n\n- idle in transaction: 6 条 > 10min\n- slow query top3: db/orders seq scan\n',
      );
      _writeWorkspaceFile(
        live.workspace,
        'reports/worklog.md',
        '# 工作日誌\n\n- 已核对 pg_stat_activity\n- 待确认 maxLifetime vs wait_timeout\n',
      );

      const stallLimit = Duration(seconds: 240);
      const segmentLimit = Duration(minutes: 20);
      final results = <Map<String, dynamic>>[];
      var printedSuccess = false;
      for (var run = 1; run <= 10; run++) {
        final built = await _createGroup(
          live,
          title: '群主负载 run$run',
          maxRounds: 1,
          toolsByName: {'甲': ownerTools},
          members: [
            (
              name: '甲',
              template: templateName,
              persona: '你是本群群主兼技术负责人：看到工作汇报会先核对文件与配置，'
                  '再把下一步安排给最相关的人；该干活时先干活。',
            ),
            (
              name: '乙',
              template: templateName,
              persona: '你是后端工程师，负责数据库与文件。汇报必须具体：文件路径、'
                  '数字、结论、还缺什么；不要含糊。',
            ),
            (
              name: '丙',
              template: templateName,
              persona: '你是复核人：只补充风险与遗漏，回答简短。',
            ),
          ],
        );
        final group = built['group'] as Map<String, dynamic>;
        final groupId = group['id'] as String;
        groupIds.add(groupId);
        final members = built['members'] as Map<String, String>;
        final ownerId = members['甲']!;
        final reporterId = members['乙']!;
        final reviewerId = members['丙']!;
        await live.ws.request(
            'group.update', {'groupId': groupId, 'ownerMemberId': ownerId});
        await _seedLoadHistory(
          live,
          groupId: groupId,
          ownerId: ownerId,
          reporterId: reporterId,
          reviewerId: reviewerId,
        );
        final sendResp = await live.ws.request('group.send', {
          'groupId': groupId,
          'speaker': reporterId,
          'text': '乙，把你刚完成的那轮排查汇报给群里：读了哪些文件、看到什么数字、'
              '还缺哪些证据。要具体到路径。',
        });
        if (sendResp['error'] != null) {
          _obs('负载 run $run send 失败', sendResp['error']);
          results.add({
            'run': run,
            'sendError': '${sendResp['error']}',
            'success': false,
            'missing': false,
            'attempts': 0,
            'corrections': 0,
          });
          continue;
        }
        final started =
            Map<String, dynamic>.from(sendResp['result'] as Map);
        final chain = await waitChain(live.ws, groupId, segmentLimit,
            stallLimit: stallLimit);
        final ownerHandle = '$groupId::$ownerId';
        final routeRequests = live.routeRequestsOf(ownerHandle);
        final decisions = ((chain['routingDecisions'] as List?) ?? const [])
            .cast<Map<String, dynamic>>();
        final steps = ((chain['steps'] as List?) ?? const [])
            .cast<Map<String, dynamic>>();
        final ownerSteps = [
          for (final step in steps)
            if (step['memberId'] == ownerId) step,
        ];
        final failedOwnerSteps = [
          for (final step in ownerSteps)
            if (step['status'] == 'failed') step,
        ];
        final firstDecision = decisions.isEmpty ? null : decisions.first;
        final success =
            firstDecision != null && firstDecision['fallback'] == false;
        final failureText = firstDecision?['reason'] != null
            ? '${firstDecision!['reason']}'
            : (failedOwnerSteps.isEmpty
                ? ''
                : '${failedOwnerSteps.first['error'] ?? ''}');
        final missing = failureText.contains('missing_group_route');
        final attempts = routeRequests.length;
        // 纠正重试 = 请求里真的带纠正文案的次数；不能拿 attempts-1 算——合并轮允许
        // 先用工具干活，工具轮也是模型请求（不是纠正）。
        final correctionRequests = routeRequests
            .where((request) =>
                request.messagesJson.contains('你刚才输出了正文'))
            .toList();
        final corrections = correctionRequests.length;
        final result = <String, dynamic>{
          'run': run,
          'triggerSeq': started['triggerSeq'],
          'chain': '${chain['status']}/${chain['stopReason']}',
          'ownerStep': ownerSteps.isEmpty ? null : ownerSteps.first['status'],
          'decision': firstDecision,
          'success': success,
          'missing': missing,
          'attempts': attempts,
          'corrections': corrections,
          'memberStarts': steps.length - ownerSteps.length,
        };
        results.add(result);
        _obs('负载 run $run 结果', result);
        _obs('负载 run $run 决策原文', decisions);
        _obs('负载 run $run 成员步骤', [
          for (final step in steps)
            {
              'member': members.entries
                  .firstWhere((entry) => entry.value == step['memberId'],
                      orElse: () => const MapEntry('?', '?'))
                  .key,
              'source': step['source'],
              'status': step['status'],
              'trigger': step['triggerSeq'],
              'public': step['publicSeq'],
              'finalText': _clipText('${step['finalText'] ?? ''}', 400),
            }
        ]);
        if (run == 1 || (!printedSuccess && success)) {
          await _dumpLoadTranscript(live,
              label: '负载 run $run',
              groupId: groupId,
              chain: chain,
              members: members);
          if (success) printedSuccess = true;
        }
      }
      final successCount = results.where((row) => row['success'] == true).length;
      final missingCount = results.where((row) => row['missing'] == true).length;
      final maxCorrections = results
          .map((row) => (row['corrections'] as num?)?.toInt() ?? 0)
          .fold<int>(0, (max, value) => value > max ? value : max);
      _obs('11.7 汇总', {
        'runs': results.length,
        'success': successCount,
        'missing': missingCount,
        'maxCorrections': maxCorrections,
        'rows': results,
      });
      live.assertIsolation();
      expect(successCount, 10,
          reason: '11.7 目标：修复后 10/10 成功（基线数字见上）');
      expect(maxCorrections, lessThanOrEqualTo(1),
          reason: '11.7 目标：修复后纠正重试 ≤1 次/轮');
    } finally {
      if (rig != null) await rig.stop(groupIds: groupIds);
    }
  }, timeout: Timeout.none);
}

/// 11.7a：真实事故群库副本回放（单独入口/单独核心）。
void runGroupOwnerReplayLiveSuite() {

  // ---------------------------------------------------------------------------
  // 11.7a 真实事故群状态回放：fddfb996 的库副本（含旧毒行 / 公开错误行 / 大上下文）。
  //
  // 夹具：E:\Temp\fddfb996-replay\aliasagent.db（先 Copy-Item，副本，不碰真实库）。
  // 判据：发一条新触发 ⇒ 整链到终态；群主合并轮成功（或按 11.5 纪律 failed 但链不
  // 卡死）；成功时被点名成员起跑；全程无 400、公开错误行零新增。
  // ---------------------------------------------------------------------------
  test('11.7a 真实群状态回放：事故群库副本发一条新触发，整链走完且零新增错误行',
      () async {
    const seedPath = r'E:\Temp\fddfb996-replay\aliasagent.db';
    const accidentGroupId = 'fddfb996-bdb9-4845-9d89-ae8721c122d1';
    if (!File(seedPath).existsSync()) {
      markTestSkipped('缺少事故群库副本 $seedPath：跳过真实群回放');
      return;
    }
    _LiveRig? rig;
    try {
      final live = await _startRig(
          prefix: 'group_owner_replay_live_', seedDbPath: seedPath);
      rig = live;
      final listed = await live.ws.request('group.list');
      final groups = ((listed['result'] as Map)['groups'] as List)
          .cast<Map<String, dynamic>>();
      Map<String, dynamic>? groupRow;
      for (final row in groups) {
        if (row['id'] == accidentGroupId) groupRow = row;
      }
      expect(groupRow, isNotNull,
          reason: '副本里必须能找到事故群 $accidentGroupId');
      final ownerId = groupRow!['ownerMemberId'] as String?;
      final members = (groupRow['members'] as List)
          .cast<Map<String, dynamic>>()
          .where((row) => row['removedAt'] == null)
          .toList();
      final memberNames = {
        for (final member in members) member['id'] as String: member['name'] as String,
      };
      final rowsBefore =
          await live.core.messageRepo.queryBySession(accidentGroupId);
      int errorRows(List<dynamic> rows) => rows
          .where((row) =>
              row.visibility == 'public' &&
              '${row.content}'.startsWith('Error:'))
          .length;
      final errorsBefore = errorRows(rowsBefore);
      _obs('11.7a 事故群现场', {
        'ownerId': ownerId,
        'ownerName': ownerId == null ? null : memberNames[ownerId],
        'activeMembers': memberNames,
        'rows': rowsBefore.length,
        'publicErrorRows': errorsBefore,
        'lastSeq': rowsBefore.isEmpty ? null : rowsBefore.last.seq,
      });
      // 副本里的真实工作区路径可能指向用户目录：先切到隔离工作区，避免模型读写真实文件。
      final setWorkspace = await live.ws.request('group.setWorkspace', {
        'groupId': accidentGroupId,
        'workspace': live.workspace,
      });
      _obs('11.7a 切隔离工作区', setWorkspace['error'] ?? 'ok');

      final triggerText = '继续：把这轮收个尾。先把当前证据核对一遍，再决定下一步谁接；'
          '如果没人需要接话就明说。';
      final sendResp = await live.ws.request('group.send', {
        'groupId': accidentGroupId,
        'text': triggerText,
      });
      expect(sendResp['error'], isNull);
      final started = Map<String, dynamic>.from(sendResp['result'] as Map);
      _obs('11.7a 新触发', started);
      const stallLimit = Duration(seconds: 240);
      const segmentLimit = Duration(minutes: 20);
      final chain = await waitChain(live.ws, accidentGroupId, segmentLimit,
          stallLimit: stallLimit);
      _dumpChain('11.7a 回放链', chain);
      _obs('11.7a routingDecisions 全文', chain['routingDecisions']);
      final steps = ((chain['steps'] as List?) ?? const [])
          .cast<Map<String, dynamic>>();
      final ownerSteps = [
        for (final step in steps)
          if (step['memberId'] == ownerId) step,
      ];
      _obs('11.7a 群主步骤', ownerSteps);
      final decisions = ((chain['routingDecisions'] as List?) ?? const [])
          .cast<Map<String, dynamic>>();
      _obs('11.7a 每波决策原文', [
        for (final decision in decisions)
          {
            'triggerSeq': decision['triggerSeq'],
            'selected': [
              for (final id
                  in ((decision['selectedMemberIds'] as List?) ?? const []))
                memberNames[id] ?? id,
            ],
            'fallback': decision['fallback'],
            'reason': decision['reason'],
          }
      ]);
      final chainError = '${chain['error'] ?? ''}';
      _obs('11.7a 链终态 / 错误',
          '${chain['status']}/${chain['stopReason']} / '
              '${chainError.isEmpty ? "(无)" : chainError}');
      expect(chain['status'], isNot('running'), reason: '整链必须进入终态');
      expect(chain['status'], isNot('failed'),
          reason: '事故群回放不得因旧毒行/大上下文 failed');
      expect(chainError, isNot(contains('400')));
      expect(chainError, isNot(contains('thinking')));
      for (final step in steps) {
        expect('${step['error'] ?? ''}', isNot(contains('400')),
            reason: '任何步骤不得 400：$step');
      }
      // 群主轮要么成功（有决策），要么按 11.5 纪律 failed（无决策、零接话）。
      if (ownerSteps.isNotEmpty && ownerSteps.first['status'] != 'failed') {
        expect(decisions, isNotEmpty,
            reason: '群主轮成功必须有 routingDecisions');
        expect(decisions.first['fallback'], isFalse);
        final named = [
          for (final id
              in ((decisions.first['selectedMemberIds'] as List?) ?? const []))
            memberNames[id] ?? id,
        ];
        _obs('11.7a 群主成功，点名', named);
        if (named.isNotEmpty) {
          final startedNames = [
            for (final step in steps)
              if (step['memberId'] != ownerId) memberNames[step['memberId']],
          ];
          _obs('11.7a 真正起跑的成员', startedNames);
          expect(startedNames, isNotEmpty, reason: '被点名成员必须起跑');
        }
      } else {
        expect(decisions, isEmpty,
            reason: '群主轮 failed ⇒ 不产生 routingDecisions（11.5）');
        _obs('11.7a 群主失败（11.5 纪律）', ownerSteps);
      }
      // 请求尾段实测：找到本次触发里群主句柄的 group_route 请求，打印尾部并验危险区。
      if (ownerId != null) {
        final routeRequests = live.routeRequestsOf('$accidentGroupId::$ownerId');
        _obs('11.7a 群主请求数', routeRequests.length);
        if (routeRequests.isNotEmpty) {
          final last = routeRequests.last;
          _obs('11.7a 请求尾段 1200 字',
              last.messagesJson.length > 1200
                  ? last.messagesJson
                      .substring(last.messagesJson.length - 1200)
                  : last.messagesJson);
          _obs('11.7a 请求思考模式', last.thinkingMode);
          if (last.thinkingMode != 'disabled') {
            _assertNoBareAssistantTail(last.messagesJson, triggerText,
                label: '11.7a 群主请求');
          } else {
            _obs('11.7a 非思考模式', '守卫不改写（API 不要求回传 thinking）');
          }
        }
      }
      final rowsAfter =
          await live.core.messageRepo.queryBySession(accidentGroupId);
      final errorsAfter = errorRows(rowsAfter);
      _obs('11.7a 公开错误行数（前 → 后）', '$errorsBefore → $errorsAfter');
      expect(errorsAfter, errorsBefore,
          reason: '事故群回放 MUST NOT 新增公开错误行');
      live.assertIsolation();
    } finally {
      if (rig != null) await rig.stop(groupIds: [accidentGroupId]);
    }
  }, timeout: Timeout.none);
}

/// 11.7b：端到端多波对话（单独入口/单独核心）。
void runGroupOwnerMultiwaveLiveSuite() {

  // ---------------------------------------------------------------------------
  // 11.7b 端到端多波对话：触发 → 群主点名 ≥2 人 → 成员带工具干活（真实 tool 行）
  // → wave 收尾 → 群主第二轮（总结/再点名）→ 收敛。
  // ---------------------------------------------------------------------------
  test('11.7b 多波对话：成员带工具干活、群主第二轮总结、链 completed、零 400', () async {
    _LiveRig? rig;
    final groupIds = <String>[];
    try {
      final live = await _startRig(prefix: 'group_owner_multiwave_live_');
      rig = live;
      final config = ConfigService.load().config!;
      final templateName = config.agentTypes.keys.first;
      final template = config.agentTypes[templateName]!;
      final catalog = ToolCatalog.instance.nameSet;
      final tools = <String>[
        for (final tool in ['read_file', 'list_dir'])
          if (template.tools.contains(tool) && catalog.contains(tool)) tool,
      ];
      expect(tools, isNotEmpty, reason: '多波段需要真实工具');
      _writeWorkspaceFile(
          live.workspace, 'reports/worklog.md', '# 工作日誌\n\n- 已核对 pg_stat_activity\n');
      _writeWorkspaceFile(
          live.workspace, 'db/pool.md', '# 池配置\n\nmaxPoolSize=40\nmaxLifetime=30m\n');
      final built = await _createGroup(
        live,
        title: '群主多波 live 组',
        maxRounds: 4,
        toolsByName: {'甲': tools, '乙': tools, '丙': tools},
        members: [
          (
            name: '甲',
            template: templateName,
            persona: '你是本群群主兼技术负责人：先让相关成员干活，拿到结论后自己总结。',
          ),
          (
            name: '乙',
            template: templateName,
            persona: '你是后端工程师，负责报告与文件；回答前先用 read_file 读指定文件。',
          ),
          (
            name: '丙',
            template: templateName,
            persona: '你是数据库工程师；回答前先用 read_file 读指定文件。',
          ),
        ],
      );
      final group = built['group'] as Map<String, dynamic>;
      final groupId = group['id'] as String;
      groupIds.add(groupId);
      final members = built['members'] as Map<String, String>;
      final ownerId = members['甲']!;
      await live.ws.request(
          'group.update', {'groupId': groupId, 'ownerMemberId': ownerId});
      const stallLimit = Duration(seconds: 240);
      const segmentLimit = Duration(minutes: 20);
      final chain = await _sendAndWait(
        live,
        groupId,
        '@甲 请安排乙和丙各查一个文件：乙看 reports/worklog.md，丙看 db/pool.md；'
        '要求他们先用 read_file 读完再各说一句结论，你最后汇总给下一步。',
        limit: segmentLimit,
        stallLimit: stallLimit,
      );
      _dumpChain('11.7b 多波', chain);
      await _dumpLoadTranscript(live,
          label: '11.7b 多波',
          groupId: groupId,
          chain: chain,
          members: members);
      final decisions = ((chain['routingDecisions'] as List?) ?? const [])
          .cast<Map<String, dynamic>>();
      final steps = ((chain['steps'] as List?) ?? const [])
          .cast<Map<String, dynamic>>();
      _obs('11.7b 决策全文', decisions);
      _obs('11.7b 步骤', steps);
      expect(chain['status'], 'completed', reason: '多波对话必须收敛');
      expect('${chain['error'] ?? ''}', isNot(contains('400')));
      expect(decisions.length, greaterThanOrEqualTo(2),
          reason: '至少两波群主决策（首波点名 + 成员回复后的第二轮）');
      for (final decision in decisions) {
        expect(decision['triggerSeq'], isNotNull,
            reason: '每波决策必须带触发 seq（归因完整）');
        expect(decision['fallback'], isFalse);
      }
      expect(decisions.first['selectedMemberIds'], isNotEmpty,
          reason: '首波必须点名（实测 ${decisions.first['selectedMemberIds']}）');
      expect((decisions.first['selectedMemberIds'] as List).length,
          greaterThanOrEqualTo(2),
          reason: '首波必须点名 ≥2 人：${decisions.first['selectedMemberIds']}');
      // 第二轮允许“总结后无人需要回应”（选空收敛），不强制非空。
      final ownerRouteRequests = live.routeRequestsOf('$groupId::$ownerId');
      _obs('11.7b 群主 host 轮请求数', ownerRouteRequests.length);
      expect(ownerRouteRequests.length, greaterThanOrEqualTo(2),
          reason: '群主至少跑过两轮（首波 + 第二轮总结）');
      final ownerSteps = [
        for (final step in steps)
          if (step['memberId'] == ownerId) step,
      ];
      _obs('11.7b 群主步骤', ownerSteps);
      expect(ownerSteps.length, greaterThanOrEqualTo(2));
      expect(ownerSteps.every((step) => step['status'] != 'failed'), isTrue,
          reason: '群主每轮都必须成功：$ownerSteps');
      final memberToolRows = <Map<String, dynamic>>[];
      final rows = await live.core.messageRepo.queryBySession(groupId);
      for (final row in rows) {
        if (row.toolCallsJson == null || row.toolCallsJson!.isEmpty) continue;
        if (row.author == ownerId) continue;
        memberToolRows.add({
          'author': row.author,
          'tools': [
            for (final raw in jsonDecode(row.toolCallsJson!) as List)
              (raw as Map)['toolName'] ?? raw['name'],
          ],
        });
      }
      _obs('11.7b 成员 tool 行', memberToolRows);
      expect(memberToolRows, isNotEmpty,
          reason: '成员必须真的调用工具并落 tool 行（带工具干活）');
      final errorRows = rows.where((row) =>
          row.visibility == 'public' && row.content.startsWith('Error:'));
      expect(errorRows, isEmpty, reason: '多波对话不得产生公开错误行');
      live.assertIsolation();
    } finally {
      if (rig != null) await rig.stop(groupIds: groupIds);
    }
  }, timeout: Timeout.none);
}
void runGroupOwnerLifecycleLiveSuite() {
  test('真实模型：群主 provider 失败静默（failed 步骤/零接话/无公开错误）、移除群主回退全员、无群主组建组回归',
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
      final ownerHandle = '$groupId::$ownerId';
      _obs('组 / 成员', {'groupId': groupId, 'members': members});
      await live.ws.request('group.update', {'groupId': groupId, 'ownerMemberId': ownerId});

      const stallLimit = Duration(seconds: 240);
      const segmentLimit = Duration(minutes: 20);

      // ① 群主 provider 不可达 ⇒ 群主轮 failed、零接话、不记决策、不降级；
      //    用户看不到公开错误行/告警；链 completed/no_members（不 failed、不阻塞）。
      final failed = await _sendAndWait(
        rig,
        groupId,
        '帮我看一下这条消息该怎么处理。',
        limit: segmentLimit,
        stallLimit: stallLimit,
      );
      _dumpChain('群主失败段', failed);
      expect(failed['status'], isNot('running'),
          reason: '链必须进入终态（不阻塞）');
      expect(failed['status'], 'completed',
          reason: '群主 provider 失败不得让链 failed（11.5/11.6）');
      expect(failed['stopReason'], 'no_members',
          reason: '本轮零接话 ⇒ completed/no_members');
      final decisions = ((failed['routingDecisions'] as List?) ?? const [])
          .cast<Map<String, dynamic>>();
      expect(decisions, isEmpty,
          reason: '群主轮失败不产生 routingDecisions（没有决定可记）');
      final steps = ((failed['steps'] as List?) ?? const [])
          .cast<Map<String, dynamic>>();
      final ownerSteps = [
        for (final step in steps)
          if (step['memberId'] == ownerId) step,
      ];
      _obs('群主失败段群主步骤', ownerSteps);
      expect(ownerSteps, isNotEmpty);
      expect(ownerSteps.single['status'], 'failed');
      expect('${ownerSteps.single['error']}', contains('Connection error'));
      expect(live.reactionRequestsOf('$groupId::${members['乙']}'), 0,
          reason: '群主失败 ⇒ 零接话，不降级全员');
      expect(live.reactionRequestsOf('$groupId::${members['丙']}'), 0);
      final failedRows =
          await live.core.messageRepo.queryBySession(groupId);
      expect(
          failedRows.where((row) =>
              row.visibility == 'public' && row.content.startsWith('Error:')),
          isEmpty,
          reason: '不写公开错误行（用户不需要看到群主失败）');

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
      final routerBefore = live.routingRequestsOf(ownerHandle);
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
      expect(live.routingRequestsOf(ownerHandle), routerBefore,
          reason: '无群主 ⇒ 零路由调用');
      final afterSteps = ((afterRemove['steps'] as List?) ?? const []).length;
      _obs('移除群主后本段步骤数', afterSteps);
      expect(afterSteps, greaterThan(0), reason: '回退全员：仍应有成员起跑');
      expect(afterRemove['status'], isNot('running'));
      expect(live.reactionRequestsOf('$groupId::${members['乙']}'),
          greaterThan(0),
          reason: '移除群主后乙必须按全员规则起跑');
      expect(live.reactionRequestsOf('$groupId::${members['丙']}'),
          greaterThan(0),
          reason: '移除群主后丙必须按全员规则起跑');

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
      final plainMembers = plain['members'] as Map<String, String>;
      final plainProbeHandle = '$plainGroupId::${plainMembers['乙']}';
      final plainRouterBefore = live.routingRequestsOf(plainProbeHandle);
      final plainChain = await _sendAndWait(
        rig,
        plainGroupId,
        '无群主的一条普通消息。',
        limit: segmentLimit,
        stallLimit: stallLimit,
      );
      _dumpChain('无群主回归', plainChain);
      expect(((plainChain['routingDecisions'] as List?) ?? const []), isEmpty);
      expect(live.routingRequestsOf(plainProbeHandle), plainRouterBefore,
          reason: '无群主 ⇒ 零路由调用（既有路径逐字不变）');
      expect((plainChain['steps'] as List).length, greaterThanOrEqualTo(2),
          reason: '既有全员规则：两名成员都应进入反应轮');

      live.assertIsolation();
    } finally {
      if (rig != null) await rig.stop(groupIds: groupIds);
    }
  }, timeout: Timeout.none);
}
