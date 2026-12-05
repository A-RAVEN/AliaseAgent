import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:path/path.dart' as p;
import 'package:sqflite_common_ffi/sqflite_ffi.dart';

import 'package:alias_agent/core/headless_core.dart';
import 'package:alias_agent/models/app_config.dart';
import 'package:alias_agent/models/group_member.dart';
import 'package:alias_agent/services/config_service.dart';
import 'package:alias_agent/services/database_service.dart';

import 'helpers/fake_sidecar.dart';
import 'helpers/group_core_harness.dart';

/// 外部成员的工作区对齐与传播走 runner 接口 + 工具执行上下文（change
/// `add-external-harness-agent` 任务 13.3 / 14.2）。
///
/// 真实 GUI 验收（2026-12-05）抓到：`_alignMemberWorkspace` 与组工作区切换传播
/// 对成员句柄直接调 `sidecar.get/set_workspace`；当时外部成员没有 sidecar 上下文，
/// 真实 DLL 返回 `unknown_context` ⇒ 成员轮硬失败。现在外部成员有**工具执行专用**
/// sidecar 上下文（14.2），但工作区对齐仍然走统一接口（runner.setWorkspace），由 runner
/// 同步更新工具上下文；假 sidecar 的默认宽容会掩盖漂移，所以本文件用**严格模式**
/// （对齐真实 DLL）钉住：工具上下文必须已建立且与组工作区一致。
void main() {
  late Directory root;
  late HeadlessCore core;
  late WsRpcClient ws;
  late FakeSidecar sidecar;

  setUp(() async {
    root = Directory.systemTemp.createTempSync('external_group_ws_');
    sidecar = FakeSidecar()..strictSetWorkspace = true;
    final fixture = p.join(Directory.current.path, 'test', 'integration',
        'fixtures', 'fake_codex_app_server.dart');
    final wrapper = File(p.join(root.path, 'codex.cmd'));
    wrapper.writeAsStringSync(
      '@echo off\r\n'
      'set FAKE_CODEX_LOG=${p.join(root.path, 'codex-requests.jsonl')}\r\n'
      'set FAKE_CODEX_REACT_SCRIPT=valid\r\n'
      'dart "$fixture" %*\r\n',
    );
    final configPath = p.join(root.path, 'config.json');
    final config = AppConfig.fromJson({
      'version': 1,
      'providers': {
        'codex-local': {
          'kind': 'codex',
          'command': wrapper.path,
          'startup_timeout_ms': 20000,
          'shutdown_timeout_ms': 600,
        },
      },
      'agent_types': {
        'external': {
          'provider': 'codex-local',
          'model': 'gpt-6.2-sol',
          'system_prompt': '你是外部成员。',
        },
      },
    });
    ConfigService.save(config, configPath: configPath);
    Directory(p.join(root.path, 'db')).createSync(recursive: true);
    sqfliteFfiInit();
    databaseFactory = databaseFactoryFfi;
    core = await buildHeadlessCore(
      config: config,
      sidecar: sidecar,
      openDatabase: () => DatabaseService.openAt(p.join(root.path, 'db')),
      configPath: configPath,
      attachmentsDir: p.join(root.path, 'attachments'),
    );
    await core.start(webRoot: p.join(root.path, 'no-web'));
    ws = await WsRpcClient.connect(core.websocketUrl);
  });

  tearDown(() async {
    for (final groupId in core.groups.runningGroupIds) {
      await core.groups.waitForChain(groupId).timeout(kTestChainTimeout);
    }
    await ws.close();
    await core.stop();
    try {
      DatabaseService.reset();
    } catch (_) {}
    try {
      if (root.existsSync()) root.deleteSync(recursive: true);
    } catch (_) {}
  });

  void obs(String line) {
    // ignore: avoid_print
    print('  [OBS] $line');
  }

  test('严格 sidecar 下外部成员 mention 轮：链 completed、步 replied（对齐走 runner 接口）',
      () async {
    final created = await ws.request('group.create', {
      'title': '外部工作区组',
      'reactionsEnabled': true,
      'maxRounds': 1,
      'parallelEnabled': false,
    });
    final groupId =
        ((created['result'] as Map)['group'] as Map)['id'] as String;
    final external = await ws.request('group.member.add', {
      'groupId': groupId,
      'name': '外部',
      'templateName': 'external',
    });
    final externalId =
        ((external['result'] as Map)['member'] as Map)['id'] as String;

    await ws.request('group.send', {'groupId': groupId, 'text': '@外部 你好'});
    await core.groups.waitForChain(groupId);
    final chainJson = (await ws.request('group.chain', {'groupId': groupId}))
        ['result'] as Map;
    final steps = (chainJson['steps'] as List).cast<Map>();
    obs('链状态=${chainJson['status']} steps='
        '${steps.map((s) => '${s['memberId']}/${s['status']}/${s['error']}').toList()}');
    expect(chainJson['status'], 'completed',
        reason: '外部成员对齐工作区不得再走 sidecar（严格模式 unknown_context）');
    expect(steps, hasLength(1));
    expect(steps.single['memberId'], externalId);
    expect(steps.single['status'], 'replied');

    // 任务 14.2：对齐在更新 runner `_workspace` 之外必须同步更新**工具执行上下文**；
    // 两者同源（工具上下文工作区 = 组工作区）。
    final groupWorkspace = sidecar.getWorkspace(groupId);
    final toolWorkspace =
        sidecar.getWorkspace(GroupMember.memberHandle(groupId, externalId));
    obs('组工作区=${groupWorkspace.workspace} 工具上下文工作区=${toolWorkspace.workspace}'
        ' ok=${toolWorkspace.ok}');
    expect(toolWorkspace.ok, isTrue,
        reason: '外部成员必须有工具执行专用 sidecar 上下文（14.2）');
    expect(toolWorkspace.workspace, groupWorkspace.workspace,
        reason: '对齐后工具上下文工作区必须与组工作区一致（两处同源）');
  });

  test('严格 sidecar 下组切工作区：传播到存活外部实例不报错（走 runner 接口）', () async {
    final created = await ws.request('group.create', {
      'title': '外部传播组',
      'reactionsEnabled': true,
      'maxRounds': 1,
      'parallelEnabled': false,
    });
    final groupId =
        ((created['result'] as Map)['group'] as Map)['id'] as String;
    final external = await ws.request('group.member.add', {
      'groupId': groupId,
      'name': '外部',
      'templateName': 'external',
    });
    final externalId =
        ((external['result'] as Map)['member'] as Map)['id'] as String;

    // 先跑一轮让外部实例存活（传播只影响已建实例）。
    await ws.request('group.send', {'groupId': groupId, 'text': '@外部 你好'});
    await core.groups.waitForChain(groupId);

    final newWorkspace = p.join(root.path, 'ws-two');
    Directory(newWorkspace).createSync(recursive: true);
    final switched = await ws.request('group.setWorkspace', {
      'groupId': groupId,
      'workspace': newWorkspace,
    });
    obs('group.setWorkspace 返回=${switched['result'] ?? switched['error']}');
    expect(switched['error'], isNull,
        reason: '传播到外部实例不得走 sidecar.set_workspace（严格模式 unknown_context）');
    final wsPath = ((switched['result'] as Map)['group'] as Map)['workspace'];
    expect(wsPath, newWorkspace);
    // 任务 14.2：组切换传播在更新 runner 之外同步更新工具执行上下文。
    final toolWorkspace =
        sidecar.getWorkspace(GroupMember.memberHandle(groupId, externalId));
    obs('切组后工具上下文工作区=${toolWorkspace.workspace}');
    expect(toolWorkspace.workspace, newWorkspace,
        reason: '组切换后工具上下文必须跟着切（两处同源）');
  });
}
