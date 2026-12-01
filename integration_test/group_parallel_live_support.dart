// 群聊**并行反应**的真实模型验收（change `group-parallel-reactions` 任务 5.1）。
//
// 形态与 `group_reaction_live_support.dart` 一致：真 sidecar DLL + 真模型 + 临时隔离目录；
// suite 本体由两个入口共用：
//   - `integration_test/group_parallel_live_test.dart`（`-d windows` 设备态入口）
//   - `test/live/group_parallel_live_test.dart`（无窗口入口，`flutter test --tags live`）
//
// 验收面（task 5.1）：
//   ① 建组默认**并行开启**（`parallelEnabled = true`，不显式传）；
//   ② 给「甲」一个长任务（`run_command` 执行 `ping -n 30`，约 29 秒）、「乙」一个较短任务
//      （`ping -n 15`，约 14 秒）；断言「乙」在「甲」仍在途时就完成（步骤先出现）——
//      即慢成员不挡快成员（无轮末屏障）；
//   ③ `runningMemberIds` 复数（同时 >= 2）；
//   ④ quiescent 收敛：终态 completed、在途集合清空、`stopReason ∈ {all_passed, round_cap}`；
//   ⑤ 乙的公开回复 `seq` 早于甲的公开回复 `seq`（乙没等甲）；
//   ⑥ 截图留档（`web/e2e/group_parallel_shot.mjs`，真实页面无头 Edge；断言 PNG 非空且
//      捕获到 >= 2 名成员同时在跑）供 `read_image` 视觉验收；
//   ⑦ 隔离核对：真实 `~/.aliasagent` 的 db / config / core.lock 指纹前后不变。
//
// 真实模型不可控之处（如模型不调用工具）不静默吞掉：打印现场并按可归因断言失败。
import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:path/path.dart' as p;
import 'package:sqflite_common_ffi/sqflite_ffi.dart';

import 'package:alias_agent/core/headless_core.dart';
import 'package:alias_agent/services/config_service.dart';
import 'package:alias_agent/services/database_service.dart';
import 'package:alias_agent/services/sidecar_bridge.dart';

import '../test/integration/group_test_support.dart' show RealUserDirBaseline;
import 'group_reaction_live_support.dart' show LiveWs, RecordingSidecar;

void _obs(String label, Object? value) {
  // ignore: avoid_print
  print('[OBS] $label: $value');
}

/// 链的测试侧上界（不是产品上限）：产品给单个模型请求的硬超时是 120s；本用例每个成员
/// 至多「一次 run_command + 每次 tool 轮一次模型请求 + 最终 group_react」，甲的命令约 29s。
/// 总上界取 12 分钟（病态兜底），无进展上界取 4 分钟（2 × 产品 120s 请求超时）。
const Duration kParallelLiveTotalBound = Duration(minutes: 12);
const Duration kParallelLiveStallBound = Duration(minutes: 4);

/// 轮询 `group.chain` 到终态，同时记录并行可观察量。
///
/// 返回：终态链 + 观察到的最多同时在途数 + 是否见过复数组 + 是否见过「快成员已完成
/// 一步而慢成员仍在途」（后两者是"无轮末屏障"的直接证据）。
Future<
    ({
      Map<String, dynamic> chain,
      int maxRunning,
      bool sawPluralRunning,
      bool sawFastStepWhileSlowRunning,
    })> _watchChain(
  LiveWs ws,
  String groupId, {
  required String slowMemberId,
  required String fastMemberId,
}) async {
  final deadline = DateTime.now().add(kParallelLiveTotalBound);
  var lastProgressAt = DateTime.now();
  String? lastSignature;
  var maxRunning = 0;
  var sawFastStepWhileSlowRunning = false;
  var sawPluralRunning = false;
  while (true) {
    final response = await ws.request('group.chain', {'groupId': groupId});
    final error = response['error'];
    if (error != null) throw StateError('group.chain 失败：$error');
    final chain = Map<String, dynamic>.from(response['result'] as Map);
    final running = [
      for (final id in (chain['runningMemberIds'] as List? ?? const []))
        '$id',
    ];
    if (running.length > maxRunning) maxRunning = running.length;
    if (running.length >= 2) sawPluralRunning = true;
    final steps = (chain['steps'] as List? ?? const []).cast<Map>();
    final fastStepped = steps.any((step) =>
        step['memberId'] == fastMemberId &&
        (step['status'] == 'replied' ||
            step['status'] == 'passed' ||
            step['status'] == 'empty' ||
            // 失败也算"这一轮完成了"（D2：回复 / PASS / 失败都算成员轮完成）；
            // 真实模型偶尔漏调 group_react 时仍能证明"乙不等甲"。
            step['status'] == 'failed'));
    if (fastStepped && running.contains(slowMemberId)) {
      sawFastStepWhileSlowRunning = true;
    }
    final signature = '${chain['status']}/${steps.length}/${running.length}';
    if (signature != lastSignature) {
      lastSignature = signature;
      lastProgressAt = DateTime.now();
    }
    if (chain['status'] != 'running') {
      return (
        chain: chain,
        maxRunning: maxRunning,
        sawPluralRunning: sawPluralRunning,
        sawFastStepWhileSlowRunning: sawFastStepWhileSlowRunning,
      );
    }
    final now = DateTime.now();
    if (now.difference(lastProgressAt) > kParallelLiveStallBound) {
      throw TimeoutException(
          '并行链连续 ${kParallelLiveStallBound.inMinutes}min 没有进展：'
          'status=${chain['status']} steps=${steps.length} running=$running');
    }
    if (now.isAfter(deadline)) {
      throw TimeoutException(
          '并行链没有在总上界（$kParallelLiveTotalBound）内进入终态：'
          'status=${chain['status']} steps=${steps.length}');
    }
    await Future<void>.delayed(const Duration(milliseconds: 200));
  }
}

void _dumpChain(String label, Map<String, dynamic> chain) {
  final steps = (chain['steps'] as List? ?? const []).cast<Map>();
  // ignore: avoid_print
  print('[OBS] $label status=${chain['status']} stopReason=${chain['stopReason']} '
      'rounds=${chain['rounds']} triggerSeq=${chain['triggerSeq']} '
      'runningMemberIds=${chain['runningMemberIds']}');
  for (final step in steps) {
    // ignore: avoid_print
    print('[OBS]   member=${step['memberId']} source=${step['source']} '
        'status=${step['status']} trigger=${step['triggerSeq']} '
        'publicSeq=${step['publicSeq']} finalText=${step['finalText']} '
        'error=${step['error']}');
  }
}

void runGroupParallelLiveSuite() {
  test('真实模型并行反应：慢甲不挡快乙、runningMemberIds 复数、quiescent 收敛（隔离 + 截图）',
      () async {
    // ---- 配置门（与既有 live 用例同一口径：缺配置就 skip，不伪绿） ----
    final loaded = ConfigService.load();
    final config = loaded.config;
    final complete = config != null &&
        config.providers.values.any((provider) =>
            provider.apiKey.isNotEmpty && provider.baseUrl.isNotEmpty) &&
        config.agentTypes.isNotEmpty;
    if (!complete) {
      _obs('配置门', '缺少完整 providers/agent_types ⇒ 跳过 live 用例');
      markTestSkipped('用户配置不完整（api_key / base_url / agent_types）：跳过并行 live 用例');
      return;
    }
    final templateName = config.agentTypes.keys.first;
    final templateTools = config.agentTypes[templateName]!.tools.toSet();
    if (!templateTools.contains('run_command')) {
      _obs('工具门', '模板 "$templateName" 没有 run_command：无法构造长任务');
      markTestSkipped('首个模板 "$templateName" 不含 run_command：跳过并行 live 用例');
      return;
    }

    // ---- 隔离：临时目录里的一份配置副本 + 临时 DB / lock / workspace / attachments ----
    final root = Directory.systemTemp.createTempSync('group_parallel_live_');
    final configPath = p.join(root.path, 'config.json');
    ConfigService.save(config, configPath: configPath);
    final workspace = p.join(root.path, 'workspace');
    Directory(workspace).createSync(recursive: true);
    final attachmentsDir = p.join(root.path, 'attachments');
    Directory(attachmentsDir).createSync(recursive: true);
    final lockPath = p.join(root.path, 'core.lock');
    final baseline = RealUserDirBaseline.capture();
    // ignore: avoid_print
    print('[OBS] ${baseline.describe()}');

    sqfliteFfiInit();
    databaseFactory = databaseFactoryFfi;

    final recorded = RecordingSidecar(SidecarBridge.instance);
    HeadlessCore? core;
    LiveWs? ws;
    String? groupId;
    Future<ProcessResult>? shotProcess;
    var failureDump = '';
    try {
      core = await HeadlessCoreRunner.start(
        configPath: configPath,
        lockPath: lockPath,
        configOverride: null,
        sidecarLoader: () => recorded,
        openDatabaseOverride: () =>
            DatabaseService.openAt(p.join(root.path, 'db')),
        attachmentsDir: attachmentsDir,
        backgroundFoldEnabled: false,
      );
      Directory(p.join(root.path, 'db')).createSync(recursive: true);
      ws = await LiveWs.connect(core.websocketUrl);
      _obs('核心', core.url);

      // ---- 建组：不传 parallelEnabled ⇒ 产品默认开启（断言回读 true） ----
      const liveMaxRounds = 4;
      final created = await ws.request('group.create', {
        'title': '并行 live 组',
        'workspace': workspace,
        'maxRounds': liveMaxRounds,
      });
      final group = (created['result'] as Map)['group'] as Map;
      groupId = group['id'] as String;
      _obs('组', {
        'id': groupId,
        'reactionsEnabled': group['reactionsEnabled'],
        'parallelEnabled': group['parallelEnabled'],
        'maxRounds': group['maxRounds'],
      });
      expect(group['reactionsEnabled'], isTrue, reason: '新建组默认开启自发反应');
      expect(group['parallelEnabled'], isTrue, reason: '新建组默认开启并行反应（D1）');

      final memberIds = <String, String>{};
      final memberTools = <String, List<String>>{
        '甲': ['run_command'],
        '乙': ['run_command'],
        '丙': <String>[],
      };
      for (final entry in memberTools.entries) {
        final added = await ws.request('group.member.add', {
          'groupId': groupId,
          'name': entry.key,
          'templateName': templateName,
          'overrides': {'toolsSubset': entry.value},
        });
        final addedMap = added['result'] as Map?;
        if (addedMap == null) {
          throw StateError('成员 "${entry.key}" 加入失败：${added['error']}');
        }
        memberIds[entry.key] = (addedMap['member'] as Map)['id'] as String;
      }
      _obs('成员 id', memberIds);

      // ---- 长任务 / 短任务 + 立即响应；甲≈29s、乙≈14s（Windows ping 的测试构造值） ----
      const prompt = '这是一次并行协作演练，三个人各自独立行动，不要等别人。'
          '甲：你必须先调用 run_command 工具执行 `ping -n 30 127.0.0.1`（约 29 秒），'
          '等它返回后再用 group_react 汇报「甲的长时间命令已完成」。'
          '乙：不要等甲。你必须先调用 run_command 工具执行 `ping -n 15 127.0.0.1`'
          '（约 14 秒），返回后用 group_react 汇报「乙的任务先完成」。'
          '丙：不要调用任何工具，直接用 group_react 说一句你的判断；没有新信息就 pass=true。';
      final sendStart = DateTime.now();
      final started = await ws.request('group.send', {
        'groupId': groupId,
        'text': prompt,
      });
      final startedResult =
          Map<String, dynamic>.from(started['result'] as Map? ?? const {});
      _obs('group.send 回包', startedResult);
      expect(startedResult['status'], 'started',
          reason: '异步契约：group.send 必须在链结束前返回 started');

      // ---- 截图脚本与链并发运行：趁甲乙同时运行时抓真实页面 ----
      final shotPath = p.normalize(p.join(
          Directory.current.path, 'test', 'live_visual', 'group_parallel_live.png'));
      shotProcess = Process.run(
        'node',
        [
          p.join(Directory.current.path, 'web', 'e2e', 'group_parallel_shot.mjs'),
          '--coreUrl=${core.url.toString().replaceAll(RegExp(r'/$'), '')}',
          '--groupTitle=并行 live 组',
          '--shotPath=$shotPath',
          '--waitMs=60000',
        ],
        workingDirectory: p.join(Directory.current.path, 'web'),
      );

      final watch = await _watchChain(
        ws,
        groupId,
        slowMemberId: memberIds['甲']!,
        fastMemberId: memberIds['乙']!,
      );
      final chain = watch.chain;
      _obs('并行观察', {
        'maxRunning': watch.maxRunning,
        'sawPluralRunning': watch.sawPluralRunning,
        'sawFastStepWhileSlowRunning': watch.sawFastStepWhileSlowRunning,
      });
      expect(watch.sawPluralRunning, isTrue,
          reason: 'runningMemberIds 必须出现过复数（并行起跑的可观察证据）');
      expect(watch.sawFastStepWhileSlowRunning, isTrue,
          reason: '乙必须在甲仍在途时就完成了一步（无轮末屏障；D2）');
      _dumpChain('并行链终态', chain);
      final elapsed = DateTime.now().difference(sendStart);
      _obs('整条链耗时', elapsed);

      final steps = (chain['steps'] as List? ?? const []).cast<Map>();
      Map<String, dynamic>? stepOf(String name, {bool repliedOnly = false}) {
        for (final step in steps) {
          if (step['memberId'] != memberIds[name]) continue;
          if (repliedOnly && step['status'] != 'replied') continue;
          return Map<String, dynamic>.from(step);
        }
        return null;
      }

      // ② 乙在甲仍在途时就完成（无轮末屏障）。_watchChain 里的观察是主证据；这里再给出
      // 结构证据：乙的步骤存在，且链终态时甲/乙的公开 seq 大小关系正确。
      expect(
        chain['status'],
        'completed',
        reason: '并行链必须是 completed（不是 failed/cancelled），实测 ${chain['status']}',
      );
      expect(['all_passed', 'round_cap'], contains(chain['stopReason']),
          reason: 'quiescent 收敛判据：all_passed / round_cap，实测 ${chain['stopReason']}');
      expect(chain['runningMemberIds'], isEmpty,
          reason: '终态时不得还有在途成员');
      expect(steps, isNotEmpty, reason: '并行链必须产生 steps');
      expect(
        steps.any((step) => step['memberId'] == memberIds['甲']),
        isTrue,
        reason: '甲必须有步骤（长任务没有被跳过）',
      );
      expect(
        steps.any((step) => step['memberId'] == memberIds['乙']),
        isTrue,
        reason: '乙必须有步骤（快成员没有被慢成员挡住）',
      );

      final aStep = stepOf('甲', repliedOnly: true);
      final bStep = stepOf('乙', repliedOnly: true);
      _obs('甲/乙的 replied 步骤', {'甲': aStep, '乙': bStep});
      if (aStep != null && bStep != null) {
        final aPublic = (aStep['publicSeq'] as num?)?.toInt();
        final bPublic = (bStep['publicSeq'] as num?)?.toInt();
        _obs('公开行 seq 对比', {'乙': bPublic, '甲': aPublic});
        expect(aPublic, isNotNull);
        expect(bPublic, isNotNull);
        expect(bPublic! < aPublic!,
            isTrue,
            reason: '乙的公开回复 seq 必须早于甲（乙没等甲完成；甲≈29s 乙≈14s）');
      } else {
        // 真模型可能让某人 PASS；那就不拿 seq 冒充证据，但必须留下可归因记录。
        _obs('缺少 replied 步骤', '至少一名成员没有 replied（真实模型选择沉默）');
      }

      // ⑦ 真模型确实执行了长/短命令（否则"乙不等甲"的物理基础不成立，要如实失败）。
      final aRequests = recorded.requests
          .where((request) => request.handle == '$groupId::${memberIds['甲']}')
          .toList();
      final bRequests = recorded.requests
          .where((request) => request.handle == '$groupId::${memberIds['乙']}')
          .toList();
      final aToolUse = aRequests.any((request) =>
          request.messagesJson.contains('"name":"run_command"'));
      final bToolUse = bRequests.any((request) =>
          request.messagesJson.contains('"name":"run_command"'));
      _obs('甲乙请求里的 run_command 回放', {'甲': aToolUse, '乙': bToolUse});
      expect(aToolUse, isTrue,
          reason: '甲必须实际调用 run_command（长任务的前提；prompt 已明确要求）');
      expect(bToolUse, isTrue,
          reason: '乙必须实际调用 run_command（短任务的前提；prompt 已明确要求）');

      // ⑥ 截图：真实页面无头 Edge；断言进程成功、PNG 非空、捕获到 >=2 名同时在跑。
      final shot = await shotProcess;
      _obs('截图脚本退出码', shot.exitCode);
      if (shot.exitCode != 0) {
        // ignore: avoid_print
        print('[OBS] 截图脚本 stderr：${shot.stderr}');
      }
      final lastJsonLine = '${shot.stdout}'
          .split('\n')
          .where((line) => line.contains('[group_parallel_shot] '))
          .toList();
      _obs('截图脚本摘要', lastJsonLine.isEmpty ? '(无摘要)' : lastJsonLine.last);
      expect(shot.exitCode, 0, reason: '真实页面截图脚本必须成功（它同时验 UI 选择器）');
      final shotFile = File(shotPath);
      _obs('截图', {
        'path': shotPath,
        'exists': shotFile.existsSync(),
        'bytes': shotFile.existsSync() ? shotFile.lengthSync() : 0,
      });
      expect(shotFile.existsSync(), isTrue, reason: '必须生成 live 截图');
      expect(shotFile.lengthSync(), greaterThan(0), reason: '截图字节数不能为 0');
      if (lastJsonLine.isNotEmpty) {
        final jsonText = lastJsonLine.last
            .substring(lastJsonLine.last.indexOf('{'));
        final summary = jsonDecode(jsonText) as Map<String, dynamic>;
        _obs('截图时同时运行的最大成员数', summary['maxRunning']);
        expect(summary['maxRunning'], greaterThanOrEqualTo(2),
            reason: '截图必须捕获到并行组两名以上成员同时在跑（视觉验收材料）');
        expect(summary['parallelEnabled'], isTrue,
            reason: '截图页面上的并行开关必须是开启态');
      }

      // ⑧ 隔离核对：真实用户目录 db/config/core.lock 指纹不变。
      final differences = baseline.differences();
      _obs('真实用户目录差异', differences);
      if (differences.isNotEmpty) {
        // ignore: avoid_print
        print('[OBS] 临时根目录=${root.path} configPath=$configPath '
            'databaseDir=${p.join(root.path, 'db')} lockPath=$lockPath '
            'workspace=$workspace');
      }
      expect(differences, isEmpty,
          reason: 'live 用例绝不能写用户真实 ~/.aliasagent 的 db/config/core.lock');
      _obs('logs（已知副作用，只记录）', baseline.logsSummary);
    } catch (error, stack) {
      failureDump = '[OBS] 失败现场：临时根目录=${root.path} '
          'configPath=$configPath lockPath=$lockPath '
          'attachmentsDir=$attachmentsDir workspace=$workspace\n'
          '[OBS] 已记录模型请求数=${recorded.requests.length}\n';
      // ignore: avoid_print
      print(failureDump);
      // ignore: avoid_print
      print('[OBS] 失败原因：$error\n$stack');
      rethrow;
    } finally {
      // R.7：异步链未结束不得销毁侧车 / 删临时目录；等终态（有界），再清理。
      final liveWs = ws;
      final id = groupId;
      if (liveWs != null && id != null) {
        try {
          await _watchChain(liveWs, id,
                  slowMemberId: 'slow', fastMemberId: 'fast')
              .timeout(const Duration(minutes: 2));
        } catch (waitError) {
          // ignore: avoid_print
          print('[OBS] 清理前等链终态失败（继续清理）：$waitError');
        }
      }
      try {
        await ws?.close();
      } catch (_) {}
      try {
        await core?.stop();
      } catch (_) {}
      // 失败路径上截图进程可能仍在跑：等它收尾，避免留下孤儿进程。
      try {
        await shotProcess;
      } catch (_) {}
      if (failureDump.isEmpty) {
        try {
          root.deleteSync(recursive: true);
        } catch (_) {}
      }
    }
  },
      // 不写字面墙钟：真正的上界在 `_watchChain`（总上界 / 无进展上界）。
      timeout: Timeout.none);
}
