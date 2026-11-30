// 无头核心的浏览器 live 套件（change `browser-headless-panel` 任务 8.1 / 8.2）。
//
// 形态：**无 Flutter 窗口**。真 `HeadlessCore`（真 sidecar.dll + 真模型 + 真 headless
// Edge）经 WebSocket 调 `agent.send` 驱动模型跑多步浏览，验收读两处：
//   ① 响应里的 `finalText`（替代窗口版的 ChatScreenState.finalAssistantReply）；
//   ② `sidecar.log` 里的机器可读 `browser-record:` 行（worker 经 stderr 路由进日志，
//      与界面/harness 无关，窗口版 live 当年用的就是这条通道）。
// 视觉证据（8.2）：经本 change 新增的 `browser.screenshot` RPC 产**页面 JPEG 截图**
// 存 `test/live_visual/`，供主循环 read_image 读图 —— 不冒充窗口版 Flutter 场景截图。
//
// 入口：
//   - `integration_test/browser_headless_live_test.dart`（规范 live 位置）；
//   - `test/live/browser_headless_live_test.dart`（无窗口跑法：`flutter test` 直接跑
//     同一个 suite，不需要 `-d windows`）。
//
// 前置：`%USERPROFILE%\.aliasagent\config.json` 有完整 general provider 配置；
//       仓库根有最新 `sidecar.dll`（先跑 scripts/sync_sidecar_dll.ps1）；
//       本机 Playwright + Edge 可用。缺任何一项 ⇒ markTestSkipped 并写明原因。
import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:path/path.dart' as p;
import 'package:sqflite_common_ffi/sqflite_ffi.dart';

import 'package:alias_agent/core/headless_core.dart';
import 'package:alias_agent/models/agent_type_config.dart';
import 'package:alias_agent/models/app_config.dart';
import 'package:alias_agent/services/config_service.dart';
import 'package:alias_agent/services/database_service.dart';

const String _shotName = 'browser_headless_live';
const String _keyword = 'AliasAgent headless live';
// 提示词里的精确选择器来自任务 1.1 spike 的实测：cn.bing.com 上 `#search_icon` 是
// **可见**的提交按钮；`#sb_form_go` 存在但不可见（点击会 20s 超时）。
const String _prompt = '请严格按顺序用浏览器工具完成一次真实搜索，不要跳步、不要省略工具调用：\n'
    '1) 调用 browser_navigate 打开 https://www.bing.com\n'
    '2) 调用 browser_type，selector 填 #sb_form_q，text 填 "$_keyword"\n'
    '3) 调用 browser_snapshot，读一次当前页\n'
    '4) 调用 browser_click，selector 填 #search_icon（页面上可见的搜索按钮；'
    '不要点 #sb_form_go，它存在但不可见）\n'
    '5) 再调用 browser_snapshot 读一次结果页\n'
    '最后回复必须包含两部分：\n'
    'A. 结果页快照正文里**第一行非空文字**，逐字原样抄下来（不要改写、不要翻译）；\n'
    'B. 用一句话说明搜索结果页是否出现，以及你看到的页面标题。';

void _obs(String label, Object? value) {
  // ignore: avoid_print
  print('[OBS] $label: $value');
}

String get _repoRoot => Directory.current.path;
String get _shotPath => p.join(_repoRoot, 'test', 'live_visual', '$_shotName.jpg');
String get _sidecarLogPath {
  final home = Platform.environment['USERPROFILE'] ??
      Platform.environment['HOME'] ??
      '';
  return p.join(home, '.aliasagent', 'logs', 'sidecar.log');
}

/// 严格的 live 配置门（与 web_core_shim_live_support 同口径）。
({AppConfig? config, String? reason}) _gateConfig() {
  final result = ConfigService.load();
  if (result.status != ConfigStatus.ok) {
    return (config: null, reason: '配置文件不可用：${result.status.name}');
  }
  final config = result.config!;
  final general = config.agentTypes['general'];
  if (general == null) return (config: null, reason: '配置里没有 general 模板');
  final provider = config.providers[general.provider];
  if (provider == null) {
    return (config: null, reason: 'provider "${general.provider}" 未定义');
  }
  if (provider.apiKey.isEmpty || provider.baseUrl.isEmpty || general.model.isEmpty) {
    return (
      config: null,
      reason: 'general 的 provider 缺 api_key/base_url/model（不回落默认端点）',
    );
  }
  return (config: config, reason: null);
}

/// 读 `sidecar.log` 自 [offset] 起新出现的 `browser-record:` 行（日志轮转时从头再读）。
List<Map<String, dynamic>> _readRecordsSince(String path, int offset) {
  final file = File(path);
  if (!file.existsSync()) return const [];
  final length = file.lengthSync();
  final start = length < offset ? 0 : offset;
  final raf = file.openSync();
  try {
    raf.setPositionSync(start);
    final text = utf8.decode(raf.readSync(length - start), allowMalformed: true);
    final records = <Map<String, dynamic>>[];
    for (final line in const LineSplitter().convert(text)) {
      final at = line.indexOf('browser-record: ');
      if (at < 0) continue;
      try {
        records.add(jsonDecode(line.substring(at + 'browser-record: '.length))
            as Map<String, dynamic>);
      } catch (_) {
        // 半行/坏行忽略（下一次读会补全后面的行）。
      }
    }
    return records;
  } finally {
    raf.closeSync();
  }
}

class _WsClient {
  _WsClient._(this._socket) {
    _subscription = _socket.listen((data) {
      final decoded = jsonDecode(data as String) as Map<String, dynamic>;
      if (decoded['method'] == 'agent.event') {
        final params = Map<String, dynamic>.from(decoded['params'] as Map);
        events.add(params);
        final type = '${params['type']}';
        for (final entry in _waiters.where((w) => w.type == type).toList()) {
          if (!entry.completer.isCompleted) {
            entry.completer.complete(params);
            _waiters.remove(entry);
          }
        }
        return;
      }
      final id = decoded['id'];
      if (id is int) {
        final pending = _pending.remove(id);
        pending?.complete(decoded);
      }
    });
  }

  final WebSocket _socket;
  late final StreamSubscription<dynamic> _subscription;
  final Map<int, Completer<Map<String, dynamic>>> _pending = {};
  final List<Map<String, dynamic>> events = [];
  final List<_EventWaiter> _waiters = [];
  int _nextId = 1;

  static Future<_WsClient> connect(Uri uri) async =>
      _WsClient._(await WebSocket.connect(uri.toString()));

  Future<Map<String, dynamic>> request(
    String method, [
    Map<String, dynamic> params = const {},
  ]) =>
      requestWithTimeout(method, params);

  /// 带自定义超时的 RPC：`agent.send` 是整轮真实模型请求，不能用 15s 的通道超时。
  Future<Map<String, dynamic>> requestWithTimeout(
    String method,
    Map<String, dynamic> params, {
    Duration timeout = const Duration(seconds: 15),
  }) {
    final id = _nextId++;
    final completer = Completer<Map<String, dynamic>>();
    _pending[id] = completer;
    _socket.add(jsonEncode({
      'jsonrpc': '2.0',
      'id': id,
      'method': method,
      'params': params,
    }));
    return completer.future.timeout(timeout);
  }

  /// 等一个 agent.event（turn.completed 用）；超时返回 null（不 fail）。
  Future<Map<String, dynamic>?> waitForEvent(String type,
      {Duration timeout = const Duration(seconds: 10)}) {
    final existing = events.where((e) => '${e['type']}' == type).toList();
    if (existing.isNotEmpty) return Future.value(existing.last);
    final waiter = _EventWaiter(type, Completer<Map<String, dynamic>>());
    _waiters.add(waiter);
    return waiter.completer.future
        .then<Map<String, dynamic>?>((value) => value)
        .timeout(timeout, onTimeout: () => null);
  }

  Future<void> close() async {
    await _subscription.cancel();
    await _socket.close();
  }
}

class _EventWaiter {
  _EventWaiter(this.type, this.completer);
  final String type;
  final Completer<Map<String, dynamic>> completer;
}

/// 从页面快照里取「第一行非空文字」：提示词让模型逐字抄的就是它（反幻觉 token）。
String? _firstLine(String text) {
  for (final line in const LineSplitter().convert(text)) {
    final trimmed = line.trim();
    if (trimmed.length >= 4) return trimmed;
  }
  return null;
}

void runBrowserHeadlessLiveSuite() {
  final configGate = _gateConfig();

  test(
    '无头核心 live：真模型多步浏览（navigate→type→snapshot→click→snapshot）+ 页面截图',
    () async {
      if (configGate.config == null) {
        markTestSkipped('live 跳过：${configGate.reason}');
        return;
      }
      final config = configGate.config!;
      // 用户的 general 模板用 `tools` 选了工具子集，当前不含 browser_*（实测：
      // ['read_file','write_file',...,'spawn_subagent']）。浏览器工具在工具目录里
      // 已经注册（config.get 能看到），但 Agent 只拿模板白名单里的那部分。本 live
      // 用例的被测对象是浏览器工具，所以**只在内存里的 configOverride** 把四个
      // browser_* 补进 general 的 tools —— 不写盘、不改用户配置；provider/model/
      // 密钥仍用真实配置。
      const browserToolNames = [
        'browser_navigate',
        'browser_click',
        'browser_type',
        'browser_snapshot',
      ];
      final general = config.agentTypes['general']!;
      final liveTools = [...general.tools];
      for (final tool in browserToolNames) {
        if (!liveTools.contains(tool)) liveTools.add(tool);
      }
      final liveGeneral =
          AgentTypeConfig.fromJson('general', general.toJson()..['tools'] = liveTools);
      final liveConfig = config.copyWith(
        agentTypes: {...config.agentTypes, 'general': liveGeneral},
      );
      _obs('live 模板 tools（内存覆盖，不写盘）', liveTools);
      final shot = File(_shotPath);
      // 8.2：失败/跳过路径也尝试留图；开跑前先删旧图，不让上一轮的图被误读成这一轮。
      if (shot.existsSync()) {
        try {
          shot.deleteSync();
        } catch (_) {}
      }

      final tempRoot = Directory.systemTemp.createTempSync('browser_live_');
      final dbDir = Directory(p.join(tempRoot.path, 'db'))..createSync();
      final workspace = Directory(p.join(tempRoot.path, 'workspace'))..createSync();
      final logPath = _sidecarLogPath;
      final logStart = File(logPath).existsSync() ? File(logPath).lengthSync() : 0;
      _obs('截图目标', _shotPath);
      _obs('sidecar.log', '$logPath（起点 offset=$logStart）');
      _obs('关键词', _keyword);

      HeadlessCore? core;
      _WsClient? ws;
      String? sessionId;
      var captured = false;
      try {
        sqfliteFfiInit();
        databaseFactory = databaseFactoryFfi;
        core = await HeadlessCoreRunner.start(
          configOverride: liveConfig,
          lockPath: p.join(tempRoot.path, 'core.lock'),
          openDatabaseOverride: () => DatabaseService.openAt(dbDir.path),
        );
        _obs('无头核心 WS', core.websocketUrl);
        _obs('RPC 方法', core.rpcMethods);

        // 浏览器栈可用性：不可用就 skip（不是失败）。
        final availableRaw = await core.sidecar.browserAvailable();
        final available = jsonDecode(availableRaw) as Map<String, dynamic>;
        _obs('browser_available', available);
        if (available['available'] != true) {
          markTestSkipped('live 跳过：浏览器栈不可用（${available['error']}）');
          return;
        }

        final session = await core.sessionRepo.create(title: 'browser headless live');
        _obs('会话 id', session.id);
        sessionId = session.id;
        await core.factory.ensure(session);
        final workspaceError = core.sidecar.setWorkspace(session.id, workspace.path);
        _obs('setWorkspace 结果', workspaceError);
        expect(workspaceError, isNull, reason: '不允许模型去碰用户 homeDir');

        ws = await _WsClient.connect(core.websocketUrl);

        final response = await ws.requestWithTimeout(
          'agent.send',
          {'sessionId': session.id, 'text': _prompt},
          timeout: const Duration(minutes: 7),
        );
        _obs('agent.send 响应', response);

        // 等记录落盘（stderr drain → sidecar.log）。
        await Future<void>.delayed(const Duration(milliseconds: 800));
        var records = _readRecordsSince(logPath, logStart);
        for (final record in records) {
          _obs('browser-record', jsonEncode(record));
        }
        final finalText = '${(response['result'] as Map?)?['finalText'] ?? ''}';
        final status = '${(response['result'] as Map?)?['status'] ?? ''}';
        final error = (response['result'] as Map?)?['error'];
        _obs('finalText', finalText);
        _obs('status / error', '$status / $error');
        _obs('事件类型序列', [for (final event in ws.events) '${event['type']}']);

        // 8.2 视觉证据：先用 browser.screenshot 留图（失败不阻断断言；try/finally 里还有
        // 一次兜底尝试）。截图走本 change 新增的 RPC 通道，存的是**页面 JPEG**。
        Future<void> capturePageShot() async {
          if (captured) return;
          captured = true;
          try {
            final shotResponse = await ws!.requestWithTimeout(
              'browser.screenshot',
              {'sessionId': session.id},
              timeout: const Duration(seconds: 90),
            );
            final result = shotResponse['result'];
            if (result is! Map || result['ok'] != true) {
              _obs('页面截图失败（非阻断）', shotResponse);
              return;
            }
            final base64Image = '${result['image']}';
            final bytes = base64Decode(base64Image);
            shot.parent.createSync(recursive: true);
            shot.writeAsBytesSync(bytes, flush: true);
            _obs('页面截图已写入', '${shot.path} (${bytes.length} bytes, '
                '${result['width']}x${result['height']}, url=${result['url']})');
          } catch (e) {
            _obs('页面截图失败（非阻断）', '$e');
            try {
              if (shot.existsSync()) shot.deleteSync();
            } catch (_) {}
          }
        }

        await capturePageShot();

        // --- 断言前的现场已全部打印（TESTING.md §3.1） ---
        // ① 配置门与工具注册：浏览器四个工具必须在工具目录里（否则模型没法调）。
        final configGet = await ws.request('config.get');
        final tools = ((configGet['result'] as Map)['tools'] as List)
            .map((tool) => '$tool')
            .toList();
        _obs('注册的工具', tools);
        expect(tools,
            containsAll(const ['browser_navigate', 'browser_click', 'browser_type', 'browser_snapshot']),
            reason: '浏览器工具没注册：模型不可能完成多步浏览');

        // ② finalText 与整轮状态。
        expect(error, isNull, reason: '整轮失败了：$error');
        expect(finalText.trim(), isNotEmpty, reason: '模型没有给出最终回复');
        expect(status, isNot('failed'));

        // ③ browser-record 通道验收（机器可读、与界面无关）。
        bool isOk(Map<String, dynamic> r) => r['ok'] == true;
        final navigateRecords = records.where((r) => r['tool'] == 'navigate').toList();
        final typeRecords = records.where((r) => r['tool'] == 'type').toList();
        final snapshotRecords = records.where((r) => r['tool'] == 'snapshot').toList();
        final clickRecords = records.where((r) => r['tool'] == 'click').toList();
        _obs('记录计数', {
          'navigate': navigateRecords.length,
          'type': typeRecords.length,
          'snapshot': snapshotRecords.length,
          'click': clickRecords.length,
        });
        expect(navigateRecords.where(isOk), isNotEmpty,
            reason: '必须有一条成功的 navigate 记录（Bing 首页）');
        final bingNav = navigateRecords.where(isOk).first;
        expect('${bingNav['url']}'.contains('bing.com'), isTrue,
            reason: 'navigate 必须真的到了 bing.com，实际 url=${bingNav['url']}');
        expect('${bingNav['snapshot_len']}', isNot('0'));

        // keyword 使用：type 的 input.text 与关键词逐字一致。
        final typed = typeRecords
            .where((r) => '${(r['input'] as Map?)?['text'] ?? ''}' == _keyword)
            .toList();
        expect(typed, isNotEmpty,
            reason: '模型必须用 browser_type 逐字输入关键词 "$_keyword"；'
                '实际 type 记录=${jsonEncode(typeRecords)}');

        // click 后 snapshot_len 变化：搜索结果页与首页明显不同。
        expect(clickRecords.where(isOk), isNotEmpty, reason: '必须有一次成功的 click');
        final clickRecord = clickRecords.where(isOk).last;
        _obs('click 记录', jsonEncode(clickRecord));
        expect('${clickRecord['url']}'.contains('search?q='), isTrue,
            reason: 'click 之后必须停在搜索结果页（url 带 search?q=），'
                '实际 url=${clickRecord['url']}');
        final clickSnapshotLen = clickRecord['snapshot_len'] as int? ?? 0;
        final navSnapshotLen = bingNav['snapshot_len'] as int? ?? 0;
        expect(clickSnapshotLen, isNot(equals(navSnapshotLen)),
            reason: 'click 后 snapshot_len 必须变化（首页 $navSnapshotLen vs 结果页 $clickSnapshotLen）');
        expect(clickSnapshotLen, greaterThan(0));
        expect(snapshotRecords.length, greaterThanOrEqualTo(2),
            reason: '模型必须至少 snapshot 两次（点搜索前 + 点搜索后）');

        // ④ stay-hidden：headless 结构上没有窗口；观测通道的 raise_count 必须恒 0，
        //    记录里也不再有用户接管 divergence 字段（本 change 已删）。
        for (final record in records) {
          expect(record['raise_count'], 0,
              reason: 'stay-hidden：worker 不许 raise（记录里有非 0 raise_count）');
          expect(record.containsKey('divergent'), isFalse,
              reason: 'divergence 已随 headless 退役，记录里不该再有 divergent');
        }

        // ⑤ landing 页反幻觉 token：测试自己经 sidecar 读一次**当时的**页面快照，
        //    取正文第一行非空文字；模型被要求逐字抄它 —— 没真读到页面就抄不出来。
        final liveSnapshotRaw =
            await core.sidecar.browserSnapshot(session.id, '{}');
        final liveSnapshot = jsonDecode(liveSnapshotRaw) as Map<String, dynamic>;
        _obs('测试自读的页面快照', {
          'ok': liveSnapshot['ok'],
          'url': liveSnapshot['url'],
          'title': liveSnapshot['title'],
          'snapshot_len': liveSnapshot['snapshot_len'],
        });
        expect(liveSnapshot['ok'], isTrue,
            reason: '测试自己再读一次页面失败：模型那边的浏览状态不可复核');
        final token = _firstLine('${liveSnapshot['snapshot'] ?? ''}');
        _obs('landing 反幻觉 token', token);
        expect(token, isNotNull, reason: '落地页快照没有可用的非空首行');
        final normalizedFinal = finalText.replaceAll(RegExp(r'\s+'), ' ');
        final normalizedToken = token!.replaceAll(RegExp(r'\s+'), ' ');
        expect(normalizedFinal.contains(normalizedToken), isTrue,
            reason: '模型回复必须逐字包含落地页快照第一行「$token」'
                '（否则它没真读到页面）；finalText=$finalText');

        // ⑥ 视觉证据（8.2）：截图失败**不阻断**测试（spec）；主循环读图验收。
        _obs('截图存在 / 字节',
            '${shot.existsSync()} / ${shot.existsSync() ? shot.lengthSync() : 0}');
        _obs('视觉验收方式', '主循环 read_image 读 $_shotPath'
            '（browser.screenshot 的页面 JPEG，不是窗口版 Flutter 场景截图）');
      } finally {
        // 8.2 失败路径：在 fail 抛出前仍尝试留一次页面截图；失败只记日志、不阻断，
        // 并确保不留下上一轮的旧图（开跑前已删过一次，这里再兜一次）。
        if (ws != null && sessionId != null && !captured) {
          try {
            final shotResponse = await ws.request(
              'browser.screenshot',
              {'sessionId': sessionId},
            );
            final result = shotResponse['result'];
            _obs('失败路径截图尝试', shotResponse);
            if (result is Map && result['ok'] == true) {
              final bytes = base64Decode('${result['image']}');
              shot.parent.createSync(recursive: true);
              shot.writeAsBytesSync(bytes, flush: true);
              _obs('失败路径截图已写入', '${shot.path} (${bytes.length} bytes)');
            }
          } catch (e) {
            _obs('失败路径截图尝试失败（非阻断）', '$e');
            try {
              if (shot.existsSync()) shot.deleteSync();
            } catch (_) {}
          }
        }
        await ws?.close();
        await core?.stop();
        try {
          DatabaseService.reset();
          tempRoot.deleteSync(recursive: true);
        } catch (e) {
          _obs('清理临时目录失败（不影响断言）', e);
        }
      }
    },
    timeout: const Timeout(Duration(minutes: 9)),
  );
}
